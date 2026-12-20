// Unlike the about:blank demo this exercises real document changes, the
// production origin checks and the tab selection path. Chrome has both
// networking and DNS disabled before any Fetch interception is installed.
use super::*;

pub(super) fn mailbox() -> Browser {
    let mut b = Browser::blank(true, true).unwrap();
    b.chrome
        .call(
            "Fetch.enable",
            json!({"patterns":[{"urlPattern":"*","resourceType":"Document"}]}),
        )
        .unwrap();
    b.navigate().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !matches!(
        b.status(),
        Ok(Status {
            state: State::MailList,
            ..
        })
    ) {
        assert!(Instant::now() < deadline, "offline fixture did not load");
        std::thread::sleep(Duration::from_millis(50));
    }
    b
}

#[test]
#[ignore = "offline Chrome"]
fn routed_mailbox_returns_to_inbox_after_empty_search_and_reloads_all_folders() {
    let mut b = mailbox();
    let page = b.headers("search", 5, Some("absent".into())).unwrap();
    assert_eq!(page["view"]["search_active"], true);
    assert_eq!(page["rendered_rows"], 0);
    for (target, count) in [
        (Destination::Inbox, 2),
        (Destination::Other, 2),
        (Destination::Focused, 2),
        (Destination::Sent, 1),
        (Destination::Archive, 0),
        (Destination::Inbox, 2),
    ] {
        let doc = b.document_id().unwrap();
        let state = b.change_view(target, || Ok(())).unwrap();
        assert_ne!(b.document_id().unwrap(), doc);
        assert!(state.view.unwrap().matches(target));
        let page = b.headers("list", 10, None).unwrap();
        assert_eq!(page["view"], json!(state.view));
        assert_eq!(page["returned_rows"], count);
    }
    // A folder chosen in the tree changes the single-page route in place.
    b.chrome.call("Runtime.evaluate",json!({"expression":r#"
        folders[6].addEventListener('click',()=>history.pushState(null,'','/mail/0/private-folder-route/'));
    "#})).unwrap();
    let (page, _) = b
        .folder_operation(&Request::Folders { offset: 0 }, || Ok(()))
        .unwrap();
    let id = page["folders"][3]["folder_id"].as_str().unwrap().to_owned();
    let (result, _) = b
        .folder_operation(&Request::Folder { id }, || Ok(()))
        .unwrap();
    assert_eq!(result["view"]["folder"], "custom");
    assert!(!result.to_string().contains("private-folder-route"));
    let headers = b.headers("list", 1, None).unwrap();
    assert_eq!(headers["headers"][0]["subject"], "Southern pipeline");
    assert!(
        b.change_view(Destination::Inbox, || Ok(()))
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Inbox)
    );
}
