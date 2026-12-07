//! End-to-end: a real listener, a fake TV agent over WebSocket and a raw HTTP client.
use super::*;
use futures_util::{SinkExt, StreamExt};
use splendid_protocol::{Hello, Reply, ServerMessage, Telemetry};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

const ADMIN: &str = "admin-token-for-tests-0001";

async fn start() -> (SocketAddr, Shared, std::path::PathBuf) {
    let data = std::env::temp_dir().join(format!(
        "splendid-server-test-{}-{}",
        std::process::id(),
        store::random_token(4)
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let config = Config {
        listen: addr.ip(),
        port: addr.port(),
        data: data.clone(),
        public_urls: vec![format!("http://tv-server.test:{}", addr.port())],
        token: Some(ADMIN.into()),
        networks: vec![],
        any_network: false,
    };
    let store = Store::open(&data).unwrap();
    let admin = store.admin_token(config.token.as_deref()).unwrap();
    let hosts = config.allowed_hosts();
    let app = Arc::new(App {
        config,
        store,
        hub: Hub::new(splendid_protocol::SigningKey::from_seed([5; 32])),
        server_key: splendid_protocol::SigningKey::from_seed([5; 32]).public_hex(),
        admin,
        hosts,
        pairings: Pairings::default(),
    });
    let service = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move { axum::serve(listener, service).await.unwrap() });
    (addr, app, data)
}

struct Http {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

impl Http {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

async fn http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Http {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    if !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("host")) {
        request.push_str(&format!("Host: 127.0.0.1:{}\r\n", addr.port()));
    }
    for (k, v) in headers {
        request.push_str(&format!("{k}: {v}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    // The server may answer (and close) before the whole body is sent: a refused upload.
    let _ = stream.write_all(body).await;
    let mut reply = vec![];
    let mut buf = vec![0u8; 65536];
    loop {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => reply.extend_from_slice(&buf[..n]),
        }
    }
    let split = reply.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&reply[..split]).into_owned();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    Http {
        status,
        headers: head,
        body: reply[split + 4..].to_vec(),
    }
}

const AUTH: (&str, &str) = ("Authorization", "Bearer admin-token-for-tests-0001");

async fn post(addr: SocketAddr, path: &str, body: Value) -> Http {
    http(
        addr,
        "POST",
        path,
        &[AUTH, ("Content-Type", "application/json")],
        body.to_string().as_bytes(),
    )
    .await
}

type Agent =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn agent(addr: SocketAddr, token: &str) -> Result<Agent, Box<tungstenite::Error>> {
    let mut request = format!("ws://{addr}/api/agent")
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse().unwrap());
    tokio_tungstenite::connect_async(request)
        .await
        .map(|(s, _)| s)
        .map_err(Box::new)
}

async fn send(agent: &mut Agent, message: &AgentMessage) {
    agent
        .send(tungstenite::Message::Text(
            serde_json::to_string(message).unwrap().into(),
        ))
        .await
        .unwrap();
}

/// The next request, checked the way the TV checks it: signed by the server's key for this TV
/// and this connection's nonce.
async fn next_request(agent: &mut Agent) -> (u64, Command) {
    let public = splendid_protocol::SigningKey::from_seed([5; 32]).public_hex();
    loop {
        if let tungstenite::Message::Text(text) = agent.next().await.unwrap().unwrap()
            && let ServerMessage::Request {
                id,
                command,
                signature,
            } = serde_json::from_str(&text).unwrap()
        {
            let message = splendid_protocol::request_message("tv-local", NONCE, id, &command);
            assert!(
                splendid_protocol::verify_hex(&public, &message, &signature),
                "signed"
            );
            let forged =
                splendid_protocol::request_message("tv-local", "other-nonce", id, &command);
            assert!(!splendid_protocol::verify_hex(&public, &forged, &signature));
            return (id, command);
        }
    }
}

const NONCE: &str = "0123456789abcdef";

fn hello(protocol: u32) -> AgentMessage {
    AgentMessage::Hello(Hello {
        protocol,
        device_id: "tv-local".into(),
        nonce: NONCE.into(),
        model: Some("OLED65C5".into()),
        webos: Some("10.2.0".into()),
        app_version: Some("0.1.0".into()),
        helper_version: "0.1.0".into(),
        commands: Command::ALL.iter().map(|s| s.to_string()).collect(),
    })
}

async fn until(mut check: impl AsyncFnMut() -> bool) {
    for _ in 0..100 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("condition not reached");
}

#[tokio::test]
async fn browser_guards() {
    let (addr, _app, data) = start().await;
    assert_eq!(http(addr, "GET", "/healthz", &[], b"").await.status, 200);
    let page = http(addr, "GET", "/", &[], b"").await;
    assert_eq!(page.status, 200);
    assert!(
        page.headers
            .to_ascii_lowercase()
            .contains("content-security-policy: default-src 'none'")
    );
    assert!(!page.headers.contains("unsafe-inline"));
    // The page's scripts are served from here (the policy allows no other).
    for script in ["/app.js", "/settings.js"] {
        let got = http(addr, "GET", script, &[], b"").await;
        assert_eq!(got.status, 200, "{script}");
        assert!(got.headers.contains("text/javascript"), "{script}");
    }
    // No token, wrong token.
    assert_eq!(
        http(addr, "GET", "/api/devices", &[], b"").await.status,
        401
    );
    assert_eq!(
        http(
            addr,
            "GET",
            "/api/devices",
            &[("Authorization", "Bearer nope-nope-nope-nope")],
            b""
        )
        .await
        .status,
        401
    );
    assert_eq!(
        http(addr, "GET", "/api/devices", &[AUTH], b"").await.status,
        200
    );
    // DNS rebinding: an unknown name is refused, the configured name and IP literals work.
    let rebind = http(
        addr,
        "GET",
        "/api/devices",
        &[AUTH, ("Host", "evil.example")],
        b"",
    )
    .await;
    assert_eq!(rebind.status, 421);
    let named = format!("tv-server.test:{}", addr.port());
    assert_eq!(
        http(addr, "GET", "/api/devices", &[AUTH, ("Host", &named)], b"")
            .await
            .status,
        200
    );
    // Cross-origin state changes are refused even with the token.
    let cross = http(
        addr,
        "POST",
        "/api/devices",
        &[
            AUTH,
            ("Origin", "http://evil.example"),
            ("Content-Type", "application/json"),
        ],
        br#"{"name":"x"}"#,
    )
    .await;
    assert_eq!(cross.status, 403);
    // Builds: only ar archives with plain names.
    // Without the token the body is not even read.
    let big = vec![b'!'; 4 * 1024 * 1024];
    assert_eq!(
        http(addr, "POST", "/api/builds?name=a.ipk", &[], &big)
            .await
            .status,
        401
    );
    let not_ipk = http(addr, "POST", "/api/builds?name=a.ipk", &[AUTH], b"<html>").await;
    assert_eq!(not_ipk.status, 400);
    let bad_name = http(
        addr,
        "POST",
        "/api/builds?name=..%2Fx.ipk",
        &[AUTH],
        b"!<arch>\nx",
    )
    .await;
    assert_eq!(bad_name.status, 400);
    std::fs::remove_dir_all(data).unwrap();
}

#[tokio::test]
async fn tv_round_trip() {
    let (addr, app, data) = start().await;
    let added = post(addr, "/api/devices", json!({"name": "Living room"})).await;
    assert_eq!(added.status, 200);
    let added = added.json();
    let (id, token) = (
        added["id"].as_str().unwrap().to_owned(),
        added["token"].as_str().unwrap().to_owned(),
    );
    assert_eq!(
        added["url"],
        json!(format!("http://tv-server.test:{}", addr.port()))
    );
    assert_eq!(
        added["key"],
        json!(splendid_protocol::SigningKey::from_seed([5; 32]).public_hex()),
        "the pairing command carries the key to pin"
    );

    // Unknown tokens cannot connect; the admin token is not a device token.
    assert!(agent(addr, "wrong-token-wrong-token").await.is_err());
    assert!(agent(addr, ADMIN).await.is_err());

    // A protocol mismatch is closed straight away.
    let mut old = agent(addr, &token).await.unwrap();
    send(&mut old, &hello(99)).await;
    assert!(matches!(
        old.next().await,
        Some(Ok(tungstenite::Message::Close(_))) | None | Some(Err(_))
    ));

    // Browser live events (token as a subprotocol, never in the URL).
    let mut request = format!("ws://{addr}/api/events")
        .into_client_request()
        .unwrap();
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        format!("splendid, token.{ADMIN}").parse().unwrap(),
    );
    let (mut events, response) = tokio_tungstenite::connect_async(request).await.unwrap();
    assert_eq!(response.headers()["sec-websocket-protocol"], "splendid");
    let mut bad = format!("ws://{addr}/api/events")
        .into_client_request()
        .unwrap();
    bad.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        "splendid, token.nope-nope-nope-nope".parse().unwrap(),
    );
    assert!(tokio_tungstenite::connect_async(bad).await.is_err());

    let mut tv = agent(addr, &token).await.unwrap();
    send(&mut tv, &hello(PROTOCOL)).await;
    send(
        &mut tv,
        &AgentMessage::Status {
            status: json!({"mounted": true, "installed": "0.1.0"}),
        },
    )
    .await;
    send(
        &mut tv,
        &AgentMessage::Telemetry {
            telemetry: Telemetry {
                cpu_percent: Some(12.0),
                mem_total_mb: Some(2000),
                mem_available_mb: Some(500),
                ..Default::default()
            },
        },
    )
    .await;
    send(
        &mut tv,
        &AgentMessage::Log {
            source: LogSource::Launcher,
            lines: vec!["hello from the TV".into()],
        },
    )
    .await;
    until(async || {
        let d = http(addr, "GET", &format!("/api/devices/{id}"), &[AUTH], b"")
            .await
            .json();
        d["online"] == true
            && d["hello"]["model"] == "OLED65C5"
            && d["history"].as_array().is_some_and(|h| h.len() == 1)
    })
    .await;
    let d = http(addr, "GET", &format!("/api/devices/{id}"), &[AUTH], b"")
        .await
        .json();
    assert_eq!(d["status"]["mounted"], true);
    assert_eq!(d["history"][0]["mem"], json!(75.0));
    let logs = http(
        addr,
        "GET",
        &format!("/api/devices/{id}/logs?source=launcher"),
        &[AUTH],
        b"",
    )
    .await
    .json();
    assert_eq!(logs["lines"], json!(["hello from the TV"]));
    // The browser saw the same events.
    let mut kinds = vec![];
    while kinds.len() < 5 {
        if let Some(Ok(tungstenite::Message::Text(text))) = events.next().await {
            let event: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(event["device"], json!(id));
            kinds.push(event["type"].as_str().unwrap().to_owned());
        }
    }
    assert_eq!(kinds, ["online", "hello", "status", "telemetry", "log"]);

    // A command goes to the TV and its reply comes back to the browser.
    let path = format!("/api/devices/{id}/command");
    let caller = tokio::spawn(async move {
        post(
            addr,
            &path,
            json!({"command": {"name": "launch", "app_id": "com.webos.app.browser"}}),
        )
        .await
    });
    let (rid, command) = next_request(&mut tv).await;
    assert_eq!(
        command,
        Command::Launch {
            app_id: "com.webos.app.browser".into()
        }
    );
    send(
        &mut tv,
        &AgentMessage::Reply(Reply {
            id: rid,
            ok: true,
            result: json!({"launched": true}),
            error: None,
        }),
    )
    .await;
    let reply = caller.await.unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["result"]["launched"], true);

    // Errors from the TV come back as errors.
    let path = format!("/api/devices/{id}/command");
    let caller =
        tokio::spawn(
            async move { post(addr, &path, json!({"command": {"name": "restart"}})).await },
        );
    let (rid, _) = next_request(&mut tv).await;
    send(
        &mut tv,
        &AgentMessage::Reply(Reply {
            id: rid,
            ok: false,
            result: Value::Null,
            error: Some("busy".into()),
        }),
    )
    .await;
    let reply = caller.await.unwrap();
    assert_eq!(reply.status, 502);
    assert_eq!(reply.json()["error"], "busy");

    // Destructive commands need confirmation; malformed ones never reach the TV.
    let path = format!("/api/devices/{id}/command");
    assert_eq!(
        post(addr, &path, json!({"command": {"name": "reboot"}}))
            .await
            .status,
        428
    );
    let sha = "0".repeat(64);
    let bad_install = json!({"command": {"name": "install", "path": "/etc/passwd", "sha256": sha}, "confirm": true});
    assert_eq!(post(addr, &path, bad_install).await.status, 400);
    let bad_launch = json!({"command": {"name": "launch", "app_id": "a;reboot"}});
    assert_eq!(post(addr, &path, bad_launch).await.status, 400);
    let shell = json!({"command": {"name": "shell", "cmd": "id"}});
    assert_eq!(post(addr, &path, shell).await.status, 422);
    assert_eq!(
        post(
            addr,
            "/api/devices/tv-unknown/command",
            json!({"command": {"name": "status"}})
        )
        .await
        .status,
        404
    );

    // Settings: a known setting with a bad value never reaches the TV; an action that asks
    // first, or an id this build doesn't know (a newer TV's), needs confirmation.
    let set = |changes: Value, confirm: bool| json!({"command": {"name": "set-settings", "changes": changes}, "confirm": confirm});
    for (changes, confirm, status) in [
        (json!({"tv.backlight": "bright"}), false, 400),
        (json!({}), false, 400),
        (json!({"Bad Id": 1}), true, 400),
        (json!({"tv.restart": null}), false, 428),
        (json!({"future.setting": 1}), false, 428),
    ] {
        let got = post(addr, &path, set(changes.clone(), confirm)).await;
        assert_eq!(got.status, status, "{changes}");
    }
    let body = set(json!({"general.hour_24": true, "tv.backlight": 70}), false);
    let to = path.clone();
    let caller = tokio::spawn(async move { post(addr, &to, body).await });
    let (rid, command) = next_request(&mut tv).await;
    assert_eq!(
        command,
        Command::SetSettings {
            changes: [
                ("general.hour_24".to_owned(), json!(true)),
                ("tv.backlight".to_owned(), json!(70)),
            ]
            .into()
        }
    );
    let results = json!({"results": {"general.hour_24": "ok", "tv.backlight": "ok"}});
    send(
        &mut tv,
        &AgentMessage::Reply(Reply {
            id: rid,
            ok: true,
            result: results.clone(),
            error: None,
        }),
    )
    .await;
    let reply = caller.await.unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["result"], results);

    // Builds: upload, list, download as the TV, refuse strangers.
    let ipk =
        b"!<arch>\ndebian-binary   0           0     0     100644  4         `\n2.0\n".to_vec();
    let name = "uk.scoty.splendid_0.2.0_arm.ipk";
    let up = http(
        addr,
        "POST",
        &format!("/api/builds?name={name}"),
        &[AUTH],
        &ipk,
    )
    .await;
    assert_eq!(up.status, 200);
    assert_eq!(up.json()["sha256"], json!(store::sha256_hex(&ipk)));
    let listed = http(addr, "GET", "/api/builds", &[AUTH], b"").await.json();
    assert_eq!(listed["builds"][0]["name"], name);
    let bearer = format!("Bearer {token}");
    let got = http(
        addr,
        "GET",
        &format!("/api/builds/{name}"),
        &[("Authorization", &bearer), ("Host", "192.0.2.10")],
        b"",
    )
    .await;
    assert_eq!(got.status, 200);
    assert_eq!(got.body, ipk);
    let stranger = http(
        addr,
        "GET",
        &format!("/api/builds/{name}"),
        &[("Authorization", "Bearer x-x-x-x-x-x-x-x-x")],
        b"",
    )
    .await;
    assert_eq!(stranger.status, 401);
    let traversal = http(
        addr,
        "GET",
        "/api/builds/..%2Fdevices.json",
        &[("Authorization", &bearer)],
        b"",
    )
    .await;
    assert_ne!(traversal.status, 200);

    // Removing the TV disconnects it and its token stops working.
    assert_eq!(
        http(addr, "DELETE", &format!("/api/devices/{id}"), &[AUTH], b"")
            .await
            .status,
        200
    );
    loop {
        match tv.next().await {
            Some(Ok(tungstenite::Message::Close(_))) | None | Some(Err(_)) => break,
            _ => {}
        }
    }
    assert!(agent(addr, &token).await.is_err());
    assert!(app.store.devices().is_empty());
    std::fs::remove_dir_all(data).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn clients_without_a_token_neither_hold_request_slots_nor_have_their_bodies_read() {
    let (addr, _app, _data) = start().await;
    // A JSON body that never comes: refused after the wrong-token wait, not read first.
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let head = format!(
        "POST /api/devices HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer nope-nope-nope-nope\r\nContent-Type: application/json\r\nContent-Length: 1000000\r\n\r\n{{",
        addr.port()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut reply = [0u8; 64];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut reply))
        .await
        .expect("answered without waiting for the body")
        .unwrap();
    assert!(String::from_utf8_lossy(&reply[..n]).starts_with("HTTP/1.1 401"));

    // 100 wrong tokens at once don't keep the admin out: their waits are outside the 64 slots.
    let mut strangers = vec![];
    for _ in 0..100 {
        strangers.push(tokio::spawn(http(
            addr,
            "GET",
            "/api/devices",
            &[("Authorization", "Bearer nope-nope-nope-nope")],
            b"",
        )));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = std::time::Instant::now();
    assert_eq!(
        http(addr, "GET", "/api/devices", &[AUTH], b"").await.status,
        200
    );
    assert!(started.elapsed() < Duration::from_millis(700));
    for stranger in strangers {
        assert_eq!(stranger.await.unwrap().status, 401);
    }
}

