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
const HISTORY: usize = 720; // one hour at 5 s

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceState {
    pub online: bool,
    pub hello: Option<Hello>,
    pub status: Option<Value>,
    pub telemetry: Option<Telemetry>,
    #[serde(skip)]
    pub history: VecDeque<(u64, Telemetry)>,
    #[serde(skip)]
    pub logs: HashMap<LogSource, VecDeque<String>>,
    pub last_seen: Option<u64>,
}

struct Connection {
    generation: u64,
    tx: mpsc::UnboundedSender<ServerMessage>,
}

#[derive(Default)]
struct Inner {
    states: HashMap<String, DeviceState>,
    connections: HashMap<String, Connection>,
    pending: HashMap<u64, (String, oneshot::Sender<Reply>)>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    next_id: AtomicU64,
    next_generation: AtomicU64,
    pub events: broadcast::Sender<Value>,
}

impl Default for Hub {
    fn default() -> Self {
        Self {
            inner: Mutex::default(),
            next_id: AtomicU64::new(1),
            next_generation: AtomicU64::new(1),
            events: broadcast::channel(512).0,
        }
    }
}

impl Hub {
    fn emit(&self, device: &str, kind: &str, data: Value) {
        let _ = self
            .events
            .send(json!({"device": device, "type": kind, "data": data}));
    }

    /// Registers a new agent connection, replacing (and so closing) an older one.
    pub fn connect(&self, device: &str) -> (u64, mpsc::UnboundedReceiver<ServerMessage>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let generation = self.next_generation.fetch_add(1, Ordering::Relaxed);
        let mut inner = self.inner.lock().unwrap();
        inner
            .connections
            .insert(device.into(), Connection { generation, tx });
        // Commands sent over an older connection will never be answered.
        inner.pending.retain(|_, (d, _)| d != device);
        let state = inner.states.entry(device.into()).or_default();
        state.online = true;
        state.last_seen = Some(crate::store::now());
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
            AgentMessage::Hello(hello) => {
                let data = serde_json::to_value(&hello).unwrap_or_default();
                state.hello = Some(hello);
                ("hello", data)
            }
            AgentMessage::Status { status } => {
                state.status = Some(status.clone());
                ("status", status)
            }
            AgentMessage::Telemetry { telemetry } => {
                state.history.push_back((now, telemetry.clone()));
                while state.history.len() > HISTORY {
                    state.history.pop_front();
                }
                let data = serde_json::to_value(&telemetry).unwrap_or_default();
                state.telemetry = Some(telemetry);
                ("telemetry", data)
            }
            AgentMessage::Log { source, lines } => {
                let buffer = state.logs.entry(source).or_default();
                buffer.extend(lines.iter().cloned());
                while buffer.len() > LOG_LINES {
                    buffer.pop_front();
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
            connection
                .tx
                .send(ServerMessage::Request { id, command })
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
                    .map(|(t, tel)| json!({"t": t, "cpu": tel.cpu_percent, "mem": tel.mem_used_percent(), "temp": tel.temperature_c}))
                    .collect()
            })
            .unwrap_or_default();
        Value::Array(points)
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

    #[tokio::test]
    async fn replies_resolve_only_their_own_device_and_disconnect_fails_pending() {
        let hub = std::sync::Arc::new(Hub::default());
        let (generation, mut rx) = hub.connect("tv-a");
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
    fn logs_and_history_are_bounded() {
        let hub = Hub::default();
        hub.connect("tv");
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
    }
}
