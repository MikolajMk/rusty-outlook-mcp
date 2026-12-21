use super::*;

pub(super) fn app(b: &mut Browser, expression: &str) {
    let reply = b
        .chrome
        .call("Runtime.evaluate", json!({"expression":expression}))
        .unwrap();
    assert!(reply.get("exceptionDetails").is_none(), "{reply}");
}

fn inbox(b: &mut Browser, request: Value) -> Result<Value> {
    b.evaluate(SIMULATE, json!({"location":{"origin":"https://outlook.cloud.microsoft",
        "pathname":"/mail/0/inbox/","href":"https://outlook.cloud.microsoft/mail/0/inbox/"},"request":request}))
}

#[test]
#[ignore = "offline Chrome"]
fn changing_tabs_waits_for_different_mail_even_when_the_old_nodes_were_rebuilt() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        go(folders[0],tabs[0]);
        tabs[0].textContent='Priorytetowe'; tabs[1].textContent='Inne';
        tabs[1].onclick=()=>{
            tabs[0].setAttribute('aria-selected','false');
            tabs[1].setAttribute('aria-selected','true');
            render('',new Map(),[0,2]);
            setTimeout(()=>go(folders[0],tabs[1]),400);
        };
    "#,
    );
    let status = inbox(&mut b, json!({"action":"navigate","target":"other"})).unwrap();
    assert_eq!(status["view"]["tab"], "other");
    assert_eq!(
        b.headers("list", 1, None).unwrap()["headers"][0]["subject"],
        "Weekly update"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn remounting_the_previous_query_cannot_confirm_new_results() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        render('Ada');
        document.querySelector('h2').textContent='All results';
        const field=document.querySelector('input');
        field.value='Ada';
        field.onkeydown=e=>{
            if(e.key!=='Enter') return;
            render('Ada');
            setTimeout(()=>render('Friday'),350);
        };
    "#,
    );
    let page = b.headers("search", 1, Some("Friday".into())).unwrap();
    assert_eq!(page["matched_rows"], 1);
    assert_eq!(page["headers"][0]["subject"], "Weekly update");
}

#[test]
#[ignore = "offline Chrome"]
fn a_loading_list_and_an_inactive_panel_do_not_leak_headers_or_handles() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        go(folders[0],tabs[0]);
        const oldPanel=document.createElement('section');
        oldPanel.id='focused-panel';
        oldPanel.setAttribute('role','tabpanel');
        oldPanel.append(list.cloneNode(true));
        list.before(oldPanel);
        go(folders[0],tabs[1]);
        const activePanel=document.createElement('section');
        activePanel.id='other-panel';
        activePanel.setAttribute('role','tabpanel');
        list.before(activePanel);
        activePanel.append(list);
        tabs[0].setAttribute('aria-controls',oldPanel.id);
        tabs[1].setAttribute('aria-controls',activePanel.id);
    "#,
    );
    assert_eq!(b.status().unwrap().rendered_rows, 2);
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["headers"][0]["subject"], "Weekly update");
    let id = page["headers"][0]["id"].as_str().unwrap();
    app(&mut b, "list.setAttribute('aria-busy','true')");
    assert_eq!(b.headers("list", 1, None), Err(Failure::MailNotReady));
    app(&mut b, "list.removeAttribute('aria-busy')");
    assert!(matches!(b.describe(id), Err(Failure::StaleId)));
    app(&mut b, "tabs[1].setAttribute('aria-controls','missing')");
    assert_eq!(b.headers("list", 1, None), Err(Failure::MailNotReady));
}

#[test]
#[ignore = "offline Chrome"]
fn empty_search_and_empty_folder_are_distinct_with_or_without_a_listbox() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        render('not-found');
        list.firstChild.textContent='Brak wyników';
        setTimeout(()=>go(folders[0]),400);
    "#,
    );
    let nav = inbox(&mut b, json!({"action":"navigate","target":"inbox"})).unwrap();
    assert_eq!(nav["rendered_rows"], 4);
    app(
        &mut b,
        r#"
        document.querySelector('input').onkeydown=()=>{
            document.querySelector('h2').textContent='Wyniki wyszukiwania';
            const notice=document.createElement('span');
            notice.setAttribute('role','status');
            notice.textContent='Brak wyników';
            list.after(notice);
            list.hidden=true;
            folders[0].addEventListener('click',()=>notice.remove());
        };
    "#,
    );
    let page = b
        .reviewed_data(
            Request::Search {
                query: "missing".into(),
                limit: 1,
            },
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(page["returned_rows"], 0);
    assert_eq!(page["view"]["search_active"], true);
    assert_eq!(
        b.change_view(Destination::Inbox, || Ok(()))
            .unwrap()
            .rendered_rows,
        4
    );
}

