//! Pairing this TV with a Splendid server from the TV itself (Settings › System › Splendid as
//! Home › Splendid server), instead of `remote set` with a token over SSH.
//!
//! `remote pair URL` asks the server to connect (`splendid_protocol::pairing`) and puts the code
//! on [`BOARD`] for Settings to show; a detached `remote pair-wait` then asks how the request
//! stands until an admin approves or denies it on the server's page, and once approved sets the
//! agent up as `remote set` does. `remote pair-cancel` takes the request back.
//!
//! The request's secret, which picks up the device token, stays in [`SECRET`] (root only). Both
//! files are in the run directory, so nothing outlives a restart, and the secret goes as soon as
//! pairing ends.
use crate::{
    RUN, Result, agent,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use splendid_protocol::pairing::{self, PairOpened, PairState, ServerHello};
use std::time::Duration;

/// Where Settings reads how pairing stands (world-readable, no secrets).
pub const BOARD: &str = "/var/run/splendid/pairing.json";
/// The request being waited on, with its secret (0600).
pub const SECRET: &str = "/var/run/splendid/pairing-secret.json";

/// How pairing stands, for Settings.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Board {
    /// waiting, connected, denied, expired or error.
    pub state: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// When the request stops waiting (seconds since 1970).
    #[serde(default)]
    pub expires: u64,
    #[serde(default)]
    pub at: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Pending {
    url: String,
    id: String,
    secret: String,
    key: String,
    code: String,
    expires: u64,
}

/// The server's HTTP API, as the TV sees it (a fake in tests). Each call answers with the status
/// and the JSON body (Null when there is none).
pub trait Server {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<(u16, Value)>;
    fn post(&self, url: &str, body: &Value) -> Result<(u16, Value)>;
    fn delete(&self, url: &str, bearer: &str) -> Result<u16>;
}

/// The real network: short timeouts, no redirects, small answers.
pub struct Network(ureq::Agent);

impl Default for Network {
    fn default() -> Self {
        Self(
            ureq::Agent::config_builder()
                .timeout_connect(Some(Duration::from_secs(5)))
                .timeout_global(Some(Duration::from_secs(15)))
                .http_status_as_error(false)
                .max_redirects(0)
                .user_agent("Splendid")
                .build()
                .into(),
        )
    }
}

fn answer(
    response: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<(u16, Value)> {
    let mut response = response.map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    Ok((
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    ))
}

impl Server for Network {
    fn get(&self, url: &str, bearer: Option<&str>) -> Result<(u16, Value)> {
        let mut request = self.0.get(url);
        if let Some(bearer) = bearer {
            request = request.header("Authorization", &format!("Bearer {bearer}"));
        }
        answer(request.call())
    }
    fn post(&self, url: &str, body: &Value) -> Result<(u16, Value)> {
        answer(
            self.0
                .post(url)
                .header("Content-Type", "application/json")
                .send(body.to_string()),
        )
    }
    fn delete(&self, url: &str, bearer: &str) -> Result<u16> {
        self.0
            .delete(url)
            .header("Authorization", &format!("Bearer {bearer}"))
            .call()
            .map(|r| r.status().as_u16())
            .map_err(|e| e.to_string())
    }
}

/// `http://host:port` without a trailing slash; only addresses the agent can connect to.
pub fn base(url: &str) -> Result<String> {
    agent::socket_url(url)?;
    let url = url.trim().trim_end_matches('/');
    if url.contains(['?', '#']) || url.chars().any(char::is_whitespace) {
        return Err("Server address must be a plain http:// or https:// address".into());
    }
    Ok(url.to_owned())
}

fn reason(status: u16, body: &Value) -> String {
    body["error"]
        .as_str()
        .map(|e| pairing::clean_text(e, 160))
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| format!("The server answered HTTP {status}"))
}

/// What the page calls this TV until the admin names it: the TV's own name (Settings › General ›
/// Devices › TV Name), else its model.
fn tv_name(system: &impl System, model: Option<&str>) -> String {
    let named = system::luna(
        system,
        "com.webos.settingsservice",
        "getSystemSettings",
        &json!({"category": "network", "keys": ["deviceName"]}),
    )
    .ok()
    .and_then(|r| r["settings"]["deviceName"].as_str().map(str::to_owned))
    .map(|n| pairing::clean_text(&n, 64))
    .filter(|n| !n.is_empty());
    named
        .or_else(|| model.map(|m| format!("LG {m}")))
        .unwrap_or_else(|| "LG TV".into())
}

pub fn board(system: &impl System) -> Option<Board> {
    system::read(system, BOARD, 16 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

fn post_board(system: &impl System, board: &Board) {
    let _ = system::mkdir(system, RUN);
    let mut board = board.clone();
    board.at = system.now_s();
    if let Ok(mut bytes) = serde_json::to_vec(&board) {
        bytes.push(b'\n');
        let _ = system::write(system, BOARD, &bytes, 0o644);
    }
}

fn pending(system: &impl System) -> Option<Pending> {
    system::read(system, SECRET, 16 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}

/// Asks the server at `url` to connect this TV. Returns the board (with the code to show); the
/// caller then starts `remote pair-wait`.
pub fn start(system: &impl System, server: &impl Server, url: &str) -> Result<Board> {
    let url = base(url)?;
    // One request at a time: a new one replaces the last.
    cancel(system, server);
    let (status, hello) = server
        .get(&format!("{url}/api/hello"), None)
        .map_err(|e| format!("No Splendid server answers at {url}: {e}"))?;
    let hello: Option<ServerHello> = serde_json::from_value(hello).ok();
    if status != 200 || hello.is_none_or(|h| h.service != pairing::SERVICE_NAME) {
        return Err(format!("No Splendid server answers at {url}"));
    }
    let model = system::luna(
        system,
        "com.webos.service.tv.systemproperty",
        "getSystemInfo",
        &json!({"keys": ["modelName"]}),
    )
    .ok()
    .and_then(|r| r["modelName"].as_str().map(str::to_owned));
    let nonce = agent::random_hex(16);
    let request = json!({
        "name": tv_name(system, model.as_deref()),
        "model": model,
        "webos": system::text(system, "/etc/starfish-release"),
        "nonce": nonce,
    });
    let (status, reply) = server.post(&format!("{url}/api/pair"), &request)?;
    if status != 200 {
        return Err(reason(status, &reply));
    }
    let opened: PairOpened =
        serde_json::from_value(reply).map_err(|_| "The server sent an unknown answer")?;
    if !pairing::valid_id(&opened.id)
        || !pairing::valid_id(&opened.secret)
        || !splendid_protocol::valid_public_key(&opened.key)
    {
        return Err("The server sent an unknown answer".into());
    }
    let code = pairing::code(&opened.key, &opened.id, &nonce);
    let expires = system.now_s() + pairing::TTL_SECS;
    let waiting = Pending {
        url: url.clone(),
        id: opened.id,
        secret: opened.secret,
        key: opened.key.to_ascii_lowercase(),
        code: code.clone(),
        expires,
    };
    system::mkdir(system, RUN)?;
    let bytes = serde_json::to_vec(&waiting).map_err(|e| e.to_string())?;
    system::write(system, SECRET, &bytes, 0o600)?;
    let board = Board {
        state: "waiting".into(),
        url,
        code: Some(code),
        error: None,
        expires,
        at: 0,
    };
    post_board(system, &board);
    Ok(board)
}

/// `remote pair-wait`: asks every two seconds until the request is decided, expires or is taken
/// back. Once approved, `connect` sets the agent up with (url, token, key).
pub fn wait(
    system: &impl System,
    server: &impl Server,
    connect: impl FnOnce(&str, &str, &str) -> Result<()>,
) -> Result<Board> {
    let mine = pending(system).ok_or("No pairing request waits")?;
    let path = format!("{}/api/pair/{}", mine.url, mine.id);
    let mut board = Board {
        state: "waiting".into(),
        url: mine.url.clone(),
        code: Some(mine.code.clone()),
        error: None,
        expires: mine.expires,
        at: 0,
    };
    let finish = |mut board: Board, state: &str, error: Option<String>| {
        let _ = system::remove(system, SECRET);
        board.state = state.into();
        board.error = error;
        board.code = None;
        post_board(system, &board);
        Ok(board)
    };
    loop {
        // Taken back, or replaced by a newer request: that one owns the board now.
        if pending(system).is_none_or(|p| p.id != mine.id) {
            return Ok(board);
        }
        if system.now_s() >= mine.expires {
            return finish(board, "expired", None);
        }
        let error = match server.get(&path, Some(&mine.secret)) {
            Ok((200, reply)) => match serde_json::from_value::<PairState>(reply) {
                Ok(PairState::Pending) => None,
                Ok(PairState::Approved { token }) => {
                    let _ = system::remove(system, SECRET);
                    return match connect(&mine.url, &token, &mine.key) {
                        Ok(()) => finish(board, "connected", None),
                        Err(e) => finish(board, "error", Some(e)),
                    };
                }
                Ok(PairState::Denied) => return finish(board, "denied", None),
                Err(_) => Some("The server sent an unknown answer".to_owned()),
            },
            // The server forgot the request (restarted, or it expired there).
            Ok((401 | 404, _)) => return finish(board, "expired", None),
            Ok((status, reply)) => Some(reason(status, &reply)),
            Err(_) => Some("Cannot reach the server; still trying".to_owned()),
        };
        if board.error != error {
            board.error = error;
            post_board(system, &board);
        }
        system.pause();
        system.pause();
    }
}

/// `remote pair-cancel`: takes a waiting request back from the server and clears the board.
pub fn cancel(system: &impl System, server: &impl Server) -> Value {
    let withdrawn = pending(system).is_some_and(|p| {
        let _ = system::remove(system, SECRET);
        server
            .delete(&format!("{}/api/pair/{}", p.url, p.id), &p.secret)
            .is_ok_and(|s| s == 200)
    });
    let _ = system::remove(system, BOARD);
    json!({"pairing": false, "withdrawn": withdrawn})
}
