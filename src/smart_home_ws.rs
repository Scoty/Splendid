//! Live Home Assistant WebSocket connection, registry room names, and services.
use crate::smart_home::{Entity, Update, parse_states};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{self, Message, stream::MaybeTlsStream};

struct Registry {
    area_names: HashMap<String, String>,
    device_areas: HashMap<String, String>,
    entity_areas: HashMap<String, String>,
    entity_devices: HashMap<String, String>,
    /// entity_category diagnostic/config, hidden_by or disabled_by.
    hidden: std::collections::HashSet<String>,
    device_names: HashMap<String, String>,
    /// Integration and translation key per entity.
    entity_meta: HashMap<String, (String, String)>,
}
impl Registry {
    fn new() -> Self {
        Self {
            area_names: HashMap::new(),
            device_areas: HashMap::new(),
            entity_areas: HashMap::new(),
            entity_devices: HashMap::new(),
            hidden: std::collections::HashSet::new(),
            device_names: HashMap::new(),
            entity_meta: HashMap::new(),
        }
    }
    fn update(&mut self, id: u64, list: &Value) {
        let Some(items) = list.as_array() else {
            return;
        };
        match id {
            3 => {
                self.area_names.clear();
                for item in items {
                    if let (Some(id), Some(name)) =
                        (item["area_id"].as_str(), item["name"].as_str())
                    {
                        self.area_names.insert(id.into(), name.into());
                    }
                }
            }
            4 => {
                self.device_areas.clear();
                self.device_names.clear();
                for item in items {
                    let Some(id) = item["id"].as_str() else {
                        continue;
                    };
                    if let Some(area) = item["area_id"].as_str() {
                        self.device_areas.insert(id.into(), area.into());
                    }
                    if let Some(name) = item["name_by_user"]
                        .as_str()
                        .or_else(|| item["name"].as_str())
                    {
                        self.device_names
                            .insert(id.into(), name.chars().take(64).collect());
                    }
                }
            }
            5 => {
                self.entity_areas.clear();
                self.entity_devices.clear();
                self.hidden.clear();
                self.entity_meta.clear();
                for item in items {
                    if let Some(id) = item["entity_id"].as_str() {
                        let text = |k: &str| {
                            item[k]
                                .as_str()
                                .unwrap_or("")
                                .chars()
                                .take(48)
                                .collect::<String>()
                        };
                        self.entity_meta
                            .insert(id.into(), (text("platform"), text("translation_key")));
                        if !item["entity_category"].is_null()
                            || !item["hidden_by"].is_null()
                            || !item["disabled_by"].is_null()
                        {
                            self.hidden.insert(id.into());
                        }
                        if let Some(area) = item["area_id"].as_str() {
                            self.entity_areas.insert(id.into(), area.into());
                        }
                        if let Some(device) = item["device_id"].as_str() {
                            self.entity_devices.insert(id.into(), device.into());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    fn attach_rooms(&self, entities: &mut [Entity]) {
        for entity in entities {
            entity.hidden = self.hidden.contains(&entity.id);
            if let Some(device) = self.entity_devices.get(&entity.id) {
                entity.device = device.clone();
                entity.device_name = self.device_names.get(device).cloned().unwrap_or_default();
            }
            if let Some((platform, key)) = self.entity_meta.get(&entity.id) {
                entity.platform = platform.clone();
                entity.key = key.clone();
            }
            let area = self.entity_areas.get(&entity.id).or_else(|| {
                self.entity_devices
                    .get(&entity.id)
                    .and_then(|id| self.device_areas.get(id))
            });
            if let Some(name) = area.and_then(|id| self.area_names.get(id)) {
                entity.area = name.clone();
            }
        }
    }
}
#[derive(Debug)]
struct Call {
    entity_id: String,
    service: String,
    data: Value,
}
/// Changes are passed on to the screen at most this often while something shows Home
/// Assistant's states (a change after a quiet second goes at once): a busy house (power meters,
/// sensors) sends several a second, and each one passed on rebuilds every entity here, then the
/// panels and the whole screen on the UI thread (18 ms on a desktop core for 1000 entities, several
/// times that on a TV's).
pub const PASS_EVERY: Duration = Duration::from_secs(1);

pub struct LiveService {
    stop: Option<Arc<AtomicBool>>,
    commands: Option<Sender<Call>>,
    online: Arc<AtomicBool>,
    /// Something on screen shows the states (`State::ha_states_shown`). While nothing does, the
    /// connection keeps them up to date without passing every change on.
    shown: Arc<AtomicBool>,
}
impl LiveService {
    pub fn new() -> Self {
        Self {
            stop: None,
            commands: None,
            online: Arc::new(AtomicBool::new(false)),
            shown: Arc::new(AtomicBool::new(false)),
        }
    }
    /// Whether something on screen shows the states now; a change kept back is passed on as
    /// soon as it does.
    pub fn show(&self, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
    }
    pub fn connected(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }
    pub fn stop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.commands = None;
        self.online.store(false, Ordering::Relaxed);
    }
    pub fn connect(&mut self, server: String, token: String, updates: Sender<Update>) {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        self.stop = Some(stop.clone());
        self.commands = Some(tx);
        let online = self.online.clone();
        let shown = self.shown.clone();
        thread::spawn(move || run(server, token, updates, rx, stop, online, shown));
    }
    pub fn call(&self, entity_id: String, service: String, data: Value) -> bool {
        if !self.connected() {
            return false;
        }
        self.commands.as_ref().is_some_and(|tx| {
            tx.send(Call {
                entity_id,
                service,
                data,
            })
            .is_ok()
        })
    }
}
fn socket_address(server: &str) -> String {
    if let Some(rest) = server.strip_prefix("https://") {
        format!("wss://{rest}/api/websocket")
    } else if let Some(rest) = server.strip_prefix("http://") {
        format!("ws://{rest}/api/websocket")
    } else {
        String::new()
    }
}
fn write_json(
    socket: &mut tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    value: Value,
) -> bool {
    socket.send(Message::Text(value.to_string().into())).is_ok()
}
/// `tungstenite::connect` with time limits: a silent server or a lost network can't hold the
/// socket thread in the TCP connect or the TLS/WebSocket handshake.
fn connect_bounded(
    address: &str,
) -> tungstenite::Result<(
    tungstenite::WebSocket<MaybeTlsStream<TcpStream>>,
    tungstenite::handshake::client::Response,
)> {
    use std::net::ToSocketAddrs;
    use tungstenite::client::IntoClientRequest;
    let request = address.into_client_request()?;
    let uri = request.uri();
    let host = uri
        .host()
        .ok_or(tungstenite::Error::Url(
            tungstenite::error::UrlError::NoHostName,
        ))?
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
    let limit = Duration::from_secs(10);
    let stream = (host.as_str(), port)
        .to_socket_addrs()?
        .find_map(|address| TcpStream::connect_timeout(&address, limit).ok())
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::TimedOut))?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    tungstenite::client_tls_with_config(request, stream, None, None).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(e) => e,
        tungstenite::HandshakeError::Interrupted(_) => {
            std::io::Error::from(std::io::ErrorKind::TimedOut).into()
        }
    })
}
fn timeout_socket(socket: &mut tungstenite::WebSocket<MaybeTlsStream<TcpStream>>) {
    match socket.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(Duration::from_millis(350)));
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(Some(Duration::from_millis(350)));
        }
        _ => {}
    }
}
fn update_entities(data: &Value, entities: &mut HashMap<String, Value>) -> bool {
    let Some(map) = data.as_object() else {
        return false;
    };
    let mut changed = false;
    if let Some(added) = map.get("a").and_then(Value::as_object) {
        for (id, val) in added {
            let attrs = val.get("a").cloned().unwrap_or_else(|| json!({}));
            entities.insert(id.clone(),json!({"entity_id":id,"state":val.get("s").and_then(Value::as_str).unwrap_or("unknown"),"attributes":attrs}));
            changed = true;
        }
    }
    // A change is `{"+": {"s": state, "a": {added or changed attributes}, ...},
    // "-": {"a": [removed attribute names]}}` (home-assistant-js-websocket, lib/states.ts).
    if let Some(modified) = map.get("c").and_then(Value::as_object) {
        for (id, delta) in modified {
            let Some(entry) = entities.get_mut(id) else {
                continue;
            };
            if let Some(added) = delta.get("+") {
                if let Some(state) = added.get("s") {
                    entry["state"] = state.clone();
                    changed = true;
                }
                if let Some(new) = added.get("a").and_then(Value::as_object) {
                    if !entry["attributes"].is_object() {
                        entry["attributes"] = json!({});
                    }
                    for (key, value) in new {
                        entry["attributes"][key] = value.clone();
                    }
                    changed = true;
                }
            }
            if let Some(old) = delta
                .get("-")
                .and_then(|removed| removed.get("a"))
                .and_then(Value::as_array)
                && let Some(attrs) = entry["attributes"].as_object_mut()
            {
                for key in old.iter().filter_map(Value::as_str) {
                    changed |= attrs.remove(key).is_some();
                }
            }
        }
    }
    if let Some(removed) = map.get("r").and_then(Value::as_array) {
        for id in removed.iter().filter_map(Value::as_str) {
            entities.remove(id);
            changed = true;
        }
    }
    changed
}
/// When the states, changed, are passed on to the screen (see [`PASS_EVERY`]).
#[derive(Default)]
struct Held {
    /// A change not passed on yet.
    changed: bool,
    passed: Option<Instant>,
}
impl Held {
    fn changed(&mut self) {
        self.changed = true;
    }
    /// Whether to pass the states on now: something changed, something on screen shows them,
    /// and the last time was [`PASS_EVERY`] ago. Checked after every message and at every read
    /// timeout (350 ms), so a change kept back goes out at most about a third of a second late.
    fn due(&mut self, shown: bool, now: Instant) -> bool {
        if !self.changed
            || !shown
            || self
                .passed
                .is_some_and(|at| now.saturating_duration_since(at) < PASS_EVERY)
        {
            return false;
        }
        self.changed = false;
        self.passed = Some(now);
        true
    }
}
fn broadcast_entities(
    entities: &HashMap<String, Value>,
    rooms: &Registry,
    updates: &Sender<Update>,
) {
    let raw = Value::Array(entities.values().cloned().collect()).to_string();
    if let Ok(mut parsed) = parse_states(&raw) {
        rooms.attach_rooms(&mut parsed);
        let _ = updates.send(Update::States(parsed));
    }
}
fn run(
    server: String,
    token: String,
    updates: Sender<Update>,
    calls: Receiver<Call>,
    stop: Arc<AtomicBool>,
    online: Arc<AtomicBool>,
    shown: Arc<AtomicBool>,
) {
    let address = socket_address(&server);
    let mut delay = 1u64;
    // Refusals of this token in a row. Each try is a failed login on the server (a notice, and a
    // step towards an IP ban), so a refused token waits minutes, not seconds; a new token comes
    // with a new socket thread.
    let mut refused = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let connection = connect_bounded(&address);
        if let Ok((mut socket, _response)) = connection {
            timeout_socket(&mut socket);
            let mut authenticated = false;
            let mut entities = HashMap::new();
            let mut rooms = Registry::new();
            let mut next_id = 10u64;
            let mut last_ping = Instant::now();
            let mut last_receive = Instant::now();
            let mut held = Held::default();
            loop {
                if stop.load(Ordering::Relaxed) {
                    let _ = socket.close(None);
                    break;
                }
                if held.due(shown.load(Ordering::Relaxed), Instant::now()) {
                    broadcast_entities(&entities, &rooms, &updates);
                }
                if authenticated {
                    while let Ok(call) = calls.try_recv() {
                        if let Some((domain, _)) = call.entity_id.split_once('.') {
                            next_id += 1;
                            if !write_json(
                                &mut socket,
                                json!({"id":next_id,"type":"call_service","domain":domain,"service":call.service,"target":{"entity_id":call.entity_id},"service_data":call.data}),
                            ) {
                                break;
                            }
                        }
                    }
                    if last_ping.elapsed() >= Duration::from_secs(25) {
                        next_id += 1;
                        if !write_json(&mut socket, json!({"id":next_id,"type":"ping"})) {
                            break;
                        }
                        last_ping = Instant::now();
                    }
                }
                if authenticated && last_receive.elapsed() > Duration::from_secs(75) {
                    break;
                }
                let incoming = match socket.read() {
                    Ok(message) => message,
                    Err(tungstenite::Error::Io(ref e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                        ) =>
                    {
                        continue;
                    }
                    Err(_) => break,
                };
                last_receive = Instant::now();
                let Message::Text(text) = incoming else {
                    continue;
                };
                let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
                    continue;
                };
                let kind = value.get("type").and_then(Value::as_str).unwrap_or("");
                match kind {
                    "auth_required" => {
                        if !write_json(&mut socket, json!({"type":"auth","access_token":token})) {
                            break;
                        }
                    }
                    "auth_ok" => {
                        authenticated = true;
                        delay = 1;
                        refused = 0;
                        online.store(true, Ordering::Relaxed);
                        let _ = updates.send(Update::Connected);
                        for (id, kind) in [
                            (1, "subscribe_entities"),
                            (2, "get_states"),
                            (3, "config/area_registry/list"),
                            (4, "config/device_registry/list"),
                            (5, "config/entity_registry/list"),
                        ] {
                            if !write_json(&mut socket, json!({"id":id,"type":kind})) {
                                break;
                            }
                        }
                    }
                    "auth_invalid" => {
                        refused += 1;
                        if refused == 1 {
                            let _ = updates.send(Update::Error(
                                "Home Assistant authentication expired".into(),
                            ));
                        }
                        break;
                    }
                    "event" if value.get("id").and_then(Value::as_u64) == Some(1) => {
                        if update_entities(&value["event"], &mut entities) {
                            held.changed();
                        }
                    }
                    "result" => {
                        let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
                        if value.get("success").and_then(Value::as_bool) == Some(true) {
                            if id == 2 {
                                if let Some(list) = value["result"].as_array() {
                                    entities.clear();
                                    for item in list {
                                        if let Some(id) = item["entity_id"].as_str() {
                                            entities.insert(id.into(), item.clone());
                                        }
                                    }
                                }
                            } else if (3..=5).contains(&id) {
                                rooms.update(id, &value["result"]);
                            }
                            if (2..=5).contains(&id) {
                                held.changed();
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        online.store(false, Ordering::Relaxed);
        if !stop.load(Ordering::Relaxed) {
            let _ = updates.send(Update::Offline);
            let wait = if refused > 0 {
                refused_wait(refused)
            } else {
                delay
            };
            for _ in 0..wait * 10 {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            // Home Assistant is on the LAN: after a restart, come back within seconds.
            delay = (delay * 2).min(10);
        }
    }
}
/// Seconds before trying a refused token again: 1, 2, 4 … minutes, at most 30.
fn refused_wait(refused: u32) -> u64 {
    (60u64 << refused.saturating_sub(1).min(5)).min(1800)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_changes_go_out_while_shown_and_at_most_every_pass_interval() {
        let start = Instant::now();
        let mut held = Held::default();
        assert!(!held.due(true, start), "nothing changed");
        held.changed();
        assert!(!held.due(false, start), "nothing shows the states");
        assert!(
            held.due(true, start),
            "shown again: the kept change goes out"
        );
        held.changed();
        assert!(
            !held.due(true, start + PASS_EVERY / 2),
            "too soon after the last"
        );
        assert!(held.due(true, start + PASS_EVERY));
        assert!(!held.due(true, start + PASS_EVERY * 3), "passed on once");
    }

    /// Against a stand-in Home Assistant on this machine: a busy house's changes are not passed on
    /// while nothing shows them, the latest goes out once something does, and a burst goes out as
    /// a few updates, not one each.
    #[test]
    fn a_busy_house_is_passed_on_only_while_shown_and_put_together() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (bursts, burst) = mpsc::channel::<u32>();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            let say = |ws: &mut tungstenite::WebSocket<TcpStream>, value: Value| {
                ws.send(Message::text(value.to_string())).unwrap();
            };
            say(&mut ws, json!({"type":"auth_required"}));
            let _auth = ws.read().unwrap();
            say(&mut ws, json!({"type":"auth_ok"}));
            say(
                &mut ws,
                json!({"id":2,"type":"result","success":true,
                       "result":[{"entity_id":"sensor.power","state":"0","attributes":{}}]}),
            );
            let mut watts = 0;
            for events in burst {
                for _ in 0..events {
                    watts += 1;
                    say(
                        &mut ws,
                        json!({"id":1,"type":"event",
                               "event":{"c":{"sensor.power":{"+":{"s":watts.to_string()}}}}}),
                    );
                }
            }
        });
        let (updates, screen) = mpsc::channel();
        let mut live = LiveService::new();
        live.connect(format!("http://127.0.0.1:{port}"), "token".into(), updates);
        let states = |within: Duration| -> Vec<Vec<Entity>> {
            let until = Instant::now() + within;
            let mut seen = vec![];
            while let Ok(update) =
                screen.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                if let Update::States(entities) = update {
                    seen.push(entities);
                }
            }
            seen
        };
        // Nothing shows Home Assistant: the first states and 30 changes stay here.
        bursts.send(30).unwrap();
        assert!(states(Duration::from_millis(1200)).is_empty());
        // Something shows them: the latest goes out, once.
        live.show(true);
        let passed = states(Duration::from_millis(1200));
        assert_eq!(passed.len(), 1);
        assert_eq!(passed[0][0].state, "30");
        // A burst of 40 while shown: a few updates (one per `PASS_EVERY` at most), the last one
        // the latest.
        let sent = Instant::now();
        bursts.send(40).unwrap();
        let passed = states(PASS_EVERY * 2 + Duration::from_millis(500));
        let most = (sent.elapsed().as_millis() / PASS_EVERY.as_millis()) as usize + 1;
        assert!(
            (1..=most).contains(&passed.len()),
            "{} updates for 40 changes",
            passed.len()
        );
        assert_eq!(passed.last().unwrap()[0].state, "70");
        live.stop();
        drop(bursts);
        server.join().unwrap();
    }
    #[test]
    fn a_refused_token_waits_minutes() {
        assert_eq!(refused_wait(1), 60);
        assert_eq!(refused_wait(2), 120);
        assert_eq!(refused_wait(6), 1800);
        assert_eq!(refused_wait(40), 1800);
    }
    #[test]
    fn websocket_endpoint_and_delta() {
        assert_eq!(
            socket_address("https://ha.local"),
            "wss://ha.local/api/websocket"
        );
        assert_eq!(
            socket_address("http://ha.local:8123"),
            "ws://ha.local:8123/api/websocket"
        );
        let mut data = HashMap::new();
        assert!(update_entities(
            &json!({"a":{"light.desk":{"s":"on","a":{"brightness":200}}}}),
            &mut data
        ));
        assert_eq!(data["light.desk"]["state"], "on");
        // Home Assistant's own shape: what changed under "+", removed attributes under "-".
        assert!(update_entities(
            &json!({"c":{"light.desk":{"+":{"s":"off","a":{"brightness":0},"lc":1.7e9}}}}),
            &mut data
        ));
        assert_eq!(data["light.desk"]["state"], "off");
        assert_eq!(data["light.desk"]["attributes"]["brightness"], 0);
        assert!(update_entities(
            &json!({"c":{"light.desk":{"+":{"lu":1.7e9},"-":{"a":["brightness"]}}}}),
            &mut data
        ));
        assert!(data["light.desk"]["attributes"].get("brightness").is_none());
        // Only a time stamp moved, or the entity is unknown: nothing to redraw.
        assert!(!update_entities(
            &json!({"c":{"light.desk":{"+":{"lu":1.8e9}},"light.other":{"+":{"s":"on"}}}}),
            &mut data
        ));
        assert!(update_entities(&json!({"r":["light.desk"]}), &mut data));
        assert!(data.is_empty());
    }
    #[test]
    fn rooms_from_registries() {
        let mut r = Registry::new();
        r.update(3, &json!([{"area_id":"lounge","name":"Living Room"}]));
        r.update(4, &json!([{"id":"d1","area_id":"lounge"}]));
        r.update(5, &json!([{"entity_id":"light.desk","device_id":"d1"}]));
        let mut entities = parse_states(
            &json!([{"entity_id":"light.desk","state":"on","attributes":{}}]).to_string(),
        )
        .unwrap();
        r.attach_rooms(&mut entities);
        assert_eq!(entities[0].area, "Living Room");
        assert!(!entities[0].hidden);
    }
    #[test]
    fn devices_and_integrations_from_registries() {
        let mut r = Registry::new();
        r.update(
            4,
            &json!([{"id":"d1","name":"Air 2in1","name_by_user":null},
                            {"id":"d2","name":"Tado X Room","name_by_user":"Kids"}]),
        );
        r.update(
            5,
            &json!([
            {"entity_id":"fan.air","device_id":"d1","platform":"philips_airpurifier_coap"},
            {"entity_id":"sensor.kids_heating_power","device_id":"d2","platform":"tado_x",
             "translation_key":"heating_power"}]),
        );
        let mut entities = parse_states(
            &json!([{"entity_id":"fan.air","state":"on","attributes":{}},
                    {"entity_id":"sensor.kids_heating_power","state":"40","attributes":{}}])
            .to_string(),
        )
        .unwrap();
        r.attach_rooms(&mut entities);
        assert_eq!(entities[0].device, "d1");
        assert_eq!(entities[0].device_name, "Air 2in1");
        assert_eq!(entities[0].platform, "philips_airpurifier_coap");
        assert_eq!(
            entities[1].device_name, "Kids",
            "the name the user gave wins"
        );
        assert_eq!(entities[1].key, "heating_power");
    }
    #[test]
    fn registry_marks_diagnostic_hidden_and_disabled() {
        let mut r = Registry::new();
        r.update(
            5,
            &json!([
                {"entity_id":"switch.led","entity_category":"config"},
                {"entity_id":"sensor.rssi","entity_category":"diagnostic"},
                {"entity_id":"light.old","disabled_by":"user"},
                {"entity_id":"light.attic","hidden_by":"user"},
                {"entity_id":"light.desk","entity_category":null}
            ]),
        );
        let mut entities = parse_states(
            &json!([
                {"entity_id":"switch.led","state":"on"},
                {"entity_id":"sensor.rssi","state":"-60"},
                {"entity_id":"light.old","state":"off"},
                {"entity_id":"light.attic","state":"off"},
                {"entity_id":"light.desk","state":"on"}
            ])
            .to_string(),
        )
        .unwrap();
        r.attach_rooms(&mut entities);
        let hidden: Vec<_> = entities
            .iter()
            .filter(|e| e.hidden)
            .map(|e| &e.id)
            .collect();
        assert_eq!(
            hidden,
            ["switch.led", "sensor.rssi", "light.old", "light.attic"]
        );
    }
}
