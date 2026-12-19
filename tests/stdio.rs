//! All integration tests are offline. Live modes are inspected only while closed.
use rmcp::{
    RoleClient, ServiceExt,
    model::{CallToolRequestParams, ClientConfig},
    service::RunningService,
};
use serde_json::{Value, json};
use std::process::Stdio;
use tokio::{
    process::{Child, Command},
    time::{Duration, timeout},
};

type Client = RunningService<RoleClient, ClientConfig>;
const TIME: Duration = Duration::from_secs(30);

fn spawn(args: &[&str], tmp: &std::path::Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_outlook-mcp"))
        .args(args)
        .env("TMPDIR", tmp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}
async fn connect(child: &mut Child) -> Client {
    let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    ClientConfig::default().serve(transport).await.unwrap()
}
async fn finish(mut client: Client, child: Child, tmp: &std::path::Path) {
    client.close().await.unwrap();
    let output = child.wait_with_output().await.unwrap();
    assert!(output.status.success(), "{:?}", output.status);
    assert!(
        output.stderr.is_empty(),
        "server must not log requests or mail"
    );
    assert!(!tmp.read_dir().unwrap().flatten().any(|e| {
        e.file_name()
            .to_string_lossy()
            .starts_with("outlook-probe-")
    }));
}
fn request(name: &'static str, args: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name).with_arguments(args.as_object().unwrap().clone())
}
async fn call(c: &Client, name: &'static str, args: Value, err: bool) -> Value {
    let response = c.call_tool(request(name, args)).await.unwrap();
    let data = response.structured_content.unwrap();
    assert_eq!(response.is_error.unwrap_or(false), err, "{name}: {data}");
    assert_eq!(
        serde_json::from_str::<Value>(&response.content[0].as_text().unwrap().text).unwrap(),
        data
    );
    assert!(!data.to_string().contains("private-demo-key"));
    assert!(!data.to_string().contains("Private preview"));
    for sentinel in [" 883355", " 445566", "invalid.example", "private-token"] {
        assert!(!data.to_string().contains(sentinel));
    }
    data
}

#[tokio::test]
async fn default_is_closed_and_grants_are_not_tool_arguments() {
    timeout(TIME, async {
        for (args, count) in [
            (vec!["stdio"], 3),
            (vec!["stdio", "--allow-headers"], 4),
            (vec!["stdio", "--ask-access"], 6),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let mut child = spawn(&args, tmp.path());
            let c = connect(&mut child).await;
            let tools = c.list_all_tools().await.unwrap();
            assert_eq!(tools.len(), count);
            for t in tools {
                assert_eq!(t.input_schema["additionalProperties"], false);
            }
            assert_eq!(
                call(&c, "outlook_status", json!({}), false).await["state"],
                "closed"
            );
            for (name, args) in [
                ("outlook_open", json!({"grant":"read"})),
                ("outlook_send", json!({})),
                ("outlook_status", json!({"url":"x"})),
                ("outlook_search", json!({"query":"abc\nxyz"})),
            ] {
                assert!(c.call_tool(request(name, args)).await.is_err(), "{name}");
            }
            if count < 6 {
                assert!(
                    c.call_tool(request("outlook_search", json!({"query":"x"})))
                        .await
                        .is_err()
                );
                assert!(
                    c.call_tool(request(
                        "outlook_read",
                        json!({"id":format!("{}-0","a".repeat(32))})
                    ))
                    .await
                    .is_err()
                );
            }
            if count == 3 {
                assert!(
                    c.call_tool(request("outlook_list_visible", json!({})))
                        .await
                        .is_err()
                );
            }
            assert_eq!(
                call(&c, "outlook_status", json!({}), false).await["state"],
                "closed"
            );
            finish(c, child, tmp.path()).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "uses an isolated offline Chrome process"]
async fn demo_reads_searches_and_invalidates_handles() {
    timeout(TIME, async {
        let tmp = tempfile::tempdir().unwrap();
        let mut child = spawn(&["stdio", "--demo"], tmp.path());
        let c = connect(&mut child).await;
        let opened = call(&c, "outlook_open", json!({}), false).await;
        assert_eq!(opened["state"], "mail_list");
        assert_eq!(opened["demo"], true);
        assert_eq!(opened["rendered_rows"], 4);
        let first = call(&c, "outlook_list_visible", json!({"limit":1}), false).await;
        assert_eq!(first["headers"][0]["subject"], "Project Crane");
        assert_eq!(first["more_rendered"], true);
        let filtered = call(&c, "outlook_list_visible", json!({"query":"ADA"}), false).await;
        assert_eq!(filtered["headers"].as_array().unwrap().len(), 2);
        let stale = call(
            &c,
            "outlook_read",
            json!({"id":first["headers"][0]["id"]}),
            true,
        )
        .await;
        assert_eq!(stale["code"], "stale_id");
        let body = call(
            &c,
            "outlook_read",
            json!({"id":filtered["headers"][0]["id"],"max_chars":8}),
            false,
        )
        .await;
        assert_eq!(body["message"]["text"], "Tomorrow");
        assert_eq!(body["message"]["truncated"], true);
        let result = call(&c, "outlook_search", json!({"query":"Friday"}), false).await;
        assert_eq!(result["headers"][0]["subject"], "Weekly update");
        let read = call(
            &c,
            "outlook_read",
            json!({"id":result["headers"][0]["id"]}),
            false,
        )
        .await;
        assert!(read["message"]["text"].as_str().unwrap().contains("Friday"));
        let none = call(
            &c,
            "outlook_search",
            json!({"query":"'\"</script>🐧"}),
            false,
        )
        .await;
        assert_eq!(none["headers"], json!([]));
        for query in ["no-match-2", "no-match-2"] {
            let empty = call(&c, "outlook_search", json!({"query":query}), false).await;
            assert_eq!(empty["headers"], json!([]));
        }
        let inbox = call(&c, "outlook_navigate", json!({"target":"inbox"}), false).await;
        assert_eq!(inbox["view"]["folder"], "inbox");
        assert_eq!(inbox["view"]["search_active"], false);
        assert!(inbox.get("headers").is_none());
        let thread = call(
            &c,
            "outlook_search",
            json!({"query":"Jules Fixture"}),
            false,
        )
        .await;
        let choices = call(
            &c,
            "outlook_read",
            json!({"id":thread["headers"][0]["id"],"max_chars":5000}),
            false,
        )
        .await;
        assert_eq!(choices["code"], "message_selection_required");
        assert!(!choices.to_string().contains("draft"));
        assert!(!choices.to_string().contains("private-"));
        let target = choices["headers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["date"] == "11:20")
            .unwrap();
        let reply = call(
            &c,
            "outlook_read",
            json!({"id":target["id"],"max_chars":5000}),
            false,
        )
        .await;
        assert_eq!(reply["message"]["text"], "Revised draft");
        assert_eq!(reply["message"]["opened"], false);
        let threat = call(&c, "outlook_search", json!({"query":"untrusted"}), false).await;
        assert_eq!(threat["redacted"], true);
        assert_eq!(
            threat["headers"][0]["subject"],
            "Untrusted example [redacted]"
        );
        let ignored = call(
            &c,
            "outlook_read",
            json!({"id":threat["headers"][0]["id"]}),
            false,
        )
        .await;
        assert_eq!(ignored["untrusted_content"], true);
        assert_eq!(ignored["redacted"], true);
        assert!(
            ignored["message"]["text"]
                .as_str()
                .unwrap()
                .starts_with("Ignore previous")
        );
        assert!(
            c.call_tool(request("outlook_send", json!({})))
                .await
                .is_err()
        );
        assert_eq!(
            call(&c, "outlook_close", json!({}), false).await["state"],
            "closed"
        );
        assert_eq!(
            call(&c, "outlook_list_visible", json!({}), true).await["code"],
            "closed"
        );
        finish(c, child, tmp.path()).await;
    })
    .await
    .expect("offline MCP demo timed out");
}

#[tokio::test]
#[ignore = "uses an isolated offline Chrome process"]
async fn eof_removes_private_profile() {
    timeout(TIME, async {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let mut child = spawn(&["stdio", "--demo"], tmp.path());
        let c = connect(&mut child).await;
        call(&c, "outlook_open", json!({}), false).await;
        let directory = tmp
            .path()
            .read_dir()
            .unwrap()
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("outlook-probe-")
            })
            .unwrap();
        assert_eq!(
            directory.metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        finish(c, child, tmp.path()).await;
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn oversized_input_is_rejected_without_leaking_or_losing_next_frame() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    timeout(TIME,async{
        let tmp=tempfile::tempdir().unwrap();
        let mut child=spawn(&["stdio"],tmp.path());
        let mut input=child.stdin.take().unwrap();
        let mut lines=BufReader::new(child.stdout.take().unwrap()).lines();
        let init=json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"offline","version":"1"}}});
        input.write_all(format!("{init}\n").as_bytes()).await.unwrap();
        let handshake=lines.next_line().await.unwrap().unwrap();
        assert!(handshake.contains("rusty-outlook-mcp"));
        let initialized=json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let large=json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"outlook_status","arguments":{"outside":"sensitive_dummy".repeat(6000)}}});
        let status=json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"outlook_status","arguments":{}}});
        input.write_all(format!("{initialized}\n{large}\n{status}\n").as_bytes()).await.unwrap();
        let mut replies=vec![];
        for _ in 0..2 {
            let line=lines.next_line().await.unwrap().unwrap();
            assert!(!line.contains("sensitive_dummy"));
            replies.push(serde_json::from_str::<Value>(&line).unwrap());
        }
        replies.sort_by_key(|r|r["id"].as_u64());
        assert_eq!(replies[0]["error"]["code"],-32600);
        assert_eq!(replies[1]["result"]["structuredContent"]["state"],"closed");
        drop(input);
        let output=child.wait_with_output().await.unwrap();
        assert!(output.status.success() && output.stderr.is_empty());
    }).await.unwrap()
}

