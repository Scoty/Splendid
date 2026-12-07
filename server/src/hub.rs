//! Connected TVs: one agent connection per paired device, its latest state, a short history,
//! log buffers, and pending command replies. Browsers subscribe to a broadcast of events.
use serde::Serialize;
use serde_json::{Value, json};
use splendid_protocol::{AgentMessage, Command, Hello, LogSource, Reply, ServerMessage, Telemetry};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::sync::{broadcast, mpsc, oneshot};

const LOG_LINES: usize = 2_000;
/// Longer log lines are cut: a TV cannot grow the server's memory with a few huge lines.
const LOG_LINE_BYTES: usize = 8 * 1024;
/// Per message, and per buffer in bytes.
const LOG_LINES_PER_MESSAGE: usize = 500;
const LOG_BUFFER_BYTES: usize = 1024 * 1024;
/// A status larger than this is replaced by a note.
const STATUS_BYTES: usize = 64 * 1024;
const HISTORY: usize = 720; // one hour at 5 s
const DAY: usize = 1440; // one day at one minute

/// The Performance charts' series, in the order [`series`] gives them.
const SERIES: [&str; 10] = [
    "cpu", "user", "sys", "io", "mem", "cache", "temp", "mhz", "rx", "tx",
];

fn series(t: &Telemetry) -> [Option<f32>; 10] {
    let cache = match (t.mem_cache_mb, t.mem_total_mb) {
        (Some(cache), Some(total)) if total > 0 => Some(cache as f32 / total as f32 * 100.),
        _ => None,
    };
    [
        t.cpu_percent,
        t.cpu_user_percent,
        t.cpu_system_percent,
        t.cpu_iowait_percent,
        t.mem_used_percent(),
        cache,
        t.temperature_c,
        t.cpu_mhz.map(|m| m as f32),
        t.net_rx_kbps,
        t.net_tx_kbps,
    ]
}

/// A minute of samples, averaged for the day chart.
#[derive(Clone, Copy, Default)]
pub struct Minute {
    minute: u64,
    sum: [f64; 10],
    count: [u32; 10],
}

impl Minute {
    fn add(&mut self, values: [Option<f32>; 10]) {
        for (i, value) in values.into_iter().enumerate() {
            if let Some(v) = value.filter(|v| v.is_finite()) {
                self.sum[i] += f64::from(v);
                self.count[i] += 1;
            }
        }
    }

