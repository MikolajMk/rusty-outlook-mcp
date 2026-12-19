use super::*;

fn owner(c: &Controller, action: &str, policy: Option<Policy>) -> Value {
    let mut args = json!({"action":action,"revision":c.revision().to_string()});
    if let Some(policy) = policy {
        args["policy"] = json!(policy);
    }
    c.handle(serde_json::from_value(args).unwrap())
}
fn running(policy: Policy) -> Controller {
    let c = Controller::default();
    assert_eq!(owner(&c, "start", Some(policy))["accepted"], true);
    c.running(Instant::now() + Duration::from_secs(900));
    c
}
fn read() -> Request {
    Request::Read {
        id: "private-id".into(),
        max_chars: 100,
    }
}

#[test]
fn permissions_are_local_versioned_and_client_specific() {
    let c = Controller::default();
    c.request();
    assert_eq!(c.phase(), Phase::Requested);
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(owner(&c, "start", Some(Policy::Full))["accepted"], false);
    let sibling = running(Policy::Restricted);
    assert_eq!(
        c.handle(Command::Start {
            revision: sibling.revision().to_string(),
            policy: Policy::Restricted
        })["accepted"],
        false
    );
    let stale = sibling.revision().to_string();
    owner(&sibling, "select", Some(Policy::Headers));
    assert_eq!(
        sibling.handle(Command::Select {
            revision: stale,
            policy: Policy::Full
        })["accepted"],
        false
    );
    assert!(
        sibling
            .authorize(&Request::List {
                limit: 1,
                query: None
            })
            .is_ok()
    );
    assert_eq!(sibling.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(
        sibling.authorize(&Request::Search {
            limit: 1,
            query: "test".into()
        }),
        Err(Failure::AccessDenied)
    );
    assert!(Request::parse("outlook_open", json!({"policy":"full"})).is_none());
    assert!(Request::parse("outlook_resume", json!({})).is_none());
}

#[test]
fn paused_and_expired_grants_never_restore_full_access() {
    let c = running(Policy::Restricted);
    owner(&c, "select", Some(Policy::Full));
    let full = c.revision();
    assert_eq!(c.authorize(&read()), Ok(Policy::Full));
    owner(&c, "pause", None);
    assert_ne!(full, c.revision());
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(owner(&c, "select", Some(Policy::Full))["accepted"], false);
    owner(&c, "resume", None);
    assert_eq!(c.authorize(&read()), Ok(Policy::Restricted));
    owner(&c, "select", Some(Policy::Full));
    assert_eq!(c.authorize(&read()), Ok(Policy::Full));
    c.with(|p| p.last_ping = SystemTime::now() - LEASE);
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(c.phase(), Phase::Closing);
    assert_eq!(c.handle(Command::Status)["phase"], "closing");
    c.closed(None);
    assert_eq!(c.phase(), Phase::Closed);
}

#[test]
fn full_read_uses_the_session_deadline_and_cannot_survive_a_new_session() {
    let c = running(Policy::Headers);
    let deadline = c.with(|p| p.expires.unwrap());
    let full = owner(&c, "select", Some(Policy::Full));
    assert_eq!(full["policy"], "full");
    assert!(full.get("full_remaining").is_none());
    assert!(c.status()["menu"].get("full_remaining").is_none());
    assert_eq!(c.with(|p| p.expires), Some(deadline));
    assert!(deadline > Instant::now() + Duration::from_secs(600));
    assert_eq!(c.authorize(&read()), Ok(Policy::Full));
    c.with(|p| p.expires = Some(Instant::now()));
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(c.phase(), Phase::Closing);
    c.closed(None);
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert_eq!(owner(&c, "start", Some(Policy::Full))["accepted"], false);
    assert!(
        serde_json::from_value::<Command>(json!({
            "action":"start", "revision":c.revision().to_string(), "policy":"strict"
        }))
        .is_err()
    );
}

#[test]
fn metadata_is_bounded_and_never_contains_agent_or_mail_data() {
    let c = running(Policy::Restricted);
    for _ in 0..15 {
        c.history(
            &Request::Search {
                query: "private-query".into(),
                limit: 2,
            },
            &Ok(json!({"text":"private-text"})),
        );
        c.history(&read(), &Err(Failure::ReviewDenied));
    }
    let snapshot = c.handle(Command::Status);
    assert_eq!(snapshot["history"].as_array().unwrap().len(), 8);
    assert!(!snapshot.to_string().contains("private-"));
    assert_eq!(snapshot["history"][0]["outcome"], "denied");
    owner(&c, "end", None);
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
}

#[test]
#[ignore = "offline Chrome"]
fn mode_matrix_uses_only_the_required_reviews_on_fictional_messages() {
    use crate::{browser::Browser, policy::Mode};
    let mut browser = Browser::start(Mode::Demo, true).unwrap();
    for (policy, expected) in [
        (Policy::Restricted, vec!["search", "open"]),
        (Policy::Full, vec![]),
        (Policy::Headers, vec![]),
    ] {
        let c = running(if policy == Policy::Full {
            Policy::Restricted
        } else {
            policy
        });
        if policy == Policy::Full {
            owner(&c, "select", Some(policy));
        }
        let mut prompts = Vec::new();
        let mut run = |request: Request| {
            let policy = c.authorize(&request)?;
            browser.reviewed_data(request, |review| {
                if policy.asks(&review) {
                    prompts.push(match review {
                        Review::Open { .. } => "open",
                        Review::Search { .. } => "search",
                        Review::Share { .. } => "share",
                    });
                }
                Ok(())
            })
        };
        run(Request::List {
            limit: 1,
            query: None,
        })
        .unwrap();
        let result = run(Request::Search {
            limit: 1,
            query: "Friday".into(),
        });
        if policy == Policy::Headers {
            assert_eq!(result, Err(Failure::AccessDenied));
            assert_eq!(run(read()), Err(Failure::AccessDenied));
        } else {
            let id = result.unwrap()["headers"][0]["id"].as_str().unwrap().into();
            let body = run(Request::Read { id, max_chars: 500 }).unwrap();
            assert!(body["message"]["text"].as_str().unwrap().contains("Friday"));
        }
        assert_eq!(prompts, expected);
    }
}

#[test]
fn shared_expiry_revokes_access_without_regrant_or_heartbeat_bypass() {
    let c = Controller::shared();
    assert!(c.test_command("start", Some(Policy::Restricted)));
    c.running(Instant::now() + Duration::from_secs(900));
    assert!(c.test_command("select", Some(Policy::Full)));
    let revision = c.revision();
    c.with(|p| p.expires = Some(Instant::now()));
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_ne!(c.revision(), revision);
    assert_eq!(c.status()["state"], "paused");
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert!(!c.inspecting());
    assert!(!c.test_command("start", Some(Policy::Restricted)));
    assert!(!c.test_command("select", Some(Policy::Full)));
    assert!(!c.test_command("forget", None));
    c.request();
    assert_eq!(c.status()["state"], "paused");
    assert!(c.test_command("resume", None));
    assert_eq!(c.phase(), Phase::Starting);
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    c.running(Instant::now() + Duration::from_secs(900));
    assert_eq!(c.authorize(&read()), Ok(Policy::Restricted));
    c.with(|p| p.last_ping = SystemTime::now() - LEASE);
    assert_eq!(c.phase(), Phase::Closing);
}

#[test]
fn only_the_local_owner_can_forget_a_closed_shared_profile() {
    let local = Controller::default();
    local.profile_present(true);
    assert!(!local.test_command("forget", None));
    let c = Controller::shared();
    assert!(!c.test_command("forget", None));
    c.profile_present(true);
    let stale = c.revision().to_string();
    c.request();
    assert!(!c.test_command("forget", None));
    c.closed(None);
    assert_eq!(
        c.handle(Command::Forget { revision: stale })["accepted"],
        false
    );
    assert!(c.test_command("forget", None));
    assert!(!c.test_command("start", Some(Policy::Headers)));
    c.closed(None);
    assert_eq!(c.phase(), Phase::Forgetting);
    c.forgotten(false);
    assert_eq!(c.handle(Command::Status)["saved_profile"], true);
    assert!(c.test_command("forget", None));
    c.forgotten(true);
    assert_eq!(c.handle(Command::Status)["saved_profile"], false);
    assert!(c.status()["menu"].get("saved_profile").is_none());
    assert!(Request::parse("outlook_forget", json!({})).is_none());
    assert!(Request::parse("outlook_close", json!({"forget":true})).is_none());
}
