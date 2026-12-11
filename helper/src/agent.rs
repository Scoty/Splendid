//! The remote agent: an outbound WebSocket from the TV to a Splendid server.
//!
//! Configured in `/var/lib/splendid/agent.json` (`splendidctl remote set URL TOKEN KEY`):
//! `{"url": "https://splendid.example:5299", "token": "...", "serverKey": "...", "deviceId": "...",
//! "enabled": true}`. The TV connects out, so the server needs no route to the TV. Only the typed
//! commands of [`splendid_protocol::Command`] exist, and the TV obeys a request only when the
//! server key pinned at pairing signed it for this TV and this connection (`request_message`):
//! someone who can see or answer the traffic (plain HTTP on a LAN) cannot command the TV.
//! Takeover changes are handed to the supervisor through its request file so they never race.
use crate::{
    APP, Result, safety,
    system::{self, System},
};
use base64::Engine;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use splendid_protocol::{
    AgentMessage, Command, Hello, LogSource, PROTOCOL, Reply, ServerMessage, Telemetry,
};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    net::TcpStream,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use tungstenite::{Message, client::IntoClientRequest, stream::MaybeTlsStream};

pub const LAUNCHER_LOG: &str = "/var/run/splendid/inbox/launcher.log";
/// Splendid's settings folders (src/storage.rs `tv_path`), in the order the launcher probes them.
pub const PREFERENCE_DIRS: [&str; 3] = [
    "/media/developer/uk.scoty.splendid",
    "/media/developer/temp/uk.scoty.splendid",
    "/media/internal/.uk.scoty.splendid",
];

pub fn log_path(source: LogSource) -> &'static str {
    match source {
        LogSource::Launcher => LAUNCHER_LOG,
        LogSource::Supervisor => safety::LOG,
        LogSource::Boot => crate::BOOT_LOG,
        LogSource::System => "/var/log/messages",
    }
}

/// `https://host:port/base` -> `wss://host:port/base/api/agent`.
pub fn socket_url(base: &str) -> Result<String> {
    let mut url = url::Url::parse(base).map_err(|e| format!("Server address: {e}"))?;
    let scheme = match url.scheme() {
        "https" | "wss" => "wss",
        "http" | "ws" => "ws",
        _ => return Err("Server address must start with http:// or https://".into()),
    };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid server address")?;
    let path = format!("{}/api/agent", url.path().trim_end_matches('/'));
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

/// The last `lines` lines of a file, reading at most the last 1 MiB.
pub fn tail(system: &impl System, path: &str, lines: usize) -> Result<Vec<String>> {
    let mut file =
        system::open_read(&system.path(Path::new(path))).map_err(|e| format!("{path}: {e}"))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err(format!("{path}: not a regular file"));
    }
    let len = metadata.len();
    let start = len.saturating_sub(1024 * 1024);
    file.seek(SeekFrom::Start(start))
        .map_err(|e| e.to_string())?;
    let mut bytes = vec![];
    file.take(1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&bytes);
    let all: Vec<&str> = text.lines().collect();
    let skip = all.len().saturating_sub(lines.min(5_000));
    Ok(all[skip..].iter().map(|s| s.to_string()).collect())
}

/// Follows a file like `tail -f`, surviving rotation (size shrink).
#[derive(Default)]
pub struct Follower {
    offsets: HashMap<LogSource, u64>,
}

impl Follower {
    pub fn start(&mut self, system: &impl System, source: LogSource) {
        let len = std::fs::metadata(system.path(Path::new(log_path(source))))
            .map(|m| m.len())
            .unwrap_or(0);
        self.offsets.insert(source, len);
    }
    pub fn stop(&mut self, source: LogSource) {
        self.offsets.remove(&source);
    }
    pub fn poll(&mut self, system: &impl System) -> Vec<(LogSource, Vec<String>)> {
        let mut out = vec![];
        for (source, offset) in self.offsets.iter_mut() {
            let path = system.path(Path::new(log_path(*source)));
            let Ok(mut file) = system::open_read(&path) else {
                continue;
            };
            let Ok(metadata) = file
                .metadata()
                .map_err(|_| ())
                .and_then(|m| if m.is_file() { Ok(m) } else { Err(()) })
            else {
                continue;
            };
            let len = metadata.len();
            if len < *offset {
                *offset = 0;
            }
            if len == *offset {
                continue;
            }
            let _ = file.seek(SeekFrom::Start(*offset));
            let mut bytes = vec![];
            let _ = file.take(256 * 1024).read_to_end(&mut bytes);
            // Only whole lines; the rest is read next time.
            let Some(end) = bytes.iter().rposition(|b| *b == b'\n') else {
                continue;
            };
            *offset += end as u64 + 1;
            let lines: Vec<String> = String::from_utf8_lossy(&bytes[..end])
                .lines()
                .map(str::to_owned)
                .collect();
            for chunk in lines.chunks(200) {
                out.push((*source, chunk.to_vec()));
            }
        }
        out
    }
}

