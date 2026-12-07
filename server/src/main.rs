//! Splendid server: remote debugging and control of Splendid TVs from a home server or NAS.
//!
//! TVs connect out to `/api/agent` with their device token; browsers use the web page with the
//! admin token from the pairing link printed at start. Security model (as LG Dev Manager's LAN
//! mode): only clients on the local network, only the configured host names (no DNS rebinding),
//! same-origin state changes, tokens compared in constant time, wrong tokens slowed down, device
//! tokens stored hashed, and no generic shell or luna passthrough: only typed commands.
//!
//! TVs may also ask to connect from the TV itself (`/api/pair`, see `splendid_protocol::pairing`):
//! the request waits on the page until an admin approves it there.
mod announce;
mod bridge;
mod config;
mod hub;
mod mqtt;
mod pairing;
mod scan;
mod store;

use axum::{
    Json, Router,
    body::Body,
    extract::{
        ConnectInfo, DefaultBodyLimit, Path, Query, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use config::Config;
use futures_util::{SinkExt, StreamExt};
use hub::Hub;
use pairing::{Pairings, Refusal};
use serde::Deserialize;
use serde_json::{Value, json};
use splendid_protocol::{
    AgentMessage, Command, LogSource, PROTOCOL,
    pairing::{PairOpened, PairRequest, ServerHello},
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use store::Store;

const INDEX: &str = include_str!("../web/index.html");
const SCRIPT: &str = include_str!("../web/app.js");
const SETTINGS_SCRIPT: &str = include_str!("../web/settings.js");
const METRICS_SCRIPT: &str = include_str!("../web/metrics.js");
const STYLE: &str = include_str!("../web/app.css");

struct App {
    config: Config,
    store: Store,
    hub: Hub,
    admin: String,
    hosts: Vec<String>,
    /// The public half of the key requests are signed with; TVs pin it at pairing.
    server_key: String,
    /// TVs that asked to connect, waiting for an admin.
    pairings: Pairings,
}

type Shared = Arc<App>;

const MAX_BUILD: usize = 192 * 1024 * 1024;

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error": message}))).into_response()
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(str::trim)
}

/// Every request: LAN client, allowed Host, same-origin for anything that changes state.
async fn guard(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if !app.config.client_allowed(peer.ip()) {
        return error(
            StatusCode::FORBIDDEN,
            "Only devices on your local network may connect",
        );
    }
    let path = request.uri().path().to_owned();
    // TVs connect by IP and port with their own token; the Host check protects browsers
    // against DNS rebinding (an attacker's name resolving to this server).
    let agent = path == "/api/agent"
        || (path.starts_with("/api/builds/")
            && *request.method() == Method::GET
            && bearer(request.headers()).is_some());
    if !agent && path != "/healthz" {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !host_allowed(&app.hosts, &host) {
            return error(
                StatusCode::MISDIRECTED_REQUEST,
                "Unknown host name: add it to SPLENDID_PUBLIC_URL",
            );
        }
        let changes = !matches!(*request.method(), Method::GET | Method::HEAD)
            || request.headers().contains_key(header::UPGRADE);
        if changes
            && let Some(origin) = request
                .headers()
                .get(header::ORIGIN)
                .and_then(|o| o.to_str().ok())
        {
            let origin_host = origin
                .split_once("://")
                .map(|(_, h)| h.to_ascii_lowercase());
            if origin_host.as_deref() != Some(host.as_str()) {
                return error(StatusCode::FORBIDDEN, "Cross-origin request refused");
            }
        }
    }
    if !token_allowed(&app, &request) {
        return refused(&path).await;
    }
    let mut response = next.run(request).await;
    let h = response.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'",
        ),
    );
    response
}

/// A configured name, or an IP literal (a rebinding attack needs a name it controls).
fn host_allowed(hosts: &[String], host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if hosts.iter().any(|h| h == host) {
        return true;
    }
    let bare = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    bare.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .is_ok()
}

