//! Home Assistant over MQTT. Every paired TV becomes a device with MQTT discovery: its settings
//! from the shared schema as entities (switch, select, number, text, button, sensor), its health
//! as sensors, what is on screen, the remote's keys as buttons, an app picker, and whether it is
//! connected. A setting from Home Assistant goes to the TV as `set-settings`, checked the same way
//! as the server page's; a key as `key`, an app as `launch`. Started when `SPLENDID_MQTT_HOST` is
//! set; nothing runs otherwise.
//!
//! Topics, under `SPLENDID_MQTT_TOPIC` (`splendid`):
//! - `splendid/bridge/availability`: `online`, or `offline` (the last will)
//! - `splendid/<tv>/availability`: whether the TV is connected to this server
//! - `splendid/<tv>/state/<setting id>`: a setting's value as Home Assistant reads it (retained)
//! - `splendid/<tv>/set/<setting id>`: commands
//! - `splendid/<tv>/sensor/<name>`: health (CPU, temperature, memory, network...), what is on
//!   screen, the remote's battery, safe mode
//! - `splendid/<tv>/key`: a remote key to press (`up`, `ok`, `volume-up`...)
//! - `splendid/<tv>/app`: an app to open, by name; `splendid/<tv>/state/app` is the one on screen
//!
//! The service menu is never offered here, nor anything that waits for another setting.
use crate::Shared;
use crate::mqtt::{self, Packet};
use serde_json::{Map, Value, json};
use splendid_protocol::metrics::Metrics;
use splendid_protocol::settings::{self, Kind, Page, SETTINGS, Setting};
use splendid_protocol::{Command, Hello, Key, Telemetry};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;

/// From the environment:
/// - `SPLENDID_MQTT_HOST` (turns the bridge on), `SPLENDID_MQTT_PORT` (1883, 8883 with TLS)
/// - `SPLENDID_MQTT_TLS=1`: TLS, the broker checked against the public roots; or
///   `SPLENDID_MQTT_CA_FILE`: TLS, checked against your own certificate authority (PEM)
/// - `SPLENDID_MQTT_USERNAME`, `SPLENDID_MQTT_PASSWORD` or `SPLENDID_MQTT_PASSWORD_FILE`
/// - `SPLENDID_MQTT_DISCOVERY_PREFIX` (`homeassistant`), `SPLENDID_MQTT_TOPIC` (`splendid`)
/// - `SPLENDID_MQTT_POLL`: seconds between reads of each TV's settings and screen (120, at least
///   30)
#[derive(Clone)]
pub struct MqttConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub discovery: String,
    pub base: String,
    pub poll: Duration,
    pub tls: Option<std::sync::Arc<tokio_rustls::rustls::ClientConfig>>,
}

impl std::fmt::Debug for MqttConfig {
    // The password never reaches a log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MqttConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("discovery", &self.discovery)
            .field("base", &self.base)
            .field("poll", &self.poll)
            .field("tls", &self.tls.is_some())
            .finish_non_exhaustive()
    }
}

/// A topic prefix: letters, digits, `_`, `-`, and `/` between levels.
fn plain_topic(topic: &str) -> bool {
    !topic.is_empty()
        && topic.len() <= 64
        && !topic.starts_with('/')
        && !topic.ends_with('/')
        && !topic.contains("//")
        && topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-/".contains(&b))
}

impl MqttConfig {
    pub fn from_env(var: &dyn Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let Some(host) = var("SPLENDID_MQTT_HOST") else {
            return Ok(None);
        };
        let host = host.trim().to_owned();
        if host.contains(['/', ' ', '@']) {
            return Err(
                "SPLENDID_MQTT_HOST must be a host name or address, without mqtt://".into(),
            );
        }
        let ca = var("SPLENDID_MQTT_CA_FILE")
            .map(|file| {
                std::fs::read(file.trim()).map_err(|e| format!("SPLENDID_MQTT_CA_FILE: {e}"))
            })
            .transpose()?;
        let tls = match (ca, var("SPLENDID_MQTT_TLS").as_deref().map(str::trim)) {
            (Some(ca), _) => Some(
                mqtt::tls_config(Some(&ca)).map_err(|e| format!("SPLENDID_MQTT_CA_FILE: {e}"))?,
            ),
            (None, Some("1" | "true" | "on")) => Some(mqtt::tls_config(None)?),
            (None, None | Some("0" | "false" | "off" | "")) => None,
            (None, Some(_)) => return Err("SPLENDID_MQTT_TLS must be 1 or 0".into()),
        };
        let port = var("SPLENDID_MQTT_PORT")
            .unwrap_or_else(|| if tls.is_some() { "8883" } else { "1883" }.into())
            .trim()
            .parse()
            .map_err(|_| "SPLENDID_MQTT_PORT must be a port number")?;
        let password = match (
            var("SPLENDID_MQTT_PASSWORD"),
            var("SPLENDID_MQTT_PASSWORD_FILE"),
        ) {
            (Some(p), _) => Some(p),
            (None, Some(file)) => Some(
                std::fs::read_to_string(file.trim())
                    .map_err(|e| format!("SPLENDID_MQTT_PASSWORD_FILE: {e}"))?
                    .trim_end_matches(['\r', '\n'])
                    .to_owned(),
            ),
            (None, None) => None,
        };
        let discovery = var("SPLENDID_MQTT_DISCOVERY_PREFIX")
            .unwrap_or_else(|| "homeassistant".into())
            .trim()
            .to_owned();
        let base = var("SPLENDID_MQTT_TOPIC")
            .unwrap_or_else(|| "splendid".into())
            .trim()
            .to_owned();
        for (name, topic) in [
            ("SPLENDID_MQTT_DISCOVERY_PREFIX", &discovery),
            ("SPLENDID_MQTT_TOPIC", &base),
        ] {
            if !plain_topic(topic) {
                return Err(format!(
                    "{name} must be letters, digits, _ and -, with / between levels"
                ));
            }
        }
        let poll: u64 = var("SPLENDID_MQTT_POLL")
            .unwrap_or_else(|| "120".into())
            .trim()
            .parse()
            .map_err(|_| "SPLENDID_MQTT_POLL must be a number of seconds")?;
        Ok(Some(Self {
            host,
            port,
            username: var("SPLENDID_MQTT_USERNAME").map(|u| u.trim().to_owned()),
            password,
            discovery,
            base,
            poll: Duration::from_secs(poll.max(30)),
            tls,
        }))
    }
}

const KEEP_ALIVE: u16 = 60;
/// After a command, the TV's settings are read again this soon.
const AFTER_COMMAND: Duration = Duration::from_secs(2);
/// A failed read is tried again this soon.
const RETRY: Duration = Duration::from_secs(60);
/// Health sensors at most this often.
const SENSORS_EVERY: Duration = Duration::from_secs(30);

