use super::*;
use consistency::app;

fn browse(b: &mut Browser, cursor: &Value, limit: u8) -> Result<Value> {
    b.browse_operation(
        &Request::Browse {
            pages: 1,
            cursor: cursor.as_str().map(str::to_owned),
            limit,
        },
        || Ok(()),
    )
    .map(|v| v.0)
}
fn cached(b: &mut Browser, q: Option<&str>) -> Value {
    b.browse_operation(
        &Request::Cached {
            query: q.map(str::to_owned),
            offset: 0,
            limit: 10,
        },
        || Ok(()),
    )
    .unwrap()
    .0
}
fn resolve(b: &mut Browser, key: &Value) -> Result<Value> {
    b.browse_operation(
        &Request::Resolve {
            reference: key.as_str().unwrap().to_owned(),
        },
        || Ok(()),
    )
    .map(|v| v.0)
}

// Exactly eight mounted rows. Each scroll replaces all nodes, reuses
// conversations across multiple messages and asynchronously paints overlaps.
const VIRTUAL: &str = r#"{
    const base=list.firstElementChild.cloneNode(true);
    list.style='height:160px;overflow-y:auto;overflow-anchor:none';
    const box=document.createElement('div');
    box.style='height:1000px;position:relative';
    list.replaceChildren(box);
    window.paintRows=(first)=>{
        box.replaceChildren();
        for(let i=first;i<first+8;i++){
            const row=base.cloneNode(true);
            row.style='position:absolute;top:'+(20*i)+'px';
            row.dataset.itemid='private-item-'+i;
            row.dataset.convid='private-thread-'+Math.floor(i/2);
            row.querySelector('.TtcXM').textContent='Test '+i;
            box.append(row);
        }
    };
    paintRows(0);
    list.onscroll=()=>{
        list.setAttribute('aria-busy','true');
        requestAnimationFrame(()=>setTimeout(()=>{
            paintRows(Math.floor(list.scrollTop/20));
            list.removeAttribute('aria-busy');
        },40));
    };
}"#;

#[test]
#[ignore = "offline Chrome"]
fn virtualized_search_stitches_fifty_headers_without_repeating_the_overlap() {
    let mut b = routed::mailbox();
    app(
        &mut b,
        &format!(
            "document.querySelector('input').onkeydown=()=>{{document.querySelector('h2').textContent='Top results';{VIRTUAL}}}"
        ),
    );
    b.headers("search", 1, Some("Ada".into())).unwrap();
    let mut cursor = Value::Null;
    let mut subjects = Vec::new();
    for _ in 0..30 {
        let page = browse(&mut b, &cursor, 3).unwrap();
        assert_eq!(page["view"]["search_active"], true);
        assert!(!page.to_string().contains("private-"));
        assert!(!page.to_string().contains("preview"));
        for h in page["headers"].as_array().unwrap() {
            assert_eq!(h["reference_kind"], "item");
            subjects.push(h["subject"].as_str().unwrap().to_owned());
        }
        cursor = page["next_cursor"].clone();
        if cursor.is_null() {
            assert_eq!(page["coverage"], "scroll_end");
            break;
        }
    }
    assert!(cursor.is_null());
    assert_eq!(
        subjects,
        (0..50).map(|i| format!("Test {i}")).collect::<Vec<_>>()
    );
    assert_eq!(cached(&mut b, None)["matched_rows"], 50);
    assert_eq!(cached(&mut b, Some("TEST 49"))["matched_rows"], 1);
    // A repeat uses the last verified viewport and still refreshes IDs.
    let page = b.headers("search", 10, Some("Ada".into())).unwrap();
    assert_eq!(page["headers"][0]["subject"], "Test 42");
    let early = cached(&mut b, Some("Test 0"));
    let fresh = resolve(&mut b, &early["headers"][0]["reference"]).unwrap();
    assert_eq!(fresh["headers"][0]["subject"], "Test 0");
    assert!(fresh["headers"][0]["id"].is_string());
}

