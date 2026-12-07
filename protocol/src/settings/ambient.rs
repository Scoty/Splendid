//! Ambient light: PicCap (screen capture for Hyperion, from the Homebrew Channel) and LG's
//! Philips Hue Sync app, both read and changed as root, and each asked only when it is
//! installed (asking a service starts it).
//!
//! Ported from GlassHouse (server/lib/piccap.js and server/lib/huesync.js; MIT, Rory Gallagher),
//! with what it learned on TVs: Hue Sync's service answers only its own app id; its values may
//! come as JSON text; and a first `set` of `streaming` often answers yes without starting, so an
//! enable is checked 3 s later and sent again, up to three times.
use super::{Setting, tv::Luna};
use serde_json::{Map, Value, json};

pub const PICCAP_DIR: &str = "/media/developer/apps/usr/palm/applications/org.webosbrew.piccap";
pub const HUE_DIR: &str = "/media/cryptofs/apps/usr/palm/services/com.lighting.huesync.service";
const LUNA: &str = "/usr/bin/luna-send -n 1 -w 3000";
const PICCAP: &str = "luna://org.webosbrew.piccap.service";
/// Hue Sync's service, called as its own app.
const HUE: &str =
    "/usr/bin/luna-send -n 1 -w 2000 -a com.lighting.huesync luna://com.lighting.huesync.service";

/// Schema id and Hue Sync key (the service's own spelling).
pub const HUE_KEYS: [(&str, &str); 7] = [
    ("ambient.huesync_mode", "sync_mode"),
    ("ambient.huesync_intensity", "intensity"),
    ("ambient.huesync_brightness", "brightness"),
    (
        "ambient.huesync_background_video",
        "background_lightning_video",
    ),
    (
        "ambient.huesync_background_games",
        "background_lightning_games",
    ),
    ("ambient.huesync_auto_start", "auto_start"),
    ("ambient.huesync_notice", "auto_start_notification"),
];

/// Read with the settings: whether it streams, its area, and what says whether it can.
const HUE_STATE: [&str; 6] = [
    "streaming",
    "current_ec",
    "ec_list",
    "ready",
    "bridge",
    "busy",
];

/// Enables sent before giving up, and how long each gets to start.
const ENABLES: u32 = 3;
const ENABLE_MS: u64 = 3000;

/// Shell lines for `tv::read`'s one root shell: PicCap's status and every Hue Sync value, each
/// app asked only when its folder is there.
pub(super) fn command() -> String {
    let keys: Vec<&str> = HUE_STATE
        .iter()
        .copied()
        .chain(HUE_KEYS.iter().map(|(_, k)| *k))
        .collect();
    format!(
        "if [ -d {PICCAP_DIR} ]; then printf 'piccap '; {LUNA} {PICCAP}/status '{{}}' 2>/dev/null; echo; fi; {}",
        hue_get_command(&keys)
    )
}

/// Asks Hue Sync for `keys`, one `hue <key> <reply>` line each; `hue-absent` when not installed.
/// A key with no answer at all ends the round, so a stuck service costs one wait, not one per key.
fn hue_get_command(keys: &[&str]) -> String {
    format!(
        "if [ -d {HUE_DIR} ]; then for k in {}; do r=$({HUE}/get \"{{\\\"key\\\":\\\"$k\\\",\\\"data\\\":\\\"\\\"}}\" 2>/dev/null); printf 'hue %s %s\\n' \"$k\" \"$r\"; [ -n \"$r\" ] || break; done; else echo hue-absent; fi; ",
        keys.join(" ")
    )
}

/// The values in `command`'s output, by schema id.
pub(super) fn values(text: &str) -> Vec<(&'static str, Value)> {
    let mut out = vec![];
    if let Some(running) = text
        .lines()
        .find_map(|l| l.strip_prefix("piccap "))
        .and_then(|j| serde_json::from_str::<Value>(j.trim()).ok())
        .and_then(|r| r["isRunning"].as_bool())
    {
        out.push(("ambient.piccap", Value::Bool(running)));
    }
    let hue = hue_replies(text);
    // Hue Sync is there only when it says whether it streams.
    let Some(streaming) = hue.get("streaming").and_then(flag) else {
        return out;
    };
    out.push(("ambient.huesync", Value::Bool(streaming)));
    out.push(("ambient.huesync_bridge", Value::from(bridge(&hue))));
    for (id, key) in HUE_KEYS {
        if let Some(value) = hue.get(key).and_then(|v| setting(key, v)) {
            out.push((id, value));
        }
    }
    out
}

