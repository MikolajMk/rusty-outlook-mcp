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
    let (_, status) = b.folder_operation(&south, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Custom);
    assert!(!json!(status).to_string().contains("South"));
    assert_eq!(
        b.folder_operation(&north, || Ok(())),
        Err(Failure::StaleFolder)
    );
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
    assert_eq!(
        b.folder_operation(&old, || Ok(())),
        Err(Failure::StaleFolder)
    );
    let last = list(&mut b, 80);
    assert_eq!(last["next_offset"], Value::Null);
    assert_eq!(last["folders"][27]["path"], json!(["Folder 104"]));
    let request = folder(&last["folders"][27]["folder_id"]);
    b.evaluate("function(){document.querySelector('[data-folderid=opaque-104]').textContent='New destination';return true;}",Value::Null).unwrap();
    assert_eq!(
        b.folder_operation(&request, || Ok(())),
        Err(Failure::StaleFolder)
    );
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

#[test]
#[ignore = "offline Chrome"]
fn incomplete_ancestry_never_reuses_a_sibling_or_promotes_a_child() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    for change in [
        "p.hidden=true",
        "p.removeAttribute('data-folderid')",
        "p.setAttribute('aria-expanded','false')",
        "p.setAttribute('aria-disabled','true')",
        "p.setAttribute('aria-level','0')",
        "c.setAttribute('aria-level','3')",
        "p.dataset.folderId='conflicting-key'",
    ] {
        consistency::app(
            &mut b,
            &format!(
                r#"{{
            const p=folders[5],c=folders[6];
            p.hidden=false; p.dataset.folderid='south'; delete p.dataset.folderId;
            p.setAttribute('aria-expanded','true'); p.removeAttribute('aria-disabled');
            p.setAttribute('aria-level','1'); c.setAttribute('aria-level','2');
            c.textContent='Unique southern leaf'; {change};
        }}"#
            ),
        );
        let page = list(&mut b, 0);
        assert!(
            !page.to_string().contains("Unique southern leaf"),
            "{change}"
        );
        assert_eq!(
            page["folders"][1]["path"],
            json!(["Project North", "Alerts"])
        );
        assert!(page["unavailable"].as_u64().unwrap() >= 1);
    }
}

#[test]
#[ignore = "offline Chrome"]
fn replacing_a_parent_or_renaming_during_navigation_invalidates_the_destination() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    let req = folder(&list(&mut b, 0)["folders"][3]["folder_id"]);
    consistency::app(&mut b, "folders[5].dataset.folderid='replacement'");
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::StaleFolder)
    );
    let req = folder(&list(&mut b, 0)["folders"][3]["folder_id"]);
    consistency::app(
        &mut b,
        "folders[6].addEventListener('click',()=>folders[5].textContent='Renamed')",
    );
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::FolderUnconfirmed(FolderIssue::Path))
    );
}

#[test]
#[ignore = "offline Chrome"]
fn equivalent_paths_and_duplicate_private_keys_have_no_handles() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        "folders[3].textContent='[Rule]'; folders[5].textContent='［Rule］'",
    );
    let p = list(&mut b, 0);
    assert!(
        p["folders"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["folder_id"].is_null())
    );
    consistency::app(
        &mut b,
        "folders[3].textContent='Different'; folders[3].dataset.folderid=folders[5].dataset.folderid",
    );
    let p = list(&mut b, 0);
    assert!(
        p["folders"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["folder_id"].is_null())
    );
}

#[test]
#[ignore = "offline Chrome"]
fn nested_inbox_uses_its_own_name_and_preserves_every_parent() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        r#"{
        const inbox=folders[0];
        inbox.dataset.folderid='stable-inbox';
        inbox.innerHTML='Inbox<span data-testid="unread-count">18</span>';
        folders[1].hidden=folders[2].hidden=true;
        const group=document.createElement('div');group.setAttribute('role','group');
        for (const i of [3,4]) folders[i].removeAttribute('aria-level');
        group.append(folders[3]);folders[3].append(folders[4]);inbox.append(group);
    }"#,
    );
    assert_eq!(b.status().unwrap().view.unwrap().folder, Folder::Inbox);
    let p = list(&mut b, 0);
    assert_eq!(
        p["folders"][1]["path"],
        json!(["Inbox", "Project North", "Alerts"])
    );
    assert!(p["folders"][1]["folder_id"].is_string());
    assert_eq!(p["unavailable"], 0);
}