/// The token every API request needs, checked in the guard: outside the concurrency limit and
/// before a handler reads a body, so a client without one can neither fill the request slots nor
/// make the server read its JSON or upload.
fn token_allowed(app: &App, request: &Request) -> bool {
    let path = request.uri().path();
    if !path.starts_with("/api/") {
        return true;
    }
    let headers = request.headers();
    let given = bearer(headers).unwrap_or("");
    let method = request.method();
    match path {
        "/api/agent" => app.store.device_for_token(given).is_some(),
        "/api/events" => store::same(subprotocol_token(headers), &app.admin),
        // A TV that found the server asks what it is, then asks to connect: no token yet.
        "/api/hello" => *method == Method::GET,
        "/api/pair" if *method == Method::POST => true,
        // It picks up the outcome (or takes the request back) with its request's secret.
        _ if matches!(*method, Method::GET | Method::DELETE) && pair_id(path).is_some() => {
            pair_id(path).is_some_and(|id| app.pairings.secret_ok(id, given))
        }
        _ if path.starts_with("/api/builds/") && *request.method() == Method::GET => {
            app.store.device_for_token(given).is_some() || store::same(given, &app.admin)
        }
        _ => store::same(given, &app.admin),
    }
}

/// A wrong token waits a second, but at most 32 wait at once; past that it is refused at once,
/// so the waits cannot pile up.
async fn refused(path: &str) -> Response {
    static WAITING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
    if let Ok(_permit) = WAITING.try_acquire() {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    let message = match path {
        "/api/agent" => "Unknown device token",
        _ if path.starts_with("/api/builds/") => "Unknown device",
        _ if pair_id(path).is_some() => "No such request: ask again from the TV",
        _ => "Pair this browser with the link from the server log",
    };
    error(StatusCode::UNAUTHORIZED, message)
}

/// The request id in `/api/pair/{id}` (and nothing below it).
fn pair_id(path: &str) -> Option<&str> {
    path.strip_prefix("/api/pair/")
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

/// The browser's token on its live connection: browsers cannot set headers on WebSockets, so it
/// travels as a subprotocol (`splendid`, `token.<admin token>`), never in the URL.
fn subprotocol_token(headers: &HeaderMap) -> &str {
    headers
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| {
            v.split(',')
                .map(str::trim)
                .find_map(|p| p.strip_prefix("token."))
        })
        .unwrap_or("")
}

/// Admin token check for the browser API; wrong tokens wait a second. The refusal is boxed: a
/// `Response` is large, and the check passes far more often than not.
async fn admin(app: &App, headers: &HeaderMap) -> Result<(), Box<Response>> {
    check_admin(app, bearer(headers).unwrap_or("")).await
}

async fn check_admin(app: &App, given: &str) -> Result<(), Box<Response>> {
    if store::same(given, &app.admin) {
        return Ok(());
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    Err(Box::new(error(
        StatusCode::UNAUTHORIZED,
        "Pair this browser with the link from the server log",
    )))
}

fn page(kind: &'static str, body: &'static str) -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, kind),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        body,
    )
}

async fn devices(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    let list: Vec<Value> = app
        .store
        .devices()
        .into_iter()
        .map(|d| {
            let mut state = app.hub.snapshot(&d.id);
            state["id"] = json!(d.id);
            state["name"] = json!(d.name);
            state["created"] = json!(d.created);
            state
        })
        .collect();
    Json(json!({"devices": list, "serverKey": app.server_key})).into_response()
}

#[derive(Deserialize)]
struct NewDevice {
    name: String,
}