    fn json(&self) -> Value {
        let mut point = serde_json::Map::new();
        point.insert("t".into(), json!(self.minute * 60));
        for (i, name) in SERIES.iter().enumerate() {
            let mean = (self.count[i] > 0).then(|| self.sum[i] / f64::from(self.count[i]));
            point.insert((*name).into(), json!(mean));
        }
        Value::Object(point)
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceState {
    pub online: bool,
    pub hello: Option<Hello>,
    pub status: Option<Value>,
    pub telemetry: Option<Telemetry>,
    #[serde(skip)]
    pub history: VecDeque<(u64, Telemetry)>,
    /// The last day, a point a minute.
    #[serde(skip)]
    pub day: VecDeque<Minute>,
    #[serde(skip)]
    pub logs: HashMap<LogSource, VecDeque<String>>,
    pub last_seen: Option<u64>,
    /// The address its agent connected from (the page matches TVs found on the network by it).
    pub address: Option<String>,
}

struct Connection {
    generation: u64,
    tx: mpsc::UnboundedSender<ServerMessage>,
    /// From this connection's `Hello`: what every request on it is signed over.
    agent_id: String,
    nonce: String,
}

#[derive(Default)]
struct Inner {
    states: HashMap<String, DeviceState>,
    connections: HashMap<String, Connection>,
    pending: HashMap<u64, (String, oneshot::Sender<Reply>)>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    key: splendid_protocol::SigningKey,
    next_id: AtomicU64,
    next_generation: AtomicU64,
    pub events: broadcast::Sender<Value>,
}

impl Hub {
    pub fn new(key: splendid_protocol::SigningKey) -> Self {
        Self {
            inner: Mutex::default(),
            key,
            next_id: AtomicU64::new(1),
            next_generation: AtomicU64::new(1),
            events: broadcast::channel(512).0,
        }
    }
}

/// Cuts a string to at most `max` bytes on a character boundary.
fn cut(text: &mut String, max: usize) {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
}

impl Hub {
    fn emit(&self, device: &str, kind: &str, data: Value) {
        let _ = self
            .events
            .send(json!({"device": device, "type": kind, "data": data}));
    }

    /// An event about no one TV (pairing requests), for the page.
    pub fn notify(&self, kind: &str, data: Value) {
        let _ = self.events.send(json!({"type": kind, "data": data}));
    }

    /// Registers a new agent connection (after its `Hello`), replacing (and so closing) an older
    /// one.
    pub fn connect(
        &self,
        device: &str,
        hello: &splendid_protocol::Hello,
        address: std::net::IpAddr,
    ) -> (u64, mpsc::UnboundedReceiver<ServerMessage>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let mut inner = self.inner.lock().unwrap();
        inner.connections.insert(
            device.into(),
            Connection {
                generation,
                tx,
                agent_id: hello.device_id.clone(),
                nonce: hello.nonce.clone(),
            },
        );
        // Commands sent over an older connection will never be answered.
        inner.pending.retain(|_, (d, _)| d != device);
        let state = inner.states.entry(device.into()).or_default();
        state.online = true;
        state.last_seen = Some(crate::store::now());
        state.address = Some(address.to_string());
        drop(inner);
        self.emit(device, "online", json!(true));
        (generation, rx)
    }

    pub fn disconnect(&self, device: &str, generation: u64) {
        let mut inner = self.inner.lock().unwrap();
        if inner
            .connections
            .get(device)
            .is_some_and(|c| c.generation == generation)
        {
            inner.connections.remove(device);
            if let Some(state) = inner.states.get_mut(device) {
                state.online = false;
            }
            // Fail the commands still waiting for this TV.
            inner.pending.retain(|_, (d, _)| d != device);
            drop(inner);
            self.emit(device, "online", json!(false));
        }
    }

    pub fn forget(&self, device: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.connections.remove(device);
        inner.states.remove(device);
    }

    pub fn on_message(&self, device: &str, message: AgentMessage) {
        let now = crate::store::now();
        let mut inner = self.inner.lock().unwrap();
        if let AgentMessage::Reply(reply) = message {
            // Only the TV the command went to may answer it.
            if inner
                .pending
                .get(&reply.id)
                .is_some_and(|(owner, _)| owner == device)
                && let Some((_, tx)) = inner.pending.remove(&reply.id)
            {
                let _ = tx.send(reply);
            }
            return;
        }
        let state = inner.states.entry(device.into()).or_default();
        state.last_seen = Some(now);
        let (kind, data) = match message {
            AgentMessage::Hello(mut hello) => {
                for text in [
                    &mut hello.device_id,
                    &mut hello.nonce,
                    &mut hello.helper_version,
                ] {
                    cut(text, 128);
                }
                for text in [&mut hello.model, &mut hello.webos, &mut hello.app_version]
                    .into_iter()
                    .flatten()
                {
                    cut(text, 128);
                }
                hello.commands.truncate(64);
                hello.commands.iter_mut().for_each(|c| cut(c, 64));
                let data = serde_json::to_value(&hello).unwrap_or_default();
                state.hello = Some(hello);
                ("hello", data)
            }
            AgentMessage::Status { status } => {
                let status =
                    if serde_json::to_vec(&status).map_or(usize::MAX, |b| b.len()) > STATUS_BYTES {
                        json!({"error": "status too large"})
                    } else {
                        status
                    };
                state.status = Some(status.clone());
                ("status", status)
            }
            AgentMessage::Telemetry { mut telemetry } => {
                telemetry.bound();
                let minute = now / 60;
                if state.day.back().is_none_or(|m| m.minute != minute) {
                    state.day.push_back(Minute {
                        minute,
                        ..Default::default()
                    });
                    while state.day.len() > DAY {
                        state.day.pop_front();
                    }
                }
                if let Some(last) = state.day.back_mut() {
                    last.add(series(&telemetry));
                }
                state.history.push_back((now, telemetry.clone()));
                while state.history.len() > HISTORY {
                    state.history.pop_front();
                }
                let data = serde_json::to_value(&telemetry).unwrap_or_default();
                state.telemetry = Some(telemetry);
                ("telemetry", data)
            }
            AgentMessage::Log { source, mut lines } => {
                if lines.len() > LOG_LINES_PER_MESSAGE {
                    lines.drain(..lines.len() - LOG_LINES_PER_MESSAGE);
                }
                lines.iter_mut().for_each(|l| cut(l, LOG_LINE_BYTES));
                let buffer = state.logs.entry(source).or_default();
                buffer.extend(lines.iter().cloned());
                let mut bytes: usize = buffer.iter().map(String::len).sum();
                while buffer.len() > LOG_LINES || bytes > LOG_BUFFER_BYTES {
                    bytes -= buffer.pop_front().map_or(0, |l| l.len());
                }
                ("log", json!({"source": source, "lines": lines}))
            }
            AgentMessage::Reply(_) => unreachable!(),
        };
        drop(inner);
        self.emit(device, kind, data);
    }

    /// Sends a command and waits for the TV's reply.
    pub async fn request(
        &self,
        device: &str,
        command: Command,
        timeout: Duration,
    ) -> Result<Reply, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut inner = self.inner.lock().unwrap();
            let Some(connection) = inner.connections.get(device) else {
                return Err("The TV is not connected".into());
            };
            // Signed for this TV and this connection: the TV pinned the server's key at pairing
            // and refuses anything else, so a stranger on the network cannot command it.
            let message = splendid_protocol::request_message(
                &connection.agent_id,
                &connection.nonce,
                id,
                &command,
            );
            let signature = self.key.sign_hex(&message);
            connection
                .tx
                .send(ServerMessage::Request {
                    id,
                    command,
                    signature,
                })
                .map_err(|_| "The TV is not connected".to_owned())?;
            inner.pending.insert(id, (device.into(), tx));
        }
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err("The TV disconnected".into()),
            Err(_) => {
                self.inner.lock().unwrap().pending.remove(&id);
                Err("The TV did not answer in time".into())
            }
        }
    }

    pub fn ping_all(&self) {
        let inner = self.inner.lock().unwrap();
        for connection in inner.connections.values() {
            let _ = connection.tx.send(ServerMessage::Ping);
        }
    }

    pub fn snapshot(&self, device: &str) -> Value {
        let inner = self.inner.lock().unwrap();
        inner
            .states
            .get(device)
            .map(|s| serde_json::to_value(s).unwrap_or_default())
            .unwrap_or_else(|| json!({"online": false}))
    }

    pub fn history(&self, device: &str) -> Value {
        let inner = self.inner.lock().unwrap();
        let points: Vec<Value> = inner
            .states
            .get(device)
            .map(|s| {
                s.history
                    .iter()
                    .map(|(t, tel)| {
                        let mut point = serde_json::Map::new();
                        point.insert("t".into(), json!(t));
                        for (name, value) in SERIES.iter().zip(series(tel)) {
                            point.insert((*name).into(), json!(value));
                        }
                        point.insert("cores".into(), json!(tel.core_percent));
                        Value::Object(point)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Value::Array(points)
    }

    /// The last day, a point (the mean) a minute.
    pub fn history_day(&self, device: &str) -> Value {
        let inner = self.inner.lock().unwrap();
        Value::Array(
            inner
                .states
                .get(device)
                .map(|s| s.day.iter().map(Minute::json).collect())
                .unwrap_or_default(),
        )
    }

    pub fn logs(&self, device: &str, source: LogSource) -> Vec<String> {
        let inner = self.inner.lock().unwrap();
        inner
            .states
            .get(device)
            .and_then(|s| s.logs.get(&source))
            .map(|b| b.iter().cloned().collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_hub() -> Hub {
        Hub::new(splendid_protocol::SigningKey::from_seed([3; 32]))
    }

    const LOCAL: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 40));

    fn test_hello() -> splendid_protocol::Hello {
        splendid_protocol::Hello {
            protocol: splendid_protocol::PROTOCOL,
            device_id: "tv-agent".into(),
            nonce: "n".into(),
            model: None,
            webos: None,
            app_version: None,
            helper_version: "0".into(),
            commands: vec![],
        }
    }

    #[tokio::test]
    async fn replies_resolve_only_their_own_device_and_disconnect_fails_pending() {
        let hub = std::sync::Arc::new(test_hub());
        let (generation, mut rx) = hub.connect("tv-a", &test_hello(), LOCAL);
        let h = hub.clone();
        let waiter = tokio::spawn(async move {
            h.request("tv-a", Command::Status, Duration::from_secs(5))
                .await
        });
        let ServerMessage::Request { id, .. } = rx.recv().await.unwrap() else {
            panic!("expected a request")
        };
        // Another TV cannot answer for this one.
        hub.on_message(
            "tv-b",
            AgentMessage::Reply(Reply {
                id,
                ok: true,
                result: json!(1),
                error: None,
            }),
        );
        hub.on_message(
            "tv-a",
            AgentMessage::Reply(Reply {
                id,
                ok: true,
                result: json!("ok"),
                error: None,
            }),
        );
        assert_eq!(waiter.await.unwrap().unwrap().result, json!("ok"));

        let h = hub.clone();
        let waiter = tokio::spawn(async move {
            h.request("tv-a", Command::Status, Duration::from_secs(5))
                .await
        });
        let _ = rx.recv().await.unwrap();
        hub.disconnect("tv-a", generation);
        assert!(waiter.await.unwrap().is_err());
        assert_eq!(hub.snapshot("tv-a")["online"], false);
        assert!(
            hub.request("tv-a", Command::Status, Duration::from_millis(10))
                .await
                .is_err()
        );
    }

    #[test]
    fn the_day_chart_averages_each_minute() {
        let mut minute = Minute {
            minute: 10,
            ..Default::default()
        };
        for cpu in [10., 30.] {
            minute.add(series(&Telemetry {
                cpu_percent: Some(cpu),
                mem_total_mb: Some(1000),
                mem_cache_mb: Some(250),
                ..Default::default()
            }));
        }
        let point = minute.json();
        assert_eq!(point["t"], 600);
        assert_eq!(point["cpu"], 20.0);
        assert_eq!(point["cache"], 25.0);
        assert_eq!(point["temp"], Value::Null);
    }

    #[test]
    fn logs_and_history_are_bounded() {
        let hub = test_hub();
        hub.connect("tv", &test_hello(), LOCAL);
        for i in 0..(LOG_LINES + 10) {
            hub.on_message(
                "tv",
                AgentMessage::Log {
                    source: LogSource::Launcher,
                    lines: vec![format!("line {i}")],
                },
            );
        }
        let logs = hub.logs("tv", LogSource::Launcher);
        assert_eq!(logs.len(), LOG_LINES);
        assert_eq!(logs.last().unwrap(), &format!("line {}", LOG_LINES + 9));
        for _ in 0..(HISTORY + 5) {
            hub.on_message(
                "tv",
                AgentMessage::Telemetry {
                    telemetry: Telemetry::default(),
                },
            );
        }
        assert_eq!(hub.history("tv").as_array().unwrap().len(), HISTORY);
        // All in the same minute: one point of the day.
        assert!(hub.history_day("tv").as_array().unwrap().len() <= 2);
        // Huge lines are cut, and a buffer never holds more than its byte budget.
        let hub = test_hub();
        hub.connect("tv", &test_hello(), LOCAL);
        for _ in 0..300 {
            hub.on_message(
                "tv",
                AgentMessage::Log {
                    source: LogSource::System,
                    lines: vec!["x".repeat(100_000); 3],
                },
            );
        }
        let logs = hub.logs("tv", LogSource::System);
        assert!(
            logs.iter()
                .all(|l| l.len() <= LOG_LINE_BYTES + '…'.len_utf8())
        );
        assert!(logs.iter().map(String::len).sum::<usize>() <= LOG_BUFFER_BYTES);
        hub.on_message(
            "tv",
            AgentMessage::Status {
                status: json!({"x": "y".repeat(STATUS_BYTES)}),
            },
        );
        assert_eq!(hub.snapshot("tv")["status"]["error"], "status too large");
    }
}
