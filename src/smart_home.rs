//! Home Assistant REST bridge. Network work never runs on the SDL/GL thread.
//! Do not log access tokens or persist them with UI preferences.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Entity {
    pub id: String,
    pub name: String,
    pub state: String,
    pub domain: String,
    pub area: String,
    pub brightness: Option<u8>,
    pub unit: String,
    /// Diagnostic/config entity, or hidden/disabled in Home Assistant itself.
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub device_class: String,
    /// The attributes Splendid reads (climate, fan, humidifier, vacuum).
    #[serde(default)]
    pub attrs: Attrs,
    /// Device registry id and name, the integration, and the entity's translation key, when
    /// the registry is available (WebSocket); empty over REST.
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub key: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Attrs {
    /// climate: measured and wanted temperature, its range and step.
    pub current_temperature: Option<f32>,
    pub target: Option<f32>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub step: Option<f32>,
    /// climate, humidifier: measured humidity; humidifier: wanted humidity.
    pub current_humidity: Option<f32>,
    pub target_humidity: Option<f32>,
    /// climate `hvac_action` (heating, idle, off), humidifier `action`.
    pub action: Option<String>,
    /// climate `hvac_modes`, humidifier `available_modes`.
    pub modes: Vec<String>,
    /// fan `preset_mode`, humidifier `mode`, and the choices.
    pub preset: Option<String>,
    pub presets: Vec<String>,
    /// vacuum `battery_level`.
    pub battery: Option<u8>,
}

impl Attrs {
    fn parse(a: Option<&Value>) -> Self {
        let get = |k: &str| a.and_then(|a| a.get(k));
        let f = |k: &str| get(k).and_then(Value::as_f64).map(|v| v as f32);
        let s = |k: &str| {
            get(k)
                .and_then(Value::as_str)
                .map(|v| v.chars().take(48).collect::<String>())
        };
        let list = |k: &str| {
            get(k)
                .and_then(Value::as_array)
                .map(|v| {
                    v.iter()
                        .filter_map(Value::as_str)
                        .take(16)
                        .map(|m| m.chars().take(32).collect())
                        .collect::<Vec<String>>()
                })
                .unwrap_or_default()
        };
        let modes = list("hvac_modes");
        let presets = list("preset_modes");
        Self {
            current_temperature: f("current_temperature"),
            target: f("temperature"),
            min: f("min_temp"),
            max: f("max_temp"),
            step: f("target_temp_step"),
            current_humidity: f("current_humidity"),
            target_humidity: f("humidity"),
            action: s("hvac_action").or_else(|| s("action")),
            modes: if modes.is_empty() {
                list("available_modes")
            } else {
                modes
            },
            preset: s("preset_mode").or_else(|| s("mode")),
            presets,
            battery: f("battery_level").map(|b| b.clamp(0., 100.) as u8),
        }
    }
}
/// The main stream id when `id` is a camera's secondary (low quality) stream,
/// e.g. `camera.garden_sd_stream` -> `camera.garden_hd_stream`.
pub fn stream_twin(id: &str) -> Option<String> {
    const PAIRS: [(&str, &str); 6] = [
        ("_sd_stream", "_hd_stream"),
        ("_sub_stream", "_main_stream"),
        ("_substream", "_mainstream"),
        ("_sub", "_main"),
        ("_fluent", "_clear"),
        ("_low", "_high"),
    ];
    PAIRS
        .iter()
        .find_map(|(low, high)| id.strip_suffix(low).map(|base| format!("{base}{high}")))
}