async fn add_device(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<NewDevice>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    let name = body.name.trim();
    if name.is_empty() {
        return error(StatusCode::BAD_REQUEST, "Name the TV");
    }
    match app.store.add_device(name) {
        Ok((device, token)) => Json(json!({
            "id": device.id,
            "name": device.name,
            "token": token,
            "key": app.server_key,
            "url": app.config.public_urls.first(),
        }))
        .into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

async fn remove_device(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    match app.store.remove_device(&id) {
        Ok(true) => {
            app.hub.forget(&id);
            Json(json!({"removed": id})).into_response()
        }
        Ok(false) => error(StatusCode::NOT_FOUND, "No such TV"),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

fn known(app: &App, id: &str) -> bool {
    app.store.devices().iter().any(|d| d.id == id)
}

async fn device(State(app): State<Shared>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    if !known(&app, &id) {
        return error(StatusCode::NOT_FOUND, "No such TV");
    }
    let mut state = app.hub.snapshot(&id);
    state["history"] = app.hub.history(&id);
    state["historyDay"] = app.hub.history_day(&id);
    Json(state).into_response()
}

#[derive(Deserialize)]
struct LogQuery {
    source: LogSource,
}

async fn logs(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<LogQuery>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    Json(json!({"lines": app.hub.logs(&id, q.source)})).into_response()
}

#[derive(Deserialize)]
struct CommandBody {
    command: Command,
    #[serde(default)]
    confirm: bool,
}

async fn command(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<CommandBody>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    if !known(&app, &id) {
        return error(StatusCode::NOT_FOUND, "No such TV");
    }
    if body.command.destructive() && !body.confirm {
        return error(
            StatusCode::PRECONDITION_REQUIRED,
            "Confirm this action first",
        );
    }
    match &body.command {
        Command::Install { path, sha256 }
            if !(splendid_protocol::valid_build_path(path)
                && splendid_protocol::valid_sha256(sha256)) =>
        {
            return error(StatusCode::BAD_REQUEST, "Invalid build");
        }
        Command::Launch { app_id } if !splendid_protocol::valid_app_id(app_id) => {
            return error(StatusCode::BAD_REQUEST, "Invalid app id");
        }
        Command::Logs { lines, .. } if *lines > 5_000 => {
            return error(StatusCode::BAD_REQUEST, "At most 5000 lines");
        }
        Command::SetSettings { changes } => {
            if let Some(problem) = settings_problem(changes) {
                return error(StatusCode::BAD_REQUEST, &problem);
            }
        }
        _ => {}
    }
    let timeout = match body.command {
        Command::Install { .. } => Duration::from_secs(420),
        Command::Screenshot | Command::Rollback => Duration::from_secs(60),
        _ => Duration::from_secs(30),
    };
    match app.hub.request(&id, body.command, timeout).await {
        Ok(reply) if reply.ok => Json(json!({"ok": true, "result": reply.result})).into_response(),
        Ok(reply) => (
            StatusCode::BAD_GATEWAY,
            Json(json!({"ok": false, "error": reply.error.unwrap_or_else(|| "The TV refused".into())})),
        )
            .into_response(),
        Err(e) if e.contains("not connected") => error(StatusCode::SERVICE_UNAVAILABLE, &e),
        Err(e) => error(StatusCode::GATEWAY_TIMEOUT, &e),
    }
}

/// Why a settings change can't go to the TV. Ids this build doesn't know (a newer TV's) pass,
/// and need the page's confirmation; a known id must have a value the schema takes.
fn settings_problem(changes: &std::collections::BTreeMap<String, Value>) -> Option<String> {
    use splendid_protocol::settings;
    if changes.is_empty() {
        return Some("Nothing to change".into());
    }
    if changes.len() > settings::MAX_CHANGES {
        return Some(format!("At most {} changes at once", settings::MAX_CHANGES));
    }
    for (id, value) in changes {
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c);
        if id.is_empty() || id.len() > 64 || !id.chars().all(plain) {
            return Some("Invalid setting id".into());
        }
        if value.to_string().len() > 1024 {
            return Some("Setting value too large".into());
        }
        if let Some(setting) = settings::find(id)
            && !setting.is_action()
            && let Err(problem) = setting.check(value)
        {
            return Some(problem);
        }
    }
    None
}

#[derive(Deserialize)]
struct UploadQuery {
    name: String,
}

async fn upload(
    State(app): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<UploadQuery>,
    body: Body,
) -> Response {
    // The token is checked before a single byte of the body is read.
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    let Some(path) = app.store.build_path(&q.name) else {
        return error(StatusCode::BAD_REQUEST, "Use a plain .ipk file name");
    };
    match receive_build(body, &path).await {
        Ok((size, sha256)) => Json(json!({
            "name": q.name,
            "path": format!("/api/builds/{}", q.name),
            "size": size,
            "sha256": sha256,
        }))
        .into_response(),
        Err((status, message)) => error(status, &message),
    }
}

/// Streams an upload to a private temporary file beside `path` (never more than `MAX_BUILD`
/// bytes, never all in memory), hashing as it goes; renamed into place only when complete.
async fn receive_build(
    body: Body,
    path: &std::path::Path,
) -> Result<(usize, String), (StatusCode, String)> {
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;
    let internal = |e: std::io::Error| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    let tmp = path.with_extension(format!("upload-{}", store::random_token(6)));
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true).mode(0o600);
    let mut file = options.open(&tmp).await.map_err(internal)?;
    let mut stream = body.into_data_stream();
    let mut hash = Sha256::new();
    let mut size = 0usize;
    let mut head = Vec::with_capacity(8);
    let result = async {
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
            size += chunk.len();
            if size > MAX_BUILD {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "The build is too large".to_owned(),
                ));
            }
            if head.len() < 8 {
                head.extend_from_slice(&chunk[..chunk.len().min(8 - head.len())]);
                // An ipk is an ar archive: refuse anything else early.
                if !b"!<arch>\n".starts_with(&head) {
                    return Err((StatusCode::BAD_REQUEST, "Not an .ipk package".to_owned()));
                }
            }
            hash.update(&chunk);
            file.write_all(&chunk).await.map_err(internal)?;
        }
        if head.len() < 8 {
            return Err((StatusCode::BAD_REQUEST, "Not an .ipk package".to_owned()));
        }
        file.sync_all().await.map_err(internal)?;
        tokio::fs::rename(&tmp, path).await.map_err(internal)?;
        Ok((size, format!("{:x}", hash.finalize())))
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&tmp).await;
    }
    result
}

