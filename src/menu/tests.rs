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
    c.running(None);
    c.update(Some(mail()));
    c
}
fn mail() -> Status {
    Status {
        state: State::MailList,
        search: true,
        folders: true,
        list: true,
        rendered_rows: 2,
        view: None,
    }
}
fn read() -> Request {
    Request::Read {
        id: "private-id".into(),
        max_chars: 100,
    }
}

fn reconnect(policy: Policy) -> Controller {
    let c = Controller::shared();
    c.profile_present(true);
    c.request();
    assert_eq!(c.starting_window(), None);
    assert!(c.test_command("start", Some(policy)));
    assert_eq!(c.starting_window(), Some(Window::Headless));
    c.running(None);
    c
}

fn observe(c: &Controller, state: State, time: Instant) {
    c.with(|p| p.observe(Some(Status { state, ..mail() }), time));
}

#[test]
fn first_login_is_visible_and_only_the_local_menu_receives_the_chrome_pid() {
    let c = Controller::shared();
    assert!(c.test_command("start", Some(Policy::Restricted)));
    assert_eq!(c.starting_window(), Some(Window::Interactive));
    c.profile_present(true);
    c.running(Some(12345));
    c.update(Some(mail()));
    let local = c.handle(Command::Status);
    assert_eq!(local["background"], false);
    assert_eq!(local["chrome_pid"], 12345);
    assert!(c.status().get("chrome_pid").is_none());
    assert!(c.status()["menu"].get("chrome_pid").is_none());
    assert!(!c.test_command("show", None));
    c.closed(None);
    assert!(c.handle(Command::Status)["chrome_pid"].is_null());
    assert!(c.test_command("start", Some(Policy::Headers)));
    assert_eq!(c.starting_window(), Some(Window::Headless));
}

#[test]
fn redirects_do_not_open_windows_or_extend_full_read() {
    let c = reconnect(Policy::Restricted);
    c.update(Some(mail()));
    assert!(c.test_command("select", Some(Policy::Full)));
    let revision = c.revision();
    let now = Instant::now();
    observe(&c, State::SignIn, now);
    assert_ne!(c.revision(), revision);
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert!(c.status()["access"].is_null());
    assert_eq!(c.authorize(&read()), Err(Failure::MailNotReady));
    assert!(!c.test_command("select", Some(Policy::Full)));
    observe(&c, State::SignIn, now + SSO_GRACE - Duration::from_secs(1));
    observe(&c, State::Unconfirmed, now + SSO_GRACE);
    observe(&c, State::SignIn, now + 2 * SSO_GRACE);
    observe(&c, State::MailList, now + 2 * SSO_GRACE);
    assert_eq!(c.authorize(&read()), Ok(Policy::Restricted));
    assert_eq!(c.handle(Command::Status)["background"], true);
    assert!(!c.test_command("show", None));
}

#[test]
fn persistent_microsoft_login_restarts_once_and_keeps_headers_only() {
    let c = reconnect(Policy::Headers);
    let now = Instant::now();
    observe(&c, State::SignIn, now - SSO_GRACE);
    // Neither a status poll nor the passage of time is a fresh observation.
    assert_eq!(c.handle(Command::Status)["phase"], "running");
    let revision = c.revision();
    observe(&c, State::SignIn, now);
    assert_eq!(c.starting_window(), Some(Window::Interactive));
    assert_ne!(revision, c.revision());
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert!(c.status()["access"].is_null());
    c.running(Some(12345));
    observe(&c, State::SignIn, now + 2 * SSO_GRACE);
    assert_eq!(c.status()["state"], "sign_in");
    assert_eq!(c.starting_window(), None);
    c.update(Some(mail()));
    assert_eq!(c.status()["access"], "headers");
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
}