impl Entity {
    /// Shown on the Smart Home tab until the user picks entities themselves:
    /// controls, cameras, scenes and room climate, never maintenance entities.
    pub fn useful(&self) -> bool {
        if self.hidden {
            return false;
        }
        // An offline camera keeps its tile and says so; other dead entities go.
        if self.domain != "camera" && matches!(self.state.as_str(), "unavailable" | "unknown") {
            return false;
        }
        // The REST fallback has no registry categories; drop obvious maintenance names.
        let name = format!("{} {}", self.id, self.name).to_lowercase();
        if [
            "battery",
            "indicator",
            "config",
            "firmware",
            "signal",
            "rssi",
            "linkquality",
            "uptime",
            "voltage",
            "update",
            "restart",
            "identify",
        ]
        .iter()
        .any(|word| name.contains(word))
        {
            return false;
        }
        match self.domain.as_str() {
            "camera" => stream_twin(&self.id).is_none(),
            "light" | "switch" | "fan" | "cover" | "lock" | "climate" | "scene" | "script" => true,
            "sensor" => {
                matches!(self.device_class.as_str(), "temperature" | "humidity")
                    || matches!(self.unit.as_str(), "°C" | "°F")
            }
            "binary_sensor" => matches!(
                self.device_class.as_str(),
                "door" | "window" | "garage_door" | "opening" | "motion" | "occupancy"
            ),
            _ => false,
        }
    }
    pub fn actionable(&self) -> bool {
        matches!(self.domain.as_str(), "light" | "switch" | "fan" | "cover")
    }
    pub fn on(&self) -> bool {
        matches!(self.state.as_str(), "on" | "open" | "opening" | "unlocked")
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// A new phone sign-in: a QR code of its own, which replaces the one shown.
    BeginPairing {
        server: String,
        /// Tags its updates, so ones from the QR code it replaced are left out.
        session: u64,
    },
    EndPairing,
    /// Look for Home Assistant on the network (again), or stop looking: only while a page needs
    /// it (see `State::ha_discovery_wanted`).
    Discover(bool),
    CredentialsReady {
        server: String,
    },
    /// The Home Assistant add-on was switched off (true) or on again (false). Credentials stay.
    Pause(bool),
    Disconnect,
    View {
        visible: bool,
        /// Something on screen shows the states (`State::ha_states_shown`): changes are passed
        /// on only then.
        live: bool,
        fullscreen: Option<String>,
        /// The cameras the tab shows, in order.
        cameras: Vec<String>,
        /// Cameras whose tile snapshots are blurred before they are saved.
        hidden: Vec<String>,
    },
    Call {
        entity_id: String,
        service: String,
        data: Value,
    },
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiscoveredServer {
    pub name: String,
    pub url: String,
    pub version: String,
    /// Where it answers (`ip:port`), to tell one server found two ways from two servers.
    pub addresses: Vec<String>,
}

/// A URL's host and port.
pub(crate) fn host_port(url: &str) -> Option<(String, u16)> {
    let url = url::Url::parse(url).ok()?;
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?))
}

/// Whether the TV's own resolver finds `host`, waiting at most `wait` (`None`: no answer in
/// time). A `.local` name resolves only where the TV's resolver speaks mDNS; a phone's does.
pub(crate) fn resolves(host: &str, port: u16, wait: Duration) -> Option<bool> {
    use std::net::ToSocketAddrs;
    if host
        .trim_matches(['[', ']'])
        .parse::<std::net::IpAddr>()
        .is_ok()
    {
        return Some(true);
    }
    let (sender, receiver) = mpsc::channel();
    let target = format!("{host}:{port}");
    thread::spawn(move || {
        let found = target
            .to_socket_addrs()
            .is_ok_and(|mut found| found.next().is_some());
        let _ = sender.send(found);
    });
    receiver.recv_timeout(wait).ok()
}

