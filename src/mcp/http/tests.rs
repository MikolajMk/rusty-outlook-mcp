use super::*;
use crate::menu::Policy;
use hyper::client::conn::http1::handshake;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use tokio::net::TcpStream;

// Test values only. Tests never inspect the installed token or a live mailbox.
const FIXTURE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn token_setup_never_overwrites_or_follows_unsafe_files() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("token");
    Token::create(&path).unwrap();
    let first = Token::load(&path).unwrap();
    Token::create(&path).unwrap();
    assert!(first.0 == Token::load(&path).unwrap().0);
    assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
    let link = dir.path().join("link");
    symlink(&path, &link).unwrap();
    assert!(Token::load(&link).is_err());
    assert!(Token::create(&link).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Token::create(&path).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&path, "x".repeat(64)).unwrap();
    assert!(Token::load(&path).is_err());
    std::fs::write(&path, FIXTURE).unwrap();
    std::fs::hard_link(&path, dir.path().join("copy")).unwrap();
    assert!(Token::load(&path).is_err());
}

#[derive(Clone, Copy)]
struct Client {
    port: u16,
    id: u32,
}
impl Client {
    fn request(self, body: Value) -> Request<Full<Bytes>> {
        Request::post("/mcp")
            .header("Host", format!("127.0.0.1:{}", self.port))
            .header("Accept", "application/json, text/event-stream")
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {FIXTURE}"))
            .body(Full::new(Bytes::from(body.to_string())))
            .unwrap()
    }
    async fn send(self, req: Request<Full<Bytes>>) -> (u16, Bytes) {
        // Use a fresh TCP connection for every request, even within a client.
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
            .await
            .unwrap();
        let (mut client, connection) = handshake(TokioIo::new(stream)).await.unwrap();
        let conn = tokio::spawn(connection);
        let response = client.send_request(req).await.unwrap();
        let code = response.status().as_u16();
        assert_eq!(response.headers()["cache-control"], "no-store");
        assert!(!response.headers().contains_key("mcp-session-id"));
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert!(!String::from_utf8_lossy(&body).contains(FIXTURE));
        conn.await.unwrap().unwrap();
        (code, body)
    }
    async fn rpc(self, method: &str, params: Value) -> Value {
        let body = json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        let (code, body) = self.send(self.request(body)).await;
        assert_eq!(code, 200, "{body:?}");
        let msg: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(msg["id"], self.id);
        msg
    }
    async fn tool(self, name: &str, args: Value) -> Value {
        let msg = self
            .rpc("tools/call", json!({"name":name,"arguments":args}))
            .await;
        assert!(msg["result"]["structuredContent"].is_object(), "{msg}");
        msg["result"]["structuredContent"].clone()
    }
    async fn init(self) {
        let init=self.rpc("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":format!("fixture-{}",self.id),"version":"1"}})).await;
        assert_eq!(
            init["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        let req = self.request(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
        assert_eq!(self.send(req).await.0, 202);
        let tools = self.rpc("tools/list", json!({})).await;
        assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 8);
    }
}
async fn start(queue: Queue) -> (Client, tokio::task::JoinHandle<io::Result<()>>) {
    let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let handle = tokio::spawn(listen(socket, Token([b'a'; 64]), queue));
    (Client { port, id: 1 }, handle)
}

#[tokio::test]
async fn endpoint_rejects_bad_auth_origins_forwarding_and_oversize() {
    let (_worker, queue) = Worker::spawn(Mode::Demo).unwrap();
    let (a, server) = start(queue).await;
    for (name, value, expected) in [
        ("authorization", None, 401),
        ("authorization", Some("Bearer incorrect"), 401),
        ("origin", Some("https://example.invalid"), 403),
        ("origin", Some("null"), 403),
        ("host", Some("example.invalid"), 403),
        ("host", Some("127.0.0.1:1"), 403),
        ("forwarded", Some("host=example.invalid"), 403),
        ("x-forwarded-host", Some("other.invalid"), 403),
    ] {
        let mut req = a.request(json!({}));
        req.headers_mut().remove(name);
        if let Some(value) = value {
            req.headers_mut().insert(name, value.parse().unwrap());
        }
        assert_eq!(a.send(req).await.0, expected, "{name}");
    }
    let mut dup = a.request(json!({}));
    dup.headers_mut().append(
        header::AUTHORIZATION,
        format!("Bearer {FIXTURE}").parse().unwrap(),
    );
    assert_eq!(a.send(dup).await.0, 401);
    for uri in ["/", "/mcp?token=forbidden", "/mcp/"] {
        let mut req = a.request(json!({}));
        *req.uri_mut() = uri.parse().unwrap();
        assert_eq!(a.send(req).await.0, 404);
    }
    let mut get = a.request(json!({}));
    *get.method_mut() = hyper::Method::GET;
    assert_eq!(a.send(get).await.0, 405);
    let oversized=a.request(json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{"padding":"x".repeat(MAX_LINE)}}));
    let (code, body) = a.send(oversized).await;
    assert!((400..500).contains(&code) && body.len() < 1024);
    a.init().await;
    server.abort();
}