#[test]
#[ignore = "offline Chrome"]
fn fractions_survive_offsets_and_truncation_is_separate_from_redaction() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        render('',new Map(),[0,1,2]);
        list.children[0].querySelector('.qq2gS').title='2026-01-01T00:00:00Z';
        list.children[1].querySelector('.qq2gS').title='2026-01-01T02:00:00.0010002+02:00';
        list.children[2].querySelector('.qq2gS').title='2026-01-01T00:00:00.0010001Z';
        list.children[1].querySelector('.TtcXM').textContent='Agenda '.repeat(50);
    "#,
    );
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["order"], "newest_first");
    assert_eq!(
        page["headers"][0]["date_time"],
        "2026-01-01T00:00:00.0010002Z"
    );
    assert_eq!(page["headers"][0]["truncated"], true);
    assert_eq!(page["truncated"], true);
    assert_eq!(page["redacted"], false);
}

#[test]
#[ignore = "offline Chrome"]
fn neither_preselection_nor_a_remounted_old_body_proves_message_identity() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for preselected in [true, false] {
        app(
            &mut b,
            &format!(
                r#"{{
            render('');
            pane.id='ReadingPaneContainerId';
            pane.innerHTML='<div role="document">Different message</div>';
            const row=list.firstElementChild;
            row.setAttribute('aria-selected','{preselected}');
            row.onclick=()=>{{
                row.setAttribute('aria-selected','true');
                pane.replaceChildren(pane.firstChild.cloneNode(true));
            }};
        }}"#
            ),
        );
        let page = b.headers("list", 1, None).unwrap();
        let id = page["headers"][0]["id"].as_str().unwrap().to_owned();
        assert_eq!(
            b.data(Request::Read { id, max_chars: 100 }),
            Err(Failure::ReadingPaneUnconfirmed(
                PaneIssue::IdentityUnconfirmed
            ))
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn inbox_waits_for_hydration_while_unrelated_folder_branches_load() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        go(folders[0],tabs[0]);
        folders[0].dataset.folderid='opaque-inbox';
        folders[0].setAttribute('aria-label','Loading');
        folders[3].setAttribute('aria-busy','true');
        tabs[0].setAttribute('aria-label','Focused, 3 unread messages');
        setTimeout(() => {
            folders[0].setAttribute('aria-label','Inbox, 8 unread messages');
            render('',new Map(),[1]);
        },350);
    "#,
    );
    let status = inbox(&mut b, json!({"action":"navigate","target":"inbox"})).unwrap();
    assert_eq!(status["rendered_rows"], 1);
    assert_eq!(
        status["view"],
        json!({"folder":"inbox","tab":"focused","search_active":false})
    );
    for label in [
        "Skrzynka odbiorcza, 8 nieprzeczytanych wiadomości",
        "Inbox 8",
        "Inbox, 1 unread message",
    ] {
        app(
            &mut b,
            &format!("folders[0].setAttribute('aria-label','{label}');"),
        );
        assert_eq!(
            inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["folder"],
            "inbox"
        );
    }
    app(
        &mut b,
        "folders[0].setAttribute('aria-label','Archive 2025');",
    );
    assert_eq!(
        inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["folder"],
        "unknown"
    );
    app(
        &mut b,
        "folders[0].setAttribute('aria-label','Sent Items');",
    );
    assert_eq!(
        inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["folder"],
        "unknown"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn inbox_counts_do_not_hide_the_folder_tree_or_tab_strip() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        go(folders[0],tabs[0]);
        folders[1].hidden=folders[2].hidden=true;
        folders[0].dataset.folderid='anchor';
        tabs[0].setAttribute('aria-label','Focused 5');
        tabs[1].setAttribute('aria-label','Other, 1 new');
        const tree=document.querySelector('[role=tree]');
        for(let i=0;i<29;++i) {
            const item=folders[3].cloneNode(true);
            item.dataset.folderid='custom-'+i;item.textContent='Rule '+i;tree.append(item);
        }
    "#,
    );
    for label in [
        "Inbox, 8 unread emails",
        "Inbox, 1 unread email",
        "Inbox, 8 unread messages, 120 total",
        "Inbox, 8 unread messages, 45 items",
        "Inbox, 8 unread messages, selected",
        "Inbox • 8",
        "Inbox, folder",
        "Inbox 8 unread, 120 total",
    ] {
        app(
            &mut b,
            &format!("folders[0].setAttribute('aria-label','{label}')"),
        );
        let st = inbox(&mut b, json!({"action":"status"})).unwrap();
        assert_eq!(st["view"]["folder"], "inbox", "{label}");
        assert_eq!(st["view"]["tab"], "focused");
        let (page, _) = b
            .folder_operation(&Request::Folders { offset: 0 }, || Ok(()))
            .unwrap();
        assert_eq!(page["rendered_folders"], 33);
        assert_eq!(page["unavailable"], 0);
    }
    let st = inbox(&mut b, json!({"action":"navigate","target":"other"})).unwrap();
    assert_eq!(st["view"]["tab"], "other");
    app(
        &mut b,
        "folders[0].setAttribute('aria-label','Inbox Project');",
    );
    assert_eq!(
        inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["folder"],
        "unknown"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn local_queries_only_match_visible_filtered_fields_before_limiting() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        list.firstChild.children[1].textContent='[EXT] Weekly update';
        list.lastChild.children[1].textContent='Long '.repeat(60)+'Omitted';
    "#,
    );
    for q in ["883355", "Omitted"] {
        let p = b.headers("list", 1, Some(q.into())).unwrap();
        assert_eq!(p["matched_rows"], 0);
    }
    for q in ["［EXT］", "[EXT]", "[redacted]"] {
        assert_eq!(
            b.headers("list", 1, Some(q.into())).unwrap()["matched_rows"],
            1
        );
    }
    let p = b.headers("list", 1, Some("weekly".into())).unwrap();
    assert_eq!(p["matched_rows"], 2);
    assert_eq!(p["more_rendered"], true);
    let p = b.headers("list", 1, Some("sam".into())).unwrap();
    assert_eq!(p["headers"][0]["sender"], "Sam Example");
    let id = p["headers"][0]["id"].as_str().unwrap().to_string();
    assert!(
        b.data(Request::Read { id, max_chars: 20 }).unwrap()["message"]["text"]
            .as_str()
            .unwrap()
            .starts_with("The release")
    );
}