pub(crate) fn preferences_path(system: &impl System) -> Option<String> {
    PREFERENCE_DIRS
        .iter()
        .map(|d| format!("{d}/preferences.json"))
        .find(|p| system::exists(system, p))
}

/// Sign-in secrets in preferences.json, as (section, key). get-preferences sends them to the
/// server's page as [`KEPT`]; set-preferences puts the TV's own value back wherever it gets
/// [`KEPT`], so a round trip through the page keeps the sign-ins without ever showing them.
const SECRETS: [(&str, &str); 5] = [
    ("jellyfin", "token"),
    ("plex", "account_token"),
    ("plex", "server_token"),
    ("youtube", "client_secret"),
    ("youtube", "refresh_token"),
];
pub const KEPT: &str = "(kept on the TV)";

/// The preferences with every sign-in secret replaced by [`KEPT`].
pub fn redact_secrets(mut preferences: Value) -> Value {
    for (section, key) in SECRETS {
        if let Some(value) = preferences.get_mut(section).and_then(|s| s.get_mut(key))
            && value.as_str().is_some_and(|v| !v.is_empty())
        {
            *value = Value::from(KEPT);
        }
    }
    preferences
}

/// Puts the secrets from `current` back wherever `incoming` says [`KEPT`] (or clears them when
/// the TV has none). Any other value, an empty one included, is taken as given.
pub fn restore_secrets(incoming: &mut Value, current: Option<&Value>) {
    for (section, key) in SECRETS {
        let Some(value) = incoming.get_mut(section).and_then(|s| s.get_mut(key)) else {
            continue;
        };
        if value.as_str() == Some(KEPT) {
            *value = current
                .and_then(|c| c.get(section))
                .and_then(|s| s.get(key))
                .filter(|v| v.is_string())
                .cloned()
                .unwrap_or_else(|| Value::from(""));
        }
    }
}

fn request_supervisor(system: &impl System, word: &str) -> Result<Value> {
    if safety::supervisor_pid(system).is_none() {
        return Err("The safety-net supervisor is not running".into());
    }
    system::write(
        system,
        safety::REQUEST,
        format!("{word}\n").as_bytes(),
        0o644,
    )?;
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(250));
        if !system::exists(system, safety::REQUEST) {
            return Ok(safety::status(system));
        }
    }
    Err("The supervisor did not pick up the request".into())
}

fn screenshot(system: &impl System) -> Result<Value> {
    // Unpredictable: the capture service writes it, and /tmp is shared.
    let path = format!("/tmp/splendid-shot-{}.png", random_hex(12));
    let param = json!({"path": path, "method": "DISPLAY", "format": "PNG"});
    let taken = system::luna(
        system,
        "com.webos.service.capture",
        "executeOneShot",
        &param,
    )
    .and_then(crate::accepted)
    .or_else(|_| {
        system::luna(
            system,
            "com.webos.service.tv.capture",
            "executeOneShot",
            &param,
        )
        .and_then(crate::accepted)
    })
    .or_else(|_| {
        let mut sized = param.clone();
        sized["width"] = json!(1920);
        sized["height"] = json!(1080);
        system::luna(
            system,
            "com.webos.service.tv.capture",
            "executeOneShot",
            &sized,
        )
        .and_then(crate::accepted)
    });
    let result = taken.and_then(|_| system::read(system, &path, 32 * 1024 * 1024));
    let _ = system::remove(system, &path);
    let png = result?;
    Ok(json!({"png": base64::engine::general_purpose::STANDARD.encode(png)}))
}

