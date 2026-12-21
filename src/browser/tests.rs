use super::*;
mod browsing;
mod consistency;
mod conversations;
mod folders;
mod links;
mod routed;
const SIMULATE: &str = concat!(
    "function(args) { const location = args.location; return (",
    include_str!("../check.js"),
    ")(args.request, false); }"
);

#[test]
fn rejects_unexpected_fields() {
    assert!(serde_json::from_value::<Status>(json!({"state":"sign_in","email":"a"})).is_err());
    assert!(
        serde_json::from_value::<Headers>(
            json!({"headers":[{"subject":"a","body":"forbidden"}],"more_rendered":false})
        )
        .is_err()
    );
}

#[test]
#[ignore = "offline Chrome"]
fn only_exact_mail_origins_are_allowed() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for (origin, path, expected) in [
        (
            "https://outlook.cloud.microsoft",
            "/mail/inbox",
            "mail_list",
        ),
        ("https://outlook.office.com", "/mail/0/", "mail_list"),
        ("https://outlook.office365.com", "/owa/", "mail_list"),
        (
            "https://outlook.cloud.microsoft.example.org",
            "/mail/",
            "outside_outlook",
        ),
        (
            "https://outlook.cloud.microsoft:444",
            "/mail/",
            "outside_outlook",
        ),
        (
            "http://outlook.cloud.microsoft",
            "/mail/",
            "outside_outlook",
        ),
        (
            "https://outlook.cloud.microsoft",
            "/mailbox",
            "outside_mail",
        ),
        (
            "https://outlook.cloud.microsoft",
            "/calendar/",
            "outside_mail",
        ),
        ("https://login.microsoftonline.com", "/mail/", "sign_in"),
    ] {
        let location = json!({"origin":origin,"pathname":path});
        let status = b
            .evaluate(
                SIMULATE,
                json!({"location":location,"request":{"action":"status"}}),
            )
            .unwrap();
        assert_eq!(status["state"], expected);
        if expected != "mail_list" {
            assert!(
                b.evaluate(
                    SIMULATE,
                    json!({"location":location,"request":{"action":"list","limit":1}})
                )
                .is_err()
            );
        }
    }
    assert_eq!(b.navigate(), Err(Failure::AccessDenied));
}

#[test]
#[ignore = "offline Chrome"]
fn owner_access_requires_a_real_local_event() {
    let mut b = Browser::blank(true, true).unwrap();
    b.prepare_access().unwrap();
    let access = b.evaluate(
        "function(){return [document.documentElement.lang,document.querySelector('h1').textContent,...Array.from(document.querySelectorAll('strong'),e=>e.textContent)]}",
        Value::Null,
    ).unwrap();
    assert_eq!(
        access,
        json!([
            "en",
            "Choose access",
            "Status only",
            "Headers and search",
            "Read and search"
        ])
    );
    assert_eq!(b.choice(), Ok(None));
    b.evaluate(
        "function(){document.getElementById('read').click();return true;}",
        Value::Null,
    )
    .unwrap();
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":"globalThis.choice = 'read'"}),
        )
        .unwrap();
    assert_eq!(
        b.choice(),
        Ok(None),
        "page JS and synthetic clicks cannot grant access"
    );
    let p=b.evaluate("function(){const r=document.getElementById('headers').getBoundingClientRect();return {x:r.x+10,y:r.y+10}}",Value::Null).unwrap();
    for kind in ["mousePressed", "mouseReleased"] {
        b.chrome
            .call(
                "Input.dispatchMouseEvent",
                json!({"type":kind,"x":p["x"],"y":p["y"],"button":"left","clickCount":1}),
            )
            .unwrap();
    }
    assert_eq!(b.choice(), Ok(Some(Access::Headers)));
    // No navigate() call in this test. Never visit a Microsoft endpoint.
}