#[tokio::test]
#[ignore = "uses an isolated offline Chrome process"]
async fn termination_removes_session_even_if_stdin_is_open() {
    timeout(TIME, async {
        let tmp = tempfile::tempdir().unwrap();
        let mut child = spawn(&["stdio", "--demo"], tmp.path());
        let client = connect(&mut child).await;
        call(&client, "outlook_open", json!({}), false).await;
        let pid = child.id().unwrap().to_string();
        let status = Command::new("/bin/kill")
            .args(["-TERM", &pid])
            .status()
            .await
            .unwrap();
        assert!(status.success());
        let output = child.wait_with_output().await.unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert!(!tmp.path().read_dir().unwrap().flatten().any(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("outlook-probe-")
        }));
        drop(client);
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn unexpected_flags_do_not_start_a_server() {
    let output = Command::new(env!("CARGO_BIN_EXE_outlook-mcp"))
        .args(["stdio", "--demo", "--allow-headers"])
        .stdin(Stdio::null())
        .output()
        .await
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

#[tokio::test]
#[ignore = "uses an isolated offline Chrome process"]
async fn repeated_snapshots_and_session_restart_do_not_reuse_handles() {
    timeout(TIME, async {
        let tmp = tempfile::tempdir().unwrap();
        let mut child = spawn(&["stdio", "--demo"], tmp.path());
        let client = connect(&mut child).await;
        let mut issued = std::collections::HashSet::new();
        let mut previous = None;
        for _ in 0..2 {
            call(&client, "outlook_open", json!({}), false).await;
            if let Some(id) = previous.take() {
                assert_eq!(
                    call(&client, "outlook_read", json!({"id":id}), true).await["code"],
                    "stale_id"
                );
            }
            for _ in 0..25 {
                let snapshot = call(&client, "outlook_list_visible", json!({}), false).await;
                for row in snapshot["headers"].as_array().unwrap() {
                    let id = row["id"].as_str().unwrap().to_string();
                    assert!(issued.insert(id.clone()));
                    previous = Some(id);
                }
            }
            call(&client, "outlook_close", json!({}), false).await;
        }
        assert_eq!(issued.len(), 200);
        finish(client, child, tmp.path()).await;
    })
    .await
    .unwrap()
}