#[test]
#[ignore = "offline Chrome"]
fn mailbox_sections_do_not_hide_rule_folders_or_leak_account_labels() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        r#"{
        const tree=document.querySelector('[role=tree]');
        tree.replaceChildren();
        for(let i=0;i<4;i++){
            const root=document.createElement('div');
            root.setAttribute('role','treeitem'); root.setAttribute('aria-level','1');
            root.setAttribute('aria-expanded','true'); root.textContent='Private heading '+i;
            if(!i) root.setAttribute('aria-selected','false');
            tree.append(root);
            for(let j=0;j<[9,8,7,6][i];j++){
                const row=document.createElement('div');
                row.setAttribute('role','treeitem');row.setAttribute('aria-level','2');
                row.setAttribute('aria-selected',String(!i && !j));
                if(j===4) row.setAttribute('aria-expanded','false');
                row.dataset.folderid='opaque-'+i+'-'+j;
                row.textContent=(!i && j===0)?'Inbox':(!i && j===1)?'Archive':j===2?'Shared':'Alerts '+i+' '+j;
                if(!i && !j)row.setAttribute('aria-label','Inbox, 15 items remaining');
                tree.append(row);
            }
        }
    }"#,
    );
    let p = list(&mut b, 0);
    assert_eq!(p["rendered_folders"], 28);
    assert_eq!(p["unavailable"], 0);
    assert_eq!(p["structure"]["groups"], 4);
    assert_eq!(p["structure"]["visible"], 34);
    assert_eq!(p["structure"]["keyed"], 30);
    assert_eq!(p["collapsed"], 4);
    assert!(!p.to_string().contains("Private heading"));
    assert!(!p.to_string().contains("opaque-"));
    let entries = p["folders"].as_array().unwrap();
    assert_eq!(
        entries.iter().filter(|f| f["folder_id"].is_null()).count(),
        4
    );
    assert!(
        entries
            .iter()
            .all(|f| f["path"].as_array().unwrap().len() == 1)
    );
    let req = folder(&entries[1]["folder_id"]);
    consistency::app(
        &mut b,
        "document.querySelector('[role=treeitem]').textContent='Different account'",
    );
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::StaleFolder)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn unkeyed_rule_destinations_remain_bound_to_the_original_account_and_nodes() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        r#"{
        const tree=document.querySelector('[role=tree]');
        tree.insertAdjacentHTML('afterbegin','<div role="treeitem" aria-expanded="true" aria-level="1">Private account</div>');
        for(const row of folders) {
            row.setAttribute('aria-level',Number(row.getAttribute('aria-level')||1)+1);
            row.removeAttribute('data-folderid');
        }
    }"#,
    );
    let p = list(&mut b, 0);
    assert_eq!(p["structure"]["node_bound"], 4);
    assert_eq!(p["folders"][3]["path"], json!(["Project South", "Alerts"]));
    let req = folder(&p["folders"][3]["folder_id"]);
    let (_, status) = b.folder_operation(&req, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Custom);
    assert_eq!(
        b.headers("list", 1, None).unwrap()["headers"][0]["subject"],
        "Southern pipeline"
    );
    let req = folder(&list(&mut b, 0)["folders"][1]["folder_id"]);
    consistency::app(&mut b, "folders[4].replaceWith(folders[4].cloneNode(true))");
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::StaleFolder)
    );
    let req = folder(&list(&mut b, 0)["folders"][3]["folder_id"]);
    consistency::app(
        &mut b,
        "document.querySelector('[role=treeitem]').setAttribute('aria-expanded','false')",
    );
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::StaleFolder)
    );
    assert_eq!(list(&mut b, 0)["rendered_folders"], 0);
}