#[test]
#[ignore = "offline Chrome"]
fn local_filter_rechecks_rows_and_searches_across_internal_pages() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        for(let i=0;i<50;i++){
            const copy=list.firstChild.cloneNode(true);
            copy.dataset.convid='test-'+i;
            copy.children[1].textContent=i===45?'Last match':'Different';
            list.append(copy);
        }
    }"#,
    );
    let p = b.headers("list", 1, Some("last match".into())).unwrap();
    assert_eq!(p["rendered_rows"], 54);
    assert_eq!(p["matched_rows"], 1);
    assert_eq!(p["headers"][0]["subject"], "Last match");
    b.evaluate(
        INSPECT,
        json!({"action":"filter","offset":0,"limit":20,"batch":"trial"}),
    )
    .unwrap();
    app(&mut b, "list.firstChild.children[1].textContent='Updated'");
    for offset in [20, 40] {
        b.evaluate(
            INSPECT,
            json!({"action":"filter","offset":offset,"limit":20,"batch":"trial"}),
        )
        .unwrap();
    }
    assert_eq!(
        b.evaluate(
            INSPECT,
            json!({"action":"list","matches":[0],"limit":1,"batch":"trial"})
        ),
        Err(Failure::MailNotReady)
    );
    let id = p["headers"][0]["id"].as_str().unwrap();
    assert!(matches!(b.describe(id), Err(Failure::StaleId)));
}

#[test]
#[ignore = "offline Chrome"]
fn list_dates_use_complete_localized_values_without_guessing_an_order() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"
        document.documentElement.lang='en-GB';
        const dates=[...list.querySelectorAll('.qq2gS')];
        dates[0].title='18/12/2026 13:25';
        dates[1].title='Friday'; dates[1].textContent='18 December 2026 13:26';
        dates[2].outerHTML='<time datetime="2026-01-02T09:30:00">Friday</time>';
        dates[3].title='Unread'; dates[3].setAttribute('aria-label','12/01/2026 10:00');
    "#,
    );
    let page = b.headers("list", 10, None).unwrap();
    assert_eq!(page["order"], "newest_first");
    assert_eq!(page["headers"][0]["date_time"], "2026-12-18T13:26:00");
    assert_eq!(page["headers"][1]["date_time"], "2026-12-18T13:25:00");
    assert_eq!(page["headers"][2]["date_time"], "2026-01-12T10:00:00");
    assert_eq!(page["headers"][3]["date_time"], "2026-01-02T09:30:00");
    app(
        &mut b,
        "document.documentElement.lang='en';dates[0].title='29/02/2025 13:25'",
    );
    let page = b.headers("list", 10, None).unwrap();
    assert_eq!(page["order"], "outlook");
    assert!(page["headers"][0]["date_time"].is_null());
    assert!(page["headers"][3]["date_time"].is_null());
}

