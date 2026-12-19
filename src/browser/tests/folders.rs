use super::*;

fn list(b: &mut Browser, offset: u16) -> Value {
    b.folder_operation(&Request::Folders { offset }, || Ok(()))
        .unwrap()
        .0
}

fn folder(id: &Value) -> Request {
    Request::Folder {
        id: id.as_str().unwrap().to_owned(),
    }
}

#[test]
#[ignore = "offline Chrome"]
fn rules_deliver_outside_both_inbox_tabs_and_paths_disambiguate_duplicate_names() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for target in [Destination::Inbox, Destination::Focused, Destination::Other] {
        b.change_view(target, || Ok(())).unwrap();
        assert_eq!(
            b.headers("list", 10, Some("pipeline".into())).unwrap()["matched_rows"],
            0
        );
    }
    let page = list(&mut b, 0);
    assert_eq!(page["rendered_folders"], 4);
    assert!(!page.to_string().contains("private-"));
    assert_eq!(
        page["folders"][1]["path"],
        json!(["Project North", "Alerts"])
    );
    assert_eq!(
        page["folders"][3]["path"],
        json!(["Project South", "Alerts"])
    );
    let north = folder(&page["folders"][1]["folder_id"]);
    let south = folder(&page["folders"][3]["folder_id"]);
    assert_eq!(
        b.chat_preview(&south).unwrap()["path"],
        json!(["Project South", "Alerts"])
    );
    let (_, status) = b.folder_operation(&south, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Custom);
    assert!(!json!(status).to_string().contains("South"));
    assert_eq!(b.chat_preview(&north), Err(Failure::StaleFolder));
    let result = b.headers("list", 10, None).unwrap();
    assert_eq!(result["returned_rows"], 1);
    assert_eq!(result["headers"][0]["subject"], "Southern pipeline");
    let id = result["headers"][0]["id"].as_str().unwrap();
    let page = list(&mut b, 0);
    let north = folder(&page["folders"][1]["folder_id"]);
    b.folder_operation(&north, || Ok(())).unwrap();
    assert!(matches!(b.describe(id), Err(Failure::StaleId)));
    assert_eq!(
        b.headers("list", 10, None).unwrap()["headers"][0]["subject"],
        "Northern pipeline"
    );
    b.change_view(Destination::Inbox, || Ok(())).unwrap();
    let search = b.headers("search", 10, Some("pipeline".into())).unwrap();
    assert_eq!(search["returned_rows"], 2);
    assert_eq!(search["view"]["search_active"], true);
}

#[test]
#[ignore = "offline Chrome"]
fn large_trees_page_safely_and_expired_or_renamed_destinations_cannot_be_clicked() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(
        r#"function(){
        const tree=document.querySelector('[role=tree]');
        for (let i=0;i<105;i++) {
          const item=document.createElement('div');
          item.setAttribute('role','treeitem');
          item.setAttribute('aria-selected','false');
          item.setAttribute('aria-level','1');
          item.dataset.folderid='opaque-'+i;
          item.textContent=i===0 ? 'Archive 2025' : 'Folder '+i;
          if (i===1) item.setAttribute('aria-expanded','false');
          if (i===2) item.hidden=true;
          item.onclick=()=>document.body.dataset.clicked='yes';
          tree.append(item);
        }
        return true;
    }"#,
        Value::Null,
    )
    .unwrap();
    let first = list(&mut b, 0);
    assert_eq!(first["rendered_folders"], 108);
    assert_eq!(first["folders"].as_array().unwrap().len(), 40);
    assert_eq!(first["collapsed"], 1);
    assert_eq!(first["folders"][4]["path"], json!(["Archive 2025"]));
    assert_eq!(first["next_offset"], 40);
    assert!(!first.to_string().contains("opaque-"));
    let old = folder(&first["folders"][0]["folder_id"]);
    assert_eq!(list(&mut b, 40)["next_offset"], 80);
    assert_eq!(b.chat_preview(&old), Err(Failure::StaleFolder));
    let last = list(&mut b, 80);
    assert_eq!(last["next_offset"], Value::Null);
    assert_eq!(last["folders"][27]["path"], json!(["Folder 104"]));
    let request = folder(&last["folders"][27]["folder_id"]);
    b.evaluate("function(){document.querySelector('[data-folderid=opaque-104]').textContent='New destination';return true;}",Value::Null).unwrap();
    assert_eq!(b.chat_preview(&request), Err(Failure::StaleFolder));
    let fresh = folder(&list(&mut b, 80)["folders"][27]["folder_id"]);
    b.evaluate("function(){for(const h of globalThis.outlookFolders.values()) h.created-=121000;return true;}",Value::Null).unwrap();
    assert_eq!(
        b.folder_operation(&fresh, || Ok(())),
        Err(Failure::StaleFolder)
    );
    assert_eq!(
        b.evaluate(
            "function(){return !!document.body.dataset.clicked;}",
            Value::Null
        )
        .unwrap(),
        false
    );
}

#[test]
#[ignore = "offline Chrome"]
fn folder_controls_inside_mail_links_and_ambiguous_destinations_are_not_actionable() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    b.evaluate(r#"function(){
        const tree=document.querySelector('[role=tree]');
        tree.insertAdjacentHTML('beforeend','<a role="treeitem" data-folderid="third" href="https://invalid.example/" aria-selected="false">Forbidden</a>');
        tree.insertAdjacentHTML('beforeend','<div role="treeitem" data-folderid="code" aria-selected="false">Code 554433</div>');
        tree.insertAdjacentHTML('beforeend','<div role="treeitem" data-folderid="copy" aria-selected="false">Project North</div>');
        const pane=document.querySelector('main');
        pane.id='ReadingPaneContainerId';
        pane.innerHTML='<div role="tree"><div role="treeitem">Inbox</div><div role="treeitem" aria-selected="false" data-folderid="fake">Spoof</div></div>';
        return true;
    }"#,Value::Null).unwrap();
    let page = list(&mut b, 0);
    for forbidden in ["554433", "Forbidden", "Spoof", "invalid.example"] {
        assert!(!page.to_string().contains(forbidden));
    }
    assert_eq!(page["folders"][0]["folder_id"], Value::Null);
    assert!(
        page["folders"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| f["folder_id"].is_null())
            .count()
            >= 3
    );
    assert_eq!(page["filtered"], true);
}