#[test]
#[ignore = "offline Chrome"]
fn hidden_rows_and_nested_mail_controls_are_excluded() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(r#"function() {
            document.querySelector('[role=option]').hidden=true;
            const forged=document.createElement('div');
            forged.setAttribute('role','document');
            forged.innerHTML='<div role="listbox"><div role="option" data-convid="bogus">secret</div></div>';
            document.body.append(forged);
            return true;
        }"#,Value::Null).unwrap();
    assert_eq!(b.status().unwrap().rendered_rows, 3);
    let page = b.headers("list", 10, None).unwrap();
    assert_eq!(page["headers"].as_array().unwrap().len(), 3);
    assert!(!page.to_string().contains("secret"));
    let id = page["headers"][0]["id"].as_str().unwrap().to_string();
    b.evaluate("function(){document.querySelectorAll('[role=option]')[1].dataset.convid='swapped';return true;}",Value::Null).unwrap();
    assert_eq!(
        b.data(Request::Read { id, max_chars: 100 }),
        Err(Failure::StaleId)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn stale_results_and_stale_reading_pane_are_never_returned() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let data = b.headers("search", 10, Some("Ada".into())).unwrap();
    assert_eq!(data["headers"].as_array().unwrap().len(), 2);
    // Change the demo application in its own world. DOM handler properties
    // assigned in the isolated world do not remove the application's handlers.
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({
                "expression": "document.querySelector('input').onkeydown=null"
            }),
        )
        .unwrap();
    for _ in 0..2 {
        assert_eq!(
            b.headers("search", 10, Some("different".into())),
            Err(Failure::SearchUnconfirmed)
        );
    }
    let page = b.headers("list", 1, None).unwrap();
    let id = page["headers"][0]["id"].as_str().unwrap().to_string();
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"{
            document.querySelector('main').innerHTML='<div role="document">unrelated</div>';
            const row=document.querySelector('[role=option]');
            row.onclick=()=>row.setAttribute('aria-selected','true');
        }"#}),
        )
        .unwrap();
    assert_eq!(
        b.data(Request::Read { id, max_chars: 100 }),
        Err(Failure::ReadingPaneUnconfirmed(PaneIssue::StaleBody))
    );
    // The failed click left aria-selected=true on the wrong content. A
    // second approval for a new snapshot cannot legitimize that stale body.
    let page = b.headers("list", 1, None).unwrap();
    let id = page["headers"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        b.data(Request::Read { id, max_chars: 100 }),
        Err(Failure::ReadingPaneUnconfirmed(PaneIssue::StaleBody))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn expired_ids_and_ambiguous_headers_cannot_open_mail() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let data = b.headers("list", 1, None).unwrap();
    let id = data["headers"][0]["id"].as_str().unwrap().to_string();
    b.evaluate("function(){for(const h of globalThis.outlookHandles.values())h.created-=121000;return true;}",Value::Null).unwrap();
    assert_eq!(
        b.data(Request::Read { id, max_chars: 100 }),
        Err(Failure::StaleId)
    );
    b.evaluate("function(){document.querySelector('[role=option]').textContent='unrecognized preview';return true;}",Value::Null).unwrap();
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["headers"][0]["id"], Value::Null);
    assert!(!page.to_string().contains("unrecognized"));
}

#[test]
#[ignore = "offline Chrome"]
fn denial_stops_external_effects_and_withholds_already_opened_text() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let denied = Err(Failure::ReviewDenied);
    let search = Request::Search {
        query: "never submit".into(),
        limit: 2,
    };
    assert_eq!(
        b.reviewed_data(search, |_| Err(Failure::ReviewDenied)),
        denied
    );
    assert_eq!(
        b.evaluate(
            "function(){return document.querySelector('input').value}",
            Value::Null
        )
        .unwrap(),
        ""
    );
    let list = Request::List {
        limit: 1,
        query: None,
    };
    assert_eq!(
        b.reviewed_data(list.clone(), |_| Err(Failure::ReviewDenied)),
        denied
    );
    let page = b.reviewed_data(list, |_| Ok(())).unwrap();
    let read = Request::Read {
        id: page["headers"][0]["id"].as_str().unwrap().into(),
        max_chars: 100,
    };
    assert_eq!(
        b.reviewed_data(read.clone(), |_| Err(Failure::ReviewDenied)),
        denied
    );
    assert_eq!(
        b.evaluate(
            "function(){return document.querySelector('main').childElementCount}",
            Value::Null
        )
        .unwrap(),
        0
    );
    assert_eq!(
        b.reviewed_data(read.clone(), |review| match review {
            Review::Open { .. } => Ok(()),
            Review::Share { .. } => Err(Failure::ReviewDenied),
            _ => panic!("unexpected approval"),
        }),
        denied
    );
    assert_eq!(b.reviewed_data(read, |_| Ok(())), Err(Failure::StaleId));
}

