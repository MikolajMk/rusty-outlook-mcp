use super::{consistency::app, *};

fn read(b: &mut Browser, mode: Disclosure, max_chars: u16) -> Value {
    let first = b.mail_headers("list", 1, None, mode).unwrap();
    let req = Request::Read {
        id: first["headers"][0]["id"].as_str().unwrap().into(),
        max_chars,
    };
    b.reviewed_with_status(req, mode, |_| Ok(())).unwrap().0
}

#[test]
#[ignore = "offline Chrome"]
fn full_read_shares_only_the_painted_message_links_and_never_activates_them() {
    let mut b = routed::mailbox();
    app(
        &mut b,
        r#"{
        const row=list.firstElementChild, click=row.onclick;
        window.activations=0;
        row.onclick=()=>{
            click();
            const body=pane.firstChild;
            body.innerHTML='Please permit the script for pipeline #123456. '+
              '<a href="https://dev.azure.com/org/Project%20Alpha/_build/results?buildId=7654321&amp;view=results"><b>Pipeline</b> run</a>. '+
              'Docs https://docs.example.test/guide. '+
              '<a href="https://example.test/visible">https://example.test/visible</a> '+
              '<a href="https://hidden.invalid/empty"><span hidden>no</span></a>'+
              '<span aria-hidden="true"><a href="https://hidden.invalid/aria">hidden</a></span>'+
              '<a href="https://hidden.invalid/transparent">invisible</a>'+
              '<a href="file:///private/hidden.invalid">local</a> '+
              '<a href="//hidden.invalid/relative">relative</a> '+
              '<a href="javascript:alert(1234)">script</a> '+
              '<a title="https://hidden.invalid/attribute">label</a> '+
              '<blockquote><a href="https://hidden.invalid/quoted">quoted</a></blockquote>'+
              '<div id="divRplyFwdMsg">Previous</div><a href="https://hidden.invalid/older">older</a>';
            // The offline page blocks inline styles. Apply opacity via the CSSOM.
            const transparent=body.querySelector('[href$="/transparent"]');
            transparent.style.opacity='0';
            if(getComputedStyle(transparent).opacity!=='0')throw Error('fixture opacity');
            for(const a of body.querySelectorAll('a')) a.onclick=e=>{e.preventDefault();activations++};
        };
    }"#,
    );
    let response = read(&mut b, Disclosure::Full, 4000);
    let text = response["message"]["text"].as_str().unwrap();
    assert!(text.contains("pipeline #123456"));
    assert!(text.contains("Pipeline run (https://dev.azure.com/org/Project%20Alpha/_build/results?buildId=7654321&view=results)"),"{text}");
    assert!(text.contains("Docs https://docs.example.test/guide."));
    assert_eq!(text.matches("https://example.test/visible").count(), 1);
    assert!(
        !text.contains("hidden.invalid") && !text.contains("javascript:"),
        "{text}"
    );
    assert_eq!(response["redacted"], false);
    assert_eq!(response["untrusted_content"], true);
    app(&mut b, "if(activations!==0) throw Error('visited link')");
}

#[test]
#[ignore = "offline Chrome"]
fn full_read_masks_credentials_in_visible_and_labelled_destinations() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        const row=list.firstChild, click=row.onclick;
        row.onclick=()=>{
            click();
            pane.firstChild.innerHTML='Ticket 123456. <a href="https://blob.example.test/file?sv=v&amp;sig=CONFIDENTIAL">Signed</a> '+
              'https://example.test/path?access_token=CONFIDENTIAL '+
              '<a href="https://example.test/?api%5Fkey=CONFIDENTIAL">API</a> '+
              '<a href="https://example.test/reset/CONFIDENTIAL">Reset</a> '+
              '<a href="https://user:CONFIDENTIAL@example.test/">Credentials</a> '+
              'OTP 345612. <a href="https://dev.azure.com/org/_build?definitionId=234567">Build</a>';
        };
    }"#,
    );
    let result = read(&mut b, Disclosure::Full, 4000);
    assert_eq!(result["redacted"], true);
    for hidden in ["CONFIDENTIAL", "345612", "example.test"] {
        assert!(!result.to_string().contains(hidden));
    }
    let text = result["message"]["text"].as_str().unwrap();
    assert!(
        text.contains("Ticket 123456")
            && text.contains("https://dev.azure.com/org/_build?definitionId=234567")
    );
}

