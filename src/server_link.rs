//! Settings › System › Splendid as Home › Splendid server: finds a Splendid server on the local
//! network so this TV can ask it to connect, and an admin approves it on the server's page (see
//! `splendid_protocol::pairing`).
//!
//! Finding runs on a thread of its own: the server's mDNS announcement (`_splendid._tcp`), and
//! the default port on the TV's own /24 when nothing announces itself. Every candidate must
//! answer `/api/hello` as a Splendid server. Asking and waiting run as root in the helper
//! (`remote pair`, which writes the agent's token); Settings only reads its board.
use serde::Deserialize;
use splendid_protocol::pairing::{DEFAULT_PORT, SERVICE, SERVICE_NAME, ServerHello};
use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

/// A Splendid server that answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The address the TV uses: the server's own public URL when the TV reaches it, else the
    /// address that answered.
    pub url: String,
    pub version: String,
}

impl Found {
    /// "192.0.2.10:5299" for the list.
    pub fn host(&self) -> &str {
        host(&self.url)
    }
}

pub fn host(url: &str) -> &str {
    url.trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
}

/// How pairing stands, as the helper reports it (`helper/src/pair.rs`, world-readable).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Board {
    /// waiting, connected, denied, expired or error.
    pub state: String,
    pub url: String,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub expires: u64,
}

/// The board in the run directory (`/var/run/splendid`, or `SPLENDID_RUN` on a desktop).
pub fn read_board(run: &std::path::Path) -> Option<Board> {
    let bytes = std::fs::read(run.join("pairing.json"))
        .ok()
        .filter(|b| b.len() <= 16 * 1024)?;
    serde_json::from_slice(&bytes).ok()
}

/// What Settings says while a board shows: (status line, is an error, done).
pub fn describe(board: &Board) -> (String, bool, bool) {
    let host = host(&board.url);
    match board.state.as_str() {
        "waiting" => match &board.error {
            Some(error) => (error.clone(), true, false),
            None => (format!("Waiting for approval on {host}…"), false, false),
        },
        "connected" => (format!("Connected to {host}"), false, true),
        "denied" => ("The server's page denied this TV".into(), true, true),
        "expired" => (
            "The request expired. Choose the server to ask again".into(),
            true,
            true,
        ),
        _ => (
            board
                .error
                .clone()
                .unwrap_or_else(|| "Connecting failed".into()),
            true,
            true,
        ),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_millis(800)))
        .timeout_global(Some(Duration::from_secs(3)))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("Splendid")
        .build()
        .into()
}

/// The server at `url` answers as a Splendid server: its hello.
fn hello(agent: &ureq::Agent, url: &str) -> Option<ServerHello> {
    let mut response = agent.get(&format!("{url}/api/hello")).call().ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(16 * 1024)
        .read_to_vec()
        .ok()?;
    serde_json::from_slice::<ServerHello>(&bytes)
        .ok()
        .filter(|h| h.service == SERVICE_NAME)
}

/// A plain http(s)://host[:port] address, or None.
pub fn plain_url(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))?;
    let ok = !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'[' | b']'));
    ok.then(|| url.to_owned())
}

/// Checks a candidate: the server's own preferred address first (what its page and its other
/// TVs use), else the address that answered.
fn verify(agent: &ureq::Agent, answered: &str, preferred: Option<&str>) -> Option<Found> {
    let first = hello(agent, answered)?;
    let preferred = preferred
        .or(first.url.as_deref())
        .and_then(plain_url)
        .filter(|p| p != answered);
    if let Some(url) = preferred
        && let Some(again) = hello(agent, &url)
    {
        return Some(Found {
            url,
            version: again.version,
        });
    }
    Some(Found {
        url: answered.to_owned(),
        version: first.version,
    })
}