/// Settings Home Assistant may see and change: not the service menu, nor anything that waits for
/// another setting, nor the first-run setup (an on-screen wizard).
pub fn exposed(s: &Setting) -> bool {
    s.page != Page::ServiceMenu && settings::needs(s.id).is_none() && s.id != "general.run_setup"
}

/// On in Home Assistant from the start; the rest are there, disabled, to turn on. Restart and
/// power off wait to be turned on: a press there doesn't ask first, as the page does.
fn enabled_by_default(s: &Setting) -> bool {
    if s.destructive() {
        return false;
    }
    s.tv_control()
        || s.page == Page::Ambient
        || matches!(
            s.id,
            "screen_time.on"
                | "screen_time.daily"
                | "screen_time.bedtime"
                | "privacy.blocker"
                | "home.watch_time"
                | "game.now"
                | "game.moonlight"
                | "appearance.saver_preview"
        )
}

/// Discovery an earlier server published that this one no longer does: (component, key). The
/// picture mode was a select of LG's mode ids, wrong for most TVs; it only reads out now.
const RETIRED: [(&str, &str); 1] = [("select", "tv.picture_mode")];

fn component(s: &Setting) -> &'static str {
    match s.kind {
        Kind::Toggle => "switch",
        Kind::Choice { .. } | Kind::App { .. } => "select",
        Kind::Number { .. } => "number",
        Kind::Text { .. } => "text",
        Kind::Action { .. } => "button",
        Kind::Info => "sensor",
    }
}

/// The entity's name: the TV controls' own, the rest with their page ("Privacy: Ad tracking").
fn entity_name(s: &Setting) -> String {
    if s.tv_control() {
        s.name.to_owned()
    } else {
        format!("{}: {}", settings::page_info(s.page).title, s.name)
    }
}

/// An id usable in a discovery topic and as a unique id.
fn object(id: &str) -> String {
    id.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// A TV's settings as last read.
#[derive(Clone, Default)]
pub struct Snapshot {
    values: Map<String, Value>,
    /// Ids in the TV's own schema.
    ids: HashSet<String>,
    /// Installed apps (id, name), for settings that open one.
    apps: Vec<(String, String)>,
    root: bool,
}

impl Snapshot {
    pub fn from_reply(reply: &Value) -> Self {
        Self {
            values: reply["values"].as_object().cloned().unwrap_or_default(),
            ids: reply["schema"]["settings"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|s| s["id"].as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
            apps: reply["apps"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|a| {
                            Some((
                                a["id"].as_str()?.to_owned(),
                                a["title"].as_str()?.to_owned(),
                            ))
                        })
                        .take(500)
                        .collect()
                })
                .unwrap_or_default(),
            root: reply["root"] == true,
        }
    }

    /// The settings this TV offers Home Assistant: in its schema, and with a value (a setting
    /// this TV lacks has none), or an action it can do.
    pub fn entities(&self) -> impl Iterator<Item = &'static Setting> + '_ {
        SETTINGS.iter().filter(move |s| {
            exposed(s)
                && self.ids.contains(s.id)
                && if s.is_action() {
                    self.root || !s.root
                } else {
                    self.values.contains_key(s.id)
                }
        })
    }

    /// A list's choices with unique labels: its options, then for an app the TV's apps.
    pub fn choices(&self, s: &Setting) -> Vec<(Value, String)> {
        let (Kind::Choice { options } | Kind::App { options }) = s.kind else {
            return vec![];
        };
        let mut out: Vec<(Value, String)> = options
            .iter()
            .map(|o| (o.value.to_value(), o.label.to_owned()))
            .collect();
        if matches!(s.kind, Kind::App { .. }) {
            for (id, label) in self.app_labels(&out) {
                out.push((Value::from(id), label));
            }
        }
        out
    }

    /// The TV's apps by title, a title two apps share followed by the id; `taken` are choices
    /// already offered, whose values and labels the apps keep clear of.
    pub fn app_labels(&self, taken: &[(Value, String)]) -> Vec<(String, String)> {
        let mut apps = self.apps.clone();
        apps.sort_by_key(|(_, title)| title.to_lowercase());
        let mut out: Vec<(String, String)> = vec![];
        for (id, title) in apps {
            if taken.iter().any(|(v, _)| *v == id.as_str()) {
                continue;
            }
            let clash = |label: &str| {
                taken.iter().any(|(_, l)| l == label) || out.iter().any(|(_, l)| l == label)
            };
            let label = if clash(&title) {
                format!("{title} ({id})")
            } else {
                title
            };
            out.push((id, label));
        }
        out
    }

    /// A setting's state payload: `ON`/`OFF`, a choice's label, a number, text; `None` when
    /// the TV has no value (Home Assistant shows it as unknown).
    pub fn state(&self, s: &Setting) -> String {
        let value = self.values.get(s.id).unwrap_or(&Value::Null);
        let none = || "None".to_owned();
        if value.is_null() {
            return none();
        }
        match s.kind {
            Kind::Toggle => match value.as_bool() {
                Some(true) => "ON".into(),
                Some(false) => "OFF".into(),
                None => none(),
            },
            Kind::Choice { options } => options
                .iter()
                .find(|o| o.value.matches(value))
                .map_or_else(none, |o| o.label.to_owned()),
            Kind::App { .. } => self
                .choices(s)
                .into_iter()
                .find(|(v, _)| v == value)
                .map_or_else(none, |(_, l)| l),
            Kind::Number { .. } => value
                .as_i64()
                .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
                .map_or_else(none, |n| n.to_string()),
            Kind::Text { .. } | Kind::Info => match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            },
            Kind::Action { .. } => none(),
        }
    }

    /// The value a command from Home Assistant asks for, checked against the schema.
    pub fn command(&self, s: &Setting, payload: &str) -> Result<Value, String> {
        let payload = payload.trim();
        let value = match s.kind {
            Kind::Action { .. } => return Ok(Value::Null),
            Kind::Info => return Err(format!("{} only reads out", s.name)),
            Kind::Toggle => match payload.to_ascii_uppercase().as_str() {
                "ON" | "TRUE" | "1" => Value::Bool(true),
                "OFF" | "FALSE" | "0" => Value::Bool(false),
                _ => return Err(format!("{}: send ON or OFF", s.name)),
            },
            Kind::Choice { .. } | Kind::App { .. } => {
                let choices = self.choices(s);
                choices
                    .iter()
                    .find(|(_, l)| l == payload)
                    .or_else(|| {
                        choices.iter().find(|(v, _)| match v {
                            Value::String(text) => text == payload,
                            Value::Number(n) => {
                                n.as_i64().is_some_and(|n| payload.parse() == Ok(n))
                            }
                            _ => false,
                        })
                    })
                    .map(|(v, _)| v.clone())
                    .ok_or_else(|| format!("{}: no choice {payload:?}", s.name))?
            }
            Kind::Number { .. } => payload
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .map(|n| Value::from(n.round() as i64))
                .ok_or_else(|| format!("{}: send a number", s.name))?,
            Kind::Text { .. } => Value::from(payload),
        };
        s.check(&value)
    }
}