#[test]
#[ignore = "offline Chrome"]
fn recycled_rows_cannot_smuggle_a_gap_a_duplicate_or_a_changed_header() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for change in [
        "list.onscroll=()=>paintRows(12)",
        "list.onscroll=()=>{paintRows(4);list.querySelector('.TtcXM').textContent='Edited'}",
        "list.onscroll=()=>{paintRows(4);list.querySelectorAll('[role=option]')[7].dataset.itemid='private-item-5'}",
        "list.onscroll=()=>{paintRows(4);list.querySelector('[role=option]').dataset.convid='new'}",
        "list.setAttribute('aria-busy','true')",
        "document.querySelector('input').value='changed'",
        "list.querySelector('[role=option]').removeAttribute('data-itemid')",
        "list.querySelector('[role=option]').setAttribute('data-item-id','conflict')",
        "list.querySelector('[role=option]').dataset.convid='different'",
        "list.querySelector('.TtcXM').textContent='Changed'",
    ] {
        app(
            &mut b,
            "list.onscroll=null;list.scrollTop=0;go(folders[0]);",
        );
        app(&mut b, VIRTUAL);
        let cursor = browse(&mut b, &Value::Null, 10).unwrap()["next_cursor"].clone();
        app(&mut b, change);
        assert_eq!(
            browse(&mut b, &cursor, 10),
            Err(Failure::StaleCursor),
            "{change}"
        );
        assert_eq!(browse(&mut b, &cursor, 10), Err(Failure::StaleCursor));
    }
}

#[test]
#[ignore = "offline Chrome"]
fn rebind_after_real_document_changes_never_opens_or_substitutes_a_message() {
    let mut b = routed::mailbox();
    let first = browse(&mut b, &Value::Null, 1).unwrap();
    let h = &first["headers"][0];
    let key = &h["reference"];
    assert_eq!(h["reference_kind"], "conversation");
    assert_eq!(h["subject"], "Project Crane");
    b.change_view(Destination::Sent, || Ok(())).unwrap();
    assert_eq!(resolve(&mut b, key), Err(Failure::StaleReference));
    let index = cached(&mut b, Some("crane"));
    assert_eq!(index["headers"][0]["reference"], *key);
    assert!(index["headers"][0].get("id").is_none());
    assert!(!index.to_string().contains("private-"));
    b.change_view(Destination::Inbox, || Ok(())).unwrap();
    let fresh = resolve(&mut b, key).unwrap();
    let new_id = fresh["headers"][0]["id"].as_str().unwrap();
    assert_ne!(*new_id, *h["id"].as_str().unwrap());
    assert_eq!(
        b.evaluate(
            "function(){return !document.querySelector('[role=document]')}",
            Value::Null
        ),
        Ok(json!(true))
    );
    let text = b
        .data(Request::Read {
            id: new_id.into(),
            max_chars: 1000,
        })
        .unwrap();
    assert!(
        text["message"]["text"]
            .as_str()
            .unwrap()
            .contains("Project Crane")
    );
    for change in [
        "list.firstChild.dataset.convid='new'",
        "list.firstChild.dataset.itemid='new'",
        "list.querySelector('.TtcXM').textContent='Edited'",
        "list.append(list.firstChild.cloneNode(true))",
    ] {
        app(&mut b, &format!("go(folders[0],tabs[0]);{change}"));
        assert_eq!(
            resolve(&mut b, key),
            Err(Failure::StaleReference),
            "{change}"
        );
    }
}