#[test]
#[ignore = "offline Chrome"]
fn only_the_selected_rows_separate_accessibility_suffix_is_decoration() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        r#"{
        go(folders[0],tabs[0]);
        folders[0].insertAdjacentHTML('beforeend','<span>selected</span>');
        folders[3].innerHTML='<span>Project North</span><span>selected</span>';
        folders[5].textContent='selected';
    }"#,
    );
    let st = b.status().unwrap();
    assert!(st.view.unwrap().matches(Destination::Focused));
    let p = list(&mut b, 0);
    assert_eq!(p["folders"][0]["path"], json!(["Project Northselected"]));
    assert_eq!(p["folders"][2]["path"], json!(["selected"]));
    for label in ["Inboxselected", "Inbox selected", "Inbox, selected later"] {
        consistency::app(&mut b, &format!("folders[0].textContent='{label}'"));
        assert_ne!(b.status().unwrap().view.unwrap().folder, Folder::Inbox);
    }
    consistency::app(
        &mut b,
        r#"{
        folders[0].innerHTML='<span>Inbox</span><span>27</span><span>selected</span>';
    }"#,
    );
    assert!(
        b.status()
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Focused)
    );
    consistency::app(
        &mut b,
        r#"{
        folders[0].innerHTML='<span>Odebrane</span><span>wybrano</span>';
        folders[0].setAttribute('aria-label','Odebranewybrano');
    }"#,
    );
    assert!(
        b.status()
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Focused)
    );
    consistency::app(&mut b, "folders[0].setAttribute('aria-label','Archive')");
    assert!(
        !b.status()
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Inbox)
    );
}

#[test]
#[ignore = "offline Chrome"]
fn changing_the_marked_row_keeps_keyless_custom_paths_and_builtins_distinct() {
    let mut b = routed::mailbox();
    consistency::app(
        &mut b,
        r#"{
        const tree=document.querySelector('[role=tree]');
        tree.insertAdjacentHTML('afterbegin','<div role="treeitem" aria-expanded="true" aria-level="1">Private account</div>');
        for(const row of folders) {
            row.setAttribute('aria-level',Number(row.getAttribute('aria-level')||1)+1);
            row.removeAttribute('data-folderid');
        }
        const mark=(index,path)=>{
            document.querySelector('.selected-hint')?.remove();
            folders[index].insertAdjacentHTML('beforeend','<span class="selected-hint">selected</span>');
            history.replaceState(null,'',path);
        };
        mark(0,'/mail/');
        folders[6].addEventListener('click',()=>mark(6,'/mail/0/private-destination/'));
        folders[1].addEventListener('click',()=>mark(1,'/mail/0/sentitems/'));
        folders[2].addEventListener('click',()=>mark(2,'/mail/0/archive/'));
    }"#,
    );
    assert!(
        b.status()
            .unwrap()
            .view
            .unwrap()
            .matches(Destination::Inbox)
    );
    let folders = list(&mut b, 0);
    assert_eq!(folders["rendered_folders"], 4);
    let req = folder(&folders["folders"][3]["folder_id"]);
    let (_, status) = b.folder_operation(&req, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Custom);
    let selected = list(&mut b, 0);
    assert_eq!(selected["folders"][3]["selected"], true);
    assert_eq!(
        selected["folders"][3]["path"],
        folders["folders"][3]["path"]
    );
    assert_eq!(
        b.headers("list", 1, None).unwrap()["headers"][0]["subject"],
        "Southern pipeline"
    );
    for (index, target) in [(1, Destination::Sent), (2, Destination::Archive)] {
        consistency::app(&mut b, &format!("folders[{index}].click()"));
        assert!(b.status().unwrap().view.unwrap().matches(target));
        assert_eq!(list(&mut b, 0)["rendered_folders"], 4);
    }
}

#[test]
#[ignore = "offline Chrome"]
fn a_verified_folder_with_no_rows_is_not_proof_of_an_empty_list() {
    let mut b = routed::mailbox();
    consistency::app(
        &mut b,
        r#"{
        folders[3].addEventListener('click',()=>{
            history.replaceState(null,'','/mail/0/private-destination/');
            list.innerHTML='<div>Loading</div>';
        });
    }"#,
    );
    let req = folder(&list(&mut b, 0)["folders"][0]["folder_id"]);
    let (page, status) = b.folder_operation(&req, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Custom);
    assert_eq!(page["list_pending"], true);
    assert!(!page.to_string().contains("private-destination"));
    assert_eq!(b.headers("list", 1, None), Err(Failure::MailNotReady));
    for label in [
        "There are no messages in this folder.",
        "Nothing in this folder",
        "Brak wiadomości w tym folderze",
    ] {
        consistency::app(&mut b, &format!("list.innerHTML='<div>{label}</div>'"));
        assert!(!b.status().unwrap().list_pending);
        assert_eq!(b.headers("list", 1, None).unwrap()["returned_rows"], 0);
    }
    consistency::app(
        &mut b,
        "list.innerHTML='<div data-testid=preview>No messages</div>'",
    );
    assert_eq!(b.headers("list", 1, None), Err(Failure::MailNotReady));
}