async fn builds(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    Json(json!({"builds": app.store.builds()})).into_response()
}

async fn remove_build(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    match app.store.build_path(&name).map(std::fs::remove_file) {
        Some(Ok(())) => Json(json!({"removed": name})).into_response(),
        _ => error(StatusCode::NOT_FOUND, "No such build"),
    }
}

/// A TV (device token) or a browser (admin token) downloads a build.
async fn download(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    let token = bearer(&headers).unwrap_or("");
    if app.store.device_for_token(token).is_none() && !store::same(token, &app.admin) {
        tokio::time::sleep(Duration::from_secs(1)).await;
        return error(StatusCode::UNAUTHORIZED, "Unknown device");
    }
    let Some(path) = app.store.build_path(&name) else {
        return error(StatusCode::BAD_REQUEST, "Invalid build name");
    };
    let file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(_) => return error(StatusCode::NOT_FOUND, "No such build"),
    };
    let size = file.metadata().await.map(|m| m.len()).unwrap_or(0);
    (
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.debian.binary-package".to_owned(),
            ),
            (header::CONTENT_LENGTH, size.to_string()),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(file)),
    )
        .into_response()
}

async fn agent(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let token = bearer(&headers).unwrap_or("").to_owned();
    let Some(device) = app.store.device_for_token(&token) else {
        tokio::time::sleep(Duration::from_secs(1)).await;
        return error(StatusCode::UNAUTHORIZED, "Unknown device token");
    };
    // A screenshot is the largest frame a TV sends (a few MB of base64).
    ws.max_message_size(16 * 1024 * 1024)
        .on_upgrade(move |socket| serve_agent(app, device.id, peer.ip(), socket))
}