/// A health sensor read from the TV's telemetry (every 5 s; sent on at most every 30 s).
struct Health {
    key: &'static str,
    name: &'static str,
    unit: &'static str,
    class: Option<&'static str>,
    decimals: usize,
    /// On in Home Assistant from the start.
    enabled: bool,
    read: fn(&Telemetry) -> Option<f32>,
}

const HEALTH: &[Health] = &[
    Health {
        key: "cpu",
        name: "CPU",
        unit: "%",
        class: None,
        decimals: 1,
        enabled: true,
        read: |t| t.cpu_percent,
    },
    Health {
        key: "temperature",
        name: "Temperature",
        unit: "°C",
        class: Some("temperature"),
        decimals: 1,
        enabled: true,
        read: |t| t.temperature_c,
    },
    Health {
        key: "memory",
        name: "Memory used",
        unit: "%",
        class: None,
        decimals: 1,
        enabled: true,
        read: Telemetry::mem_used_percent,
    },
    Health {
        key: "swap",
        name: "Swap used",
        unit: "MB",
        class: Some("data_size"),
        decimals: 0,
        enabled: false,
        read: |t| t.swap_used_mb.map(|v| v as f32),
    },
    Health {
        key: "wifi",
        name: "Wi-Fi signal",
        unit: "dBm",
        class: Some("signal_strength"),
        decimals: 0,
        enabled: false,
        read: |t| t.wifi_dbm.map(|v| v as f32),
    },
    Health {
        key: "download",
        name: "Download",
        unit: "kbit/s",
        class: Some("data_rate"),
        decimals: 0,
        enabled: false,
        read: |t| t.net_rx_kbps,
    },
    Health {
        key: "upload",
        name: "Upload",
        unit: "kbit/s",
        class: Some("data_rate"),
        decimals: 0,
        enabled: false,
        read: |t| t.net_tx_kbps,
    },
    Health {
        key: "flash_wear",
        name: "Flash wear",
        unit: "%",
        class: None,
        decimals: 0,
        enabled: false,
        read: |t| t.emmc_wear_percent.map(|v| v as f32),
    },
    Health {
        key: "storage_free",
        name: "App storage free",
        unit: "MB",
        class: Some("data_size"),
        decimals: 0,
        enabled: false,
        read: |t| t.storage_free_mb.map(|v| v as f32),
    },
    Health {
        key: "uptime",
        name: "Uptime",
        unit: "h",
        class: Some("duration"),
        decimals: 1,
        enabled: false,
        read: |t| t.uptime_s.map(|v| v as f32 / 3600.),
    },
];

/// The remote's keys as buttons: the payload sent to `<base>/<tv>/key`, the name, and whether
/// the button is on in Home Assistant from the start (the arrows are there to turn on).
const KEYS: &[(Key, &str, &str, bool)] = &[
    (Key::Up, "up", "Remote up", false),
    (Key::Down, "down", "Remote down", false),
    (Key::Left, "left", "Remote left", false),
    (Key::Right, "right", "Remote right", false),
    (Key::Ok, "ok", "Remote OK", false),
    (Key::Back, "back", "Remote Back", false),
    (Key::Home, "home", "Remote Home", true),
    (Key::Settings, "settings", "Remote Settings", false),
    (Key::Play, "play", "Play", true),
    (Key::Pause, "pause", "Pause", true),
    (Key::Stop, "stop", "Stop", true),
    (Key::Rewind, "rewind", "Rewind", false),
    (Key::FastForward, "fast-forward", "Fast forward", false),
    (Key::VolumeUp, "volume-up", "Volume up", true),
    (Key::VolumeDown, "volume-down", "Volume down", true),
    (Key::Mute, "mute", "Mute", true),
];

/// What the TV's Metrics read says about the screen and the remote (read with its settings).
#[derive(Clone, Default, PartialEq)]
struct Live {
    app_id: Option<String>,
    hdmi: Option<u8>,
    input: Option<String>,
    hdr: Option<String>,
    remote_battery: Option<u32>,
}

impl Live {
    fn from_metrics(m: &Metrics) -> Self {
        Self {
            app_id: m.screen.app_id.clone(),
            hdmi: m.screen.hdmi,
            input: m.screen.input_label.clone(),
            hdr: m.screen.hdr.clone(),
            remote_battery: m.remote.as_ref().and_then(|r| r.battery_percent),
        }
    }

    /// What is on screen, by name: the app's title, the input's name, or the app's id.
    fn on_screen(&self, snapshot: Option<&Snapshot>) -> String {
        if let Some(n) = self.hdmi {
            return self.input.clone().unwrap_or_else(|| format!("HDMI {n}"));
        }
        let Some(id) = &self.app_id else {
            return "None".into();
        };
        snapshot
            .and_then(|s| s.apps.iter().find(|(a, _)| a == id))
            .map_or_else(|| id.clone(), |(_, title)| title.clone())
    }
}

#[derive(Default)]
struct Tv {
    name: String,
    online: bool,
    hello: Option<Hello>,
    telemetry: Option<Telemetry>,
    safe_mode: Option<bool>,
    snapshot: Option<Snapshot>,
    live: Option<Live>,
    next_read: Option<Instant>,
    reading: bool,
    sensors_at: Option<Instant>,
    /// Discovery topics published for it (in this server's run).
    discovered: HashSet<String>,
}

/// Whether the TV's agent does `command` (an older one lacks the newer commands).
fn can(tv: &Tv, command: &str) -> bool {
    tv.hello
        .as_ref()
        .is_some_and(|h| h.commands.iter().any(|c| c == command))
}

/// What goes to the broker, retained state sent again only when it changed.
struct Out {
    writer: mqtt::Writer,
    sent: HashMap<String, Vec<u8>>,
}

impl Out {
    async fn raw(&mut self, bytes: &[u8]) -> Result<(), String> {
        let lost = |e: std::io::Error| format!("lost the broker: {e}");
        self.writer.write_all(bytes).await.map_err(lost)?;
        // TLS holds records back until flushed.
        self.writer.flush().await.map_err(lost)
    }