const CLOSED_BRANCH: &str = r#"{
    const parent=folders[3];
    parent.setAttribute('aria-expanded','false');
    folders[4].hidden=true;
    const button=document.createElement('button');
    button.setAttribute('aria-label','Expand folder');
    button.textContent='›';
    parent.prepend(button);
    window.expansions=0;
    button.onclick=e=>{
        e.stopPropagation();
        expansions++;
        parent.setAttribute('aria-expanded','true');
        parent.setAttribute('aria-busy','true');
        setTimeout(()=>{
            folders[4].hidden=false;
            parent.removeAttribute('aria-busy');
        },100);
    };
}"#;

#[test]
#[ignore = "offline Chrome"]
fn expands_a_single_verified_branch_without_navigating_and_refreshes_folder_ids() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(&mut b, CLOSED_BRANCH);
    let initial = list(&mut b, 0);
    assert_eq!(initial["rendered_folders"], 3);
    let parent = &initial["folders"][0];
    assert_eq!(parent["path"], json!(["Project North"]));
    let req = Request::Expand {
        id: parent["expand_id"].as_str().unwrap().into(),
        offset: 0,
    };
    let (page, status) = b.folder_operation(&req, || Ok(())).unwrap();
    assert_eq!(status.view.unwrap().folder, Folder::Inbox);
    assert_eq!(page["rendered_folders"], 4);
    assert_eq!(
        page["folders"][1]["path"],
        json!(["Project North", "Alerts"])
    );
    assert_eq!(
        page["folders"][3]["path"],
        json!(["Project South", "Alerts"])
    );
    assert_eq!(
        b.folder_operation(&req, || Ok(())),
        Err(Failure::StaleFolder)
    );
    let req = folder(&page["folders"][1]["folder_id"]);
    b.folder_operation(&req, || Ok(())).unwrap();
    assert_eq!(
        b.headers("list", 1, None).unwrap()["headers"][0]["subject"],
        "Northern pipeline"
    );
}

#[test]
#[ignore = "offline Chrome"]
fn expansion_rejects_replaced_conflicting_disabled_and_masked_controls() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(&mut b, CLOSED_BRANCH);
    let initial = list(&mut b, 0);
    let id = initial["folders"][0]["expand_id"]
        .as_str()
        .unwrap()
        .to_owned();
    consistency::app(
        &mut b,
        "{const btn=folders[3].firstChild;btn.replaceWith(btn.cloneNode(true))}",
    );
    assert_eq!(
        b.folder_operation(&Request::Expand { id, offset: 0 }, || Ok(())),
        Err(Failure::StaleFolder)
    );
    for action in [
        "p.append(btn.cloneNode(true))",
        "p.lastChild.remove();btn.disabled=true",
        "btn.disabled=false;btn.setAttribute('aria-label','Delete folder')",
        "btn.setAttribute('aria-label','Rozwiń');p.append(' Code 123456')",
    ] {
        consistency::app(
            &mut b,
            &format!("{{const p=folders[3],btn=p.firstChild;{action}}}"),
        );
        let page = list(&mut b, 0);
        assert!(page["folders"][0].get("expand_id").is_none(), "{action}");
        assert!(!page.to_string().contains("123456"));
    }
    consistency::app(&mut b, "if(expansions)throw Error('unexpected click')");
}

#[test]
#[ignore = "offline Chrome"]
fn inbox_can_expose_an_expand_only_handle_and_a_view_change_is_never_success() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    consistency::app(
        &mut b,
        r#"{
       const p=folders[0];
       p.setAttribute('aria-expanded','false');
       p.insertAdjacentHTML('afterbegin','<button aria-label="Expand">›</button>');
       p.firstChild.onclick=e=>{e.stopPropagation();p.setAttribute('aria-expanded','true');go(folders[1]);};
    }"#,
    );
    let page = list(&mut b, 0);
    let first = &page["folders"][0];
    assert_eq!(first["path"], json!(["Inbox"]));
    assert!(first["folder_id"].is_null());
    let id = first["expand_id"].as_str().unwrap().to_string();
    assert_eq!(
        b.folder_operation(&Request::Folder { id: id.clone() }, || Ok(())),
        Err(Failure::StaleFolder)
    );
    assert_eq!(
        b.folder_operation(&Request::Expand { id, offset: 0 }, || Ok(())),
        Err(Failure::ExpansionUnconfirmed)
    );
}