/// Downloads a build from the server, verifies it and installs it with appinstalld. The safety
/// net then treats it as a trial build (rolled back automatically if it crash-loops).
fn install(
    system: &impl System,
    base: &str,
    token: &str,
    path: &str,
    sha256: &str,
) -> Result<Value> {
    if !splendid_protocol::valid_build_path(path) || !splendid_protocol::valid_sha256(sha256) {
        return Err("Invalid build reference".into());
    }
    let url = format!("{}{path}", base.trim_end_matches('/'));
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .get(&url)
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| format!("Download: {e}"))?;
    if response.status().as_u16() != 200 {
        return Err(format!("Download: HTTP {}", response.status()));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(256 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("Download: {e}"))?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != sha256.to_ascii_lowercase() {
        return Err(format!(
            "Checksum mismatch: expected {sha256}, got {actual}"
        ));
    }
    install_verified(system, &bytes, "splendid")
}

/// Hands checked package bytes to appinstalld, which reads the package by its path. The usual
/// place, /media/developer/temp, may be writable by other users, who could then swap the file
/// between the check and the install. So the package goes in a new folder with a random name that
/// only root can write, and the result is refused if that folder or the file was replaced while
/// the installer ran.
pub(crate) fn install_verified(system: &impl System, bytes: &[u8], name: &str) -> Result<Value> {
    const TEMP: &str = "/media/developer/temp";
    system::mkdir(system, TEMP)?;
    let dir = format!("{TEMP}/splendid-{}", random_hex(8));
    let real = system.path(Path::new(&dir));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o755);
    builder
        .create(&real)
        .map_err(|e| format!("{}: {e}", real.display()))?;
    let identity = |path: &Path| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            std::fs::symlink_metadata(path)
                .ok()
                .map(|m| (m.is_dir(), m.dev(), m.ino()))
        }
        #[cfg(not(unix))]
        {
            std::fs::symlink_metadata(path)
                .ok()
                .map(|m| (m.is_dir(), 0, 0))
        }
    };
    let created = identity(&real);
    let file = format!("{dir}/{name}.ipk");
    let result =
        system::write(system, &file, bytes, 0o644).and_then(|()| install_ipk(system, &file));
    let ours = identity(&real) == created;
    let unchanged =
        ours && system::read(system, &file, bytes.len() + 1).is_ok_and(|now| now == bytes);
    if ours {
        let _ = system::remove_tree(system, &dir);
    }
    match result {
        Ok(_) if !unchanged => {
            Err("The package was replaced while it installed: install it again".into())
        }
        other => other,
    }
}

pub(crate) fn install_ipk(system: &impl System, file: &str) -> Result<Value> {
    let payload = json!({"id": "com.ares.defaultName", "ipkUrl": file, "subscribe": true});
    let output = system.run(
        "/usr/bin/luna-send",
        &[
            "-i".into(),
            "-w".into(),
            "180000".into(),
            "luna://com.webos.appInstallService/dev/install".into(),
            payload.to_string(),
        ],
        Duration::from_secs(200),
        1024 * 1024,
    );
    // luna-send -i only ends at the deadline; the replies are judged from what it printed.
    let stdout = match output {
        Ok(o) => o.stdout,
        Err(e) if e.contains("timed out") => return Err("Install did not finish in time".into()),
        Err(e) => return Err(e),
    };
    install_outcome(&String::from_utf8_lossy(&stdout))
}

/// Judges appinstalld's reply stream: an error anywhere fails, a final "installed" succeeds.
pub fn install_outcome(stream: &str) -> Result<Value> {
    let mut installed = false;
    for value in serde_json::Deserializer::from_str(stream).into_iter::<Value>() {
        let Ok(reply) = value else { break };
        let details = &reply["details"];
        if reply["returnValue"] == false || details.get("errorCode").is_some() {
            return Err(reply["errorText"]
                .as_str()
                .or(details["reason"].as_str())
                .unwrap_or("Install failed")
                .to_owned());
        }
        if details["state"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("installed"))
        {
            installed = true;
        }
    }
    if installed {
        Ok(json!({"installed": true}))
    } else {
        Err("appinstalld did not report completion".into())
    }
}