    /// A retained message, unless the broker already has this payload from us.
    async fn retain(&mut self, topic: &str, payload: &[u8]) -> Result<(), String> {
        if self.sent.get(topic).is_some_and(|p| p == payload) {
            return Ok(());
        }
        self.raw(&mqtt::publish_packet(topic, payload, true))
            .await?;
        self.sent.insert(topic.to_owned(), payload.to_vec());
        Ok(())
    }
}

enum Done {
    /// A TV's settings, and what its Metrics read says where it has one.
    Read(String, Result<Value, String>, Option<Live>),
    /// A command sent: the TV, what it was, its outcome.
    Sent(String, String, Result<(), String>),
}

pub struct Bridge {
    app: Shared,
    cfg: MqttConfig,
    tvs: BTreeMap<String, Tv>,
    done_tx: mpsc::UnboundedSender<Done>,
    done_rx: mpsc::UnboundedReceiver<Done>,
}

impl Bridge {
    pub fn new(app: Shared, cfg: MqttConfig) -> Self {
        let (done_tx, done_rx) = mpsc::unbounded_channel();
        Self {
            app,
            cfg,
            tvs: BTreeMap::new(),
            done_tx,
            done_rx,
        }
    }

    fn topic(&self, tv: &str, rest: &str) -> String {
        format!("{}/{tv}/{rest}", self.cfg.base)
    }

    fn bridge_topic(&self) -> String {
        format!("{}/bridge/availability", self.cfg.base)
    }