/// Each answered `hue <key> <reply>` line: the key and its value, JSON text decoded.
fn hue_replies(text: &str) -> Map<String, Value> {
    let mut out = Map::new();
    for line in text.lines() {
        let Some((key, json)) = line.strip_prefix("hue ").and_then(|l| l.split_once(' ')) else {
            continue;
        };
        let Ok(reply) = serde_json::from_str::<Value>(json.trim()) else {
            continue;
        };
        if reply["returnValue"] != true || reply.get("key").is_some_and(|k| k != key) {
            continue;
        }
        let value = match &reply["value"] {
            Value::String(text) => {
                serde_json::from_str(text).unwrap_or_else(|_| Value::from(text.as_str()))
            }
            other => other.clone(),
        };
        if !value.is_null() {
            out.insert(key.to_owned(), value);
        }
    }
    out
}

/// `true`/`false`, also as 1/0.
fn flag(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| {
        value
            .as_i64()
            .filter(|n| *n == 0 || *n == 1)
            .map(|n| n == 1)
    })
}

/// A Hue Sync value in the schema's form; `None` when it is not one the setting takes. Numbers
/// may come as text ("1").
fn setting(key: &str, value: &Value) -> Option<Value> {
    let number = value
        .as_f64()
        .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
        .filter(|n: &f64| n.is_finite())
        .map(|n| n.round() as i64);
    match key {
        "sync_mode" => number.filter(|n| (0..=1).contains(n)).map(Value::from),
        "intensity" => number.filter(|n| (0..=3).contains(n)).map(Value::from),
        "brightness" => number.filter(|n| (0..=100).contains(n)).map(Value::from),
        _ => value.as_bool().map(Value::Bool),
    }
}

/// What stops Hue Sync from streaming, from its own state values.
fn blocked(hue: &Map<String, Value>) -> Option<&'static str> {
    let field = |key: &str, name: &str| hue.get(key).and_then(|v| v[name].as_bool());
    if field("ready", "supported") == Some(false) {
        Some("Not supported on this TV")
    } else if field("bridge", "Authorized") == Some(false) {
        Some("Not paired: pair the bridge in the Hue Sync app")
    } else if field("bridge", "Connected") == Some(false) {
        Some("Can't reach the bridge")
    } else if hue.get("busy").and_then(flag) == Some(true) {
        Some("Busy")
    } else if field("ready", "ready") == Some(false) {
        Some("Not ready yet")
    } else {
        None
    }
}

/// The Bridge row: what stops it, or "Connected" and the entertainment area.
fn bridge(hue: &Map<String, Value>) -> String {
    if let Some(why) = blocked(hue) {
        return why.into();
    }
    let area = hue
        .get("current_ec")
        .and_then(Value::as_str)
        .and_then(|id| {
            hue.get("ec_list")?
                .as_array()?
                .iter()
                .find(|a| a["Id"] == id)?["Name"]
                .as_str()
        })
        .filter(|name| !name.trim().is_empty());
    match area {
        Some(name) => format!("Connected · {}", name.trim()),
        None => "Connected".into(),
    }
}

/// Changes one of the page's settings. `value` has passed [`Setting::check`].
pub(super) fn write(luna: &impl Luna, setting: &Setting, value: &Value) -> Result<(), String> {
    match setting.id {
        "ambient.piccap" => piccap(luna, value.as_bool() == Some(true)),
        "ambient.huesync" => hue_power(luna, value.as_bool() == Some(true)),
        id => {
            let key = HUE_KEYS
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, k)| *k)
                .ok_or_else(|| format!("{} can't be changed", setting.name))?;
            hue_set(luna, key, value)
        }
    }
}

/// A command as root; its output. It ends well even when a luna-send fails, so a failure here
/// means no root.
fn shell(luna: &impl Luna, body: &str) -> Result<String, String> {
    let body = body.trim_end().trim_end_matches(';');
    luna.root_shell(&format!("[ \"$(id -u)\" = 0 ] || exit 1; {body}; true"))
        .map_err(|_| "Needs root (Homebrew Channel)".to_owned())
}

/// The last JSON line of a luna-send's output.
fn reply(out: &str) -> Value {
    out.lines()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .unwrap_or(Value::Null)
}