#[test]
#[ignore = "offline Chrome"]
fn sent_recipients_are_separate_and_conflicting_senders_are_unknown() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        const s=list.firstChild.firstChild;
        s.dataset.testid='sender';
        const extra=s.cloneNode(true); extra.textContent='Other'; s.after(extra);
    }"#,
    );
    let p = b.headers("list", 1, None).unwrap();
    assert!(p["headers"][0]["sender"].is_null());
    b.change_view(Destination::Sent, || Ok(())).unwrap();
    app(
        &mut b,
        r#"{
        const recipient=list.firstChild.firstChild;
        recipient.dataset.testid='recipient-name';
        recipient.title='private@example.invalid';
    }"#,
    );
    let p = b.headers("list", 1, Some("Sam".into())).unwrap();
    assert!(p["headers"][0]["sender"].is_null());
    assert_eq!(p["headers"][0]["recipient"], "Sam Example");
    assert!(!p.to_string().contains("private@"));
    let id = p["headers"][0]["id"].as_str().unwrap();
    app(&mut b, "list.firstChild.firstChild.textContent='Changed'");
    assert!(matches!(b.describe(id), Err(Failure::StaleId)));
}

#[test]
#[ignore = "offline Chrome"]
fn repeated_verified_queries_survive_virtualization_without_resubmitting_or_reusing_handles() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let page = b.headers("search", 1, Some("Ada".into())).unwrap();
    let id = page["headers"][0]["id"].as_str().unwrap();
    app(
        &mut b,
        r#"{
        window.calls=0;
        document.querySelector('input').onkeydown=()=>{window.calls++};
        render('Ada');
    }"#,
    );
    let repeat = b.headers("search", 10, Some("Ada".into())).unwrap();
    assert_eq!(repeat["returned_rows"], 2);
    assert_ne!(repeat["headers"][0]["id"], id);
    assert!(matches!(b.describe(id), Err(Failure::StaleId)));
    app(
        &mut b,
        "if(window.calls)throw Error('query repeated');render('Friday')",
    );
    assert_eq!(
        b.headers("search", 1, Some("Ada".into())),
        Err(Failure::SearchUnconfirmed)
    );
    app(
        &mut b,
        "if(window.calls!==1)throw Error('unverified reuse')",
    );
}

#[test]
#[ignore = "offline Chrome"]
fn sent_display_names_are_filterable_without_claiming_an_address_role() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.change_view(Destination::Sent, || Ok(())).unwrap();
    app(
        &mut b,
        "list.firstChild.firstChild.title='private@example.invalid'",
    );
    let p = b.headers("list", 1, Some("sam".into())).unwrap();
    let h = &p["headers"][0];
    assert!(h["sender"].is_null() && h["recipient"].is_null());
    assert_eq!(h["display_name"], "Sam Example");
    assert!(!p.to_string().contains("private@"));
    app(
        &mut b,
        "list.firstChild.prepend(list.firstChild.firstChild.cloneNode(true))",
    );
    assert_eq!(
        b.headers("list", 1, Some("sam".into())).unwrap()["returned_rows"],
        0
    );
}

#[test]
#[ignore = "offline Chrome"]
fn inbox_distinguishes_badges_and_pressed_tabs_from_conflicting_controls() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        go(folders[0],tabs[0]);
        folders[0].innerHTML='<span>Inbox</span><span>38</span>';
        tabs[0].parentNode.setAttribute('role','group');
        for (const t of tabs) {
            t.removeAttribute('role'); t.removeAttribute('aria-selected');
            t.setAttribute('aria-pressed',String(t===tabs[0]));
        }
    }"#,
    );
    let s = inbox(&mut b, json!({"action":"status"})).unwrap();
    assert_eq!(s["view"]["folder"], "inbox");
    assert_eq!(s["view"]["tab"], "focused");
    app(&mut b, "tabs[1].setAttribute('aria-selected','true')");
    assert_eq!(
        inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["tab"],
        "unknown"
    );
    app(&mut b, "folders[0].setAttribute('aria-label','Loading')");
    assert_eq!(
        inbox(&mut b, json!({"action":"status"})).unwrap()["view"]["folder"],
        "unknown"
    );
}
