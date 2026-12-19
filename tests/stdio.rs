use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
#[ignore = "opens the Microsoft sign-in page in a temporary Chrome window"]
fn sign_in_window() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_outlook-mcp"))
        .arg("stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut rpc = |id: u32, method: &str, params: Value| -> Value {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        assert!(reply.get("error").is_none());
        reply["result"].clone()
    };
    let init = rpc(
        1,
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
    );
    assert_eq!(init["protocolVersion"], "2025-11-25");
    let list = rpc(2, "tools/list", json!({}));
    assert_eq!(list["tools"].as_array().unwrap().len(), 3);
    let mut call = |id, name: &str| {
        rpc(id, "tools/call", json!({"name":name,"arguments":{}}))["structuredContent"]["state"]
            .clone()
    };
    assert_eq!(call(3, "outlook_status"), "closed");
    let mut state = call(4, "outlook_open");
    for id in 5..35 {
        if state == "sign_in" || state == "mail_list" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        state = call(id, "outlook_status");
    }
    assert_eq!(call(35, "outlook_close"), "closed");
    assert_eq!(call(36, "outlook_status"), "closed");
    drop(input);
    assert!(child.wait().unwrap().success());
    assert!(state == "sign_in" || state == "mail_list");
}
