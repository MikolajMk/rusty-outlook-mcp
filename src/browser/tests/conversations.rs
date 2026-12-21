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

fn conflict(result: Result<Value>) -> PaneConflict {
    match result {
        Err(Failure::ReadingPaneUnconfirmed(PaneIssue::MultipleBodies(d))) => d,
        _ => panic!("expected a typed refusal with no message"),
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
    use ConflictCause::*;
    for (change, expected) in [
        (
            "root.lastChild.dataset.itemid=root.firstChild.dataset.itemid",
            Some(DuplicateReplyKey),
        ),
        (
            "root.lastChild.removeAttribute('data-itemid')",
            Some(MissingReplyKey),
        ),
        (
            "root.lastChild.dataset.convid='different-conversation'",
            None,
        ),
        (
            "root.removeAttribute('data-convid')",
            Some(MissingConversationBinding),
        ),
        (
            "root.firstChild.querySelector('header').remove()",
            Some(MissingReplyHeader),
        ),
        (
            "root.lastChild.setAttribute('data-item-id','conflicting')",
            None,
        ),
        (
            "root.setAttribute('data-conversation-id','conflicting')",
            None,
        ),
        ("pane.append(root.cloneNode(true))", Some(MultiplePanes)),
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
        let result = b.data(req);
        if let Some(expected) = expected {
            assert_eq!(conflict(result).cause, expected);
        } else {
            assert_eq!(
                result,
                Err(Failure::ReadingPaneUnconfirmed(PaneIssue::BindingMismatch))
            );
        }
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
    assert_eq!(conflict(b.data(req)).cause, ConflictCause::GroupChanged);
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

// Exercise the search result's original ID in the production inspection
// path. The URL is intercepted by the test fixture with Chrome offline.
enum ReplyLayout {
    Identified,
    OneMissingKey,
    Unkeyed,
}

fn sender_result(b: &mut Browser, layout: ReplyLayout) -> Request {
    app(
        b,
        r#"
        window.clicks = 0;
        const field = document.querySelector('input');
        field.onkeydown = event => {
            if (event.key !== 'Enter' || field.value !== 'from:jules@example.invalid') return;
            history.pushState(null, '', '/mail/0/search/fixture/');
            list.setAttribute('aria-busy','true');
            setTimeout(() => {
                render('Jules Fixture');
                document.querySelector('h2').textContent = 'Top results';
                const row = list.firstElementChild, open = row.onclick;
                row.onclick = () => {
                    clicks++;
                    open();
                    const root = pane.firstChild;
                    root.setAttribute('data-conversation-id', root.dataset.convid);
                    root.removeAttribute('data-convid');
                    history.pushState(null, '', '/mail/0/search/fixture/id/thread');
                    for (const article of root.children) {
                        const body = article.querySelector('[role=document]');
                        body.setAttribute('data-message-id',article.dataset.itemid);
                        article.removeAttribute('data-itemid');
                        body.setAttribute('aria-label','Message body');
                        article.querySelector('[data-testid=sender]').dataset.testid='message-sender';
                        article.querySelector('[data-testid=subject]').dataset.testid='message-subject';
                        body.insertAdjacentHTML('beforeend',
                            '<blockquote><article data-message-id="injected"><span data-testid="sender">Impostor</span><div role="document">Secret quote</div></article></blockquote>');
                    }
                    if (window.incomplete)
                        root.lastChild.querySelector('[role=document]').removeAttribute('data-message-id');
                    if (window.unkeyed) {
                        root.removeAttribute('data-conversation-id');
                        for (const article of [...root.children]) {
                            const wrapper = document.createElement('div');
                            article.querySelector('[role=document]').removeAttribute('data-message-id');
                            wrapper.append(...article.childNodes);
                            article.replaceWith(wrapper);
                        }
                    }
                };
                list.removeAttribute('aria-busy');
            },100);
        };
    "#,
    );
    match layout {
        ReplyLayout::Identified => (),
        ReplyLayout::OneMissingKey => app(b, "window.incomplete = true"),
        ReplyLayout::Unkeyed => app(b, "window.unkeyed = true"),
    }
    let page = b
        .reviewed_data(
            Request::Search {
                query: "from:jules@example.invalid".into(),
                limit: 10,
            },
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(page["view"]["search_active"], true);
    assert_eq!(page["matched_rows"], 1);
    read(&page, 0)
}

#[test]
#[ignore = "offline Chrome"]
fn sender_search_selects_a_verified_reply_by_header_after_route_and_order_change() {
    let mut b = routed::mailbox();
    let request = sender_result(&mut b, ReplyLayout::Identified);
    let choices = b.reviewed_data(request, |_| Ok(())).unwrap();
    assert_eq!(choices["code"], "message_selection_required");
    let headers = choices["headers"].as_array().unwrap();
    assert_eq!(headers.len(), 3);
    for marker in ["draft", "Impostor", "Secret quote", "injected", "private-"] {
        assert!(!choices.to_string().contains(marker));
    }
    let reply = headers
        .iter()
        .find(|h| h["date_time"] == "2026-01-02T11:20:00Z")
        .unwrap();
    assert_eq!(reply["sender"], "Jules Fixture");
    app(
        &mut b,
        "pane.firstChild.append(pane.firstChild.children[1])",
    );
    let id = reply["id"].as_str().unwrap().to_owned();
    let data = b
        .reviewed_data(
            Request::Read {
                id,
                max_chars: 5000,
            },
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(data["message"]["text"], "Revised draft");
    assert_eq!(data["message"]["opened"], false);
    app(&mut b, "if (clicks !== 1) throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn sender_search_rejects_an_unidentified_reply_even_with_a_key_in_quoted_html() {
    let mut b = routed::mailbox();
    let req = sender_result(&mut b, ReplyLayout::OneMissingKey);
    let diagnostic = conflict(b.reviewed_data(req.clone(), |review| {
        assert!(matches!(review, Review::Open { .. }));
        Ok(())
    }));
    assert_eq!(diagnostic.cause, ConflictCause::MissingReplyKey);
    assert_eq!(diagnostic.message_keys, Coverage::Partial);
    assert_eq!(diagnostic.conversation_keys, Coverage::All);
    assert_eq!(diagnostic.labelled_bodies, Coverage::All);
    assert_eq!(b.data(req), Err(Failure::StaleId));
    app(&mut b, "if (clicks !== 1) throw Error('repeated click')");
}

// Reproduce only the structural signals of the reported failure. The
// search row names a conversation, but labelled bodies have no known keys
// or enclosing articles. Nearby header-shaped nodes are not evidence.
#[test]
#[ignore = "offline Chrome"]
fn sender_search_with_only_a_conversation_row_and_unkeyed_bodies_stops_before_selection() {
    let mut b = routed::mailbox();
    let request = sender_result(&mut b, ReplyLayout::Unkeyed);
    let diagnostic = conflict(b.reviewed_data(request, |review| {
        assert!(matches!(review, Review::Open { .. }));
        Ok(())
    }));
    assert_eq!(
        diagnostic,
        PaneConflict {
            cause: ConflictCause::MissingReplyKey,
            row_item: false,
            row_conversation: true,
            pane: true,
            item_keys: Coverage::None,
            conversation_keys: Coverage::None,
            message_keys: Coverage::None,
            articles: Coverage::None,
            labelled_bodies: Coverage::All,
            header_markers: Coverage::None,
            links: Some(PaneLinks {
                route_changed: true,
                route_item: true,
                route_matches: false,
                route_variant: false,
                distinct_dates: true,
                controls_pane: false,
                list_expander: false,
                separate_containers: Coverage::All,
                unique_body_ids: Coverage::None,
                unique_container_ids: Coverage::None,
                labelled_by: Coverage::None,
                controls_body: Coverage::None,
                regions: Coverage::None,
                headers: Coverage::All,
                sender_fields: Coverage::All,
                date_fields: Coverage::All,
                complete_dates: Coverage::All,
                time_labels: Coverage::None,
                contact_controls: Coverage::None,
                disclosure_controls: Coverage::None,
                header_issues: None,
            }),
        }
    );
    let count = b
        .evaluate(
            "function(){return globalThis.outlookHandles.size}",
            Value::Null,
        )
        .unwrap();
    assert_eq!(count, 0);
    app(&mut b, "if (clicks !== 1) throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn route_and_element_ids_alone_do_not_verify_an_interactive_reply_header() {
    let mut b = routed::mailbox();
    let request = sender_result(&mut b, ReplyLayout::Unkeyed);
    app(
        &mut b,
        r#"
        list.firstChild.addEventListener('click', event => {
            const row = event.currentTarget;
            const root = pane.firstChild;
            root.id = 'fixture-pane';
            row.setAttribute('aria-controls', root.id);
            row.setAttribute('aria-expanded','false');
            history.replaceState(null, '', '/mail/0/search/fixture/id/' + row.dataset.convid);
            for (const wrapper of root.children) {
                const header = wrapper.querySelector('header');
                const body = wrapper.querySelector('[role=document]');
                const suffix = crypto.randomUUID();
                wrapper.id = 'fixture-owner-' + suffix;
                wrapper.setAttribute('role','region');
                header.id = 'fixture-header-' + suffix;
                body.id = 'fixture-body-' + suffix;
                body.setAttribute('aria-labelledby',header.id);
                header.setAttribute('aria-controls',body.id);
                header.setAttribute('aria-expanded','true');
            }
        });
    "#,
    );
    let diagnostic = conflict(b.data(request));
    assert_eq!(diagnostic.cause, ConflictCause::MissingReplyHeader);
    let links = diagnostic.links.unwrap();
    assert!(links.route_matches && links.controls_pane && links.list_expander);
    assert!(links.header_issues.unwrap().no_contact_control);
    assert_eq!(links.unique_container_ids, Coverage::All);
    assert_eq!(links.unique_body_ids, Coverage::All);
    assert_eq!(links.labelled_by, Coverage::All);
    assert_eq!(links.controls_body, Coverage::All);
    assert_eq!(links.regions, Coverage::All);
    assert_eq!(links.disclosure_controls, Coverage::All);
    let wire = json!(diagnostic);
    assert!(!wire.to_string().contains("fixture"));
    let mut contaminated = wire;
    contaminated["links"]["body_id"] = json!("not allowed");
    assert!(serde_json::from_value::<PaneConflict>(contaminated).is_err());
}

// No article, data item ID, time element, Outlook date class or sender
// test ID. This is a structural fixture, independent of mailbox data.
const INTERACTIVE: &str = r#"
    window.interactive = root => {
        for (const wrapper of root.children) {
            const header = wrapper.querySelector('header');
            const time = header.querySelector('time').textContent;
            const label = header.querySelector('span').textContent;
            const body = wrapper.querySelector('[role=document]');
            const group = document.createElement('div');
            group.innerHTML = '<div role="heading"><span role="button" aria-haspopup="dialog"></span></div>' +
                '<button aria-expanded="true">Toggle</button><span class="stamp"></span>' +
                '<span data-testid="snippet">Private preview</span>' +
                '<span hidden>Private hidden text</span>';
            group.querySelector('[role=button]').textContent = label;
            group.querySelector('.stamp').textContent = 'Fri 1/2/2026 ' + time + ' AM';
            header.replaceWith(group);
            body.setAttribute('aria-label','Message body');
            body.insertAdjacentHTML('beforeend',
                '<blockquote><div role="heading">Fake header</div><span>12:34</span></blockquote>');
        }
    };
"#;

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_search_uses_the_changed_route_and_selects_by_header_without_another_click() {
    let mut b = routed::mailbox();
    let req = sender_result(&mut b, ReplyLayout::Unkeyed);
    app(&mut b, INTERACTIVE);
    app(
        &mut b,
        r#"
        document.documentElement.lang = 'en-US';
        list.firstChild.addEventListener('click', event => {
            const row = event.currentTarget;
            const root = pane.firstChild;
            row.setAttribute('aria-expanded','false');
            history.replaceState(null, '', '/mail/0/search/fixture/id/' + encodeURIComponent(row.dataset.convid));
            interactive(root);
            root.firstChild.id = 'private-unstable-element-id';
            root.prepend(root.children[1]);
        });
    "#,
    );
    let choices = b.reviewed_data(req, |_| Ok(())).unwrap();
    assert_eq!(choices["code"], "message_selection_required");
    assert_eq!(choices["snapshot_bound"], true);
    assert_eq!(choices["opened"], true);
    assert!(choices.get("message").is_none());
    for secret in [
        "draft",
        "private-",
        "Private",
        "Fake header",
        "Toggle",
        "Secret quote",
        "Impostor",
    ] {
        assert!(!choices.to_string().contains(secret));
    }
    let headers = choices["headers"].as_array().unwrap();
    assert_eq!(headers.len(), 3);
    let target = headers
        .iter()
        .find(|h| h["date_time"] == "2026-01-02T11:20:00")
        .unwrap();
    assert_eq!(target["heading"], "Jules Fixture");
    assert!(target["sender"].is_null() && target["subject"].is_null());
    let req = Request::Read {
        id: target["id"].as_str().unwrap().into(),
        max_chars: 5000,
    };
    let result = b
        .reviewed_data(req.clone(), |review| {
            if let Review::Open { header, .. } = review {
                assert_eq!(header.heading.as_deref(), Some("Jules Fixture"));
                assert_eq!(header.date.as_deref(), Some("Fri 1/2/2026 11:20 AM"));
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(result["message"]["text"], "Revised draft");
    assert_eq!(result["message"]["opened"], false);
    assert_eq!(b.data(req), Err(Failure::StaleId));
    app(&mut b, "if (clicks !== 1) throw Error('repeated click')");
}

// A second layout binds the conversation in the pane itself. Use a normal
// folder, alternate language and semantic headers. No search URL required.
fn unkeyed_folder(b: &mut Browser, change: &str) -> Request {
    app(b, INTERACTIVE);
    app(
        b,
        &format!(
            r#"
        document.querySelector('h2').textContent = 'Inbox';
        document.documentElement.lang = 'pl';
        pane.replaceChildren();
        row.setAttribute('aria-selected','false');
        row.onclick = () => {{
            openThread();
            const root = pane.firstChild;
            for (const reply of root.children) {{
                reply.removeAttribute('data-itemid');
                reply.querySelector('[role=document]').setAttribute('aria-label','Treść wiadomości');
            }}
            {change}
        }};
    "#
        ),
    );
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["view"]["search_active"], false);
    read(&page, 0)
}

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_folder_with_semantic_headers_can_select_a_reply_without_a_route() {
    let mut b = thread();
    let req = unkeyed_folder(&mut b, "");
    let choices = b.data(req).unwrap();
    assert_eq!(choices["snapshot_bound"], true);
    let target = choices["headers"]
        .as_array()
        .unwrap()
        .iter()
        .position(|h| h["sender"] == "Jules Fixture" && h["date"] == "11:30")
        .unwrap();
    assert_eq!(
        b.data(read(&choices, target)).unwrap()["message"]["text"],
        "Final draft"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_ids_expire_on_transient_edits_movement_and_snapshot_replacement() {
    let mut b = thread();
    for change in [
        "const s = body.firstChild.data; body.firstChild.data='changed'; body.firstChild.data=s",
        "target.replaceWith(target.cloneNode(true))",
        "const next=target.nextSibling; root.append(target); root.insertBefore(target,next)",
        "root.remove(); pane.append(root)",
        "pane.remove(); document.body.append(pane)",
        "target.querySelector('time').textContent='changed'",
        "target.setAttribute('data-message-id','unexpected')",
        "root.lastChild.remove()",
        "body.hidden=true; body.hidden=false",
    ] {
        let req = unkeyed_folder(&mut b, "");
        let choices = b.data(req).unwrap();
        app(
            &mut b,
            &format!(
                "{{const root=pane.firstChild,target=root.children[1],body=target.lastChild;{change};}}"
            ),
        );
        let failure = b.data(read(&choices, 1)).unwrap_err();
        assert!(matches!(failure, Failure::SnapshotChanged(_)), "{change}");
        assert_eq!(b.data(read(&choices, 0)), Err(failure), "{change}");
    }
    let req = unkeyed_folder(&mut b, "");
    let choices = b.data(req).unwrap();
    b.headers("list", 1, None).unwrap();
    assert_eq!(b.data(read(&choices, 1)), Err(Failure::StaleId));
    assert_eq!(
        b.evaluate("function(){return !globalThis.outlookGuard}", Value::Null)
            .unwrap(),
        true
    );
}

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_groups_refuse_missing_conflicting_or_indistinguishable_headers() {
    let mut b = thread();
    for change in [
        "interactive(root); root.firstChild.querySelector('[role=heading]').remove()",
        "interactive(root); root.firstChild.querySelector('[aria-expanded]').remove()",
        "interactive(root); root.firstChild.querySelector('[aria-haspopup]').remove()",
        "interactive(root); root.firstChild.lastChild.before(root.firstChild.lastChild.cloneNode(true)); root.firstChild.lastChild.hidden=true",
        "interactive(root); root.removeAttribute('data-convid')",
        "interactive(root); root.firstChild.dataset.itemid='only-one'",
        "interactive(root); root.firstChild.querySelector('[role=heading]').insertAdjacentHTML('afterend','<h3>Ambiguous</h3>')",
        "interactive(root); root.firstChild.querySelector('[role=heading]').after(root.firstChild.lastChild);",
    ] {
        let req = unkeyed_folder(&mut b, change);
        assert!(
            matches!(b.data(req), Err(Failure::ReadingPaneUnconfirmed(_))),
            "{change}"
        );
        assert_eq!(
            b.evaluate(
                "function(){return globalThis.outlookHandles.size}",
                Value::Null
            )
            .unwrap(),
            0
        );
    }
    for change in [
        "interactive(root); for (const el of root.querySelectorAll('.stamp')) el.textContent = '12:00'",
        "interactive(root); let i=0; for (const el of root.querySelectorAll('[aria-haspopup]')) el.textContent = 'Code '+(123456 + i++); for (const stamp of root.querySelectorAll('.stamp')) stamp.remove()",
    ] {
        let req = unkeyed_folder(&mut b, change);
        assert_eq!(
            b.data(req),
            Err(Failure::ReadingPaneUnconfirmed(PaneIssue::AmbiguousHeaders))
        );
        assert_eq!(
            b.evaluate(
                "function(){return globalThis.outlookHandles?.size || 0}",
                Value::Null
            )
            .unwrap(),
            0
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn changing_the_rendered_headers_outside_the_pane_invalidates_snapshot_choices() {
    let mut b = thread();
    let req = unkeyed_folder(&mut b, "");
    let choices = b.data(req).unwrap();
    // Styles elsewhere can hide a sibling without a mutation inside the pane.
    app(
        &mut b,
        r#"
        const sheet = new CSSStyleSheet();
        sheet.replaceSync('article:first-child{display:none}');
        document.adoptedStyleSheets = [sheet];
        if (pane.firstChild.firstChild.getClientRects().length ||
            !pane.firstChild.children[1].getClientRects().length) throw Error('fixture visibility');
        "#,
    );
    assert_eq!(
        b.data(read(&choices, 1)),
        Err(Failure::SnapshotChanged(SnapshotChange::Membership))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_choices_reject_a_nested_document_and_expire_even_without_dom_changes() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"root.firstChild.lastChild.insertAdjacentHTML('beforeend','<div role="document">Different document</div>')"#,
    );
    let choices = b.data(req).unwrap();
    assert_eq!(
        conflict(b.data(read(&choices, 0))).cause,
        ConflictCause::NestedBodies
    );
    let req = unkeyed_folder(&mut b, "");
    let choices = b.data(req).unwrap();
    b.evaluate("function(){for (const h of globalThis.outlookHandles.values()) h.created -= 121000;return true;}",Value::Null).unwrap();
    assert_eq!(
        b.data(read(&choices, 1)),
        Err(Failure::SnapshotChanged(SnapshotChange::Expired))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn an_action_in_a_heading_does_not_hide_or_supply_the_reply_label() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"
        interactive(root);
        for (const wrapper of root.children) {
            const heading = wrapper.querySelector('[role=heading]');
            const action = document.createElement('button');
            action.textContent = 'Private action text';
            heading.append(action);
            const stamp = wrapper.querySelector('.stamp');
            stamp.setAttribute('role','button');
            stamp.textContent = stamp.textContent.replace('Fri 1/2/2026 ', 'pt. 02.01.2026 ').replace(' AM','');
        }
    "#,
    );
    let choices = b.data(req).unwrap();
    assert_eq!(choices["snapshot_bound"], true);
    assert!(!choices.to_string().contains("Private"));
    let headers = choices["headers"].as_array().unwrap();
    assert!(headers.iter().all(|h| h["heading"] == "Jules Fixture"));
    let index = headers
        .iter()
        .position(|h| h["date_time"] == "2026-01-02T11:20:00")
        .unwrap();
    assert_eq!(
        b.data(read(&choices, index)).unwrap()["message"]["text"],
        "Revised draft"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn nested_contact_controls_do_not_make_a_recipient_or_an_action_a_sender() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"
        interactive(root);
        for (const wrapper of root.children) {
            const heading = wrapper.querySelector('[role=heading]');
            heading.innerHTML = '<button aria-label="Private address">Private action</button>';
            heading.insertAdjacentHTML('beforeend','<span role="button" aria-haspopup="dialog">Private recipient 1</span><span role="button" aria-haspopup="dialog">Private recipient 2</span>');
            wrapper.querySelector('.stamp').remove();
        }
    "#,
    );
    let diag = conflict(b.data(req));
    assert_eq!(diag.cause, ConflictCause::MissingReplyHeader);
    assert!(diag.links.unwrap().header_issues.unwrap().no_display_label);
    assert!(!json!(diag).to_string().contains("Private"));
}

#[test]
#[ignore = "offline Chrome"]
fn reply_dates_require_an_unambiguous_calendar_and_never_come_from_attributes() {
    let mut b = thread();
    for (date, lang, expected) in [
        ("Fri 18/12/2026", "en", Some("2026-12-18T11:10:00")),
        ("Fri 12/18/2026", "en", Some("2026-12-18T11:10:00")),
        ("Fri 02/01/2026", "en-GB", Some("2026-01-02T11:10:00")),
        ("Fri 02/01/2026", "en", None),
        ("Fri 31/02/2026", "en-GB", None),
    ] {
        let req = unkeyed_folder(
            &mut b,
            &format!(
                r#"
            interactive(root);
            document.documentElement.lang = '{lang}';
            for (const wrapper of root.children) {{
                const stamp = wrapper.querySelector('.stamp');
                stamp.title = 'Private header 10:43';
                stamp.textContent = stamp.textContent.replace('Fri 1/2/2026 ', '{date} ').replace(' AM','');
            }}
        "#
            ),
        );
        let result = b.data(req).unwrap();
        assert_eq!(result["headers"][0]["date_time"], json!(expected));
        assert!(!result.to_string().contains("Private"));
    }
}

#[test]
#[ignore = "offline Chrome"]
fn diagnostic_separates_header_and_date_ambiguity_without_exposing_labels() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"
        interactive(root);
        root.firstChild.querySelector('[role=heading]').remove();
        root.children[1].querySelector('[role=heading]').insertAdjacentHTML('beforebegin','<h4>Secret heading</h4>');
        root.lastChild.querySelector('.stamp').insertAdjacentHTML('afterend','<span>10:23</span>');
    "#,
    );
    let diagnostic = conflict(b.data(req));
    let flags = diagnostic.links.unwrap().header_issues.unwrap();
    assert!(flags.no_leading_header && flags.competing_headers && flags.competing_dates);
    let mut wire = json!(diagnostic);
    assert!(!wire.to_string().contains("Secret"));
    wire["links"]["header_issues"]["text"] = json!("sensitive");
    assert!(serde_json::from_value::<PaneConflict>(wire).is_err());
}

#[test]
#[ignore = "offline Chrome"]
fn split_headings_are_resolved_by_role_even_with_reordered_recipients_and_dates() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"
        interactive(root);
        for (const wrapper of root.children) {
            const heading = wrapper.querySelector('[role=heading]');
            const stamp = wrapper.querySelector('.stamp');
            stamp.setAttribute('role','heading');
            stamp.textContent = stamp.textContent.replace('Fri 1/2/2026 ', 'pt. 02.01.2026 ').replace(' AM','');
            heading.insertAdjacentHTML('beforebegin','<h4>Do: <span role="button" aria-haspopup="dialog">Private recipient</span></h4>');
            heading.insertAdjacentHTML('afterend','<div role="heading">Cc: Private list</div>');
            heading.insertAdjacentHTML('beforebegin','<h3><button>Private action</button></h3>');
        }
        const middle = root.children[1];
        middle.firstChild.prepend(middle.querySelector('.stamp'));
        root.append(middle);
    "#,
    );
    let choices = b.data(req).unwrap();
    assert_eq!(choices["code"], "message_selection_required");
    assert_eq!(choices["snapshot_bound"], true);
    assert!(!choices.to_string().contains("Private"));
    let headers = choices["headers"].as_array().unwrap();
    assert!(headers.iter().all(|h| h["heading"] == "Jules Fixture"));
    let index = headers
        .iter()
        .position(|h| h["date_time"] == "2026-01-02T11:20:00")
        .unwrap();
    assert_eq!(
        b.data(read(&choices, index)).unwrap()["message"]["text"],
        "Revised draft"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn two_competing_sender_headings_or_a_recipient_without_a_sender_do_not_supply_a_label() {
    let mut b = thread();
    for change in [
        "const other=heading.cloneNode(true);other.firstChild.textContent='Other person';heading.after(other)",
        "heading.insertAdjacentHTML('beforebegin','<h3>Second unclassified label</h3>')",
        "heading.innerHTML='To: <span role=button aria-haspopup=dialog>Private recipient</span>';root.firstChild.querySelector('.stamp').remove()",
    ] {
        let req = unkeyed_folder(
            &mut b,
            &format!(
                "interactive(root);const heading=root.firstChild.querySelector('[role=heading]');{change};"
            ),
        );
        let diag = conflict(b.data(req));
        assert_eq!(diag.cause, ConflictCause::MissingReplyHeader);
        assert!(diag.links.unwrap().header_issues.is_some());
        assert!(!json!(diag).to_string().contains("Private"));
    }
}

#[test]
#[ignore = "offline Chrome"]
fn cosmetic_pane_updates_preserve_the_same_verified_reply() {
    let mut b = thread();
    let req = unkeyed_folder(&mut b, "");
    let page = b.data(req).unwrap();
    app(
        &mut b,
        r#"{
        const root=pane.firstChild;
        root.classList.add('focused');
        root.querySelector('header').append(document.createElement('button'));
    }"#,
    );
    let req = read(&page, 1);
    let data = b.data(req).unwrap();
    assert_eq!(data["message"]["text"], "Revised draft");
    assert_eq!(data["message"]["opened"], false);
}

#[test]
#[ignore = "offline Chrome"]
fn direct_read_refuses_a_second_document_and_ends_at_the_reply_separator() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for content in [
        "Current<section role=document aria-label='Message body'>Prior</section>",
        "Current<section data-testid=message-body>Prior</section>",
    ] {
        app(
            &mut b,
            &format!(
                r#"render('');list.firstChild.click();pane.firstChild.innerHTML="{content}";"#
            ),
        );
        let req = first(&mut b);
        assert_eq!(conflict(b.data(req)).cause, ConflictCause::NestedBodies);
    }
    app(
        &mut b,
        r#"render('');list.firstChild.click();
        pane.firstChild.innerHTML='<table><tr><td>June</td><td>100</td></tr></table><div>Current</div>End<div id="divRplyFwdMsg">From</div><div>Prior</div>';"#,
    );
    let req = first(&mut b);
    let result = b.data(req).unwrap();
    assert_eq!(result["message"]["text"], "June 100\nCurrent\nEnd");
}

#[test]
#[ignore = "offline Chrome"]
fn a_complete_semantic_reply_in_one_article_needs_no_header_wrapper() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        "for (const h of root.querySelectorAll('header')) h.replaceWith(...h.childNodes)",
    );
    let choices = b.data(req).unwrap();
    let data = b.data(read(&choices, 1)).unwrap();
    assert_eq!(data["message"]["text"], "Revised draft");
    let req = unkeyed_folder(
        &mut b,
        "const h=root.firstChild.querySelector('header');h.querySelector('time').remove();h.replaceWith(...h.childNodes)",
    );
    assert_eq!(
        conflict(b.data(req)).cause,
        ConflictCause::MissingReplyHeader
    );
}

#[test]
#[ignore = "offline Chrome"]
fn only_a_pure_message_wrapper_can_share_a_body_boundary() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"render('');list.firstChild.click();
        pane.firstChild.setAttribute('aria-label','Message body');
        pane.firstChild.innerHTML='<div><div role="document">Only message</div></div>';"#,
    );
    let req = first(&mut b);
    assert_eq!(b.data(req).unwrap()["message"]["text"], "Only message");
    app(&mut b, "pane.firstChild.firstChild.dataset.convid='other'");
    let req = first(&mut b);
    assert_eq!(conflict(b.data(req)).cause, ConflictCause::NestedItem);
    app(&mut b, "delete pane.firstChild.firstChild.dataset.convid");
    app(&mut b, "pane.firstChild.prepend('Different message')");
    let req = first(&mut b);
    assert_eq!(conflict(b.data(req)).cause, ConflictCause::NestedBodies);
}

#[test]
#[ignore = "offline Chrome"]
fn a_verified_conversation_survives_header_actions_and_one_unique_row_remount() {
    let mut b = thread();
    app(
        &mut b,
        "folders[0].dataset.folderid='stable';folders[0].innerHTML='<span>Inbox</span><span>38</span>'",
    );
    let req = unkeyed_folder(&mut b, "");
    let page = b.reviewed_data(req, |_| Ok(())).unwrap();
    let id = read(&page, 1);
    app(
        &mut b,
        r#"{
        const article=pane.firstChild.children[1], header=article.firstChild;
        folders[0].lastChild.textContent='37';
        article.classList.add('focus');
        header.setAttribute('aria-description','New tooltip');
        header.insertAdjacentHTML('beforeend','<button title="Reply"><span>Action</span></button>');
        row.replaceWith(row.cloneNode(true));
    }"#,
    );
    let result = b.reviewed_data(id, |_| Ok(())).unwrap();
    assert_eq!(result["message"]["text"], "Revised draft");
    assert_eq!(result["message"]["opened"], false);
    assert!(!result.to_string().contains("tooltip"));
}

#[test]
#[ignore = "offline Chrome"]
fn remounting_cannot_change_a_selected_result_or_swap_a_reply() {
    for change in [
        "const copy=row.cloneNode(true);row.replaceWith(copy);list.append(copy.cloneNode(true))",
        "const copy=row.cloneNode(true);copy.dataset.convid='changed';row.replaceWith(copy)",
        "const copy=row.cloneNode(true);copy.setAttribute('aria-selected','false');row.replaceWith(copy)",
        "const copy=row.cloneNode(true);copy.firstChild.textContent='Other';row.replaceWith(copy)",
        "const body=pane.firstChild.children[1].lastChild;body.className='other';body.className=''",
        "const header=pane.firstChild.children[1].firstChild;header.insertAdjacentHTML('beforeend','<button><time datetime=\"2020-12-01\">Other</time></button>')",
    ] {
        let mut b = thread();
        let req = unkeyed_folder(&mut b, "");
        let page = b.data(req).unwrap();
        app(&mut b, &format!("{{{change};}}"));
        let err = b.reviewed_data(read(&page, 1), |_| Ok(())).unwrap_err();
        assert!(
            matches!(
                err,
                Failure::SnapshotChanged(
                    SnapshotChange::Row
                        | SnapshotChange::BodyAttribute
                        | SnapshotChange::PaneStructure
                )
            ),
            "{change} {err:?}"
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn wait_for_late_hydration_before_issuing_single_use_choices() {
    let mut b = thread();
    let req = unkeyed_folder(
        &mut b,
        r#"setTimeout(()=>{
        const article=root.children[1];
        article.lastChild.firstChild.data='Hydrated answer';
        article.querySelector('time').textContent='11:24';
    },170)"#,
    );
    let p = b.data(req).unwrap();
    let actual = p["headers"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v["date"] == "11:24")
        .unwrap();
    assert_eq!(
        b.data(read(&p, actual)).unwrap()["message"]["text"],
        "Hydrated answer"
    );
}

// The row identifies the thread. Only the initial click creates a verified
// route transition. The three replies share a display name and have no IDs.
fn open_unkeyed_search(b: &mut Browser) -> Value {
    let request = sender_result(b, ReplyLayout::Unkeyed);
    app(b, INTERACTIVE);
    app(
        b,
        r#"
        document.documentElement.lang = 'en-US';
        list.firstChild.addEventListener('click', event => {
            const row = event.currentTarget;
            const root = pane.firstChild;
            history.replaceState(null, '', '/mail/0/search/fixture/id/' + encodeURIComponent(row.dataset.convid));
            interactive(root);
            for (const [i, reply] of [...root.children].entries()) {
                reply.querySelector('[role=document]').insertAdjacentHTML('afterbegin',
                    '<a href="https://build.example.test/' + i + '">Pipeline</a> ');
            }
            root.prepend(root.children[1]);
        });
    "#,
    );
    let choices = full(b, request).unwrap();
    assert_eq!(choices["opened"], true);
    choices
}

fn full(b: &mut Browser, request: Request) -> Result<Value> {
    b.reviewed_with_status(request, Disclosure::Full, |_| Ok(()))
        .map(|t| t.0)
}

fn by_time(choices: &Value, minute: &str) -> Request {
    assert_eq!(choices["code"], "message_selection_required");
    assert_eq!(choices["snapshot_bound"], true);
    assert!(!choices.to_string().contains("draft"));
    assert!(!choices.to_string().contains("https://"));
    let headers = choices["headers"].as_array().unwrap();
    assert_eq!(headers.len(), 3);
    let target = headers
        .iter()
        .position(|h| h["date_time"] == format!("2026-01-02T11:{minute}:00"))
        .unwrap();
    read(choices, target)
}

#[test]
#[ignore = "offline Chrome"]
fn repeat_unkeyed_search_read_after_success_issues_fresh_choices_without_clicking() {
    let mut b = routed::mailbox();
    let choices = open_unkeyed_search(&mut b);
    let original = by_time(&choices, "20");
    let result = full(&mut b, original.clone()).unwrap();
    assert_eq!(
        result["message"]["text"],
        "Pipeline (https://build.example.test/1) Revised draft"
    );
    assert_eq!(full(&mut b, original.clone()), Err(Failure::StaleId));
    let page = full(
        &mut b,
        Request::List {
            limit: 10,
            query: Some("Jules Fixture".into()),
        },
    )
    .unwrap();
    let again = full(&mut b, read(&page, 0)).unwrap();
    assert_eq!(again["opened"], false);
    assert_ne!(again["headers"][0]["id"], choices["headers"][0]["id"]);
    assert_eq!(full(&mut b, original), Err(Failure::StaleId));
    let last = full(&mut b, by_time(&again, "30")).unwrap();
    assert_eq!(
        last["message"]["text"],
        "Pipeline (https://build.example.test/2) Final draft"
    );
    app(&mut b, "if(clicks!==1)throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn repeat_unkeyed_search_read_after_a_stale_choice_requires_new_ids() {
    let mut b = routed::mailbox();
    let choices = open_unkeyed_search(&mut b);
    let old = by_time(&choices, "20");
    app(
        &mut b,
        "pane.querySelector('[role=document]').setAttribute('data-loaded','true')",
    );
    assert_eq!(
        full(&mut b, old.clone()),
        Err(Failure::SnapshotChanged(SnapshotChange::BodyAttribute))
    );
    let request = first(&mut b);
    let again = full(&mut b, request).unwrap();
    assert_eq!(again["opened"], false);
    assert_eq!(full(&mut b, old), Err(Failure::StaleId));
    let result = full(&mut b, by_time(&again, "20")).unwrap();
    assert_eq!(
        result["message"]["text"],
        "Pipeline (https://build.example.test/1) Revised draft"
    );
    app(&mut b, "if(clicks!==1)throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn repeat_verified_search_can_replace_unconsumed_choices_without_resubmitting() {
    let mut b = routed::mailbox();
    let choices = open_unkeyed_search(&mut b);
    app(
        &mut b,
        r#"
        window.submissions=0;
        document.querySelector('input').onkeydown=()=>submissions++;
        list.firstChild.replaceWith(list.firstChild.cloneNode(true));
    "#,
    );
    let list = full(
        &mut b,
        Request::Search {
            query: "from:jules@example.invalid".into(),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(full(&mut b, by_time(&choices, "20")), Err(Failure::StaleId));
    let refreshed = full(&mut b, read(&list, 0)).unwrap();
    assert_eq!(refreshed["opened"], false);
    let result = full(&mut b, by_time(&refreshed, "10")).unwrap();
    assert_eq!(
        result["message"]["text"],
        "Pipeline (https://build.example.test/0) Early draft"
    );
    app(
        &mut b,
        "if(submissions || clicks!==1)throw Error('repeated UI action')",
    );
}

#[test]
#[ignore = "offline Chrome"]
fn repeat_unkeyed_folder_read_survives_expired_ids_but_never_extends_thread_lifetime() {
    let mut b = thread();
    let req = unkeyed_folder(&mut b, "");
    let original = b.data(req).unwrap();
    b.evaluate("function(){for(const h of globalThis.outlookHandles.values())h.created-=121000;globalThis.outlookThread.created-=121000;return true;}",Value::Null).unwrap();
    assert_eq!(
        b.data(read(&original, 0)),
        Err(Failure::SnapshotChanged(SnapshotChange::Expired))
    );
    let req = first(&mut b);
    let renewed = b.data(req).unwrap();
    assert_eq!(renewed["opened"], false);
    let id = renewed["headers"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v["date"] == "11:20")
        .unwrap();
    assert_eq!(
        b.data(read(&renewed, id)).unwrap()["message"]["text"],
        "Revised draft"
    );
    b.evaluate(
        "function(){globalThis.outlookThread.created-=780000;return true;}",
        Value::Null,
    )
    .unwrap();
    let req = first(&mut b);
    assert_eq!(
        b.data(req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::Expired)
        ))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn thread_evidence_does_not_survive_content_link_header_selection_or_scope_changes() {
    let mut b = thread();
    for change in [
        "body.firstChild.data='changed'",
        "const s=body.firstChild.data;body.firstChild.data='changed';body.firstChild.data=s",
        "body.querySelector('a').href='https://other.invalid/'",
        "body.replaceWith(body.cloneNode(true))",
        "body.classList.add('hidden-content')",
        "body.setAttribute('data-loaded','true');body.firstChild.data='changed'",
        "article.querySelector('time').textContent='11:22'",
        "root.append(article)",
        "root.replaceWith(root.cloneNode(true))",
        "root.lastChild.remove();root.lastChild.remove()",
        "root.lastChild.remove();root.lastChild.remove();row.replaceWith(row.cloneNode(true))",
        "article.hidden=true",
        "row.querySelector('.TtcXM').textContent='Different'",
        "row.setAttribute('aria-selected','false');row.setAttribute('aria-selected','true')",
        "folders[0].dataset.folderid='different'",
        "document.querySelector('input').value='changed'",
    ] {
        let request = unkeyed_folder(
            &mut b,
            r#"root.children[1].lastChild.insertAdjacentHTML('beforeend','<a href="https://build.example.test/">Build</a>');"#,
        );
        let choices = b.data(request).unwrap();
        let fresh = first(&mut b);
        assert_eq!(b.data(read(&choices, 1)), Err(Failure::StaleId));
        app(
            &mut b,
            &format!(
                "{{const root=pane.firstChild,article=root.children[1],body=article.lastChild;{change};}}"
            ),
        );
        // A new list may reflect a changed row or view, but it cannot vouch for a pane.
        let req = first(&mut b);
        assert_eq!(b.data(fresh), Err(Failure::StaleId));
        assert!(
            matches!(
                b.data(req),
                Err(Failure::ReadingPaneUnconfirmed(
                    PaneIssue::ConversationRefreshRequired(_)
                ))
            ),
            "{change}"
        );
        assert_eq!(b.evaluate("function(){return !globalThis.outlookThread && !globalThis.outlookGuard && !globalThis.outlookHandles.size}",Value::Null).unwrap(),true);
        if change.contains("row.replaceWith") {
            app(&mut b, "list.firstChild.replaceWith(row)");
        }
    }
}

#[test]
#[ignore = "offline Chrome"]
fn previously_selected_pane_and_permission_changes_cannot_mint_new_reply_ids() {
    let mut b = thread();
    b.maintain_index(Some(Uuid::new_v4()));
    let _ = unkeyed_folder(&mut b, "");
    app(&mut b, "row.click()");
    let req = first(&mut b);
    assert_eq!(
        b.data(req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::Pane)
        ))
    );
    let request = unkeyed_folder(&mut b, "");
    let choices = b.data(request).unwrap();
    b.maintain_index(Some(Uuid::new_v4()));
    assert_eq!(b.data(read(&choices, 1)), Err(Failure::StaleId));
    let req = first(&mut b);
    assert_eq!(
        b.data(req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::Pane)
        ))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn a_route_change_cannot_restore_an_old_conversation_by_returning_to_the_same_url() {
    let mut b = routed::mailbox();
    let _ = open_unkeyed_search(&mut b);
    app(
        &mut b,
        r#"{
        const saved=location.href;
        history.replaceState(null,'','/mail/0/search/other/id/other');
        history.replaceState(null,'',saved);
    }"#,
    );
    let req = first(&mut b);
    assert_eq!(
        b.data(req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::Route)
        ))
    );
    app(&mut b, "if(clicks!==1)throw Error('unexpected click')");
}

fn single_search_result(b: &mut Browser, late_siblings: bool) -> Request {
    let request = sender_result(b, ReplyLayout::Unkeyed);
    app(b, INTERACTIVE);
    app(
        b,
        &format!(
            r#"
        document.documentElement.lang = 'en-US';
        list.firstChild.addEventListener('click', event => {{
            const row = event.currentTarget;
            const root = pane.firstChild;
            history.replaceState(null, '', '/mail/0/search/fixture/id/' + encodeURIComponent(row.dataset.convid));
            interactive(root);
            const replies = [...root.children];
            root.replaceChildren(replies[1]);
            root.querySelector('[role=document]').insertAdjacentHTML('afterbegin',
                '<a href="https://build.example.test/job?buildId=1234567">Pipeline</a> ');
            if ({late_siblings}) setTimeout(() => root.append(replies[0], replies[2]), 180);
        }});
    "#
        ),
    );
    request
}

#[test]
#[ignore = "offline Chrome"]
fn repeat_single_search_result_rechecks_the_same_message_without_an_outlook_key() {
    let mut b = routed::mailbox();
    let req = single_search_result(&mut b, false);
    let initial = full(&mut b, req.clone()).unwrap();
    assert_eq!(initial["message"]["opened"], true);
    assert_eq!(
        initial["message"]["text"],
        "Pipeline (https://build.example.test/job?buildId=1234567) Revised draft"
    );
    assert_eq!(full(&mut b, req), Err(Failure::StaleId));
    let page = full(
        &mut b,
        Request::List {
            limit: 10,
            query: Some("Design notes".into()),
        },
    )
    .unwrap();
    let new = read(&page, 0);
    let again = full(&mut b, new.clone()).unwrap();
    assert_eq!(again["message"]["opened"], false);
    assert_eq!(again["message"]["text"], initial["message"]["text"]);
    assert_eq!(full(&mut b, new), Err(Failure::StaleId));
    app(&mut b, "if(clicks!==1)throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn a_single_body_during_loading_is_not_the_final_reply_selection() {
    let mut b = routed::mailbox();
    let req = single_search_result(&mut b, true);
    let choices = full(&mut b, req).unwrap();
    let answer = full(&mut b, by_time(&choices, "30")).unwrap();
    assert_eq!(answer["message"]["text"], "Final draft");
    app(&mut b, "if(clicks!==1)throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn single_message_reread_refuses_swaps_edits_and_an_unverified_pane() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for change in [
        "body.replaceWith(body.cloneNode(true))",
        "body.firstChild.data='changed'",
        "body.querySelector('a').href='https://substitute.invalid/'",
        "body.after(body.cloneNode(true))",
        "body.dataset.convid=row.dataset.convid;body.textContent='Other message'",
        "row.querySelector('.TtcXM').textContent='Different'",
        "pane.remove();document.body.append(pane)",
    ] {
        app(
            &mut b,
            r#"{
          render('');pane.id='ReadingPaneContainerId';pane.replaceChildren();
          const row=list.firstChild, open=row.onclick;
          row.onclick=()=>{
            open();
            const body=pane.firstChild;
            body.removeAttribute('data-convid');
            body.innerHTML='Single message <a href="https://build.example.test/job">Pipeline</a>';
          };
        }"#,
        );
        let req = first(&mut b);
        assert!(
            full(&mut b, req).unwrap()["message"]["text"]
                .as_str()
                .unwrap()
                .starts_with("Single message")
        );
        app(
            &mut b,
            &format!("{{const body=pane.firstChild,row=list.firstChild;{change};}}"),
        );
        let req = first(&mut b);
        assert!(
            matches!(
                full(&mut b, req),
                Err(Failure::ReadingPaneUnconfirmed(
                    PaneIssue::ConversationRefreshRequired(_)
                ))
            ),
            "{change}"
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn single_message_reread_ignores_toolbar_changes_but_refuses_a_different_rendering() {
    let mut b = routed::mailbox();
    let req = single_search_result(&mut b, false);
    app(
        &mut b,
        r#"
        list.firstChild.addEventListener('click',()=>{
            const extra=document.createElement('span');
            extra.className='extra';
            extra.style.display='none';
            extra.textContent='Other content';
            pane.querySelector('[role=document]').prepend(extra);
        });
    "#,
    );
    let initial = full(&mut b, req).unwrap();
    assert!(!initial.to_string().contains("Other content"));
    assert_eq!(
        b.evaluate(
            "function(){return globalThis.outlookThread.fingerprint.length}",
            Value::Null
        )
        .unwrap(),
        32
    );
    app(
        &mut b,
        r#"
        pane.firstChild.insertAdjacentHTML('beforeend','<div role="toolbar"><button>Action</button></div>');
        pane.querySelector('[role=document]').classList.add('painted');
        pane.querySelector('a').title='Pipeline status';
    "#,
    );
    let req = first(&mut b);
    let second = full(&mut b, req).unwrap();
    assert_eq!(second["message"]["text"], initial["message"]["text"]);
    assert_eq!(second["message"]["opened"], false);
    app(
        &mut b,
        "pane.querySelector('.extra').style.display='inline'",
    );
    let req = first(&mut b);
    assert_eq!(
        full(&mut b, req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::BodyContent)
        ))
    );
    app(&mut b, "if(clicks!==1)throw Error('repeated click')");
}

#[test]
#[ignore = "offline Chrome"]
fn single_message_reread_cannot_reuse_a_changed_link_or_leak_verification_material() {
    let mut b = routed::mailbox();
    let req = single_search_result(&mut b, false);
    let initial = full(&mut b, req).unwrap();
    assert!(initial.get("verify").is_none() && initial.get("fingerprint").is_none());
    let mut small = first(&mut b);
    if let Request::Read { max_chars, .. } = &mut small {
        *max_chars = 5;
    }
    let limited = full(&mut b, small).unwrap();
    assert_eq!(limited["message"]["text"], "Pipel");
    assert_eq!(limited["message"]["truncated"], true);
    app(
        &mut b,
        "pane.querySelector('a').href='https://other.invalid/new'",
    );
    let req = first(&mut b);
    assert_eq!(
        full(&mut b, req),
        Err(Failure::ReadingPaneUnconfirmed(
            PaneIssue::ConversationRefreshRequired(SnapshotChange::BodyAttribute)
        ))
    );
}