#[test]
#[ignore = "offline Chrome"]
fn hidden_content_attributes_links_and_codes_do_not_cross_the_review_boundary() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(
        r#"function(){
        const row = document.querySelector('[role=option]');
        row.children[0].title = 'HIDDEN_ADDRESS';
        row.children[1].innerHTML = 'Kod 123456<span hidden>HIDDEN_SUBJECT</span>';
        row.children[2].title = 'HIDDEN_DATE';
        row.click();
        document.querySelector('main div').innerHTML = 'visible' +
            '<span aria-hidden="true">HIDDEN_ARIA</span>' +
            '<span hidden>HIDDEN_ATTRIBUTE</span>' +
            '<blockquote>HIDDEN_QUOTE</blockquote>' +
            '<a href="https://invalid.example/path"> link</a>' +
            '<input value="HIDDEN_FIELD"> login 652347 https://invalid.example/path';
        const style = document.createElement('span');
        style.textContent = 'HIDDEN_OPACITY';
        style.style.opacity = '0';
        document.querySelector('main div').append(style);
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    let mut confirm = |review: Review<'_>| {
        let data = serde_json::to_string(&review).unwrap();
        for prohibited in [
            "HIDDEN_",
            "123456",
            "652347",
            "invalid.example",
            "Private preview",
        ] {
            assert!(
                !data.contains(prohibited),
                "field was disclosed: {prohibited}"
            );
        }
        Ok(())
    };
    let page = b
        .reviewed_data(
            Request::List {
                query: None,
                limit: 1,
            },
            &mut confirm,
        )
        .unwrap();
    assert_eq!(page["redacted"], true);
    let id = page["headers"][0]["id"].as_str().unwrap().into();
    let result = b
        .reviewed_data(Request::Read { id, max_chars: 300 }, confirm)
        .unwrap();
    assert_eq!(result["redacted"], true);
    assert!(
        result["message"]["text"]
            .as_str()
            .unwrap()
            .contains("visible link")
    );
}

