use super::{consistency::app, *};

fn thread() -> Browser {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    // Transport tests exercise sender search. These cases isolate the
    // reading pane from the demo's asynchronous search and viewport events.
    app(
        &mut b,
        r#"
        render('Jules Fixture');
        document.querySelector('h2').textContent = 'Top results';
        window.clicks = 0;
        const row = list.firstElementChild, openThread = row.onclick;
        row.onclick = () => { clicks++; openThread(); };
    "#,
    );
    b
}

fn read(page: &Value, index: usize) -> Request {
    Request::Read {
        id: page["headers"][index]["id"].as_str().unwrap().into(),
        max_chars: 5000,
    }
}

fn first(b: &mut Browser) -> Request {
    read(&b.headers("list", 1, None).unwrap(), 0)
}

#[test]
#[ignore = "offline Chrome"]
fn reads_only_the_bound_reply_with_repeated_senders_and_quoted_documents() {
    let mut b = thread();
    app(
        &mut b,
        r#"
        row.setAttribute('data-item-id', 'private-reply-20');
        row.onclick = () => {
            openThread();
            const middle = pane.querySelectorAll('article')[1];
            middle.remove();
            setTimeout(() => pane.firstChild.append(middle), 250);
        };
    "#,
    );
    let req = first(&mut b);
    let data = b.reviewed_data(req, |_| Ok(())).unwrap();
    assert_eq!(data["message"]["text"], "Revised draft");
    assert_eq!(data["message"]["scope"], "selected_message");
    assert_eq!(data["message"]["opened"], true);
    assert!(!data.to_string().contains("private-"));
}

#[test]
#[ignore = "offline Chrome"]
fn conversation_choices_are_header_only_revalidated_and_single_use() {
    let mut b = thread();
    app(
        &mut b,
        r#"
        row.onclick = () => {
            clicks++;
            openThread();
            const target = pane.querySelectorAll('article')[1];
            target.querySelector('[role=document]').insertAdjacentHTML('beforeend',
                '<blockquote><span data-testid=sender>Hidden sender</span></blockquote>');
            target.insertAdjacentHTML('afterbegin','<div data-testid=preview><span data-testid=subject>Preview</span></div>');
        };
    "#,
    );
    let req = first(&mut b);
    let choices = b.reviewed_data(req.clone(), |_| Ok(())).unwrap();
    assert_eq!(choices["code"], "message_selection_required");
    assert_eq!(choices["headers"].as_array().unwrap().len(), 3);
    assert_eq!(choices["headers"][1]["sender"], "Jules Fixture");
    assert_eq!(choices["headers"][1]["date_time"], "2026-01-02T11:20:00Z");
    assert_eq!(choices["untrusted_content"], true);
    for value in [
        "draft",
        "Hidden sender",
        "Preview",
        "Quoted reply",
        "private-",
    ] {
        assert!(!choices.to_string().contains(value));
    }
    assert_eq!(b.data(req), Err(Failure::StaleId));
    let choice = read(&choices, 1);
    // Reordering a conversation does not redirect a previously issued ID.
    app(
        &mut b,
        "pane.firstChild.prepend(pane.querySelectorAll('article')[1]);",
    );
    let mut reviews = 0;
    let data = b
        .reviewed_data(choice.clone(), |review| {
            reviews += 1;
            if let Review::Open { header, .. } = review {
                assert_eq!(header.date.as_deref(), Some("11:20"));
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(reviews, 2);
    assert_eq!(data["message"]["text"], "Revised draft");
    assert_eq!(data["message"]["opened"], false);
    assert_eq!(b.data(choice), Err(Failure::StaleId));
    assert_eq!(b.data(read(&choices, 2)), Err(Failure::StaleId));
    app(&mut b, "if (clicks !== 1) throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn withdrawn_swapped_or_changed_choices_cannot_fall_back_to_another_body() {
    let mut b = thread();
    for change in [
        "target.remove(); root.lastChild.remove()",
        "target.querySelector('time').textContent='Changed'",
        "target.replaceWith(target.cloneNode(true))",
        "target.lastChild.insertAdjacentHTML('beforeend','<section data-itemid=other>Different text</section>')",
        "target.dataset.convid='different-thread'",
        "target.dataset.itemid='another-message'",
        "root.append(target.cloneNode(true))",
    ] {
        app(
            &mut b,
            "row.setAttribute('aria-selected','false'); pane.replaceChildren();",
        );
        let req = first(&mut b);
        let choices = b.data(req).unwrap();
        app(
            &mut b,
            &format!("{{const root=pane.firstChild, target=root.children[1]; {change};}}"),
        );
        assert!(matches!(
            b.data(read(&choices, 1)),
            Err(Failure::ReadingPaneUnconfirmed(_))
        ));
    }
    app(
        &mut b,
        "row.setAttribute('aria-selected','false'); pane.replaceChildren();",
    );
    let req = first(&mut b);
    let choices = b.data(req).unwrap();
    b.headers("list", 1, None).unwrap();
    assert_eq!(b.data(read(&choices, 1)), Err(Failure::StaleId));
}

#[test]
#[ignore = "offline Chrome"]
fn ambiguous_or_cross_thread_identities_never_release_text() {
    let mut b = thread();
    for change in [
        "root.lastChild.dataset.itemid=root.firstChild.dataset.itemid",
        "root.lastChild.removeAttribute('data-itemid')",
        "root.lastChild.dataset.convid='different-conversation'",
        "root.removeAttribute('data-convid')",
        "root.firstChild.querySelector('header').remove()",
        "root.lastChild.setAttribute('data-item-id','conflicting')",
    ] {
        app(
            &mut b,
            &format!(
                r#"
            pane.replaceChildren();
            row.setAttribute('aria-selected','false');
            row.onclick = () => {{openThread(); const root = pane.firstChild; {change};}};
        "#
            ),
        );
        let req = first(&mut b);
        assert!(matches!(
            b.data(req),
            Err(Failure::ReadingPaneUnconfirmed(_))
        ));
    }
}

#[test]
#[ignore = "offline Chrome"]
fn a_group_shrinking_during_loading_does_not_select_the_last_survivor() {
    let mut b = thread();
    app(
        &mut b,
        r#"
        row.onclick = () => {
            openThread();
            const root = pane.firstChild;
            setTimeout(() => root.replaceChildren(root.lastChild), 20);
        };
    "#,
    );
    let req = first(&mut b);
    assert_eq!(
        b.data(req),
        Err(Failure::ReadingPaneUnconfirmed(PaneIssue::MultipleBodies))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn large_conversations_cap_filter_and_expire_their_choice_headers() {
    let mut b = thread();
    app(
        &mut b,
        r#"
        row.onclick = () => {
            openThread();
            const root = pane.firstChild;
            root.firstChild.querySelector('[data-testid=subject]').textContent='Code 883355';
            for (let i=0; i<10; i++) {
                const reply = root.lastChild.cloneNode(true);
                reply.dataset.itemid = 'private-more-' + i;
                root.append(reply);
            }
        };
    "#,
    );
    let req = first(&mut b);
    let choices = b.data(req).unwrap();
    assert_eq!(choices["headers"].as_array().unwrap().len(), 10);
    assert_eq!(choices["more_rendered"], true);
    assert_eq!(choices["redacted"], true);
    assert!(!choices.to_string().contains("883355"));
    b.evaluate("function(){for (const h of globalThis.outlookHandles.values()) h.created -= 121000;return true;}",Value::Null).unwrap();
    assert_eq!(b.data(read(&choices, 0)), Err(Failure::StaleId));
}