async fn serve_agent(app: Shared, device: String, address: std::net::IpAddr, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    // The first frame must be a compatible Hello.
    let hello = match tokio::time::timeout(Duration::from_secs(20), stream.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<AgentMessage>(&text).ok(),
        _ => None,
    };
    let Some(AgentMessage::Hello(hello)) = hello else {
        let _ = sink.send(Message::Close(None)).await;
        return;
    };
    if hello.protocol != PROTOCOL {
        eprintln!(
            "splendid-server: {device} speaks protocol {} (server {PROTOCOL}); update it",
            hello.protocol
        );
        let _ = sink.send(Message::Close(None)).await;
        return;
    }
    // Requests are signed over the TV's id and this nonce: both must be plain and present.
    let plain = |s: &str| (8..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic());
    if !plain(&hello.nonce) || !plain(&hello.device_id) {
        let _ = sink.send(Message::Close(None)).await;
        return;
    }
    let (generation, mut outgoing) = app.hub.connect(&device, &hello, address);
    app.hub.on_message(&device, AgentMessage::Hello(hello));
    eprintln!("splendid-server: {device} connected");
    // The writer ends when the hub drops this connection (TV removed, or a newer connection).
    let mut writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            let Ok(text) = serde_json::to_string(&message) else {
                continue;
            };
            if sink.send(Message::Text(text.into())).await.is_err() {
                return;
            }
        }
        let _ = sink.send(Message::Close(None)).await;
    });
    loop {
        tokio::select! {
            _ = &mut writer => break,
            frame = tokio::time::timeout(Duration::from_secs(90), stream.next()) => match frame {
                Ok(Some(Ok(Message::Text(text)))) => match serde_json::from_str::<AgentMessage>(&text) {
                    Ok(AgentMessage::Hello(_)) => {}
                    Ok(message) => app.hub.on_message(&device, message),
                    Err(e) => eprintln!("splendid-server: {device} sent an unknown frame: {e}"),
                },
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) | Err(_) => break,
                Ok(Some(Ok(_))) => {}
            },
        }
    }
    writer.abort();
    app.hub.disconnect(&device, generation);
    eprintln!("splendid-server: {device} disconnected");
}