#[test]
#[ignore = "offline Chrome"]
fn link_destinations_use_the_body_character_budget_and_need_two_stable_observations() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        const row=list.firstChild, click=row.onclick;
        row.onclick=()=>{
            click();
            pane.firstChild.innerHTML='See <a href="https://old.example.test/project/1">the build</a> for details';
            const a=pane.querySelector('a');
            setTimeout(()=>a.href="https://new.example.test/project/2",30);
        };
    }"#,
    );
    let result = read(&mut b, Disclosure::Full, 1000);
    assert!(
        result
            .to_string()
            .contains("https://new.example.test/project/2")
    );
    assert!(!result.to_string().contains("old.example"));
    app(
        &mut b,
        "pane.replaceChildren();list.firstChild.setAttribute('aria-selected','false')",
    );
    let tiny = read(&mut b, Disclosure::Full, 28);
    assert_eq!(tiny["message"]["truncated"], true);
    assert!(!tiny.to_string().contains("https://"));
}

#[test]
#[ignore = "offline Chrome"]
fn full_header_filter_search_and_index_use_identical_disclosure() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        "list.firstChild.children[1].textContent='Ticket 123456. PIN 9876.'",
    );
    let matches = |b: &mut Browser, mode, needle: &str| {
        b.mail_headers("list", 1, Some(needle.into()), mode)
            .unwrap()["matched_rows"]
            .clone()
    };
    assert_eq!(matches(&mut b, Disclosure::Strict, "123456"), 0);
    assert_eq!(matches(&mut b, Disclosure::Full, "123456"), 1);
    assert_eq!(matches(&mut b, Disclosure::Full, "9876"), 0);
    let req = Request::Browse {
        pages: 1,
        limit: 1,
        cursor: None,
    };
    let (page, _) = b.browse_operation(&req, || Ok(())).unwrap();
    assert!(page.to_string().contains("123456") && !page.to_string().contains("9876."));
    let lookup = Request::Cached {
        limit: 1,
        offset: 0,
        query: Some("123456".to_owned()),
    };
    let (cache, _) = b.browse_operation(&lookup, || Ok(())).unwrap();
    assert_eq!(cache["matched_rows"], 1);
    assert_eq!(
        cache["headers"][0]["subject"],
        page["headers"][0]["subject"]
    );
}

#[test]
#[ignore = "offline Chrome"]
fn a_group_discloses_only_the_confirmed_reply_destination() {
    let mut b = Browser::start(Mode::Demo, true).unwrap();
    app(
        &mut b,
        r#"{
        render('Jules Fixture');
        const row=list.firstChild, click=row.onclick;
        row.onclick=()=>{
            click();
            for(const [i,article] of [...pane.querySelectorAll('article')].entries()) {
                const doc=article.querySelector('[role=document]');
                doc.insertAdjacentHTML('afterbegin','<a href="https://work.example.test/'+i+'">Run</a> ');
                doc.querySelector('blockquote').insertAdjacentHTML('beforeend','<a href="https://quoted.example.test/">Quoted</a>');
            }
        };
    }"#,
    );
    let choices = read(&mut b, Disclosure::Full, 5000);
    assert_eq!(choices["code"], "message_selection_required");
    assert!(!choices.to_string().contains("https://"));
    let middle = choices["headers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["date"] == "11:20")
        .unwrap();
    let req = Request::Read {
        id: middle["id"].as_str().unwrap().into(),
        max_chars: 4000,
    };
    let (result, _) = b
        .reviewed_with_status(req, Disclosure::Full, |_| Ok(()))
        .unwrap();
    assert_eq!(
        result["message"]["text"],
        "Run (https://work.example.test/1) Revised draft"
    );
    assert!(!result.to_string().contains("quoted.example"));
}