fn refused(reply: &Value, what: &str) -> String {
    reply["errorText"]
        .as_str()
        .filter(|t| !t.is_empty())
        .map_or_else(|| format!("{what} refused"), str::to_owned)
}

fn piccap(luna: &impl Luna, on: bool) -> Result<(), String> {
    let method = if on { "start" } else { "stop" };
    let out = shell(
        luna,
        &format!(
            "[ -d {PICCAP_DIR} ] || {{ echo absent; exit 0; }}; {LUNA} {PICCAP}/{method} '{{}}' 2>/dev/null"
        ),
    )?;
    if out.lines().any(|l| l.trim() == "absent") {
        return Err("PicCap isn't installed on this TV".into());
    }
    let answer = reply(&out);
    if answer["returnValue"] != true {
        return Err(refused(&answer, "PicCap"));
    }
    // Then the page reads it again: give it a moment to start or stop.
    luna.nap(400);
    Ok(())
}

/// Hue Sync's answers for `keys`.
fn hue_get(luna: &impl Luna, keys: &[&str]) -> Result<Map<String, Value>, String> {
    let out = shell(luna, &hue_get_command(keys))?;
    if out.lines().any(|l| l.trim() == "hue-absent") {
        return Err("Hue Sync isn't installed on this TV".into());
    }
    Ok(hue_replies(&out))
}

fn streaming(luna: &impl Luna) -> Result<Option<bool>, String> {
    Ok(hue_get(luna, &["streaming"])?
        .get("streaming")
        .and_then(flag))
}

/// One `set`. `data` is a number, a flag or "0"/"1": nothing to quote.
fn hue_send(luna: &impl Luna, key: &str, data: Value) -> Result<(), String> {
    let payload = json!({"key": key, "data": data}).to_string();
    if payload.contains('\'') {
        return Err("Hue Sync can't take this value".into());
    }
    let answer = reply(&shell(
        luna,
        &format!("[ -d {HUE_DIR} ] && {HUE}/set '{payload}' 2>/dev/null"),
    )?);
    if answer["returnValue"] == true {
        Ok(())
    } else {
        Err(refused(&answer, "Hue Sync"))
    }
}

/// Starts or stops the lights following the picture, and waits until they do.
fn hue_power(luna: &impl Luna, on: bool) -> Result<(), String> {
    let state = hue_get(luna, &["streaming", "ready", "bridge", "busy"])?;
    if !state.contains_key("streaming") {
        return Err("Hue Sync didn't answer".into());
    }
    if on {
        if let Some(why) = blocked(&state) {
            return Err(format!("Hue Sync: {}", why.to_lowercase()));
        }
        for _ in 0..ENABLES {
            hue_send(luna, "streaming", Value::Bool(true))?;
            luna.nap(ENABLE_MS);
            if streaming(luna)? == Some(true) {
                return Ok(());
            }
        }
        return Err("Hue Sync did not start: is the bridge on?".into());
    }
    hue_send(luna, "streaming", Value::Bool(false))?;
    for _ in 0..5 {
        luna.nap(400);
        if streaming(luna)? == Some(false) {
            return Ok(());
        }
    }
    Err("Hue Sync did not stop".into())
}

/// Changes one Hue Sync setting and waits until it reads back.
fn hue_set(luna: &impl Luna, key: &str, value: &Value) -> Result<(), String> {
    let state = hue_get(luna, &["ready", "bridge", "busy", key])?;
    if let Some(why) = blocked(&state) {
        return Err(format!("Hue Sync: {}", why.to_lowercase()));
    }
    if !state.contains_key(key) {
        return Err("This Hue Sync doesn't have this setting".into());
    }
    let data = match key {
        // Kept as text by the service.
        "sync_mode" => Value::from(value.as_i64().unwrap_or(0).to_string()),
        _ => value.clone(),
    };
    hue_send(luna, key, data)?;
    for _ in 0..5 {
        luna.nap(300);
        let now = hue_get(luna, &[key])?;
        if now.get(key).and_then(|v| setting(key, v)).as_ref() == Some(value) {
            return Ok(());
        }
    }
    Err("Hue Sync didn't take the change".into())
}

#[cfg(test)]
mod tests {
    use super::super::find;
    use super::*;
    use std::cell::RefCell;