/// Runs one command. `base`/`token` are needed only for `install`.
pub fn execute(system: &impl System, command: &Command, base: &str, token: &str) -> Result<Value> {
    match command {
        Command::Status => Ok(safety::status(system)),
        Command::Telemetry => system::json(system, safety::TELEMETRY),
        Command::Logs { source, lines } => {
            Ok(json!({"lines": tail(system, log_path(*source), *lines)?}))
        }
        Command::Follow { .. } => Ok(json!({})),
        Command::Restart => request_supervisor(system, "restart"),
        Command::LgHome => request_supervisor(system, "lg-home"),
        Command::Stock => request_supervisor(system, "stock"),
        Command::Resume => request_supervisor(system, "resume"),
        Command::Rollback => request_supervisor(system, "rollback"),
        Command::Key { key } => crate::accepted(system::luna(
            system,
            "com.webos.service.networkinput",
            "test/sendKeyCode",
            &json!({"keyCode": key.code()}),
        )?),
        Command::Screenshot => screenshot(system),
        Command::Install { path, sha256 } => install(system, base, token, path, sha256),
        Command::GetPreferences => {
            let path = preferences_path(system).ok_or("No preferences saved yet")?;
            let preferences = redact_secrets(system::json(system, &path)?);
            Ok(json!({"path": path, "preferences": preferences}))
        }
        Command::SetPreferences { preferences } => {
            if !preferences.is_object() {
                return Err("Preferences must be a JSON object".into());
            }
            let current = preferences_path(system).and_then(|p| system::json(system, &p).ok());
            let mut preferences = preferences.clone();
            restore_secrets(&mut preferences, current.as_ref());
            let path = save_preferences(system, &preferences)?;
            // Restart the launcher so it reads the new file.
            let _ = request_supervisor(system, "restart");
            Ok(json!({"path": path}))
        }
        Command::Launch { app_id } => {
            if !splendid_protocol::valid_app_id(app_id) {
                return Err("Invalid app id".into());
            }
            crate::accepted(system::luna(
                system,
                "com.webos.applicationManager",
                "launch",
                &json!({"id": app_id}),
            )?)
        }
        Command::Reboot => {
            // The boot after it comes back on Splendid's Home (see `safety::RESTARTED`).
            let _ = system::write(system, safety::RESTARTED, b"", 0o644);
            system::command(system, "/bin/sync", &[])?;
            system::command(system, "/sbin/reboot", &[])?;
            Ok(json!({}))
        }
        Command::GetSettings => crate::settings::get(system),
        Command::SetSettings { changes } => crate::settings::set(system, changes),
        Command::Metrics => {
            let mut reader = crate::metrics::shared()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            serde_json::to_value(reader.read(system)).map_err(|e| e.to_string())
        }
        Command::WatchTime => {
            serde_json::to_value(crate::watch::read(system)).map_err(|e| e.to_string())
        }
    }
}

/// Writes preferences.json (at most 1 MiB) where the launcher keeps it, keeping the file's
/// owner (the app user's, so the launcher can still replace it). Returns its path.
pub(crate) fn save_preferences(system: &impl System, preferences: &Value) -> Result<String> {
    let bytes = serde_json::to_vec_pretty(preferences).map_err(|e| e.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("Preferences are larger than 1 MiB".into());
    }
    let path = preferences_path(system)
        .unwrap_or_else(|| format!("{}/preferences.json", PREFERENCE_DIRS[0]));
    #[cfg(unix)]
    let owner = {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(system.path(Path::new(&path)))
            .ok()
            .filter(|m| m.is_file())
            .map(|m| (m.uid(), m.gid()))
    };
    #[cfg(not(unix))]
    let owner = None;
    system::write_owned(system, &path, &bytes, 0o600, owner)?;
    Ok(path)
}

/// A request is obeyed only when the pinned server key signed it for this TV and this connection,
/// with an id above every one already obeyed on it (no replays within the connection).
pub fn signed_by_server(
    key: &str,
    device_id: &str,
    nonce: &str,
    last_id: u64,
    id: u64,
    command: &Command,
    signature: &str,
) -> bool {
    id > last_id
        && splendid_protocol::verify_hex(
            key,
            &splendid_protocol::request_message(device_id, nonce, id, command),
            signature,
        )
}