#[test]
fn stalled_resume_requires_an_explicit_local_action_and_can_be_revoked() {
    for state in [
        State::NetworkError,
        State::Unconfirmed,
        State::OutsideOutlook,
        State::OutsideMail,
    ] {
        let c = reconnect(Policy::Restricted);
        assert!(!c.test_command("show", None));
        observe(&c, state, Instant::now() - RESUME_WAIT);
        assert_eq!(c.phase(), Phase::Running);
        assert_eq!(c.handle(Command::Status)["can_show"], true);
        assert_eq!(
            c.handle(Command::Show {
                revision: "stale".into()
            })["accepted"],
            false
        );
        assert!(c.test_command("show", None));
        assert_eq!(c.starting_window(), Some(Window::Interactive));
        assert!(c.test_command("sign_out", None));
        assert_eq!(c.starting_window(), None);
        c.running(Some(12345));
        c.update(Some(mail()));
        assert_eq!(c.phase(), Phase::SigningOut);
        assert!(c.status()["access"].is_null());
    }
    assert!(Request::parse("outlook_show", json!({})).is_none());
    assert!(Request::parse("outlook_open", json!({"show":true})).is_none());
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
fn full_read_returns_to_restricted_after_one_idle_hour_and_keeps_the_tab() {
    let c = running(Policy::Restricted);
    assert!(c.test_command("select", Some(Policy::Full)));
    let revision = c.revision();
    for minutes in [15, 59] {
        c.with(|p| p.full_activity = Some(SystemTime::now() - Duration::from_secs(minutes * 60)));
        assert_eq!(c.status()["menu"]["policy"], "full");
    }
    let before = c.with(|p| p.full_activity);
    c.handle(Command::Status);
    c.update(Some(mail()));
    assert_eq!(c.status()["menu"]["policy"], "full");
    assert_eq!(c.with(|p| p.full_activity), before);
    c.used();
    assert!(c.with(|p| p.full_activity) > before);
    c.with(|p| p.full_activity = Some(SystemTime::now() - Duration::from_secs(3600)));
    assert_ne!(c.revision(), revision);
    let status = c.status();
    assert_eq!(status["state"], "mail_list");
    assert_eq!(status["menu"]["policy"], "restricted");
    assert_eq!(status["rendered_rows"], 2);
    assert_eq!(c.authorize(&read()), Ok(Policy::Restricted));
    assert!(Policy::Restricted.asks(&Request::Search {
        query: "weekly".into(),
        limit: 1
    }));
    assert!(!c.test_command("select", Some(Policy::Restricted)));
    assert_eq!(
        c.handle(Command::Select {
            revision: revision.to_string(),
            policy: Policy::Full
        })["accepted"],
        false
    );
}

#[test]
fn inactivity_never_upgrades_headers_or_ends_restricted() {
    for policy in [Policy::Headers, Policy::Restricted] {
        let c = running(policy);
        let revision = c.revision();
        c.test_idle();
        assert_eq!(c.phase(), Phase::Running);
        assert_eq!(c.revision(), revision);
        assert_eq!(c.status()["menu"]["policy"], json!(policy));
        if policy == Policy::Headers {
            assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
        }
    }
}

#[test]
fn missing_owner_or_reauthentication_never_preserves_full_read() {
    let c = running(Policy::Headers);
    assert!(c.test_command("select", Some(Policy::Full)));
    c.update(Some(Status {
        state: State::SignIn,
        ..mail()
    }));
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert!(c.status()["access"].is_null());
    assert_eq!(c.authorize(&read()), Err(Failure::SignIn));
    assert!(!c.test_command("select", Some(Policy::Full)));
    c.update(Some(mail()));
    assert!(c.test_command("select", Some(Policy::Full)));
    c.with(|p| p.last_ping = Some(Instant::now() - LEASE));
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert_eq!(c.phase(), Phase::Closing);
    c.closed(None);
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert!(!c.test_command("start", Some(Policy::Full)));
    for action in ["pause", "resume", "forget"] {
        assert!(
            serde_json::from_value::<Command>(json!({"action":action,"revision":"fixture"}))
                .is_err()
        );
    }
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
            if policy.asks(&request) {
                prompts.push(match request {
                    Request::Read { .. } => "open",
                    Request::Search { .. } => "search",
                    _ => panic!("unexpected chat question"),
                });
            }
            browser.reviewed_data(request, |_| Ok(()))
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
fn sign_out_revokes_immediately_and_only_the_owner_can_retry_cleanup() {
    let c = Controller::shared();
    assert!(!c.test_command("sign_out", None));
    c.profile_present(true);
    let stale = c.revision();
    assert!(c.test_command("start", Some(Policy::Restricted)));
    c.running(None);
    c.update(Some(mail()));
    assert!(c.test_command("select", Some(Policy::Full)));
    assert_eq!(
        c.handle(Command::SignOut {
            revision: stale.to_string()
        })["accepted"],
        false
    );
    let revision = c.revision();
    assert!(c.test_command("sign_out", None));
    assert_ne!(revision, c.revision());
    assert_eq!(c.authorize(&read()), Err(Failure::AccessDenied));
    assert!(!c.test_command("start", Some(Policy::Headers)));
    c.closed(None);
    assert_eq!(c.phase(), Phase::SigningOut);
    c.signed_out(false);
    c.request();
    assert_eq!(c.phase(), Phase::Closed);
    assert_eq!(c.handle(Command::Status)["saved_profile"], true);
    assert!(!c.test_command("start", Some(Policy::Restricted)));
    assert!(c.test_command("sign_out", None));
    c.signed_out(true);
    assert_eq!(c.handle(Command::Status)["saved_profile"], false);
    assert!(c.status()["menu"].get("saved_profile").is_none());
    assert!(Request::parse("outlook_sign_out", json!({})).is_none());
    assert!(Request::parse("outlook_close", json!({"sign_out":true})).is_none());
}

#[test]
fn an_unconfirmed_search_can_only_navigate_and_reauth_revokes_it() {
    let c = running(Policy::Restricted);
    let target = Request::Navigate {
        target: crate::policy::Destination::Inbox,
    };
    let missing = serde_json::from_value(json!({"state":"unconfirmed","view":{"folder":"unknown","tab":"unknown","search_active":true}})).unwrap();
    c.update(Some(missing));
    assert_eq!(c.authorize(&target), Ok(Policy::Restricted));
    assert_eq!(c.authorize(&read()), Err(Failure::MailNotReady));
    assert_eq!(
        c.authorize(&Request::List {
            limit: 1,
            query: None
        }),
        Err(Failure::MailNotReady)
    );
    let before = c.revision();
    c.require_reauth();
    assert_ne!(before, c.revision());
    assert_eq!(c.authorize(&target), Err(Failure::MailNotReady));
    c.update(Some(mail()));
    assert!(c.test_command("select", Some(Policy::Full)));
    c.require_reauth();
    assert_eq!(c.status()["menu"]["policy"], "restricted");
    assert!(c.status()["access"].is_null());
}