#[test]
#[ignore = "offline Chrome"]
fn cache_only_matches_masked_fields_and_references_bind_the_unmasked_header() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    assert_eq!(cached(&mut b, None)["matched_rows"], 0);
    let page = browse(&mut b, &Value::Null, 10).unwrap();
    assert_eq!(page["coverage"], "rendered_only");
    assert_eq!(page["redacted"], true);
    let key = &page["headers"][2]["reference"];
    assert_eq!(cached(&mut b, Some("883355"))["matched_rows"], 0);
    let masked = cached(&mut b, Some("[redacted]"));
    assert_eq!(masked["matched_rows"], 1);
    assert!(!masked.to_string().contains("883355"));
    assert_eq!(masked["headers"][0]["reference"], *key);
    let again = browse(&mut b, &Value::Null, 10).unwrap();
    assert_eq!(again["headers"][2]["reference"], *key);
    assert_eq!(cached(&mut b, None)["matched_rows"], 4);
    app(
        &mut b,
        "list.children[2].querySelector('.TtcXM').textContent='Untrusted example 998877'",
    );
    assert_eq!(resolve(&mut b, key), Err(Failure::StaleReference));
}

#[test]
#[ignore = "offline Chrome"]
fn cursor_cannot_be_replayed_or_reused_across_operations() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let first = browse(&mut b, &Value::Null, 1).unwrap();
    let cursor = &first["next_cursor"];
    let next = browse(&mut b, cursor, 1).unwrap();
    assert_eq!(browse(&mut b, cursor, 1), Err(Failure::StaleCursor));
    let last = browse(&mut b, &next["next_cursor"], 1).unwrap();
    b.headers("list", 10, None).unwrap();
    assert_eq!(
        browse(&mut b, &last["next_cursor"], 1),
        Err(Failure::StaleCursor)
    );
    let first = browse(&mut b, &Value::Null, 1).unwrap();
    b.evaluate(
        "function(){globalThis.outlookBrowse.created-=120001;return true}",
        Value::Null,
    )
    .unwrap();
    assert_eq!(
        browse(&mut b, &first["next_cursor"], 1),
        Err(Failure::StaleCursor)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn automatic_pages_release_only_live_ids_and_can_restore_an_earlier_row() {
    let mut b = routed::mailbox();
    app(&mut b, VIRTUAL);
    let req = Request::Browse {
        pages: 5,
        limit: 10,
        cursor: None,
    };
    let (page, _) = b.browse_operation(&req, || Ok(())).unwrap();
    assert_eq!(page["pages"], 5);
    assert_eq!(page["returned_rows"], 27);
    assert!(page["headers"][0]["id"].is_null());
    assert!(page["headers"][26]["id"].is_string());
    let fresh = resolve(&mut b, &page["headers"][0]["reference"]).unwrap();
    assert_eq!(fresh["headers"][0]["subject"], "Test 0");
    assert_eq!(
        browse(&mut b, &page["next_cursor"], 10),
        Err(Failure::StaleCursor)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn cancelled_multi_page_calls_do_not_commit_partial_headers() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let count = std::cell::Cell::new(0);
    let req = Request::Browse {
        pages: 4,
        limit: 1,
        cursor: None,
    };
    assert_eq!(
        b.browse_operation(&req, || {
            count.set(count.get() + 1);
            if count.get() > 5 {
                Err(Failure::Cancelled)
            } else {
                Ok(())
            }
        }),
        Err(Failure::Cancelled)
    );
    assert_eq!(cached(&mut b, None)["matched_rows"], 0);
}

#[test]
#[ignore = "offline Chrome"]
fn structured_search_integrates_with_paging_and_a_grouped_read() {
    let mut b = routed::mailbox();
    let req = Request::parse(
        "outlook_search",
        json!({"from":"Jules Fixture","subject":"Design notes",
        "received":"2025-12-31","received_until":"2026-01-03"}),
    )
    .unwrap();
    let found = b.data(req).unwrap();
    assert_eq!(found["returned_rows"], 1);
    let browsed = browse(&mut b, &Value::Null, 10).unwrap();
    let fresh = resolve(&mut b, &browsed["headers"][0]["reference"]).unwrap();
    let choices = b
        .data(Request::Read {
            id: fresh["headers"][0]["id"].as_str().unwrap().into(),
            max_chars: 1000,
        })
        .unwrap();
    assert_eq!(choices["code"], "message_selection_required");
    assert_eq!(choices["headers"].as_array().unwrap().len(), 3);
    assert!(!choices.to_string().contains("Final draft"));
}
