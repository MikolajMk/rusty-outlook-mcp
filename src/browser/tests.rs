use super::*;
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
        Err(Failure::ReadingPaneUnconfirmed)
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