#[derive(Clone, Debug)]
pub enum Update {
    States(Vec<Entity>),
    Offline,
    Connected,
    Discovered(DiscoveredServer),
    Snapshot {
        id: String,
        path: String,
    },
    /// Home Assistant returned no picture for this camera.
    SnapshotFailed {
        id: String,
    },
    Error(String),
    /// A search for Home Assistant on the network started (true) or is over (false).
    Searching(bool),
    SignedOut,
    QrReady {
        session: u64,
        authorize: Option<String>,
        fallback: String,
    },
    /// The sign-in goes on (the QR code still answers); this is what went wrong.
    PairingError {
        session: u64,
        message: String,
    },
    /// The sign-in is over without signing in (expired, or its listener failed): its QR code no
    /// longer answers and must not stay on screen.
    PairingEnded {
        session: u64,
        message: String,
    },
    Authorized {
        server: String,
    },
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Secrets {
    pub(crate) access_token: String,
    #[serde(default)]
    pub(crate) refresh_token: Option<String>,
    #[serde(default)]
    pub(crate) client_id: Option<String>,
    #[serde(default)]
    pub(crate) expires_at: u64,
}
pub struct Service {
    sender: Sender<Command>,
    receiver: Receiver<Update>,
    updates: Sender<Update>,
    /// Started and stopped from the UI thread, so a page's search begins at once even while
    /// the worker waits on Home Assistant; nothing in it blocks.
    discovery: std::cell::RefCell<crate::smart_home_discovery::Discovery>,
}
impl Service {
    pub fn new(path: PathBuf, server: String, enabled: bool) -> Self {
        let (sender, commands) = mpsc::channel();
        let pair_commands = sender.clone();
        let (updates, receiver) = mpsc::channel();
        let service_updates = updates.clone();
        thread::spawn(move || {
            let mut secrets = read_auth(&path);
            let mut url = normalize_url(&server).unwrap_or_default();
            let mut retry = Duration::from_secs(1);
            let mut next = Instant::now();
            let mut next_snapshot = Instant::now() + Duration::from_secs(8);
            let mut visible = false;
            let mut fullscreen: Option<String> = None;
            let mut known_cameras: Vec<String> = Vec::new();
            let mut shown_cameras: Vec<String> = Vec::new();
            let mut hidden_cameras: Vec<String> = Vec::new();
            let mut refresh_at = Instant::now();
            let mut refresh_retry = Duration::from_secs(2);
            let mut snapshot_count = 0u64;
            let mut refused_told = false;
            let mut websocket = crate::smart_home_ws::LiveService::new();
            if let Some(secret) = &secrets
                && !url.is_empty()
                && enabled
            {
                websocket.connect(url.clone(), secret.access_token.clone(), updates.clone());
            }
            let mut pairing: Option<Pairing> = None;
            loop {
                let wait = if visible && secrets.is_some() {
                    next.min(next_snapshot)
                        .saturating_duration_since(Instant::now())
                } else {
                    next.saturating_duration_since(Instant::now())
                };
                match commands.recv_timeout(wait) {
                    Ok(Command::BeginPairing { server, session }) => {
                        // The old listener closes first, so the new QR code gets the same port
                        // and a phone holding the old one is told it is old, not refused.
                        end_pairing(&mut pairing, Duration::from_millis(500));
                        let canceled =
                            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                        let thread = crate::smart_home_pairing::start(
                            server,
                            session,
                            path.clone(),
                            updates.clone(),
                            pair_commands.clone(),
                            canceled.clone(),
                        );
                        pairing = Some((canceled, thread));
                    }
                    Ok(Command::Pause(true)) => {
                        websocket.stop();
                        visible = false;
                    }
                    Ok(Command::Pause(false)) => {
                        if let Some(secret) = &secrets
                            && !url.is_empty()
                            && !websocket.connected()
                        {
                            websocket.connect(
                                url.clone(),
                                secret.access_token.clone(),
                                updates.clone(),
                            );
                        }
                    }
                    // Handled by `Service::send` on the UI thread.
                    Ok(Command::Discover(_)) => {}
                    Ok(Command::EndPairing) => end_pairing(&mut pairing, Duration::ZERO),
                    Ok(Command::CredentialsReady { server }) => {
                        end_pairing(&mut pairing, Duration::ZERO);
                        url = server.clone();
                        secrets = read_auth(&path);
                        if let Some(secret) = &secrets {
                            websocket.connect(
                                url.clone(),
                                secret.access_token.clone(),
                                updates.clone(),
                            );
                        }
                        next = Instant::now();
                        let _ = updates.send(Update::Authorized { server });
                    }
                    Ok(Command::View {
                        visible: show,
                        live,
                        fullscreen: camera,
                        cameras,
                        hidden,
                    }) => {
                        websocket.show(live);
                        visible = show;
                        fullscreen = camera;
                        shown_cameras = cameras;
                        hidden_cameras = hidden;
                        next_snapshot = Instant::now();
                    }
                    Ok(Command::Disconnect) => {
                        // Long-lived access tokens are not revocable using /auth/revoke;
                        // delete local credentials rather than falsely claiming server revocation.
                        end_pairing(&mut pairing, Duration::ZERO);
                        if let Some(ref old) = secrets
                            && let Some(ref refresh) = old.refresh_token
                        {
                            let form = format!(
                                "token={}",
                                url::form_urlencoded::byte_serialize(refresh.as_bytes())
                                    .collect::<String>()
                            );
                            let _ = http()
                                .post(&format!("{url}/auth/revoke"))
                                .header("Content-Type", "application/x-www-form-urlencoded")
                                .send(form.as_bytes());
                        }
                        websocket.stop();
                        secrets = None;
                        let _ = std::fs::remove_file(&path);
                        let _ = updates.send(Update::SignedOut);
                        next = Instant::now() + Duration::from_secs(3600);
                    }
                    Ok(Command::Call {
                        entity_id,
                        service,
                        data,
                    }) => {
                        if let Some(secret) = &secrets
                            && let Some((domain, _)) = entity_id.split_once('.')
                        {
                            if !callable(domain, &service) {
                                continue;
                            }
                            let body = if data.is_object() {
                                data
                            } else {
                                json!({"entity_id":entity_id})
                            };
                            if websocket.call(entity_id.clone(), service.clone(), body.clone()) {
                                continue;
                            }
                            let endpoint = format!("{url}/api/services/{domain}/{service}");
                            let result = http()
                                .post(&endpoint)
                                .header("Authorization", &format!("Bearer {}", secret.access_token))
                                .header("Content-Type", "application/json")
                                .send(body.to_string().as_bytes());
                            if result.is_err() {
                                let _ = updates.send(Update::Error(
                                    "Action failed. Check Home Assistant.".into(),
                                ));
                            }
                            next = Instant::now();
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(secret) = &mut secrets {
                            if secret.refresh_token.is_some()
                                && secret.expires_at > 0
                                && unix_time().saturating_add(90) >= secret.expires_at
                                && Instant::now() >= refresh_at
                            {
                                match refresh_auth(&url, secret) {
                                    Ok(new) => {
                                        refresh_retry = Duration::from_secs(2);
                                        if save_auth(&path, &new).is_ok() {
                                            websocket.connect(
                                                url.clone(),
                                                new.access_token.clone(),
                                                updates.clone(),
                                            );
                                            *secret = new;
                                            next = Instant::now();
                                        }
                                    }
                                    Err(RefreshError::Unreachable) => {
                                        // After TV wake the network comes up late; keep trying.
                                        let _ = updates.send(Update::Offline);
                                        refresh_at = Instant::now() + refresh_retry;
                                        refresh_retry =
                                            (refresh_retry * 2).min(Duration::from_secs(60));
                                        continue;
                                    }
                                    Err(RefreshError::Rejected) => {
                                        refresh_at = Instant::now() + Duration::from_secs(300);
                                        let _ = updates.send(Update::Error(
                                            "Home Assistant session expired. Sign in again.".into(),
                                        ));
                                    }
                                }
                            }
                            if url.is_empty() {
                                next = Instant::now() + Duration::from_secs(30);
                                continue;
                            }
                            if Instant::now() >= next && websocket.connected() {
                                next = Instant::now() + Duration::from_secs(30);
                            }
                            if Instant::now() >= next {
                                match fetch_states(&url, &secret.access_token) {
                                    Ok(entities) => {
                                        refused_told = false;
                                        known_cameras = entities
                                            .iter()
                                            .filter(|e| e.domain == "camera")
                                            .map(|e| e.id.clone())
                                            .take(2)
                                            .collect();
                                        retry = Duration::from_secs(1);
                                        if !websocket.connected() {
                                            // Server is back (e.g. after a Home Assistant
                                            // restart): don't wait out the socket's backoff.
                                            websocket.connect(
                                                url.clone(),
                                                secret.access_token.clone(),
                                                updates.clone(),
                                            );
                                        }
                                        let _ = updates.send(Update::Connected);
                                        let _ = updates.send(Update::States(entities));
                                        next = Instant::now() + Duration::from_secs(7);
                                    }
                                    Err(FetchError::Refused) => {
                                        // Every refused call is a failed login on the server:
                                        // ask again in minutes, and say so once.
                                        let _ = updates.send(Update::Offline);
                                        if !refused_told {
                                            refused_told = true;
                                            let _ = updates.send(Update::Error(
                                                "Home Assistant refused the saved sign-in. Sign in again.".into(),
                                            ));
                                        }
                                        next = Instant::now() + Duration::from_secs(300);
                                    }
                                    Err(FetchError::Unreachable) => {
                                        let _ = updates.send(Update::Offline);
                                        next = Instant::now() + retry;
                                        retry = (retry * 2).min(Duration::from_secs(10));
                                    }
                                }
                            }
                            if visible && Instant::now() >= next_snapshot {
                                let ids = fullscreen
                                    .as_ref()
                                    .map(|id| vec![id.clone()])
                                    .unwrap_or_else(|| {
                                        if shown_cameras.is_empty() {
                                            known_cameras.clone()
                                        } else {
                                            shown_cameras.iter().take(4).cloned().collect()
                                        }
                                    });
                                for id in ids {
                                    if let Some(path) = fetch_snapshot(
                                        &url,
                                        &secret.access_token,
                                        &id,
                                        &path,
                                        snapshot_count,
                                        hidden_cameras.contains(&id)
                                            && fullscreen.as_ref() != Some(&id),
                                    ) {
                                        let _ = updates.send(Update::Snapshot { id, path });
                                    } else {
                                        let _ = updates.send(Update::SnapshotFailed { id });
                                    }
                                }
                                snapshot_count += 1;
                                next_snapshot = Instant::now()
                                    + Duration::from_millis(if fullscreen.is_some() {
                                        900
                                    } else {
                                        8000
                                    });
                            }
                        } else {
                            next = Instant::now() + Duration::from_secs(30);
                        }
                    }
                }
            }
        });
        Self {
            sender,
            receiver,
            updates: service_updates,
            discovery: Default::default(),
        }
    }
    pub fn send(&self, action: Command) {
        if let Command::Discover(on) = action {
            self.discovery.borrow_mut().set(on, &self.updates);
            return;
        }
        let _ = self.sender.send(action);
    }
    pub fn try_recv(&self) -> Option<Update> {
        self.receiver.try_recv().ok()
    }
}
/// The phone sign-in in progress: its cancel flag and its thread.
type Pairing = (
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread::JoinHandle<()>,
);

/// Ends the phone sign-in in progress, waiting up to `wait` for its listener to close.
fn end_pairing(pairing: &mut Option<Pairing>, wait: Duration) {
    let Some((canceled, thread)) = pairing.take() else {
        return;
    };
    canceled.store(true, std::sync::atomic::Ordering::Relaxed);
    let until = Instant::now() + wait;
    while !thread.is_finished() && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
}

/// The only service calls Splendid makes: switching things, scenes and scripts, covers, the
/// heating's target and mode, purifier and humidifier modes, the vacuum, and buttons.
pub fn callable(domain: &str, service: &str) -> bool {
    match domain {
        "light" | "switch" => matches!(service, "turn_on" | "turn_off"),
        "fan" => matches!(service, "turn_on" | "turn_off" | "set_preset_mode"),
        "humidifier" => matches!(service, "turn_on" | "turn_off" | "set_mode"),
        "scene" | "script" => service == "turn_on",
        "cover" => matches!(service, "open_cover" | "close_cover"),
        "climate" => matches!(service, "set_temperature" | "set_hvac_mode"),
        "vacuum" => matches!(service, "start" | "pause" | "return_to_base"),
        "button" => service == "press",
        _ => false,
    }
}
pub fn normalize_url(value: &str) -> Option<String> {
    let value = value.trim().trim_end_matches('/');
    if value.starts_with("http://") || value.starts_with("https://") {
        if value.contains('@') || value.contains('#') || value.chars().any(char::is_whitespace) {
            return None;
        }
        let host = value.split("://").nth(1)?;
        if host.is_empty() || host.starts_with('/') {
            return None;
        }
        Some(value.to_owned())
    } else {
        None
    }
}
/// Every call to Home Assistant has a time limit: one request stalled by standby or a lost
/// network must not hold the one smart-home worker (service calls, cameras, token refresh).
pub(crate) fn http() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
}

#[derive(Debug, PartialEq)]
enum FetchError {
    /// No answer, or one that could not be read.
    Unreachable,
    /// Home Assistant refused the token (401/403).
    Refused,
}

fn fetch_states(server: &str, token: &str) -> Result<Vec<Entity>, FetchError> {
    let response = http()
        .get(&format!("{server}/api/states"))
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(401 | 403) => FetchError::Refused,
            _ => FetchError::Unreachable,
        })?;
    let mut body = response.into_body();
    let source = body.read_to_string().map_err(|_| FetchError::Unreachable)?;
    parse_states(&source).map_err(|_| FetchError::Unreachable)
}
pub fn parse_states(source: &str) -> Result<Vec<Entity>, serde_json::Error> {
    let items: Vec<Value> = serde_json::from_str(source)?;
    Ok(items
        .iter()
        .filter_map(|v| {
            let id = v.get("entity_id")?.as_str()?;
            let (domain, _) = id.split_once('.')?;
            if !matches!(
                domain,
                "light"
                    | "switch"
                    | "fan"
                    | "cover"
                    | "lock"
                    | "climate"
                    | "sensor"
                    | "binary_sensor"
                    | "camera"
                    | "scene"
                    | "script"
                    | "alarm_control_panel"
                    | "humidifier"
                    | "vacuum"
                    | "button"
            ) {
                return None;
            }
            let attrs = v.get("attributes");
            let name = attrs
                .and_then(|a| a.get("friendly_name"))
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_owned();
            let unit = attrs
                .and_then(|a| a.get("unit_of_measurement"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let device_class = attrs
                .and_then(|a| a.get("device_class"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let brightness = attrs
                .and_then(|a| a.get("brightness"))
                .and_then(Value::as_u64)
                .map(|n| ((n.min(255) * 100) / 255) as u8);
            Some(Entity {
                id: id.into(),
                domain: domain.into(),
                name,
                area: String::new(),
                state: v
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .into(),
                brightness,
                unit,
                hidden: false,
                device_class,
                attrs: Attrs::parse(attrs),
                ..Default::default()
            })
        })
        .take(2000)
        .collect())
}
fn fetch_snapshot(
    server: &str,
    token: &str,
    id: &str,
    auth_path: &std::path::Path,
    n: u64,
    blur: bool,
) -> Option<String> {
    if !id.starts_with("camera.")
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_')
    {
        return None;
    }
    let data = http()
        .get(&format!("{server}/api/camera_proxy/{id}"))
        .header("Authorization", &format!("Bearer {token}"))
        .call()
        .ok()?
        .into_body()
        .read_to_vec()
        .ok()?;
    if data.len() > 4_000_000 || !data.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    // A hidden camera's tile picture never reaches the disk sharp.
    let (data, kind) = if blur {
        (blur_snapshot(&data)?, "blur-")
    } else {
        (data, "")
    };
    let folder = auth_path.parent()?.join("ha-camera-cache");
    // Pictures are numbered from 0 in each run: the last run's would otherwise stay for good.
    static FRESH: std::sync::Once = std::sync::Once::new();
    FRESH.call_once(|| {
        let _ = std::fs::remove_dir_all(&folder);
    });
    camera_folder(&folder)?;
    let file = folder.join(format!("{id}-{kind}{n}.jpg"));
    crate::storage::replace_file(&file, &data, 0o600).ok()?;
    if n >= 4 {
        for old in ["", "blur-"] {
            let _ = std::fs::remove_file(folder.join(format!("{id}-{old}{}.jpg", n - 4)));
        }
    }
    Some(file.to_string_lossy().into_owned())
}
/// The camera picture folder inside the settings folder: made if missing, never a link, and
/// given the settings folder's owner when root makes it there as Home, so the app can clear it.
fn camera_folder(folder: &std::path::Path) -> Option<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        if let Err(error) = std::fs::DirBuilder::new().mode(0o700).create(folder)
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            return None;
        }
        if !std::fs::symlink_metadata(folder).ok()?.is_dir() {
            return None;
        }
        if let Some((uid, gid)) = crate::storage::shared_owner(folder.parent()?) {
            std::os::unix::fs::lchown(folder, Some(uid), Some(gid)).ok()?;
        }
        Some(())
    }
    #[cfg(not(unix))]
    std::fs::create_dir_all(folder).ok()
}
/// Shrinks and blurs a snapshot until nothing in it can be made out.
pub(crate) fn blur_snapshot(data: &[u8]) -> Option<Vec<u8>> {
    use image::imageops::FilterType;
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Jpeg);
    reader.limits(crate::renderer::image_limits());
    let picture = reader.decode().ok()?;
    let small = picture.resize_exact(48, 27, FilterType::Triangle).blur(1.5);
    let soft = small.resize_exact(480, 270, FilterType::Triangle).blur(8.);
    let mut out = Vec::new();
    soft.to_rgb8()
        .write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::Jpeg,
        )
        .ok()?;
    Some(out)
}
pub fn auth_path(preferences: &std::path::Path) -> PathBuf {
    preferences.with_file_name("ha-auth.json")
}
fn read_auth(path: &std::path::Path) -> Option<Secrets> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).ok()?;
        }
    }
    serde_json::from_slice(&crate::storage::read_file(path, 64 * 1024).ok()?).ok()
}
pub(crate) fn save_auth(path: &std::path::Path, secrets: &Secrets) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let parent = path.parent().ok_or("No credentials directory")?;
        if !parent.exists() {
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(parent)
                .map_err(|e| e.to_string())?;
        }
        // A temporary file of its own each time (one cut short by a power cut never blocks a
        // later save), 0600, and the settings folder's owner when root saves there as Home.
        // Older builds used one fixed name: clear a leftover (a link is removed, not followed).
        let _ = std::fs::remove_file(path.with_extension("json.tmp"));
        let bytes = serde_json::to_vec(secrets).map_err(|e| e.to_string())?;
        crate::storage::replace_file(path, &bytes, 0o600).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, secrets);
        Err("Credential storage unavailable".into())
    }
}