    /// Hue Sync and PicCap as the shell sees them: values by key, and how many enables it
    /// takes before it streams.
    struct Tv {
        hue: RefCell<Map<String, Value>>,
        piccap: bool,
        enables_needed: u32,
        enables: RefCell<u32>,
        shell: RefCell<Vec<String>>,
        naps: RefCell<u64>,
    }

    impl Tv {
        fn new(hue: Value) -> Self {
            Self {
                hue: RefCell::new(hue.as_object().cloned().unwrap_or_default()),
                piccap: true,
                enables_needed: 1,
                enables: RefCell::new(0),
                shell: RefCell::default(),
                naps: RefCell::default(),
            }
        }
        fn installed(&self) -> bool {
            !self.hue.borrow().is_empty()
        }
    }

    impl Luna for Tv {
        fn call(&self, _: &str, _: Value) -> Result<Value, String> {
            Err("luna calls go through the shell here".into())
        }
        fn root_shell(&self, command: &str) -> Result<String, String> {
            self.shell.borrow_mut().push(command.into());
            let mut out = String::new();
            if let Some(start) = command.find("for k in ") {
                if !self.installed() {
                    return Ok("hue-absent\n".into());
                }
                let keys = &command[start + 9..command[start..].find("; do").unwrap() + start];
                for key in keys.split(' ') {
                    match self.hue.borrow().get(key) {
                        // As the service sends them: text holding JSON.
                        Some(v) => out.push_str(&format!(
                            "hue {key} {}\n",
                            json!({"returnValue": true, "key": key, "value": v.to_string()})
                        )),
                        None => out.push_str(&format!(
                            "hue {key} {}\n",
                            json!({"returnValue": false, "errorText": "unknown key"})
                        )),
                    }
                }
            }
            if command.contains("piccap.service/status") && self.piccap {
                out.push_str("piccap {\"returnValue\":true,\"isRunning\":false}\n");
            }
            if command.contains("piccap.service/start") {
                out.push_str("{\"returnValue\":true}\n");
            }
            if let Some(start) = command.find("/set '") {
                let payload: Value =
                    serde_json::from_str(&command[start + 6..command.rfind('\'').unwrap()])
                        .unwrap();
                let key = payload["key"].as_str().unwrap().to_owned();
                let mut data = payload["data"].clone();
                if key == "streaming" && data == true {
                    *self.enables.borrow_mut() += 1;
                    if *self.enables.borrow() < self.enables_needed {
                        data = json!(0);
                    }
                }
                self.hue.borrow_mut().insert(key, data);
                out.push_str("{\"returnValue\":true}\n");
            }
            Ok(out)
        }
        fn nap(&self, ms: u64) {
            *self.naps.borrow_mut() += ms;
        }
    }

    fn paired() -> Value {
        json!({
            "streaming": 0,
            "current_ec": "ec-2",
            "ec_list": [{"Id": "ec-1", "Name": "Office"}, {"Id": "ec-2", "Name": "Living room"}],
            "ready": {"ready": true, "supported": true},
            "bridge": {"Connected": true, "Authorized": true},
            "busy": false,
            "sync_mode": "1",
            "intensity": 2,
            "brightness": 80,
            "background_lightning_video": true,
            "background_lightning_games": false,
            "auto_start": true,
            "auto_start_notification": false,
        })
    }

    fn read(tv: &Tv) -> Map<String, Value> {
        let text = tv.root_shell(&command()).unwrap();
        values(&text)
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect()
    }

    #[test]
    fn reads_both_apps_only_when_installed() {
        let tv = Tv::new(paired());
        let v = read(&tv);
        assert_eq!(v["ambient.piccap"], false);
        assert_eq!(v["ambient.huesync"], false);
        assert_eq!(v["ambient.huesync_bridge"], "Connected · Living room");
        assert_eq!(v["ambient.huesync_mode"], 1);
        assert_eq!(v["ambient.huesync_intensity"], 2);
        assert_eq!(v["ambient.huesync_brightness"], 80);
        assert_eq!(v["ambient.huesync_background_video"], true);
        assert_eq!(v["ambient.huesync_notice"], false);
        let mode = find("ambient.huesync_mode").unwrap();
        assert_eq!(mode.label(&v["ambient.huesync_mode"]), "Game");
        // The command looks for each app before asking it, and asks Hue Sync as itself.
        let command = command();
        assert!(command.contains(&format!("if [ -d {PICCAP_DIR} ]")));
        assert!(command.contains(&format!("if [ -d {HUE_DIR} ]")));
        assert!(
            command.contains("-a com.lighting.huesync luna://com.lighting.huesync.service/get")
        );

        let mut bare = Tv::new(json!({}));
        bare.piccap = false;
        assert!(read(&bare).is_empty());
    }