/// Browser live updates. Browsers cannot set headers on WebSockets, so the token travels as a
/// subprotocol (`splendid`, `token.<admin token>`), never in the URL; the guard checks Origin.
async fn events(State(app): State<Shared>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let given = subprotocol_token(&headers).to_owned();
    if let Err(r) = check_admin(&app, &given).await {
        return *r;
    }
    ws.protocols(["splendid"])
        .on_upgrade(move |mut socket| async move {
            let mut events = app.hub.events.subscribe();
            loop {
                tokio::select! {
                    event = events.recv() => match event {
                        Ok(event) => {
                            if socket.send(Message::Text(event.to_string().into())).await.is_err() {
                                break;
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    },
                    incoming = socket.recv() => match incoming {
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                        _ => {}
                    },
                }
            }
        })
}

/// What a TV that found this server sees first: that it is a Splendid server, and the address
/// TVs should use.
async fn hello(State(app): State<Shared>) -> Response {
    Json(ServerHello {
        service: splendid_protocol::pairing::SERVICE_NAME.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        url: app.config.public_urls.first().cloned(),
    })
    .into_response()
}

/// A TV asks to connect. It waits on the page (with the code the TV shows) until an admin
/// approves or denies it.
async fn ask_to_pair(
    State(app): State<Shared>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    Json(body): Json<PairRequest>,
) -> Response {
    match app.pairings.open(peer.ip(), &app.server_key, &body) {
        Ok((id, secret)) => {
            eprintln!("splendid-server: {} asks to connect", peer.ip());
            app.hub.notify("pairing", json!({"status": "waiting"}));
            Json(PairOpened {
                id,
                secret,
                key: app.server_key.clone(),
            })
            .into_response()
        }
        Err(Refusal::Busy) => error(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many TVs are asking to connect: approve or deny them on the server's page first",
        ),
        Err(Refusal::Invalid(message)) => error(StatusCode::BAD_REQUEST, message),
    }
}

/// The TV that asked picks up the outcome (the guard checked its secret).
async fn pair_state(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    match app.pairings.poll(&id, bearer(&headers).unwrap_or("")) {
        Some(state) => Json(state).into_response(),
        None => error(
            StatusCode::NOT_FOUND,
            "No such request: ask again from the TV",
        ),
    }
}

/// The TV that asked stopped asking (Back on the TV): the request leaves the page.
async fn withdraw_pair(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if !app.pairings.withdraw(&id, bearer(&headers).unwrap_or("")) {
        return error(
            StatusCode::NOT_FOUND,
            "No such request: ask again from the TV",
        );
    }
    app.hub.notify("pairing", json!({"status": "withdrawn"}));
    Json(json!({"withdrawn": id})).into_response()
}

async fn pair_requests(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    Json(json!({"requests": app.pairings.list()})).into_response()
}

#[derive(Deserialize)]
struct Approval {
    #[serde(default)]
    name: Option<String>,
}

/// An admin approves a TV's request: it becomes a device, and its token waits for the TV.
async fn approve_pair(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Approval>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    let Some(asked) = app.pairings.pending_name(&id) else {
        return error(StatusCode::NOT_FOUND, "This request is no longer waiting");
    };
    let name = body
        .name
        .map(|n| splendid_protocol::pairing::clean_text(&n, 64))
        .filter(|n| !n.is_empty())
        .unwrap_or(asked);
    let (device, token) = match app.store.add_device(&name) {
        Ok(added) => added,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    };
    // It expired or was decided meanwhile: the device must not stay without its TV.
    if !app.pairings.approve(&id, token) {
        let _ = app.store.remove_device(&device.id);
        return error(StatusCode::NOT_FOUND, "This request is no longer waiting");
    }
    eprintln!("splendid-server: {} approved as {}", device.name, device.id);
    app.hub.notify(
        "pairing",
        json!({"status": "approved", "device": device.id}),
    );
    Json(json!({"id": device.id, "name": device.name})).into_response()
}

async fn deny_pair(
    State(app): State<Shared>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    if !app.pairings.deny(&id) {
        return error(StatusCode::NOT_FOUND, "This request is no longer waiting");
    }
    app.hub.notify("pairing", json!({"status": "denied"}));
    Json(json!({"denied": id})).into_response()
}

/// LG TVs on the local network (SSDP), each marked with the TV it is connected as, if any.
async fn scan_network(State(app): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(r) = admin(&app, &headers).await {
        return *r;
    }
    let found = scan::find_tvs(Duration::from_secs(3)).await;
    let devices = app.store.devices();
    let waiting: Vec<String> = app
        .pairings
        .list()
        .iter()
        .filter_map(|r| r["address"].as_str().map(str::to_owned))
        .collect();
    let tvs: Vec<Value> = found
        .into_iter()
        .map(|tv| {
            let paired = devices
                .iter()
                .find(|d| app.hub.snapshot(&d.id)["address"].as_str() == Some(tv.address.as_str()));
            json!({
                "address": tv.address,
                "name": tv.name,
                "model": tv.model,
                "device": paired.map(|d| &d.id),
                "deviceName": paired.map(|d| &d.name),
                "waiting": waiting.contains(&tv.address),
            })
        })
        .collect();
    Json(json!({"tvs": tvs})).into_response()
}

fn router(app: Shared) -> Router {
    Router::new()
        .route(
            "/",
            get(|| async { page("text/html; charset=utf-8", INDEX) }),
        )
        .route(
            "/app.js",
            get(|| async { page("text/javascript; charset=utf-8", SCRIPT) }),
        )
        .route(
            "/settings.js",
            get(|| async { page("text/javascript; charset=utf-8", SETTINGS_SCRIPT) }),
        )
        .route(
            "/metrics.js",
            get(|| async { page("text/javascript; charset=utf-8", METRICS_SCRIPT) }),
        )
        .route(
            "/app.css",
            get(|| async { page("text/css; charset=utf-8", STYLE) }),
        )
        .route("/healthz", get(|| async { "ok" }))
        .route("/api/agent", get(agent))
        .route("/api/events", get(events))
        .route("/api/devices", get(devices).post(add_device))
        .route("/api/devices/{id}", get(device).delete(remove_device))
        .route("/api/devices/{id}/logs", get(logs))
        .route("/api/devices/{id}/command", post(command))
        .route("/api/hello", get(hello))
        .route(
            "/api/pair",
            get(pair_requests)
                .post(ask_to_pair)
                .layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .route("/api/pair/{id}", get(pair_state).delete(withdraw_pair))
        .route("/api/pair/{id}/approve", post(approve_pair))
        .route("/api/pair/{id}/deny", post(deny_pair))
        .route("/api/scan", get(scan_network))
        .route(
            "/api/builds",
            get(builds)
                .post(upload)
                .layer(DefaultBodyLimit::max(MAX_BUILD)),
        )
        .route(
            "/api/builds/{name}",
            get(download).merge(delete(remove_build)),
        )
        // At most 64 requests at a time, each finished within 5 minutes (a large build over a slow
        // link); WebSockets are past this once upgraded.
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(300),
        ))
        .layer(tower::limit::ConcurrencyLimitLayer::new(64))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

/// `splendid-server healthcheck`: Docker's HEALTHCHECK in an image without curl or a shell.
fn healthcheck() -> ! {
    use std::io::{Read, Write};
    let port: u16 = std::env::var("SPLENDID_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(5299);
    let listen: std::net::IpAddr = std::env::var("SPLENDID_LISTEN")
        .ok()
        .and_then(|l| l.parse().ok())
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
    let host = if listen.is_unspecified() {
        std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
    } else {
        listen
    };
    let ok =
        std::net::TcpStream::connect_timeout(&SocketAddr::new(host, port), Duration::from_secs(3))
            .and_then(|mut s| {
                s.set_read_timeout(Some(Duration::from_secs(3)))?;
                s.write_all(b"GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n")?;
                let mut reply = String::new();
                s.read_to_string(&mut reply)?;
                Ok(reply.starts_with("HTTP/1.0 200") || reply.starts_with("HTTP/1.1 200"))
            })
            .unwrap_or(false);
    std::process::exit(if ok { 0 } else { 1 });
}

#[tokio::main]
async fn main() {
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        healthcheck();
    }
    let config = match Config::from_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("splendid-server: {e}");
            std::process::exit(2);
        }
    };
    let store = Store::open(&config.data).unwrap_or_else(|e| {
        eprintln!("splendid-server: cannot use {}: {e}", config.data.display());
        std::process::exit(2);
    });
    let admin = store
        .admin_token(config.token.as_deref())
        .unwrap_or_else(|e| {
            eprintln!("splendid-server: cannot keep the admin token: {e}");
            std::process::exit(2);
        });
    let key = store.signing_key().unwrap_or_else(|e| {
        eprintln!("splendid-server: cannot keep the signing key: {e}");
        std::process::exit(2);
    });
    let server_key = key.public_hex();
    let hosts = config.allowed_hosts();
    let addr = SocketAddr::new(config.listen, config.port);
    println!("Splendid server {} on {addr}", env!("CARGO_PKG_VERSION"));
    println!("Server key (TVs pin it when paired): {server_key}");
    let urls = if config.public_urls.is_empty() {
        vec![format!("http://localhost:{}", config.port)]
    } else {
        config.public_urls.clone()
    };
    // A token you set yourself is never printed; the generated one is, as the pairing link.
    if config.token.is_none() {
        for url in &urls {
            println!("Pair a browser: {url}/#/pair?token={admin}");
        }
    } else {
        println!(
            "Pair a browser with the token in SPLENDID_TOKEN: {}/#/pair",
            urls[0]
        );
    }
    if config.public_urls.is_empty() {
        println!(
            "Set SPLENDID_PUBLIC_URL to the address you open it at (e.g. http://nas.local:{}).",
            config.port
        );
    }
    let app = Arc::new(App {
        config,
        store,
        hub: Hub::new(key),
        admin,
        hosts,
        server_key,
        pairings: Pairings::default(),
    });
    if let Some(mqtt) = app.config.mqtt.clone() {
        tokio::spawn(bridge::run(app.clone(), mqtt));
    }
    // Announced so TVs find the server by themselves; not when only this machine may connect.
    let _announced = (!app.config.listen.is_loopback())
        .then(|| {
            announce::start(
                app.config.port,
                app.config.public_urls.first().map(String::as_str),
                &app.server_key,
            )
        })
        .flatten();
    let pinger = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(30)).await;
            pinger.hub.ping_all();
        }
    });
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("splendid-server: cannot listen on {addr}: {e}");
            std::process::exit(2);
        });
    axum::serve(
        listener,
        router(app).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {},
            _ = term.recv() => {},
        }
    })
    .await
    .unwrap_or_else(|e| eprintln!("splendid-server: {e}"));
}

#[cfg(test)]
mod tests;