pub(crate) fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
enum RefreshError {
    /// Home Assistant answered and refused the refresh token.
    Rejected,
    /// No answer (network not up yet, server restarting): try again later.
    Unreachable,
}
fn refresh_auth(server: &str, old: &Secrets) -> Result<Secrets, RefreshError> {
    let (Some(refresh), Some(client_id)) = (old.refresh_token.as_ref(), old.client_id.as_ref())
    else {
        return Err(RefreshError::Rejected);
    };
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("refresh_token", refresh)
        .append_pair("client_id", client_id)
        .finish();
    let response = match http()
        .post(&format!("{server}/auth/token"))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes())
    {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(400..=403)) => return Err(RefreshError::Rejected),
        Err(_) => return Err(RefreshError::Unreachable),
    };
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|_| RefreshError::Unreachable)?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|_| RefreshError::Unreachable)?;
    let access_token = value
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or(RefreshError::Rejected)?;
    Ok(Secrets {
        access_token: access_token.into(),
        refresh_token: Some(
            value
                .get("refresh_token")
                .and_then(Value::as_str)
                .unwrap_or(refresh)
                .into(),
        ),
        client_id: old.client_id.clone(),
        expires_at: unix_time().saturating_add(
            value
                .get("expires_in")
                .and_then(Value::as_u64)
                .unwrap_or(1800),
        ),
    })
}
pub fn qr_matrix(content: &str) -> Vec<Vec<bool>> {
    crate::phone_link::qr_matrix(content)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_entities_and_actionability() {
        let entities = parse_states(r#"[{"entity_id":"light.office","state":"on","attributes":{"friendly_name":"Office","brightness":128}},{"entity_id":"sensor.temp","state":"23","attributes":{"unit_of_measurement":"°C"}},{"entity_id":"automation.fake","state":"on"}]"#).unwrap();
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].brightness, Some(50));
        assert!(entities[0].actionable());
        assert!(!entities[1].actionable());
    }
    /// A phone's request to the TV's listener, and the answer's first line and page.
    pub(crate) fn get(port: u16, path: &str) -> std::io::Result<String> {
        use std::io::{Read, Write};
        let ip = crate::phone_link::lan_ip().unwrap();
        let mut stream = std::net::TcpStream::connect((ip.as_str(), port))?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        write!(stream, "GET {path} HTTP/1.1\r\nHost: tv\r\n\r\n")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }

    /// The QR codes the sign-in shows: its session, the port in it, and the state it carries.
    pub(crate) fn qr(updates: &Receiver<Update>) -> (u64, u16, Option<String>) {
        loop {
            match updates
                .recv_timeout(Duration::from_secs(10))
                .expect("a QR code")
            {
                Update::QrReady {
                    session,
                    authorize,
                    fallback,
                } => {
                    let port = url::Url::parse(&fallback).unwrap().port().unwrap();
                    let state = authorize.map(|url| {
                        let query = url.split_once('?').unwrap().1;
                        crate::phone_link::parse_form(query)["state"].clone()
                    });
                    return (session, port, state);
                }
                Update::PairingError { .. } => {}
                other => panic!("unexpected {other:?}"),
            }
        }
    }

    #[test]
    fn a_new_qr_code_replaces_the_old_one_on_the_same_port_and_closes_when_its_page_goes() {
        if crate::phone_link::lan_ip().is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("splendid-pairing-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (updates, receiver) = mpsc::channel();
        let (commands, _) = mpsc::channel();
        let mut pairing: Option<Pairing> = None;
        let begin = |pairing: &mut Option<Pairing>, session| {
            end_pairing(pairing, Duration::from_millis(500));
            let canceled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let thread = crate::smart_home_pairing::start(
                "http://192.0.2.10:8123".into(),
                session,
                dir.join("ha-auth.json"),
                updates.clone(),
                commands.clone(),
                canceled.clone(),
            );
            *pairing = Some((canceled, thread));
        };
        begin(&mut pairing, 1);
        let (session, first, old_state) = qr(&receiver);
        assert_eq!(session, 1);
        assert!(get(first, "/").unwrap().starts_with("HTTP/1.1 200"));
        // New QR code: the old listener is closed first, so the new one answers on its port.
        begin(&mut pairing, 2);
        let (session, second, _) = qr(&receiver);
        assert_eq!((session, second), (2, first));
        assert!(get(second, "/").unwrap().starts_with("HTTP/1.1 200"));
        // A phone back from the old QR code is told it is an earlier one, and so is the TV.
        let answer = get(
            second,
            &format!("/auth/callback?code=c&state={}", old_state.unwrap()),
        )
        .unwrap();
        assert!(answer.starts_with("HTTP/1.1 400"));
        assert!(answer.contains("That QR code is from an earlier sign-in"));
        match receiver.recv_timeout(Duration::from_secs(5)).unwrap() {
            Update::PairingError { session, message } => {
                assert_eq!(session, 2);
                assert!(message.contains("earlier sign-in"));
            }
            other => panic!("unexpected {other:?}"),
        }
        // Its page closed: nothing answers any more, and the TV is not told it expired.
        end_pairing(&mut pairing, Duration::from_millis(500));
        assert!(get(second, "/").is_err());
        assert!(receiver.recv_timeout(Duration::from_millis(200)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_validation() {
        assert_eq!(
            normalize_url(" http://homeassistant.local:8123/ ").as_deref(),
            Some("http://homeassistant.local:8123")
        );
        assert!(normalize_url("http://user:password@host/").is_none());
        assert!(normalize_url("file:///etc/passwd").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn sign_in_survives_loosened_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("splendid-auth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ha-auth.json");
        std::fs::write(
            &path,
            r#"{"access_token":"a","refresh_token":"r","client_id":"c","expires_at":1}"#,
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o777)).unwrap();
        let secrets = read_auth(&path).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // A temporary file left by a save that was cut short doesn't block the next save.
        std::fs::write(dir.join("ha-auth.json.tmp"), "half").unwrap();
        save_auth(&path, &secrets).unwrap();
        assert!(read_auth(&path).is_some());
        assert!(!dir.join("ha-auth.json.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
