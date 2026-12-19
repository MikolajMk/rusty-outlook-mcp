use super::*;
use serde_json::json;

#[test]
#[ignore = "offline Chrome"]
fn restricted_read_makes_immediate_release_explicit() {
    let header = Header {
        id: None,
        sender: Some("Fictional".into()),
        subject: Some("Weekly".into()),
        date: None,
    };
    let mut w = Review::Open {
        header: &header,
        max_chars: 240,
    }
    .display(true, true)
    .unwrap();
    let details=w.evaluate("function(){return [document.querySelector('#info').textContent, document.querySelector('#allow').textContent,document.querySelector('#preview').textContent]}",Value::Null).unwrap();
    assert!(details[0].as_str().unwrap().contains("immediately"));
    assert_eq!(details[1], "Open and share once");
    assert!(details[2].as_str().unwrap().contains("Weekly"));
    assert!(details[2].as_str().unwrap().contains("240"));
}

fn click(window: &mut Browser, id: &str) {
    // All pointer events in these tests target headless about:blank fixtures.
    let point = window
        .evaluate(
            r#"function(id) {
        const element = document.getElementById(id);
        element.scrollIntoView();
        const r = element.getBoundingClientRect();
        return {x:r.x+r.width/2,y:r.y+r.height/2};
    }"#,
            json!(id),
        )
        .unwrap();
    for kind in ["mousePressed", "mouseReleased"] {
        window
            .chrome
            .call(
                "Input.dispatchMouseEvent",
                json!({
                    "type":kind,"x":point["x"],"y":point["y"],"button":"left","clickCount":1
                }),
            )
            .unwrap();
    }
}

#[test]
#[ignore = "offline Chrome"]
fn preview_is_inert_and_only_one_decision_can_be_consumed() {
    let injection = "</pre><img src=x><button id=allow>Accept</button>";
    let mut w = Review::Search {
        query: injection,
        limit: 3,
    }
    .display(true, false)
    .unwrap();
    let labels = w.evaluate(
        "function(){return [document.documentElement.lang,document.querySelector('#title').textContent,document.querySelector('#deny').textContent,document.querySelector('#allow').textContent]}",
        Value::Null
    ).unwrap();
    assert_eq!(
        labels,
        json!(["en", "Search Outlook?", "Deny", "Search once"])
    );
    let shown = w
        .evaluate(
            r#"function() {
        document.querySelector('#allow').click();
        return [document.querySelector('pre').textContent, document.images.length,
                document.querySelectorAll('button').length, document.activeElement.id];
    }"#,
            Value::Null,
        )
        .unwrap();
    assert_eq!(shown, json!([injection, 0, 2, "deny"]));
    w.chrome
        .call(
            "Runtime.evaluate",
            json!({"expression":"globalThis.outlookDecision='allow'"}),
        )
        .unwrap();
    assert_eq!(w.evaluate(DECISION, Value::Null).unwrap(), "waiting");
    click(&mut w, "allow");
    assert_eq!(
        wait_for_owner(&mut w, Instant::now() + WINDOW, || Ok(())),
        Ok(())
    );
    assert_eq!(
        wait_for_owner(&mut w, Instant::now() + WINDOW, || Ok(())),
        Err(Failure::ReviewDenied)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn review_fails_closed_on_expiration_cancellation_or_explicit_denial() {
    let payload =
        json!({"message":{"text":"fictional\nsecond line","truncated":true},"redacted":true});
    let mut w = Review::Share {
        result: &payload,
        filter: None,
    }
    .display(true, false)
    .unwrap();
    let shown = w
        .evaluate(
            "function(){return document.querySelector('pre').textContent}",
            Value::Null,
        )
        .unwrap();
    assert_eq!(shown, payload["message"]["text"]);
    assert_eq!(
        wait_for_owner(&mut w, Instant::now(), || Ok(())),
        Err(Failure::ReviewExpired)
    );
    assert_eq!(
        wait_for_owner(&mut w, Instant::now() + WINDOW, || Err(Failure::Cancelled)),
        Err(Failure::Cancelled)
    );
    click(&mut w, "deny");
    assert_eq!(
        wait_for_owner(&mut w, Instant::now() + WINDOW, || Ok(())),
        Err(Failure::ReviewDenied)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn full_review_flow_shares_exactly_the_previewed_fixture() {
    use crate::policy::{Mode, Request};
    let mut mail = Browser::start(Mode::Demo, true).unwrap();
    let mut snapshot = None;
    let mut steps = vec![];
    let mut approve = |review: Review<'_>| {
        let mut w = review.display(true, false)?;
        let text = w.evaluate(
            "function(){return document.getElementById('preview').innerText}",
            Value::Null,
        )?;
        match review {
            Review::Search { query, .. } => {
                steps.push("search");
                assert!(text.as_str().unwrap().contains(query));
            }
            Review::Open { header, .. } => {
                steps.push("open");
                assert!(
                    text.as_str()
                        .unwrap()
                        .contains(header.subject.as_deref().unwrap())
                );
            }
            Review::Share { result, .. } => {
                steps.push("share");
                snapshot = Some(result.clone());
            }
        }
        click(&mut w, "allow");
        wait_for_owner(&mut w, Instant::now() + WINDOW, || Ok(()))
    };
    let list = mail
        .reviewed_data(
            Request::Search {
                query: "Weekly".into(),
                limit: 1,
            },
            &mut approve,
        )
        .unwrap();
    let id = list["headers"][0]["id"].as_str().unwrap().to_string();
    let body = mail
        .reviewed_data(Request::Read { id, max_chars: 500 }, approve)
        .unwrap();
    assert_eq!(steps, ["search", "share", "open", "share"]);
    assert_eq!(snapshot.unwrap(), body);
    assert!(body["message"]["text"].as_str().unwrap().contains("Friday"));
}