#[tokio::test]
#[ignore = "offline Chrome"]
async fn twenty_concurrent_header_lists_reach_their_own_clients() {
    timeout(Duration::from_secs(30), async {
        let home = tempfile::tempdir().unwrap();
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let (_worker, queue, _menu) = Worker::offline_shared(profile);
        let (client, server) = start(queue).await;
        client.init().await;
        let mut calls = JoinSet::new();
        for id in 1..=20 {
            let peer = Client { id, ..client };
            calls.spawn(async move {
                let sender = if id % 2 == 0 {
                    "Ada Example"
                } else {
                    "Sam Example"
                };
                let result = peer
                    .tool("outlook_list_visible", json!({"limit":1,"query":sender}))
                    .await;
                assert_eq!(result["headers"][0]["sender"], sender);
            });
        }
        while let Some(call) = calls.join_next().await {
            call.unwrap();
        }
        server.abort();
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "offline Chrome"]
async fn two_http_clients_share_a_mailbox_owner_decisions_and_revocation() {
    timeout(Duration::from_secs(30), async {
        let home = tempfile::tempdir().unwrap();
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let path = profile.prepare().unwrap().to_owned();
        let (_worker, queue, menu) = Worker::offline_shared(profile);
        let (a, server) = start(queue).await;
        let b = Client {
            port: a.port,
            id: 2,
        };
        tokio::join!(a.init(), b.init());
        let (first, second) = tokio::join!(
            a.tool("outlook_status", json!({})),
            b.tool("outlook_status", json!({}))
        );
        for status in [first, second] {
            assert_eq!(status["menu"]["shared"], true);
            assert_eq!(status["menu"]["policy"], "restricted");
        }
        let page = a.tool("outlook_list_visible", json!({"limit":1})).await;
        assert_eq!(page["headers"][0]["subject"], "Project Crane");
        assert!(menu.test_command("select", Some(Policy::Full)));
        let results = b.tool("outlook_search", json!({"query":"Friday"})).await;
        let stale = a
            .tool("outlook_read", json!({"id":page["headers"][0]["id"]}))
            .await;
        assert_eq!(stale["code"], "stale_id");
        let message = a
            .tool("outlook_read", json!({"id":results["headers"][0]["id"]}))
            .await;
        assert!(
            message["message"]["text"]
                .as_str()
                .unwrap()
                .contains("Friday")
        );
        menu.test_idle();
        for client in [a, b] {
            assert_eq!(
                client.tool("outlook_status", json!({})).await["menu"]["policy"],
                "restricted"
            );
            assert!(
                client
                    .tool("outlook_list_visible", json!({"limit":1}))
                    .await["headers"]
                    .is_array()
            );
        }
        assert!(menu.test_command("sign_out", None));
        for client in [a, b] {
            assert_eq!(
                client.tool("outlook_list_visible", json!({})).await["code"],
                "closed"
            );
        }
        assert!(!path.exists());
        assert_eq!(
            b.tool("outlook_open", json!({})).await["state"],
            "approval_required"
        );
        assert_eq!(
            a.tool("outlook_status", json!({})).await["state"],
            "approval_required"
        );
        server.abort();
    })
    .await
    .unwrap()
}

fn answer(mut args: Value, question: &Value, decision: &str) -> Value {
    assert_eq!(question["code"], "chat_confirmation_required");
    assert_eq!(question["untrusted_content"], true);
    assert_eq!(question["confirmation_id"].as_str().unwrap().len(), 32);
    assert!(question.get("message").is_none());
    args["chat_reply"] = json!({"id":question["confirmation_id"],"decision":decision});
    args
}

#[tokio::test]
#[ignore = "offline Chrome"]
async fn restricted_chat_only_releases_the_approved_operation_once() {
    timeout(Duration::from_secs(30), async {
        let home = tempfile::tempdir().unwrap();
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let (_worker, queue, menu) = Worker::offline_shared(profile);
        let (client, server) = start(queue).await;
        client.init().await;
        let catalog = client.rpc("tools/list", json!({})).await;
        let tools = catalog["result"]["tools"].as_array().unwrap();
        for tool in tools {
            let asks = matches!(
                tool["name"].as_str(),
                Some(
                    "outlook_read" | "outlook_search" | "outlook_navigate" | "outlook_list_folders"
                )
            );
            assert_eq!(
                tool["inputSchema"]["properties"]["chat_reply"].is_object(),
                asks
            );
        }
        let query = json!({"query":"Friday","limit":2});
        let search = client.tool("outlook_search", query.clone()).await;
        assert_eq!(search["review"]["query"], "Friday");
        assert!(search.get("headers").is_none());
        let status = client.tool("outlook_status", json!({})).await;
        assert_eq!(status["rendered_rows"], 4, "no search before consent");
        assert!(!status.to_string().contains("Friday"));
        let approved = answer(query.clone(), &search, "allow_once");
        let results = client.tool("outlook_search", approved.clone()).await;
        assert_eq!(results["headers"][0]["subject"], "Weekly update");
        assert_eq!(
            client.tool("outlook_search", approved).await["code"],
            "invalid_confirmation"
        );
        let read = json!({"id":results["headers"][0]["id"],"max_chars":100});
        let question = client.tool("outlook_read", read.clone()).await;
        assert_eq!(question["review"]["header"]["sender"], "Sam Example");
        assert_eq!(question["review"]["header"]["subject"], "Weekly update");
        assert_eq!(question["review"]["max_chars"], 100);
        assert!(!question.to_string().contains("Bring your notes"));
        let ok = answer(read.clone(), &question, "allow_once");
        let mut modified = ok.clone();
        modified["max_chars"] = json!(101);
        assert_eq!(
            client.tool("outlook_read", modified).await["code"],
            "invalid_confirmation"
        );
        assert_eq!(
            client.tool("outlook_read", ok).await["code"],
            "invalid_confirmation"
        );
        let question = client.tool("outlook_read", read.clone()).await;
        let denied = answer(read.clone(), &question, "deny");
        assert_eq!(
            client.tool("outlook_read", denied).await["code"],
            "review_denied"
        );
        assert_eq!(
            client
                .tool(
                    "outlook_read",
                    answer(read.clone(), &question, "allow_once")
                )
                .await["code"],
            "invalid_confirmation"
        );
        // Exercise the old 30-second cooldown, six-per-minute rate limit
        // and 30-request budget, without advancing any clock.
        let mut latest = Value::Null;
        for _ in 0..36 {
            latest = client
                .tool("outlook_list_visible", json!({"limit":1}))
                .await;
            assert_eq!(latest["headers"][0]["sender"], "Sam Example");
        }
        let read = json!({"id":latest["headers"][0]["id"]});
        let question = client.tool("outlook_read", read.clone()).await;
        let ok = answer(read.clone(), &question, "allow_once");
        let body = client.tool("outlook_read", ok.clone()).await;
        assert!(
            body["message"]["text"]
                .as_str()
                .unwrap()
                .contains("Bring your notes")
        );
        assert_eq!(
            client.tool("outlook_read", ok).await["code"],
            "invalid_confirmation"
        );
        let question = client.tool("outlook_search", query.clone()).await;
        assert!(menu.test_command("select", Some(Policy::Full)));
        assert_eq!(
            client
                .tool("outlook_search", answer(query, &question, "allow_once"))
                .await["code"],
            "invalid_confirmation"
        );
        server.abort();
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "offline Chrome"]
async fn navigation_is_bound_to_the_approved_target_and_updates_every_client() {
    timeout(Duration::from_secs(30), async {
        let home = tempfile::tempdir().unwrap();
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let (_worker, queue, menu) = Worker::offline_shared(profile);
        let (a, server) = start(queue).await;
        let b = Client {
            port: a.port,
            id: 2,
        };
        tokio::join!(a.init(), b.init());
        let target = json!({"target":"inbox"});
        let nav = "outlook_navigate";
        assert!(menu.test_command("select", Some(Policy::Headers)));
        assert_eq!(a.tool(nav, target.clone()).await["code"], "access_denied");
        assert!(menu.test_command("select", Some(Policy::Full)));
        let results = a.tool("outlook_search", json!({"query":"Friday"})).await;
        assert_eq!(results["view"]["search_active"], true);
        assert_eq!(
            b.tool("outlook_status", json!({})).await["view"],
            results["view"]
        );
        assert!(menu.test_command("select", Some(Policy::Restricted)));
        let question = a.tool(nav, target.clone()).await;
        assert_eq!(
            question["review"],
            json!({"kind":"navigate","target":"inbox"})
        );
        let changed = answer(json!({"target":"archive"}), &question, "allow_once");
        assert_eq!(a.tool(nav, changed).await["code"], "invalid_confirmation");
        let question = a.tool(nav, target.clone()).await;
        let denied = answer(target.clone(), &question, "deny");
        assert_eq!(a.tool(nav, denied).await["code"], "review_denied");
        let question = a.tool(nav, target.clone()).await;
        assert_eq!(
            b.tool("outlook_status", json!({})).await["view"],
            results["view"]
        );
        let approved = answer(target, &question, "allow_once");
        let inbox = a.tool(nav, approved.clone()).await;
        assert_eq!(inbox["view"]["folder"], "inbox");
        assert_eq!(inbox["view"]["search_active"], false);
        assert!(inbox.get("headers").is_none());
        assert_eq!(
            b.tool("outlook_status", json!({})).await["view"],
            inbox["view"]
        );
        assert_eq!(a.tool(nav, approved).await["code"], "invalid_confirmation");
        let stale = json!({"id":results["headers"][0]["id"]});
        assert_eq!(b.tool("outlook_read", stale).await["code"], "stale_id");
        assert!(menu.test_command("select", Some(Policy::Full)));
        let other = b.tool(nav, json!({"target":"other"})).await;
        assert_eq!(other["view"]["tab"], "other");
        assert_eq!(
            a.tool("outlook_list_visible", json!({})).await["view"],
            other["view"]
        );
        server.abort();
    })
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "offline Chrome"]
async fn folder_paths_are_private_and_confirmation_is_bound_to_the_exact_folder() {
    timeout(Duration::from_secs(30), async {
        let home = tempfile::tempdir().unwrap();
        let profile = crate::profile::Profile::acquire(home.path()).unwrap();
        let (_worker, queue, menu) = Worker::offline_shared(profile);
        let (client, server) = start(queue).await;
        client.init().await;
        let folders = "outlook_list_folders";
        let nav = "outlook_navigate";
        assert!(menu.test_command("select", Some(Policy::Headers)));
        assert_eq!(
            client.tool(folders, json!({})).await["code"],
            "access_denied"
        );
        assert!(menu.test_command("select", Some(Policy::Restricted)));
        let ask = client.tool(folders, json!({})).await;
        assert!(!ask.to_string().contains("Project North"));
        let page = client
            .tool(folders, answer(json!({}), &ask, "allow_once"))
            .await;
        let north = json!({"target":"folder","folder_id":page["folders"][1]["folder_id"]});
        let south = json!({"target":"folder","folder_id":page["folders"][3]["folder_id"]});
        let ask = client.tool(nav, north.clone()).await;
        assert_eq!(ask["review"]["path"], json!(["Project North", "Alerts"]));
        assert_eq!(
            client
                .tool(nav, answer(south.clone(), &ask, "allow_once"))
                .await["code"],
            "invalid_confirmation"
        );
        let ask = client.tool(nav, north.clone()).await;
        let revoked = answer(north.clone(), &ask, "allow_once");
        assert!(menu.test_command("select", Some(Policy::Headers)));
        assert!(menu.test_command("select", Some(Policy::Restricted)));
        assert_eq!(
            client.tool(nav, revoked).await["code"],
            "invalid_confirmation"
        );
        let ask = client.tool(nav, north.clone()).await;
        let approved = answer(north.clone(), &ask, "allow_once");
        let response = client.tool(nav, approved.clone()).await;
        assert_eq!(response["view"]["folder"], "custom");
        assert_eq!(
            client.tool(nav, approved).await["code"],
            "invalid_confirmation"
        );
        let status = client.tool("outlook_status", json!({})).await;
        assert!(!status.to_string().contains("North"));
        let page = client.tool("outlook_list_visible", json!({})).await;
        assert_eq!(page["headers"][0]["subject"], "Northern pipeline");
        assert!(menu.test_command("select", Some(Policy::Full)));
        let page = client.tool(folders, json!({})).await;
        let south = json!({"target":"folder","folder_id":page["folders"][3]["folder_id"]});
        assert_eq!(
            client.tool(nav, south.clone()).await["view"]["folder"],
            "custom"
        );
        assert!(menu.test_command("select", Some(Policy::Headers)));
        assert_eq!(client.tool(nav, south).await["code"], "access_denied");
        server.abort();
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn idle_loopback_connections_release_their_slot_before_the_header_deadline() {
    let (_worker, queue) = Worker::spawn(Mode::Demo).unwrap();
    let (client, server) = start(queue).await;
    let idle = TcpStream::connect((Ipv4Addr::LOCALHOST, client.port))
        .await
        .unwrap();
    client.init().await;
    let mut buffer = [0];
    let read = timeout(Duration::from_secs(3), idle.peek(&mut buffer))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(read, 0);
    assert_eq!(
        client.tool("outlook_status", json!({})).await["state"],
        "closed"
    );
    server.abort();
}