#[test]
#[ignore = "offline Chrome"]
fn changed_or_ambiguous_panes_never_reach_the_agent() {
    let conflict = |cause| {
        PaneIssue::MultipleBodies(PaneConflict {
            cause,
            row_item: false,
            row_conversation: true,
            pane: false,
            item_keys: Coverage::None,
            conversation_keys: Coverage::All,
            message_keys: Coverage::None,
            articles: Coverage::None,
            labelled_bodies: Coverage::None,
            header_markers: Coverage::None,
            links: None,
        })
    };
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for (modification, issue) in [
        (
            "document.querySelector('main').append(document.querySelector('main div').cloneNode(true))",
            conflict(ConflictCause::MissingPane),
        ),
        (
            "document.querySelector('main div').dataset.convid='wrong'",
            PaneIssue::BindingMismatch,
        ),
        (
            "row.querySelector('.TtcXM').textContent='substituted'",
            PaneIssue::RowChanged,
        ),
        (
            "row.replaceWith(row.cloneNode(true), row.cloneNode(true))",
            PaneIssue::RowChanged,
        ),
        (
            "document.querySelector('main div').innerHTML='<div role=document>A</div><div role=document>B</div>'",
            conflict(ConflictCause::NestedBodies),
        ),
        (
            "row.setAttribute('aria-selected','false')",
            PaneIssue::SelectionUnconfirmed,
        ),
        (
            "document.querySelector('main').replaceChildren()",
            PaneIssue::MissingBody,
        ),
        (
            "document.querySelector('main div').setAttribute('aria-busy','true')",
            PaneIssue::Busy,
        ),
    ] {
        b.chrome
            .call(
                "Runtime.evaluate",
                json!({"expression":format!(r#"
            render('');
            {{
              const row=document.querySelector('[role=option]');
              const open=row.onclick;
              row.onclick=()=>{{open();{modification};}};
            }}"#)}),
            )
            .unwrap();
        let data = b.headers("list", 1, None).unwrap();
        let id = data["headers"][0]["id"].as_str().unwrap().into();
        assert_eq!(
            b.reviewed_data(Request::Read { id, max_chars: 10 }, |r| {
                assert!(matches!(r, Review::Open { .. }));
                Ok(())
            }),
            Err(Failure::ReadingPaneUnconfirmed(issue))
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn english_interface_still_recognizes_polish_outlook_controls() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(
        r#"function() {
        const input = document.querySelector('input');
        input.removeAttribute('id');
        input.setAttribute('aria-label', 'Szukaj w poczcie');
        const list = document.querySelector('[role=listbox]');
        list.setAttribute('aria-label', 'Lista wiadomości');
        list.replaceChildren();
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    let status = b.status().unwrap();
    assert_eq!(status.state, State::MailList);
    assert!(status.list && status.search);
    assert_eq!(status.rendered_rows, 0);
}

#[test]
#[ignore = "offline Chrome"]
fn dedicated_profile_survives_restart_but_forget_clears_local_site_data() {
    // Offline file storage proves the Chrome profile is reusable without
    // touching a real account, signing in, or inspecting any cookies.
    let home = tempfile::tempdir().unwrap();
    let fixture = home.path().join("offline.html");
    std::fs::write(&fixture, "<!doctype html><title>Local fixture</title>").unwrap();
    let launch = |profile: &crate::profile::Profile, window| {
        let chrome = Chrome::saved(profile, window, true).unwrap();
        let mut b = Browser::attach(chrome).unwrap();
        b.chrome
            .call(
                "Page.navigate",
                json!({"url":format!("file://{}", fixture.display())}),
            )
            .unwrap();
        for _ in 0..100 {
            if b.evaluate("function(){return document.title}", Value::Null)
                == Ok(json!("Local fixture"))
            {
                return b;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        panic!("Offline fixture did not load");
    };
    let get = "function(){return localStorage.getItem('outlook-mcp-offline-fixture')}";
    {
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let window = if std::env::var_os("OUTLOOK_TEST_WINDOW").is_some() {
            Window::Interactive
        } else {
            Window::Headless
        };
        let mut b = launch(&profile, window);
        assert!(b.evaluate(get, Value::Null).unwrap().is_null());
        b.evaluate(
            "function(){localStorage.setItem('outlook-mcp-offline-fixture','saved');return true}",
            Value::Null,
        )
        .unwrap();
    }
    let profile = crate::profile::Profile::acquire(home.path()).unwrap();
    {
        let mut b = launch(&profile, Window::Headless);
        assert!(b.window_pid().is_none());
        assert_eq!(b.evaluate(get, Value::Null).unwrap(), "saved");
    }
    profile.forget().unwrap();
    let mut b = launch(&profile, Window::Headless);
    assert!(b.evaluate(get, Value::Null).unwrap().is_null());
}

#[test]
#[ignore = "offline Chrome"]
fn shared_login_hides_the_dedicated_window_and_resumes_headless() {
    let home = tempfile::tempdir().unwrap();
    let profile = crate::profile::Profile::acquire(home.path()).unwrap();
    let gui = std::env::var_os("OUTLOOK_TEST_WINDOW").is_some();
    let menu = crate::menu::Controller::shared();
    for saved in [false, true] {
        menu.profile_present(profile.exists().unwrap());
        assert!(menu.test_command("start", Some(crate::menu::Policy::Headers)));
        let window = menu.starting_window().unwrap();
        assert_eq!(window == Window::Headless, saved);
        if !saved && !gui {
            profile.prepare().unwrap();
            menu.closed(None);
            continue;
        }
        let mut b = Browser::attach(Chrome::saved(&profile, window, true).unwrap()).unwrap();
        b.set_document(DEMO).unwrap();
        b.demo = true;
        menu.running(b.window_pid());
        let status = b.status().unwrap();
        b.follow_login(&status.state, false);
        menu.update(Some(status));
        assert_eq!(menu.status()["state"], "mail_list");
        if saved {
            assert!(b.window_pid().is_none());
            assert_eq!(
                b.evaluate("function(){return window.innerWidth >= 1200}", Value::Null)
                    .unwrap(),
                true
            );
        } else {
            assert!(!b.chrome.minimized().unwrap());
            let helper = std::process::Command::new("target/menu-tests")
                .arg("--login-window")
                .arg(b.window_pid().unwrap().to_string())
                .status()
                .unwrap();
            assert!(helper.success());
            std::thread::sleep(std::time::Duration::from_millis(500));
            assert_eq!(
                b.evaluate("function(){return document.hidden}", Value::Null)
                    .unwrap(),
                true
            );
        }
        let page = b
            .data(Request::Search {
                query: "Friday".into(),
                limit: 1,
            })
            .unwrap();
        assert_eq!(page["headers"][0]["sender"], "Sam Example");
        let id = page["headers"][0]["id"].as_str().unwrap().to_owned();
        let body = b
            .data(Request::Read {
                id,
                max_chars: 1000,
            })
            .unwrap();
        assert!(body["message"]["text"].as_str().unwrap().contains("Friday"));
        let inbox = b.change_view(Destination::Inbox, || Ok(())).unwrap();
        assert_eq!(inbox.rendered_rows, 4);
        assert!(inbox.view.unwrap().matches(Destination::Inbox));
        let (page, _) = b
            .folder_operation(&Request::Folders { offset: 0 }, || Ok(()))
            .unwrap();
        let id = page["folders"][1]["folder_id"].as_str().unwrap().to_owned();
        let (_, status) = b
            .folder_operation(&Request::Folder { id }, || Ok(()))
            .unwrap();
        assert_eq!(status.view.unwrap().folder, Folder::Custom);
        if !saved {
            assert_eq!(
                b.evaluate("function(){return document.hidden}", Value::Null)
                    .unwrap(),
                true
            );
        }
        menu.closed(None);
    }
}

#[test]
#[ignore = "offline Chrome"]
fn sign_in_minimizes_only_once_and_the_background_tab_remains_usable() {
    // The local GUI run exercises real macOS window state. CI runs all data
    // operations in a headless, isolated offline browser.
    let gui = std::env::var_os("OUTLOOK_TEST_WINDOW").is_some();
    let mut b = Browser::blank(!gui, true).unwrap();
    b.set_document(DEMO).unwrap();
    b.demo = true;
    b.follow_login(&State::SignIn, true);
    b.follow_login(&State::Unconfirmed, true);
    assert!(!b.mail_ready);
    let status = b.status().unwrap();
    assert_eq!(status.state, State::MailList);
    b.follow_login(&status.state, true);
    assert!(b.mail_ready);
    if gui {
        std::thread::sleep(std::time::Duration::from_secs(1));
        assert!(b.chrome.minimized().unwrap());
    }
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["headers"][0]["subject"], "Project Crane");
    let search = b
        .reviewed_data(
            Request::Search {
                query: "Friday".into(),
                limit: 1,
            },
            |_| Ok(()),
        )
        .unwrap();
    assert_eq!(search["headers"][0]["sender"], "Sam Example");
    assert_eq!(search["redacted"], false);
    if gui {
        assert!(b.chrome.minimized().unwrap());
        assert_eq!(
            b.evaluate("function(){return document.hidden}", Value::Null)
                .unwrap(),
            true
        );
    }
    let id = search["headers"][0]["id"].as_str().unwrap().to_string();
    let body = b
        .data(Request::Read {
            id,
            max_chars: 1000,
        })
        .unwrap();
    assert!(body["message"]["text"].as_str().unwrap().contains("Friday"));
    let other = b.change_view(Destination::Other, || Ok(())).unwrap();
    assert!(other.view.unwrap().matches(Destination::Other));
    if gui {
        assert!(b.chrome.minimized().unwrap());
        b.chrome.set_minimized(false).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(650));
        b.follow_login(&State::MailList, true);
        assert!(
            !b.chrome.minimized().unwrap(),
            "respect a manually restored window"
        );
        b.chrome.set_minimized(true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(650));
    }
    b.follow_login(&State::SignIn, true);
    assert!(!b.mail_ready);
    if gui {
        std::thread::sleep(std::time::Duration::from_millis(650));
        assert!(!b.chrome.minimized().unwrap());
    }
}

#[test]
#[ignore = "offline Chrome"]
fn nested_display_names_never_read_titles_previews_or_ambiguous_fields() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(r#"function() {
        const [nested, ambiguous, missing, explicit] = document.querySelectorAll('[role=option]');
        nested.children[0].outerHTML =
            '<div><button title="action">NOT_A_NAME</button><span hidden title="x">HIDDEN</span>' +
            '<span title="private@example.invalid"><bdi>Ada Example</bdi></span></div>';
        nested.querySelector('.TtcXM').textContent = '[EXT] Re: [test] PR #9';
        nested.lastElementChild.title = 'preview';
        ambiguous.children[0].outerHTML = '<div><span title="a">One</span><span title="b">Two</span></div>';
        missing.children[0].outerHTML = '<div data-testid="preview"><span title="preview">PRIVATE</span></div>';
        missing.querySelector('.TtcXM').textContent = 'Normal subject';
        explicit.children[0].outerHTML = '<div><span data-testid="sender-name">Bob Example</span></div>';
        return true;
    }"#,Value::Null).unwrap();
    let page = b.headers("list", 10, None).unwrap();
    assert_eq!(page["headers"][0]["sender"], "Ada Example");
    assert_eq!(page["headers"][1]["sender"], Value::Null);
    assert_eq!(page["headers"][2]["sender"], Value::Null);
    assert_eq!(page["headers"][3]["sender"], "Bob Example");
    assert_eq!(page["redacted"], false);
    for marker in [
        "PRIVATE",
        "NOT_A_NAME",
        "HIDDEN",
        "example.invalid",
        "Private preview",
    ] {
        assert!(!page.to_string().contains(marker));
    }
    let filtered = b
        .headers("list", 10, Some("Ada Example".to_owned()))
        .unwrap();
    assert_eq!(filtered["headers"].as_array().unwrap().len(), 1);
}

#[test]
#[ignore = "offline Chrome"]
fn virtualized_search_accepts_retained_rows_but_rejects_a_stale_heading() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(
        "function(){globalThis.oldRow=document.querySelector('[role=option]');return true}",
        Value::Null,
    )
    .unwrap();
    let page = b.headers("search", 10, Some("Ada".to_owned())).unwrap();
    assert_eq!(page["headers"].as_array().unwrap().len(), 2);
    assert_eq!(
        b.evaluate(
            "function(){return globalThis.oldRow===document.querySelector('[role=option]')}",
            Value::Null
        )
        .unwrap(),
        true
    );
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"document.querySelector('input').onkeydown=()=>{
        document.querySelector('h2').textContent='All results';
    }"#}),
        )
        .unwrap();
    assert_eq!(
        b.headers("search", 10, Some("Friday".to_owned())),
        Err(Failure::SearchUnconfirmed)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn confirms_localized_search_controls_without_headings_and_ignores_mail_lookalikes() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.chrome.call("Runtime.evaluate", json!({"expression":r#"
        document.querySelector('input').onkeydown=e=>{
          if (e.key !== 'Enter') return;
          render(e.target.value);
          document.querySelector('h2').textContent='Inbox';
        };
        document.querySelector('main').innerHTML='<div role="document"><h3>Search results</h3></div>';
        "#})).unwrap();
    assert_eq!(
        b.headers("search", 10, Some("Ada".to_owned())),
        Err(Failure::SearchUnconfirmed)
    );
    b.evaluate(
        r#"function(){
        const exit = document.createElement('button');
        exit.setAttribute('aria-label','Zakończ wyszukiwanie');
        exit.textContent='X';document.body.prepend(exit);return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    let page = b.headers("search", 10, Some("Friday".to_owned())).unwrap();
    assert_eq!(page["headers"][0]["sender"], "Sam Example");
}

#[test]
#[ignore = "offline Chrome"]
fn reading_pane_survives_a_remounted_row_and_delayed_localized_body() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for lang in ["Message body", "Treść wiadomości"] {
        b.chrome.call("Runtime.evaluate", json!({"expression":format!(r#"
            render('');
            {{
              document.querySelector('main').id='ReadingPaneContainerId';
              document.querySelector('main').innerHTML='<div role="document">Previous message</div>';
              const row=document.querySelector('[role=option]');
              row.children[0].textContent='no-reply';
              row.dataset.itemid='approved-mail';
              const unrelated=document.createElement('div');
              unrelated.setAttribute('role','document');
              unrelated.textContent='Other application region';
              document.body.append(unrelated);
              window.clicks=0;
              row.onclick=()=>{{
                window.clicks++;
                const replacement=row.cloneNode(true);
                replacement.setAttribute('aria-selected','true');
                row.replaceWith(replacement);
                const pane=document.querySelector('main');
                pane.setAttribute('aria-busy','true');
                setTimeout(()=>{{
                  pane.innerHTML='<header>Notification service</header><div data-itemid="approved-mail" aria-label="{lang}">Loading</div>';
                }},80);
                setTimeout(()=>{{
                  pane.lastElementChild.textContent='Approved notification';
                  pane.removeAttribute('aria-busy');
                }},240);
              }};
            }}
        "#)})).unwrap();
        let data = b.headers("list", 1, None).unwrap();
        assert_eq!(data["headers"][0]["sender"], "no-reply");
        let id = data["headers"][0]["id"].as_str().unwrap().into();
        let body = b
            .reviewed_data(Request::Read { id, max_chars: 100 }, |_| Ok(()))
            .unwrap();
        assert_eq!(body["message"]["text"], "Approved notification");
        assert_eq!(body["message"]["opened"], true);
        let clicks = b
            .chrome
            .call("Runtime.evaluate", json!({"expression":"window.clicks"}))
            .unwrap();
        assert_eq!(clicks["result"]["value"], 1);
    }
}

#[test]
#[ignore = "offline Chrome"]
fn reading_pane_accepts_a_reused_bound_container_only_after_replacement() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"{
        const row = document.querySelector('[role=option]');
        row.dataset.itemid='approved';
        row.children[0].remove();
        const container=document.querySelector('main');
        container.innerHTML='<div role="document" data-itemid="old">Wrong message</div>';
        const body=container.firstChild;
        row.onclick=()=>{
            row.setAttribute('aria-selected','true');
            body.dataset.itemid='approved';
            setTimeout(()=>{body.textContent='Correct message'},250);
        };
    }"#}),
        )
        .unwrap();
    let data = b.headers("list", 1, None).unwrap();
    assert!(data["headers"][0]["sender"].is_null());
    let id = data["headers"][0]["id"].as_str().unwrap().into();
    let body = b.data(Request::Read { id, max_chars: 100 }).unwrap();
    assert_eq!(body["message"]["text"], "Correct message");
}

#[test]
#[ignore = "offline Chrome"]
fn reading_pane_rejects_substituted_messages_in_the_same_conversation() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"{
        const row = document.querySelector('[role=option]');
        row.dataset.itemid='approved';
        row.onclick=()=>{
            row.setAttribute('aria-selected','true');
            const pane=document.querySelector('main');
            pane.dataset.convid=row.dataset.convid;
            pane.innerHTML='<div role="document" data-itemid="different">PRIVATE</div>';
        };
    }"#}),
        )
        .unwrap();
    let page = b.headers("list", 1, None).unwrap();
    let id = page["headers"][0]["id"].as_str().unwrap().to_owned();
    let result = b.reviewed_data(Request::Read { id, max_chars: 100 }, |review| {
        assert!(matches!(review, Review::Open { .. }));
        Ok(())
    });
    assert_eq!(
        result,
        Err(Failure::ReadingPaneUnconfirmed(PaneIssue::BindingMismatch))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn navigation_leaves_search_and_returns_only_verified_view_metadata() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let initial = b.status().unwrap();
    assert!(initial.view.unwrap().matches(Destination::Inbox));
    assert!(initial.search);
    let search = b.headers("search", 10, Some("Friday".to_owned())).unwrap();
    assert_eq!(search["view"]["search_active"], true);
    assert_eq!(search["view"]["folder"], "unknown");
    let id = search["headers"][0]["id"].as_str().unwrap();
    for (target, count) in [
        (Destination::Inbox, 4),
        (Destination::Focused, 2),
        (Destination::Other, 2),
        (Destination::Sent, 1),
        (Destination::Archive, 0),
        (Destination::Inbox, 4),
    ] {
        let status = b.change_view(target, || Ok(())).unwrap();
        assert_eq!(status.rendered_rows, count);
        assert!(status.view.unwrap().matches(target));
        assert_eq!(b.status().unwrap(), status);
        assert!(!json!(status).to_string().contains("Example"));
        assert!(matches!(b.describe(id), Err(Failure::StaleId)));
    }
    let page = b.headers("list", 1, Some("Ada".to_owned())).unwrap();
    assert_eq!(page["rendered_rows"], 4);
    assert_eq!(page["matched_rows"], 2);
    assert_eq!(page["returned_rows"], 1);
    assert_eq!(page["more_rendered"], true);
    assert_eq!(page["view"], json!(initial.view));
    assert_eq!(page["order"], "outlook");
    assert_eq!(
        b.evaluate(
            "function(){return document.querySelector('main').childElementCount}",
            Value::Null
        )
        .unwrap(),
        0
    );
}

#[test]
#[ignore = "offline Chrome"]
fn navigation_rejects_spoofed_tabs_unchanged_rows_and_conflicting_folders() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let simulated = |path| json!({"location":{"origin":"https://outlook.cloud.microsoft","pathname":path},"request":{"action":"status"}});
    let status = b
        .evaluate(SIMULATE, simulated("/mail/0/search/private-query"))
        .unwrap();
    assert_eq!(status["view"]["search_active"], true);
    assert!(!status.to_string().contains("private-query"));
    let status = b
        .evaluate(SIMULATE, simulated("/mail/0/sentitems/"))
        .unwrap();
    assert_eq!(status["view"]["folder"], "unknown");
    b.evaluate(
        r#"function(){
        const tabs = document.querySelectorAll('[role=tab]');
        tabs[0].textContent='Priorytetowe'; tabs[1].textContent='Inne';
        document.querySelector('[role=treeitem]').textContent='Skrzynka odbiorcza (8)';
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    assert!(
        b.change_view(Destination::Other, || Ok(()))
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Other)
    );
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"
        tabs[0].onclick = () => tabs[0].setAttribute('aria-selected','true');
    "#}),
        )
        .unwrap();
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(
        b.change_view(Destination::Focused, || Ok(())),
        Err(Failure::NavigationUnconfirmed)
    );
    assert!(matches!(
        b.describe(page["headers"][0]["id"].as_str().unwrap()),
        Err(Failure::StaleId)
    ));
    b.evaluate(
        r#"function(){
        const strip = document.querySelector('[role=tablist]');
        const fake = document.createElement('div');
        fake.setAttribute('role','document');
        fake.append(strip);
        document.body.append(fake);
        strip.addEventListener('click',()=>document.body.dataset.clicked='yes');
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    assert_eq!(
        b.change_view(Destination::Other, || Ok(())),
        Err(Failure::NavigationUnconfirmed)
    );
    assert_eq!(
        b.evaluate(
            "function(){return !!document.body.dataset.clicked}",
            Value::Null
        )
        .unwrap(),
        false
    );
}

#[test]
#[ignore = "offline Chrome"]
fn dates_sort_before_limiting_and_never_disclose_raw_tooltips() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let set = r#"function(values) {
        document.documentElement.lang='en-US';
        document.querySelectorAll('.qq2gS').forEach((el,i)=>el.title=values[i]);
        return true;
    }"#;
    b.evaluate(
        set,
        json!([
            "2025-12-29T23:59:00",
            "Mon, 1/5/2026 12:01 AM",
            "31.12.2025 12:00",
            "pon., 05.01.2026 00:02"
        ]),
    )
    .unwrap();
    let page = b.headers("list", 2, None).unwrap();
    assert_eq!(page["order"], "newest_first");
    assert_eq!(page["headers"][0]["date_time"], "2026-01-05T00:02:00");
    assert_eq!(page["headers"][1]["date_time"], "2026-01-05T00:01:00");
    assert_eq!(page["headers"][0]["subject"], "Lunch 🍏");
    let id = page["headers"][0]["id"].as_str().unwrap().to_owned();
    let body = b.data(Request::Read { id, max_chars: 100 }).unwrap();
    assert_eq!(body["message"]["text"], "Lunch at noon.");
    b.evaluate(
        set,
        json!([
            "2026-01-02T00:30:00+02:00",
            "2026-01-01T23:00:00Z",
            "2026-01-01T01:00:00Z",
            "2026-01-01T00:00:00Z"
        ]),
    )
    .unwrap();
    let page = b.headers("list", 1, None).unwrap();
    assert_eq!(page["headers"][0]["subject"], "Weekly update");
    assert_eq!(page["headers"][0]["date_time"], "2026-01-01T23:00:00Z");
    b.evaluate(
        set,
        json!([
            "2026-01-01T01:00:00Z",
            "2026-01-02T01:00:00",
            "private-tooltip",
            "29.02.2025 07:15"
        ]),
    )
    .unwrap();
    let page = b.headers("list", 10, None).unwrap();
    assert_eq!(page["order"], "outlook");
    assert_eq!(page["headers"][0]["subject"], "Project Crane");
    assert_eq!(page["headers"][2]["date_time"], Value::Null);
    assert_eq!(page["headers"][3]["date_time"], Value::Null);
    assert!(!page.to_string().contains("private-tooltip"));
    let page = b.headers("list", 2, Some("Example".to_owned())).unwrap();
    assert_eq!(page["order"], "outlook");
    b.evaluate(
        set,
        json!([
            "Friday, December 18, 2026 at 1:25 PM",
            "piątek, 18 grudnia 2026 13:26",
            "Mon, Jan 5, 2026 9:00 AM",
            "5 stycznia 2026 8:00"
        ]),
    )
    .unwrap();
    let page = b.headers("search", 1, Some("Example".to_owned())).unwrap();
    assert_eq!(page["order"], "newest_first");
    assert_eq!(page["headers"][0]["date_time"], "2026-12-18T13:26:00");
    assert_eq!(page["headers"][0]["subject"], "Weekly update");
}

#[test]
#[ignore = "offline Chrome"]
fn empty_search_recovery_and_delayed_inbox_rows_are_verified() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let result = b
        .headers("search", 5, Some("missing-query".to_owned()))
        .unwrap();
    assert_eq!(result["returned_rows"], 0);
    assert_eq!(result["view"]["search_active"], true);
    b.evaluate(
        "function(){document.querySelector('[role=listbox]').hidden=true;return true}",
        Value::Null,
    )
    .unwrap();
    let missing = b.status().unwrap();
    assert_eq!(missing.state, State::Unconfirmed);
    assert!(missing.can_navigate());
    assert_eq!(b.headers("list", 1, None), Err(Failure::MailNotReady));
    let inbox = b.change_view(Destination::Inbox, || Ok(())).unwrap();
    assert_eq!(inbox.rendered_rows, 4);
    let doc = b.document_id().unwrap();
    // Simulate landing on a production route before the virtual list renders.
    b.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":r#"
        list.replaceChildren();
        setTimeout(() => render(''), 350);
    "#}),
        )
        .unwrap();
    let args = json!({"location":{"origin":"https://outlook.cloud.microsoft","pathname":"/mail/0/inbox/"},
        "request":{"action":"navigate","target":"inbox"}});
    let result = b.evaluate(SIMULATE, args).unwrap();
    assert_eq!(result["rendered_rows"], 4);
    assert_eq!(result["view"]["folder"], "inbox");
    assert_eq!(b.document_id().unwrap(), doc);
    let args = json!({"location":{"origin":"https://outlook.cloud.microsoft","pathname":"/mail/inbox/"},
        "request":{"action":"navigate","target":"other"}});
    let result = b.evaluate(SIMULATE, args).unwrap();
    assert_eq!(result["view"]["tab"], "other");
    assert_eq!(result["rendered_rows"], 2);
    let page = b.headers("list", 1, None).unwrap();
    b.evaluate(
        r#"function(){
        const tabs = document.querySelectorAll('[role=tab]');
        tabs[0].setAttribute('aria-selected','true');
        tabs[1].setAttribute('aria-selected','false');
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    assert!(matches!(
        b.describe(page["headers"][0]["id"].as_str().unwrap()),
        Err(Failure::StaleId)
    ));
}