/// The TV's own LAN address (no packet is sent by a UDP connect).
fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// mDNS: (address that answered, the URL its TXT record names).
fn browse(wait: Duration) -> Vec<(String, Option<String>)> {
    use mdns_sd::{ServiceDaemon, ServiceEvent};
    let Ok(daemon) = ServiceDaemon::new() else {
        return vec![];
    };
    let Ok(events) = daemon.browse(SERVICE) else {
        let _ = daemon.shutdown();
        return vec![];
    };
    let deadline = Instant::now() + wait;
    let mut found = vec![];
    while let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        if let ServiceEvent::ServiceResolved(info) = event
            && let Some(ip) = info.get_addresses_v4().iter().next()
        {
            let answered = format!("http://{ip}:{}", info.get_port());
            let txt = info.get_property_val_str("url").map(str::to_owned);
            if !found.iter().any(|(a, _)| *a == answered) {
                found.push((answered, txt));
            }
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    let _ = daemon.stop_browse(SERVICE);
    let _ = daemon.shutdown();
    found
}

/// Hosts on the local /24 with the server's default port open.
fn sweep(local: Ipv4Addr) -> Vec<String> {
    let o = local.octets();
    let (tx, rx) = mpsc::channel();
    for chunk in (1u8..=254).collect::<Vec<_>>().chunks(64) {
        let handles: Vec<_> = chunk
            .iter()
            .filter(|&&last| last != o[3])
            .map(|&last| {
                let tx = tx.clone();
                let addr = SocketAddr::from(([o[0], o[1], o[2], last], DEFAULT_PORT));
                thread::spawn(move || {
                    if TcpStream::connect_timeout(&addr, Duration::from_millis(400)).is_ok() {
                        let _ = tx.send(format!("http://{addr}"));
                    }
                })
            })
            .collect();
        for handle in handles {
            let _ = handle.join();
        }
    }
    drop(tx);
    let mut hosts: Vec<String> = rx.into_iter().collect();
    hosts.sort();
    hosts
}

/// Every Splendid server that answers: announced ones, then (only when none announced itself)
/// the default port on this /24.
pub fn find() -> Vec<Found> {
    let agent = agent();
    let add = |found: &mut Vec<Found>, server: Option<Found>| {
        if let Some(server) = server
            && !found.iter().any(|f| f.url == server.url)
        {
            found.push(server);
        }
    };
    let mut found: Vec<Found> = vec![];
    for (answered, txt) in browse(Duration::from_millis(2500)) {
        add(&mut found, verify(&agent, &answered, txt.as_deref()));
    }
    if found.is_empty()
        && let Some(local) = local_ipv4()
    {
        for answered in sweep(local) {
            add(&mut found, verify(&agent, &answered, None));
        }
    }
    found
}

pub struct Service {
    sender: Mutex<mpsc::Sender<()>>,
    pub receiver: Mutex<mpsc::Receiver<Vec<Found>>>,
}

impl Service {
    /// The finding thread: one search per request, results in order.
    pub fn new() -> Self {
        let (sender, requests) = mpsc::channel::<()>();
        let (reply, receiver) = mpsc::channel();
        thread::spawn(move || {
            while requests.recv().is_ok() {
                // Requests made meanwhile are answered by this search.
                while requests.try_recv().is_ok() {}
                let _ = reply.send(find());
            }
        });
        Self {
            sender: Mutex::new(sender),
            receiver: Mutex::new(receiver),
        }
    }
    pub fn find(&self) {
        let _ = self.sender.lock().unwrap().send(());
    }
}

/// What Settings › System › Splendid as Home › Splendid server shows.
#[derive(Clone, Debug, Default)]
pub struct Link {
    pub servers: Vec<Found>,
    pub searching: bool,
    /// The server asked (or being asked).
    pub selected: Option<String>,
    pub board: Option<Board>,
    pub status: Option<String>,
    pub error: bool,
}

impl Link {
    /// A request waits on the server's page.
    pub fn waiting(&self) -> bool {
        self.board.as_ref().is_some_and(|b| b.state == "waiting")
    }

    /// The code to show (only while it waits).
    pub fn code(&self) -> Option<&str> {
        self.board
            .as_ref()
            .filter(|b| b.state == "waiting")
            .and_then(|b| b.code.as_deref())
    }
}