    #[test]
    fn the_bridge_row_says_what_stops_it() {
        let mut hue = paired().as_object().cloned().unwrap();
        hue.insert(
            "bridge".into(),
            json!({"Connected": true, "Authorized": false}),
        );
        assert_eq!(
            bridge(&hue),
            "Not paired: pair the bridge in the Hue Sync app"
        );
        hue.insert(
            "bridge".into(),
            json!({"Connected": false, "Authorized": true}),
        );
        assert_eq!(bridge(&hue), "Can't reach the bridge");
        hue.insert(
            "bridge".into(),
            json!({"Connected": true, "Authorized": true}),
        );
        hue.insert("current_ec".into(), json!("gone"));
        assert_eq!(bridge(&hue), "Connected");
        hue.insert("busy".into(), json!(1));
        assert_eq!(bridge(&hue), "Busy");
    }

    #[test]
    fn hue_sync_is_enabled_again_until_it_streams() {
        let mut tv = Tv::new(paired());
        tv.enables_needed = 2;
        write(&tv, find("ambient.huesync").unwrap(), &json!(true)).unwrap();
        assert_eq!(*tv.enables.borrow(), 2);
        assert_eq!(tv.hue.borrow()["streaming"], true);
        assert_eq!(*tv.naps.borrow(), 2 * ENABLE_MS);

        let mut stuck = Tv::new(paired());
        stuck.enables_needed = 9;
        let error = write(&stuck, find("ambient.huesync").unwrap(), &json!(true)).unwrap_err();
        assert!(error.contains("did not start"), "{error}");
        assert_eq!(*stuck.enables.borrow(), ENABLES);

        // Off answers at once.
        write(&tv, find("ambient.huesync").unwrap(), &json!(false)).unwrap();
        assert_eq!(tv.hue.borrow()["streaming"], false);
    }

    #[test]
    fn hue_sync_is_not_started_without_its_bridge() {
        let mut hue = paired();
        hue["bridge"] = json!({"Connected": false, "Authorized": true});
        let tv = Tv::new(hue);
        let error = write(&tv, find("ambient.huesync").unwrap(), &json!(true)).unwrap_err();
        assert_eq!(error, "Hue Sync: can't reach the bridge");
        assert!(!tv.shell.borrow().iter().any(|c| c.contains("/set '")));
        let absent = Tv::new(json!({}));
        assert_eq!(
            write(&absent, find("ambient.huesync").unwrap(), &json!(true)).unwrap_err(),
            "Hue Sync isn't installed on this TV"
        );
    }

    #[test]
    fn settings_are_written_in_the_services_form_and_read_back() {
        let tv = Tv::new(paired());
        write(&tv, find("ambient.huesync_mode").unwrap(), &json!(0)).unwrap();
        assert_eq!(tv.hue.borrow()["sync_mode"], "0");
        write(&tv, find("ambient.huesync_brightness").unwrap(), &json!(55)).unwrap();
        assert_eq!(tv.hue.borrow()["brightness"], 55);
        write(
            &tv,
            find("ambient.huesync_auto_start").unwrap(),
            &json!(false),
        )
        .unwrap();
        assert_eq!(tv.hue.borrow()["auto_start"], false);
        let set = tv
            .shell
            .borrow()
            .iter()
            .find(|c| c.contains("/set '"))
            .cloned()
            .unwrap();
        assert!(
            set.contains(r#"/set '{"data":"0","key":"sync_mode"}'"#),
            "{set}"
        );
        assert!(write(&tv, find("ambient.huesync_bridge").unwrap(), &json!(1)).is_err());
    }

    #[test]
    fn piccap_starts_through_its_service() {
        let tv = Tv::new(json!({}));
        write(&tv, find("ambient.piccap").unwrap(), &json!(true)).unwrap();
        let shell = tv.shell.borrow();
        assert!(shell[0].contains("org.webosbrew.piccap.service/start '{}'"));
        assert!(shell[0].starts_with("[ \"$(id -u)\" = 0 ] || exit 1;"));
    }
}