/// Fresh random hex (from the kernel); a time-and-pid digest only if that cannot be read.
pub(crate) fn random_hex(bytes: usize) -> String {
    use std::io::Read;
    let mut buf = vec![0u8; bytes];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_err()
    {
        let seed = format!(
            "{}{:?}{:?}",
            std::process::id(),
            Instant::now(),
            std::time::SystemTime::now()
        );
        buf = Sha256::digest(seed.as_bytes())[..bytes.min(32)].to_vec();
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

fn hello(system: &impl System, device_id: &str, nonce: &str) -> Hello {
    let model = system::luna(
        system,
        "com.webos.service.tv.systemproperty",
        "getSystemInfo",
        &json!({"keys": ["modelName"]}),
    )
    .ok()
    .and_then(|r| r["modelName"].as_str().map(str::to_owned));
    Hello {
        protocol: PROTOCOL,
        device_id: device_id.into(),
        nonce: nonce.into(),
        model,
        webos: system::text(system, "/etc/starfish-release"),
        app_version: crate::app_dir(system).and_then(|d| safety::installed_version(system, &d)),
        helper_version: env!("CARGO_PKG_VERSION").into(),
        commands: Command::ALL.iter().map(|s| s.to_string()).collect(),
    }
}

type Socket = tungstenite::WebSocket<MaybeTlsStream<TcpStream>>;

fn set_timeout(socket: &mut Socket) {
    let timeout = Some(Duration::from_millis(500));
    match socket.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(timeout);
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(timeout);
        }
        _ => {}
    }
}

/// Connects with a time limit on every step: a server that takes the connection and then says
/// nothing would otherwise hold the agent forever (tungstenite's `connect` sets none). Writes keep
/// the limit afterwards; reads get the short poll of [`set_timeout`].
pub(crate) fn connect_bounded(
    request: tungstenite::handshake::client::Request,
    limit: Duration,
) -> Result<Socket> {
    use std::net::ToSocketAddrs;
    let uri = request.uri();
    let host = uri
        .host()
        .ok_or("No server address")?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let port = uri
        .port_u16()
        .unwrap_or(if uri.scheme_str() == Some("wss") {
            443
        } else {
            80
        });
    let stream = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find_map(|address| TcpStream::connect_timeout(&address, limit).ok())
        .ok_or("Server did not answer")?;
    stream
        .set_read_timeout(Some(limit))
        .and_then(|()| stream.set_write_timeout(Some(limit)))
        .map_err(|e| e.to_string())?;
    match tungstenite::client_tls_with_config(request, stream, None, None) {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::HandshakeError::Failure(e)) => Err(e.to_string()),
        Err(tungstenite::HandshakeError::Interrupted(_)) => Err("Server did not answer".into()),
    }
}

fn send(socket: &mut Socket, message: &AgentMessage) -> bool {
    serde_json::to_string(message).is_ok_and(|text| socket.send(Message::Text(text.into())).is_ok())
}

/// `splendid-helper agent`: connects, serves, reconnects with backoff. Exits only when the
/// configuration is removed or disabled.
pub fn run(system: &(impl System + Sync)) -> Result<()> {
    system::root(system)?;
    let mut backoff = 2u64;
    loop {
        let config = system::json(system, safety::AGENT_CONFIG)?;
        if config["enabled"] == false {
            return Ok(());
        }
        let base = config["url"]
            .as_str()
            .ok_or("No server address")?
            .to_owned();
        let token = config["token"]
            .as_str()
            .ok_or("No device token")?
            .to_owned();
        let device_id = config["deviceId"].as_str().unwrap_or(APP).to_owned();
        let key = config["serverKey"]
            .as_str()
            .filter(|k| splendid_protocol::valid_public_key(k))
            .ok_or("No server key: pair the TV again (splendidctl remote set URL TOKEN KEY)")?
            .to_owned();
        let started = Instant::now();
        match session(system, &base, &token, &key, &device_id) {
            Ok(()) => {}
            Err(e) => safety::log(system, &format!("agent: {e}")),
        }
        if started.elapsed() > Duration::from_secs(60) {
            backoff = 2;
        }
        std::thread::sleep(Duration::from_secs(backoff));
        backoff = (backoff * 2).min(60);
    }
}