/// A TV asks to connect without a token, the page sees the request and its code, an admin
/// approves it, and the TV picks up its token once and connects with it.
#[tokio::test]
async fn pairing_from_the_tv() {
    let (addr, app, data) = start().await;
    let hello_reply = http(addr, "GET", "/api/hello", &[], b"").await;
    assert_eq!(hello_reply.status, 200);
    let server: splendid_protocol::pairing::ServerHello =
        serde_json::from_slice(&hello_reply.body).unwrap();
    assert_eq!(server.service, "splendid-server");
    assert_eq!(
        server.url,
        Some(format!("http://tv-server.test:{}", addr.port()))
    );

    let ask = |name: &str| {
        json!({"name": name, "model": "OLED65C4", "webos": "9.2.0", "nonce": "cd".repeat(16)})
            .to_string()
    };
    let json_type = ("Content-Type", "application/json");
    let opened = http(
        addr,
        "POST",
        "/api/pair",
        &[json_type],
        ask("LG TV").as_bytes(),
    )
    .await;
    assert_eq!(
        opened.status,
        200,
        "{}",
        String::from_utf8_lossy(&opened.body)
    );
    let opened: splendid_protocol::pairing::PairOpened =
        serde_json::from_slice(&opened.body).unwrap();
    assert_eq!(opened.key, app.server_key);
    let code = splendid_protocol::pairing::code(&opened.key, &opened.id, &"cd".repeat(16));

    // Another site cannot ask on a visitor's behalf.
    let cross = http(
        addr,
        "POST",
        "/api/pair",
        &[json_type, ("Origin", "http://attacker.example")],
        ask("Evil").as_bytes(),
    )
    .await;
    assert_eq!(cross.status, 403);
    // A large body is refused before it is read.
    let big = json!({"name": "x".repeat(8000), "nonce": "cd".repeat(16)}).to_string();
    assert_eq!(
        http(addr, "POST", "/api/pair", &[json_type], big.as_bytes())
            .await
            .status,
        413
    );

    let state_path = format!("/api/pair/{}", opened.id);
    let secret = format!("Bearer {}", opened.secret);
    let pending = http(addr, "GET", &state_path, &[("Authorization", &secret)], b"").await;
    assert_eq!(pending.json(), json!({"status": "pending"}));
    // Without the request's secret (or with the admin token) nothing comes back.
    assert_eq!(http(addr, "GET", &state_path, &[], b"").await.status, 401);
    assert_eq!(
        http(addr, "GET", &state_path, &[AUTH], b"").await.status,
        401
    );

    // Only the admin sees and decides requests.
    assert_eq!(http(addr, "GET", "/api/pair", &[], b"").await.status, 401);
    let approve_path = format!("/api/pair/{}/approve", opened.id);
    assert_eq!(
        http(addr, "POST", &approve_path, &[json_type], b"{}")
            .await
            .status,
        401
    );
    let listed = http(addr, "GET", "/api/pair", &[AUTH], b"").await.json();
    let requests = listed["requests"].as_array().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["code"], json!(code));
    assert_eq!(requests[0]["address"], json!("127.0.0.1"));
    assert!(requests[0].get("secret").is_none());

    let approved = post(addr, &approve_path, json!({"name": "Bedroom"})).await;
    assert_eq!(approved.status, 200);
    let device = approved.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(approved.json()["name"], json!("Bedroom"));
    assert_eq!(post(addr, &approve_path, json!({})).await.status, 404);
    let listed = http(addr, "GET", "/api/pair", &[AUTH], b"").await.json();
    assert_eq!(listed["requests"], json!([]));

    let outcome = http(addr, "GET", &state_path, &[("Authorization", &secret)], b"").await;
    assert_eq!(outcome.json()["status"], json!("approved"));
    let token = outcome.json()["token"].as_str().unwrap().to_owned();
    // The token comes once.
    assert_eq!(
        http(addr, "GET", &state_path, &[("Authorization", &secret)], b"")
            .await
            .status,
        401
    );

    let mut tv = agent(addr, &token).await.unwrap();
    send(&mut tv, &hello(PROTOCOL)).await;
    until(async || {
        http(addr, "GET", &format!("/api/devices/{device}"), &[AUTH], b"")
            .await
            .json()["online"]
            == json!(true)
    })
    .await;
    let state = http(addr, "GET", &format!("/api/devices/{device}"), &[AUTH], b"")
        .await
        .json();
    assert_eq!(state["address"], json!("127.0.0.1"));

    // A denied request ends too, and tells the TV once.
    let opened = http(
        addr,
        "POST",
        "/api/pair",
        &[json_type],
        ask("Other").as_bytes(),
    )
    .await;
    let opened: splendid_protocol::pairing::PairOpened =
        serde_json::from_slice(&opened.body).unwrap();
    assert_eq!(
        post(addr, &format!("/api/pair/{}/deny", opened.id), json!({}))
            .await
            .status,
        200
    );
    let secret = format!("Bearer {}", opened.secret);
    let state_path = format!("/api/pair/{}", opened.id);
    let outcome = http(addr, "GET", &state_path, &[("Authorization", &secret)], b"").await;
    assert_eq!(outcome.json(), json!({"status": "denied"}));
    assert_eq!(
        http(addr, "GET", "/api/devices", &[AUTH], b"").await.json()["devices"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // The TV takes a request back.
    let opened = http(
        addr,
        "POST",
        "/api/pair",
        &[json_type],
        ask("Gone").as_bytes(),
    )
    .await;
    let opened: splendid_protocol::pairing::PairOpened =
        serde_json::from_slice(&opened.body).unwrap();
    let state_path = format!("/api/pair/{}", opened.id);
    assert_eq!(
        http(addr, "DELETE", &state_path, &[AUTH], b"").await.status,
        401
    );
    let secret = format!("Bearer {}", opened.secret);
    assert_eq!(
        http(
            addr,
            "DELETE",
            &state_path,
            &[("Authorization", &secret)],
            b""
        )
        .await
        .status,
        200
    );
    let listed = http(addr, "GET", "/api/pair", &[AUTH], b"").await.json();
    assert_eq!(listed["requests"], json!([]));

    // One address cannot fill the list.
    for n in 0..pairing::MAX_PER_ADDRESS {
        let r = http(
            addr,
            "POST",
            "/api/pair",
            &[json_type],
            ask(&format!("TV {n}")).as_bytes(),
        )
        .await;
        assert_eq!(r.status, 200);
    }
    let r = http(
        addr,
        "POST",
        "/api/pair",
        &[json_type],
        ask("One more").as_bytes(),
    )
    .await;
    assert_eq!(r.status, 429);
    let _ = std::fs::remove_dir_all(data);
}