    /// The paired TVs as the store has them, with what the hub knows. A TV no longer paired is
    /// taken out of Home Assistant.
    async fn refresh_tvs(&mut self, out: &mut Out) -> Result<(), String> {
        let paired = self.app.store.devices();
        let ids: HashSet<&str> = paired.iter().map(|d| d.id.as_str()).collect();
        let gone: Vec<String> = self
            .tvs
            .keys()
            .filter(|id| !ids.contains(id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            if let Some(tv) = self.tvs.remove(&id) {
                for topic in tv.discovered {
                    out.raw(&mqtt::publish_packet(&topic, b"", true)).await?;
                    out.sent.remove(&topic);
                }
            }
            let prefix = format!("{}/{id}/", self.cfg.base);
            let retained: Vec<String> = out
                .sent
                .keys()
                .filter(|t| t.starts_with(&prefix))
                .cloned()
                .collect();
            for topic in retained {
                out.raw(&mqtt::publish_packet(&topic, b"", true)).await?;
                out.sent.remove(&topic);
            }
        }
        for device in paired {
            if self.tvs.contains_key(&device.id) {
                if let Some(tv) = self.tvs.get_mut(&device.id) {
                    tv.name = device.name;
                }
                continue;
            }
            let snapshot = self.app.hub.snapshot(&device.id);
            let mut tv = Tv {
                name: device.name,
                online: snapshot["online"] == true,
                hello: serde_json::from_value(snapshot["hello"].clone()).ok(),
                telemetry: serde_json::from_value(snapshot["telemetry"].clone()).ok(),
                safe_mode: snapshot
                    .get("status")
                    .filter(|s| s.is_object())
                    .map(|s| !s["safeMode"].is_null()),
                next_read: Some(Instant::now()),
                ..Tv::default()
            };
            // Entities an earlier server offered under another kind: counted as published, so the
            // first publish takes them out of Home Assistant (their config is retained).
            tv.discovered = RETIRED
                .iter()
                .map(|(component, key)| self.discovery_topic(&device.id, component, key))
                .collect();
            self.tvs.insert(device.id.clone(), tv);
            self.publish_tv(&device.id, out).await?;
        }
        Ok(())
    }

    /// The device block every entity of a TV carries.
    fn device(&self, id: &str, tv: &Tv) -> Value {
        let mut device = json!({
            "identifiers": [format!("splendid_{}", object(id))],
            "name": tv.name,
            "manufacturer": "LG",
        });
        if let Some(hello) = &tv.hello {
            if let Some(model) = &hello.model {
                device["model"] = json!(model);
            }
            if let Some(version) = &hello.app_version {
                device["sw_version"] = json!(format!("Splendid {version}"));
            }
        }
        if let Some(url) = self.app.config.public_urls.first() {
            device["configuration_url"] = json!(format!("{url}/#/tv/{id}"));
        }
        device
    }

    fn entity(&self, id: &str, tv: &Tv, key: &str, name: &str) -> Value {
        json!({
            "name": name,
            "unique_id": format!("splendid_{}_{}", object(id), object(key)),
            "device": self.device(id, tv),
            "origin": {"name": "Splendid server", "sw_version": env!("CARGO_PKG_VERSION")},
            "availability": [
                {"topic": self.bridge_topic()},
                {"topic": self.topic(id, "availability")},
            ],
            "availability_mode": "all",
        })
    }

    /// Discovery for one setting.
    fn setting_config(&self, id: &str, tv: &Tv, s: &Setting, snapshot: &Snapshot) -> Value {
        let mut c = self.entity(id, tv, s.id, &entity_name(s));
        let state = self.topic(id, &format!("state/{}", s.id));
        let set = self.topic(id, &format!("set/{}", s.id));
        if !s.is_action() {
            c["state_topic"] = json!(state);
        }
        if !matches!(s.kind, Kind::Info) {
            c["command_topic"] = json!(set);
        }
        match s.kind {
            Kind::Toggle => {}
            Kind::Choice { .. } | Kind::App { .. } => {
                c["options"] = json!(
                    snapshot
                        .choices(s)
                        .into_iter()
                        .map(|(_, l)| l)
                        .collect::<Vec<_>>()
                );
            }
            Kind::Number {
                min,
                max,
                step,
                unit,
                ..
            } => {
                c["min"] = json!(min);
                c["max"] = json!(max);
                c["step"] = json!(step);
                c["mode"] = json!(if (max - min) / step.max(1) <= 200 {
                    "slider"
                } else {
                    "box"
                });
                if !unit.is_empty() {
                    c["unit_of_measurement"] = json!(unit);
                }
            }
            Kind::Text { max } => {
                c["max"] = json!(max.min(255));
                c["mode"] = json!("text");
            }
            Kind::Action { .. } => c["payload_press"] = json!("PRESS"),
            Kind::Info => {}
        }
        if matches!(s.kind, Kind::Info) {
            c["entity_category"] = json!("diagnostic");
        } else if !(s.tv_control() || s.page == Page::Ambient) {
            c["entity_category"] = json!("config");
        }
        if !enabled_by_default(s) {
            c["enabled_by_default"] = json!(false);
        }
        c
    }

    fn discovery_topic(&self, id: &str, component: &str, key: &str) -> String {
        format!(
            "{}/{component}/splendid_{}/{}/config",
            self.cfg.discovery,
            object(id),
            object(key)
        )
    }

    /// Everything about one TV: availability, health sensors, and its settings once read.
    async fn publish_tv(&mut self, id: &str, out: &mut Out) -> Result<(), String> {
        let Some(tv) = self.tvs.get(id) else {
            return Ok(());
        };
        let mut wanted: Vec<(String, Value)> = vec![];
        for h in HEALTH {
            let mut c = self.entity(id, tv, h.key, h.name);
            c["state_topic"] = json!(self.topic(id, &format!("sensor/{}", h.key)));
            c["unit_of_measurement"] = json!(h.unit);
            c["state_class"] = json!("measurement");
            c["entity_category"] = json!("diagnostic");
            if let Some(class) = h.class {
                c["device_class"] = json!(class);
            }
            if !h.enabled {
                c["enabled_by_default"] = json!(false);
            }
            wanted.push((self.discovery_topic(id, "sensor", h.key), c));
        }
        let mut safe = self.entity(id, tv, "safe_mode", "Safe mode");
        safe["state_topic"] = json!(self.topic(id, "sensor/safe_mode"));
        safe["device_class"] = json!("problem");
        safe["entity_category"] = json!("diagnostic");
        wanted.push((self.discovery_topic(id, "binary_sensor", "safe_mode"), safe));
        let mut states: Vec<(String, String)> = vec![];
        let snapshot = tv.snapshot.as_ref();
        if can(tv, "metrics") {
            let live = tv.live.clone().unwrap_or_default();
            let mut screen = self.entity(id, tv, "on_screen", "On screen");
            screen["state_topic"] = json!(self.topic(id, "sensor/on_screen"));
            screen["icon"] = json!("mdi:television-play");
            wanted.push((self.discovery_topic(id, "sensor", "on_screen"), screen));
            let mut hdr = self.entity(id, tv, "hdr", "HDR");
            hdr["state_topic"] = json!(self.topic(id, "sensor/hdr"));
            hdr["icon"] = json!("mdi:hdr");
            hdr["enabled_by_default"] = json!(false);
            wanted.push((self.discovery_topic(id, "sensor", "hdr"), hdr));
            let mut battery = self.entity(id, tv, "remote_battery", "Remote battery");
            battery["state_topic"] = json!(self.topic(id, "sensor/remote_battery"));
            battery["unit_of_measurement"] = json!("%");
            battery["device_class"] = json!("battery");
            battery["state_class"] = json!("measurement");
            battery["entity_category"] = json!("diagnostic");
            wanted.push((
                self.discovery_topic(id, "sensor", "remote_battery"),
                battery,
            ));
            let none = || "None".to_owned();
            states.push((self.topic(id, "sensor/on_screen"), live.on_screen(snapshot)));
            states.push((
                self.topic(id, "sensor/hdr"),
                live.hdr.clone().unwrap_or_else(none),
            ));
            states.push((
                self.topic(id, "sensor/remote_battery"),
                live.remote_battery.map_or_else(none, |b| b.to_string()),
            ));
            if let Some(snapshot) = snapshot.filter(|s| can(tv, "launch") && !s.apps.is_empty()) {
                let apps = snapshot.app_labels(&[]);
                let mut open = self.entity(id, tv, "open_app", "Open app");
                open["state_topic"] = json!(self.topic(id, "state/app"));
                open["command_topic"] = json!(self.topic(id, "app"));
                open["options"] = json!(apps.iter().map(|(_, l)| l).collect::<Vec<_>>());
                open["icon"] = json!("mdi:apps");
                wanted.push((self.discovery_topic(id, "select", "open_app"), open));
                let front = apps
                    .iter()
                    .find(|(a, _)| Some(a) == live.app_id.as_ref() && live.hdmi.is_none())
                    .map_or_else(none, |(_, l)| l.clone());
                states.push((self.topic(id, "state/app"), front));
            }
        }
        if can(tv, "key") {
            for (_, payload, name, enabled) in KEYS {
                let key = format!("key_{}", object(payload));
                let mut c = self.entity(id, tv, &key, name);
                c["command_topic"] = json!(self.topic(id, "key"));
                c["payload_press"] = json!(payload);
                if !enabled {
                    c["enabled_by_default"] = json!(false);
                }
                wanted.push((self.discovery_topic(id, "button", &key), c));
            }
        }
        if let Some(snapshot) = snapshot {
            for s in snapshot.entities() {
                wanted.push((
                    self.discovery_topic(id, component(s), s.id),
                    self.setting_config(id, tv, s, snapshot),
                ));
                if !s.is_action() {
                    states.push((
                        self.topic(id, &format!("state/{}", s.id)),
                        snapshot.state(s),
                    ));
                }
            }
        }
        let availability = if tv.online { "online" } else { "offline" };
        let old: Vec<String> = tv
            .discovered
            .iter()
            .filter(|t| !wanted.iter().any(|(w, _)| w == *t))
            .cloned()
            .collect();
        out.retain(&self.topic(id, "availability"), availability.as_bytes())
            .await?;
        for (topic, config) in &wanted {
            out.retain(topic, config.to_string().as_bytes()).await?;
        }
        for (topic, payload) in &states {
            out.retain(topic, payload.as_bytes()).await?;
        }
        // Gone from the TV (an app removed, root lost): gone from Home Assistant.
        for topic in &old {
            out.raw(&mqtt::publish_packet(topic, b"", true)).await?;
            out.sent.remove(topic);
        }
        if let Some(tv) = self.tvs.get_mut(id) {
            tv.discovered = wanted.into_iter().map(|(t, _)| t).collect();
        }
        self.publish_health(id, out, true).await
    }

    async fn publish_health(&mut self, id: &str, out: &mut Out, now: bool) -> Result<(), String> {
        let Some(tv) = self.tvs.get_mut(id) else {
            return Ok(());
        };
        if !now && tv.sensors_at.is_some_and(|t| t.elapsed() < SENSORS_EVERY) {
            return Ok(());
        }
        tv.sensors_at = Some(Instant::now());
        let mut messages = vec![];
        for h in HEALTH {
            let value = tv
                .telemetry
                .as_ref()
                .and_then(h.read)
                .filter(|v| v.is_finite());
            messages.push((
                format!("{}/{id}/sensor/{}", self.cfg.base, h.key),
                value.map_or_else(|| "None".to_owned(), |v| format!("{v:.*}", h.decimals)),
            ));
        }
        if let Some(safe) = tv.safe_mode {
            messages.push((
                format!("{}/{id}/sensor/safe_mode", self.cfg.base),
                if safe { "ON" } else { "OFF" }.to_owned(),
            ));
        }
        for (topic, payload) in messages {
            out.retain(&topic, payload.as_bytes()).await?;
        }
        Ok(())
    }

    /// Starts the reads that are due, one at a time per TV.
    fn read_due(&mut self) {
        let now = Instant::now();
        for (id, tv) in &mut self.tvs {
            if !tv.online || tv.reading || tv.next_read.is_none_or(|t| t > now) {
                continue;
            }
            tv.reading = true;
            let metrics = can(tv, "metrics");
            let app = self.app.clone();
            let done = self.done_tx.clone();
            let id = id.clone();
            tokio::spawn(async move {
                let ask = |command| {
                    let app = app.clone();
                    let id = id.clone();
                    async move {
                        app.hub
                            .request(&id, command, Duration::from_secs(30))
                            .await
                            .and_then(|r| {
                                if r.ok {
                                    Ok(r.result)
                                } else {
                                    Err(r.error.unwrap_or_else(|| "The TV refused".into()))
                                }
                            })
                    }
                };
                let result = ask(Command::GetSettings).await;
                // One after the other: the TV answers one read at a time anyway.
                let live = if metrics && result.is_ok() {
                    ask(Command::Metrics)
                        .await
                        .ok()
                        .and_then(|m| serde_json::from_value::<Metrics>(m).ok())
                        .map(|m| Live::from_metrics(&m))
                } else {
                    None
                };
                let _ = done.send(Done::Read(id, result, live));
            });
        }
    }

    async fn on_event(&mut self, event: Value, out: &mut Out) -> Result<(), String> {
        let Some(id) = event["device"].as_str() else {
            return Ok(());
        };
        let Some(tv) = self.tvs.get_mut(id) else {
            return Ok(());
        };
        let data = event["data"].clone();
        match event["type"].as_str() {
            Some("online") => {
                tv.online = data == true;
                if tv.online {
                    tv.next_read = Some(Instant::now());
                }
                let payload = if tv.online { "online" } else { "offline" };
                let topic = self.topic(id, "availability");
                out.retain(&topic, payload.as_bytes()).await?;
            }
            Some("hello") => {
                let hello: Option<Hello> = serde_json::from_value(data).ok();
                let changed = hello.as_ref().map(|h| (&h.model, &h.app_version))
                    != tv.hello.as_ref().map(|h| (&h.model, &h.app_version));
                tv.hello = hello;
                if changed {
                    let id = id.to_owned();
                    self.publish_tv(&id, out).await?;
                }
            }
            Some("telemetry") => {
                tv.telemetry = serde_json::from_value(data).ok();
                let id = id.to_owned();
                self.publish_health(&id, out, false).await?;
            }
            Some("status") => {
                tv.safe_mode = data.is_object().then(|| !data["safeMode"].is_null());
            }
            _ => {}
        }
        Ok(())
    }

    async fn on_done(&mut self, done: Done, out: &mut Out) -> Result<(), String> {
        match done {
            Done::Read(id, result, live) => {
                let Some(tv) = self.tvs.get_mut(&id) else {
                    return Ok(());
                };
                tv.reading = false;
                if live.is_some() {
                    tv.live = live;
                }
                match result {
                    Ok(reply) => {
                        tv.snapshot = Some(Snapshot::from_reply(&reply));
                        tv.next_read = Some(Instant::now() + self.cfg.poll);
                        self.publish_tv(&id, out).await?;
                    }
                    Err(e) => {
                        tv.next_read = Some(Instant::now() + RETRY.min(self.cfg.poll));
                        eprintln!("MQTT: couldn't read {}'s settings: {e}", tv.name);
                    }
                }
            }
            Done::Sent(id, what, result) => {
                if let Some(tv) = self.tvs.get_mut(&id) {
                    if let Err(e) = result {
                        eprintln!("MQTT: {} refused {what}: {e}", tv.name);
                    }
                    // A key only moves what is on screen; the rest shows in the next read.
                    if !what.starts_with("key ") {
                        tv.next_read = Some(Instant::now() + AFTER_COMMAND);
                    }
                }
            }
        }
        Ok(())
    }

    /// A message on a command topic: `<base>/<tv>/set/<setting id>`, `<base>/<tv>/key` or
    /// `<base>/<tv>/app`.
    fn on_command(&mut self, topic: &str, payload: &[u8]) {
        let Some(rest) = topic.strip_prefix(&format!("{}/", self.cfg.base)) else {
            return;
        };
        let mut parts = rest.splitn(3, '/');
        let (Some(id), Some(kind)) = (parts.next(), parts.next()) else {
            return;
        };
        let Some(tv) = self.tvs.get(id) else {
            return;
        };
        let payload = String::from_utf8_lossy(&payload[..payload.len().min(1024)]);
        let payload = payload.trim();
        let sent = match (kind, parts.next()) {
            ("set", Some(setting)) => self.setting_command(tv, setting, payload),
            ("key", None) if can(tv, "key") => KEYS
                .iter()
                .find(|(_, p, _, _)| *p == payload)
                .map(|(key, p, _, _)| (format!("key {p}"), Command::Key { key: *key }))
                .ok_or_else(|| format!("no key {payload:?}")),
            ("app", None) if can(tv, "launch") => tv
                .snapshot
                .as_ref()
                .and_then(|s| {
                    s.app_labels(&[])
                        .into_iter()
                        .find(|(app, label)| label == payload || app == payload)
                })
                .filter(|(app, _)| splendid_protocol::valid_app_id(app))
                .map(|(app, _)| (format!("opening {app}"), Command::Launch { app_id: app }))
                .ok_or_else(|| format!("no app {payload:?} on the TV")),
            _ => return,
        };
        let (what, command) = match sent {
            Ok(sent) => sent,
            Err(e) => {
                eprintln!("MQTT: {}: {e}", tv.name);
                return;
            }
        };
        let app = self.app.clone();
        let done = self.done_tx.clone();
        let id = id.to_owned();
        tokio::spawn(async move {
            let setting = match &command {
                Command::SetSettings { changes } => changes.keys().next().cloned(),
                _ => None,
            };
            let result = app
                .hub
                .request(&id, command, Duration::from_secs(30))
                .await
                .and_then(|reply| match (reply.ok, &setting) {
                    (true, None) => Ok(()),
                    (true, Some(setting)) => match reply.result["results"][setting].as_str() {
                        Some("ok") => Ok(()),
                        Some(why) => Err(why.to_owned()),
                        None => Err("The TV refused".into()),
                    },
                    (false, _) => Err(reply.error.unwrap_or_else(|| "The TV refused".into())),
                });
            let _ = done.send(Done::Sent(id, what, result));
        });
    }

    /// `set-settings` for a setting Home Assistant may change, with the value its payload asks
    /// for, checked as the server page's are.
    fn setting_command(
        &self,
        tv: &Tv,
        setting: &str,
        payload: &str,
    ) -> Result<(String, Command), String> {
        let s = settings::find(setting)
            .filter(|s| exposed(s))
            .ok_or_else(|| format!("{setting} can't be set from Home Assistant"))?;
        let snapshot = tv
            .snapshot
            .as_ref()
            .filter(|snap| snap.entities().any(|e| e.id == s.id))
            .ok_or_else(|| format!("{setting} isn't read from the TV yet"))?;
        let value = snapshot.command(s, payload)?;
        let changes: BTreeMap<String, Value> = [(s.id.to_owned(), value)].into();
        if let Some(problem) = crate::settings_problem(&changes) {
            return Err(problem);
        }
        Ok((s.id.to_owned(), Command::SetSettings { changes }))
    }

    /// One connection to the broker, until it ends.
    async fn session(&mut self) -> Result<(), String> {
        let client_id = format!("splendid-server-{}", self.cfg.base.replace('/', "-"));
        let will_topic = self.bridge_topic();
        let session = mqtt::connect(
            &self.cfg.host,
            self.cfg.port,
            self.cfg.tls.as_ref(),
            &mqtt::Connect {
                client_id: &client_id,
                username: self.cfg.username.as_deref(),
                password: self.cfg.password.as_deref(),
                keep_alive: KEEP_ALIVE,
                will: Some(mqtt::Will {
                    topic: &will_topic,
                    payload: b"offline",
                    retain: true,
                }),
            },
        )
        .await?;
        println!(
            "MQTT: connected to {}:{}{}, Home Assistant discovery under {}/",
            self.cfg.host,
            self.cfg.port,
            if self.cfg.tls.is_some() { " (TLS)" } else { "" },
            self.cfg.discovery
        );
        let mqtt::Session { mut reader, writer } = session;
        let mut out = Out {
            writer,
            sent: HashMap::new(),
        };
        let mut events = self.app.hub.events.subscribe();
        out.retain(&will_topic, b"online").await?;
        let settings = format!("{}/+/set/+", self.cfg.base);
        let keys = format!("{}/+/key", self.cfg.base);
        let apps = format!("{}/+/app", self.cfg.base);
        let birth = format!("{}/status", self.cfg.discovery);
        out.raw(&mqtt::subscribe_packet(
            1,
            &[&settings, &keys, &apps, &birth],
        ))
        .await?;
        // Everything again: the broker may have lost what it had.
        for tv in self.tvs.values_mut() {
            tv.discovered.clear();
        }
        let ids: Vec<String> = self.tvs.keys().cloned().collect();
        for id in ids {
            self.publish_tv(&id, &mut out).await?;
        }
        self.refresh_tvs(&mut out).await?;
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        let mut ping = tokio::time::interval(Duration::from_secs(u64::from(KEEP_ALIVE) / 2));
        ping.tick().await;
        let mut heard = Instant::now();
        loop {
            tokio::select! {
                packet = reader.next() => {
                    heard = Instant::now();
                    match packet? {
                        Packet::Publish { topic, payload, ack } => {
                            if let Some(id) = ack {
                                out.raw(&mqtt::puback_packet(id)).await?;
                            }
                            if topic == birth {
                                // Home Assistant started again: send everything again.
                                if payload == b"online" {
                                    out.sent.clear();
                                    out.retain(&will_topic, b"online").await?;
                                    let ids: Vec<String> = self.tvs.keys().cloned().collect();
                                    for id in ids {
                                        self.publish_tv(&id, &mut out).await?;
                                    }
                                }
                            } else {
                                self.on_command(&topic, &payload);
                            }
                        }
                        Packet::SubAck { ok: false, .. } => {
                            return Err("the broker refused the subscriptions".into());
                        }
                        _ => {}
                    }
                }
                event = events.recv() => match event {
                    Ok(event) => self.on_event(event, &mut out).await?,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
                },
                Some(done) = self.done_rx.recv() => self.on_done(done, &mut out).await?,
                _ = tick.tick() => {
                    self.refresh_tvs(&mut out).await?;
                    self.read_due();
                }
                _ = ping.tick() => {
                    if heard.elapsed() > Duration::from_secs(u64::from(KEEP_ALIVE) * 3 / 2) {
                        return Err("the broker stopped answering".into());
                    }
                    out.raw(&mqtt::PINGREQ).await?;
                }
            }
        }
    }
}

/// Keeps the bridge connected, waiting longer after each failure (5 s up to a minute).
pub async fn run(app: Shared, cfg: MqttConfig) {
    let mut bridge = Bridge::new(app, cfg);
    let mut wait = 5;
    loop {
        let started = Instant::now();
        if let Err(e) = bridge.session().await {
            eprintln!("MQTT: {e}");
        }
        for tv in bridge.tvs.values_mut() {
            tv.reading = false;
        }
        if started.elapsed() > Duration::from_secs(60) {
            wait = 5;
        }
        tokio::time::sleep(Duration::from_secs(wait)).await;
        wait = (wait * 2).min(60);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn config_from_the_environment() {
        assert!(MqttConfig::from_env(&env(&[])).unwrap().is_none());
        let c = MqttConfig::from_env(&env(&[
            ("SPLENDID_MQTT_HOST", "192.0.2.5"),
            ("SPLENDID_MQTT_USERNAME", "splendid"),
            ("SPLENDID_MQTT_PASSWORD", "secret-pw"),
            ("SPLENDID_MQTT_POLL", "5"),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!((c.host.as_str(), c.port), ("192.0.2.5", 1883));
        assert_eq!(
            (c.discovery.as_str(), c.base.as_str()),
            ("homeassistant", "splendid")
        );
        assert_eq!(c.poll, Duration::from_secs(30), "at least 30 s");
        assert!(c.tls.is_none());
        assert!(!format!("{c:?}").contains("secret-pw"));
        let tls = MqttConfig::from_env(&env(&[
            ("SPLENDID_MQTT_HOST", "broker.example"),
            ("SPLENDID_MQTT_TLS", "1"),
        ]))
        .unwrap()
        .unwrap();
        assert!(tls.tls.is_some());
        assert_eq!(tls.port, 8883);
        let dir = std::env::temp_dir().join(format!("splendid-mqtt-ca-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let not_pem = dir.join("ca.pem");
        std::fs::write(&not_pem, "hello").unwrap();
        let not_pem = not_pem.to_string_lossy().into_owned();
        let missing = dir.join("missing.pem").to_string_lossy().into_owned();
        for bad in [
            ("SPLENDID_MQTT_HOST", "mqtt://192.0.2.5"),
            ("SPLENDID_MQTT_TOPIC", "splendid/#"),
            ("SPLENDID_MQTT_DISCOVERY_PREFIX", "/ha"),
            ("SPLENDID_MQTT_PORT", "x"),
            ("SPLENDID_MQTT_TLS", "maybe"),
            ("SPLENDID_MQTT_CA_FILE", &not_pem),
            ("SPLENDID_MQTT_CA_FILE", &missing),
        ] {
            let mut pairs = vec![("SPLENDID_MQTT_HOST", "192.0.2.5")];
            pairs.retain(|(k, _)| *k != bad.0);
            pairs.push(bad);
            assert!(MqttConfig::from_env(&env(&pairs)).is_err(), "{bad:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    fn snapshot() -> Snapshot {
        Snapshot::from_reply(&json!({
            "schema": settings::schema(),
            "values": {
                "tv.screen_shift": true,
                "tv.picture_mode": "filmMaker",
                "tv.backlight": 80,
                "tv.panel_hours": "4769 h",
                "remote.netflix": "org.jellyfin.webos",
                "general.greeting_name": "Sam",
                "screen_time.daily": 120,
                "service.allowed": true,
                "service.locked": true,
            },
            "apps": [{"id": "org.jellyfin.webos", "title": "Jellyfin"}, {"id": "com.example.b", "title": "Jellyfin"}],
            "root": true,
        }))
    }

    #[test]
    fn settings_become_entities_and_states() {
        let snap = snapshot();
        let ids: Vec<&str> = snap.entities().map(|s| s.id).collect();
        // With a value, or an action the TV can do; never the service menu or the setup.
        for id in [
            "tv.screen_shift",
            "tv.backlight",
            "tv.power_off",
            "tv.restart",
            "screen_time.daily",
        ] {
            assert!(ids.contains(&id), "{id}");
        }
        for id in [
            "service.allowed",
            "service.locked",
            "service.in_start",
            "general.run_setup",
            "tv.sleep_timer",
        ] {
            assert!(!ids.contains(&id), "{id}");
        }
        let find = |id| settings::find(id).unwrap();
        assert_eq!(snap.state(find("tv.screen_shift")), "ON");
        assert_eq!(snap.state(find("tv.backlight")), "80");
        assert_eq!(snap.state(find("tv.panel_hours")), "4769 h");
        assert_eq!(snap.state(find("screen_time.daily")), "2 hours");
        assert_eq!(snap.state(find("remote.netflix")), "Jellyfin");
        assert_eq!(snap.state(find("general.greeting_name")), "Sam");
        // Two apps with one name stay apart.
        let labels: Vec<String> = snap
            .choices(find("remote.netflix"))
            .into_iter()
            .map(|(_, l)| l)
            .collect();
        assert!(labels.contains(&"Jellyfin (com.example.b)".to_owned()));
        assert_eq!(component(find("tv.power_off")), "button");
        // The picture mode reads out (an older TV sends LG's id, a newer one the name).
        assert_eq!(component(find("tv.picture_mode")), "sensor");
        assert_eq!(snap.state(find("tv.picture_mode")), "filmMaker");
        assert!(snap.command(find("tv.picture_mode"), "Vivid").is_err());
        assert_eq!(
            entity_name(find("screen_time.daily")),
            "Screen time: Each day"
        );
        assert_eq!(entity_name(find("tv.backlight")), "OLED light");
        // The TV's own controls are told by their ids, so they keep their plain names and
        // start enabled whichever settings page shows them.
        for s in SETTINGS.iter().filter(|s| s.tv_control()) {
            assert_eq!(entity_name(s), s.name);
            assert_eq!(enabled_by_default(s), !s.destructive(), "{}", s.id);
        }
        assert!(
            enabled_by_default(find("tv.backlight")) && !enabled_by_default(find("remote.netflix"))
        );
        assert!(
            !enabled_by_default(find("tv.restart")) && !enabled_by_default(find("tv.power_off"))
        );
    }

    #[test]
    fn keys_screen_and_apps() {
        // A key's payload is its name in the protocol, so the TV reads it the same way.
        for (key, payload, _, _) in KEYS {
            assert_eq!(serde_json::to_value(key).unwrap(), json!(payload));
        }
        let snap = snapshot();
        let live = |app: Option<&str>, hdmi: Option<u8>, input: Option<&str>| Live {
            app_id: app.map(str::to_owned),
            hdmi,
            input: input.map(str::to_owned),
            ..Live::default()
        };
        let jellyfin = live(Some("org.jellyfin.webos"), None, None);
        assert_eq!(jellyfin.on_screen(Some(&snap)), "Jellyfin");
        assert_eq!(jellyfin.on_screen(None), "org.jellyfin.webos");
        let hdmi = Some("com.webos.app.hdmi2");
        assert_eq!(
            live(hdmi, Some(2), Some("PlayStation 5")).on_screen(Some(&snap)),
            "PlayStation 5"
        );
        assert_eq!(live(hdmi, Some(2), None).on_screen(Some(&snap)), "HDMI 2");
        assert_eq!(live(None, None, None).on_screen(Some(&snap)), "None");
        assert_eq!(
            snap.app_labels(&[]),
            vec![
                ("org.jellyfin.webos".to_owned(), "Jellyfin".to_owned()),
                (
                    "com.example.b".to_owned(),
                    "Jellyfin (com.example.b)".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn commands_are_read_and_checked() {
        let snap = snapshot();
        let find = |id| settings::find(id).unwrap();
        assert_eq!(
            snap.command(find("tv.screen_shift"), "OFF"),
            Ok(json!(false))
        );
        assert_eq!(
            snap.command(find("screen_time.daily"), "1 hour"),
            Ok(json!(60))
        );
        assert_eq!(snap.command(find("screen_time.daily"), "90"), Ok(json!(90)));
        assert_eq!(
            snap.command(find("remote.netflix"), "Jellyfin (com.example.b)"),
            Ok(json!("com.example.b"))
        );
        assert_eq!(snap.command(find("tv.backlight"), "64.6"), Ok(json!(65)));
        assert_eq!(snap.command(find("tv.power_off"), "PRESS"), Ok(Value::Null));
        assert!(snap.command(find("tv.backlight"), "250").is_err());
        assert!(snap.command(find("tv.screen_shift"), "maybe").is_err());
        assert!(snap.command(find("tv.panel_hours"), "1").is_err());
        assert!(snap.command(find("screen_time.daily"), "forever").is_err());
    }
}