fn session(
    system: &(impl System + Sync),
    base: &str,
    token: &str,
    key: &str,
    device_id: &str,
) -> Result<()> {
    let mut request = socket_url(base)?
        .into_client_request()
        .map_err(|e| e.to_string())?;
    request.headers_mut().insert(
        "Authorization",
        format!("Bearer {token}")
            .parse()
            .map_err(|_| "Invalid device token")?,
    );
    let mut socket =
        connect_bounded(request, Duration::from_secs(15)).map_err(|e| format!("connect: {e}"))?;
    set_timeout(&mut socket);
    let nonce = random_hex(16);
    if !send(
        &mut socket,
        &AgentMessage::Hello(hello(system, device_id, &nonce)),
    ) {
        return Err("hello not sent".into());
    }
    let mut last_id = 0u64;
    safety::log(system, &format!("agent connected to {base}"));
    let (tx, rx) = mpsc::channel::<AgentMessage>();
    let mut follower = Follower::default();
    let mut last_status = Instant::now() - Duration::from_secs(60);
    let mut last_telemetry = Instant::now() - Duration::from_secs(60);
    let mut last_follow = Instant::now();
    std::thread::scope(|scope| -> Result<()> {
        loop {
            match socket.read() {
                Ok(Message::Text(text)) => match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(ServerMessage::Request {
                        id,
                        command,
                        signature,
                    }) => {
                        if !signed_by_server(
                            key, device_id, &nonce, last_id, id, &command, &signature,
                        ) {
                            safety::log(
                                system,
                                "agent: refused a request the paired server did not sign",
                            );
                            let _ = tx.send(AgentMessage::Reply(Reply {
                                id,
                                ok: false,
                                result: Value::Null,
                                error: Some("Refused: not signed by the paired server".into()),
                            }));
                            continue;
                        }
                        last_id = id;
                        if let Command::Follow { source, on } = &command {
                            if *on {
                                follower.start(system, *source);
                            } else {
                                follower.stop(*source);
                            }
                        }
                        let tx = tx.clone();
                        let (base, token) = (base.to_owned(), token.to_owned());
                        scope.spawn(move || {
                            let result = execute(system, &command, &base, &token);
                            let _ = tx.send(AgentMessage::Reply(match result {
                                Ok(result) => Reply {
                                    id,
                                    ok: true,
                                    result,
                                    error: None,
                                },
                                Err(error) => Reply {
                                    id,
                                    ok: false,
                                    result: Value::Null,
                                    error: Some(error),
                                },
                            }));
                        });
                    }
                    Ok(ServerMessage::Ping) => {}
                    Err(e) => safety::log(system, &format!("agent: unknown frame ignored: {e}")),
                },
                Ok(Message::Close(_)) => return Ok(()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(ref e))
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) => {}
                Err(e) => return Err(format!("read: {e}")),
            }
            while let Ok(message) = rx.try_recv() {
                if !send(&mut socket, &message) {
                    return Err("send failed".into());
                }
            }
            if last_telemetry.elapsed() >= Duration::from_secs(5) {
                last_telemetry = Instant::now();
                if let Ok(value) = system::json(system, safety::TELEMETRY)
                    && let Ok(telemetry) = serde_json::from_value::<Telemetry>(value)
                    && !send(&mut socket, &AgentMessage::Telemetry { telemetry })
                {
                    return Err("send failed".into());
                }
            }
            if last_status.elapsed() >= Duration::from_secs(10) {
                last_status = Instant::now();
                if !send(
                    &mut socket,
                    &AgentMessage::Status {
                        status: safety::status(system),
                    },
                ) {
                    return Err("send failed".into());
                }
            }
            if last_follow.elapsed() >= Duration::from_secs(1) {
                last_follow = Instant::now();
                for (source, lines) in follower.poll(system) {
                    if !send(&mut socket, &AgentMessage::Log { source, lines }) {
                        return Err("send failed".into());
                    }
                }
            }
        }
    })
}

/// Writes the agent configuration (root only, 0600: it holds the device token) with the server
/// key to pin.
pub fn configure(system: &impl System, url: &str, token: &str, key: &str) -> Result<Value> {
    socket_url(url)?;
    if token.len() < 16 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("The device token must be at least 16 printable characters".into());
    }
    if !splendid_protocol::valid_public_key(key) {
        return Err("The server key must be the 64 hex characters the server shows".into());
    }
    let device_id = system::json(system, safety::AGENT_CONFIG)
        .ok()
        .and_then(|c| c["deviceId"].as_str().map(str::to_owned))
        .unwrap_or_else(|| {
            let seed = format!(
                "{}{}{:?}",
                std::process::id(),
                system.uptime_ms(),
                Instant::now()
            );
            format!("tv-{:x}", Sha256::digest(seed.as_bytes()))[..19].to_owned()
        });
    system::mkdir(system, crate::STATE)?;
    let config = json!({
        "url": url,
        "token": token,
        "serverKey": key.to_ascii_lowercase(),
        "deviceId": device_id,
        "enabled": true
    });
    let bytes = serde_json::to_vec_pretty(&config).map_err(|e| e.to_string())?;
    system::write(system, safety::AGENT_CONFIG, &bytes, 0o600)?;
    safety::install_hook(system)?;
    Ok(json!({"deviceId": device_id, "url": url}))
}
