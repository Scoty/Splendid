//! The TV side of the schema: reading and changing LG's own settings (`Store::Tv`), the few
//! values worked out by code (`Store::Special`) and the TV's actions (`Store::Action { by: Tv }`).
//!
//! Shared by the launcher (which reaches luna as the app, or as root when it is Home) and the
//! root agent, each through its own [`Luna`]. Only ordinary user settings are changed, the same
//! ones LG's menus change, so nothing here needs undoing when Splendid is removed. Ported from
//! GlassHouse's feature catalogue (MIT, Rory Gallagher).
use super::{Actor, Form, Setting, Store};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// How a caller reaches the TV.
pub trait Luna {
    /// One luna call; the reply as JSON.
    fn call(&self, uri: &str, payload: Value) -> Result<Value, String>;
    /// A shell command as root (the Homebrew Channel's elevated exec, or directly when the
    /// caller already is root). Its standard output.
    fn root_shell(&self, command: &str) -> Result<String, String>;
}

/// The two names of LG's settings service (webOS 2 has only the first).
const SERVICES: [&str; 2] = ["com.webos.settingsservice", "com.webos.service.settings"];

/// LG's settings for on-screen promotions (GlassHouse D.7; harmless switches). Live Promotion
/// is ads over the picture while Live Plus is on. A TV has some of them.
pub const PROMOTION_KEYS: [(&str, &str); 4] = [
    ("general", "homePromotion"),
    ("general", "screenSaverAd"),
    ("other", "contentRecommendation"),
    ("option", "livePromotion"),
];

/// LG's Smart Tips: suggestions over apps, and in its own Settings.
pub const SMART_TIP_KEYS: [(&str, &str); 2] =
    [("general", "aiNudge"), ("general", "aiSettingsNudge")];

/// Each of `keys` the TV has, with its value: one call per category.
fn present(
    luna: &impl Luna,
    keys: &[(&'static str, &'static str)],
) -> Vec<((&'static str, &'static str), Value)> {
    let mut categories: Vec<&str> = keys.iter().map(|(c, _)| *c).collect();
    categories.sort_unstable();
    categories.dedup();
    let mut out = vec![];
    for category in categories {
        let wanted: Vec<&str> = keys
            .iter()
            .filter(|(c, _)| *c == category)
            .map(|(_, k)| *k)
            .collect();
        let Some(found) = settings_get(luna, category, &wanted) else {
            continue;
        };
        for key in keys.iter().filter(|(c, _)| *c == category) {
            if let Some(value) = found.get(key.1).filter(|v| !v.is_null()) {
                out.push((*key, value.clone()));
            }
        }
    }
    out
}

/// A switch made of several LG keys: on while any key the TV has is on.
fn read_switch(luna: &impl Luna, keys: &[(&'static str, &'static str)]) -> Option<Value> {
    let found = present(luna, keys);
    (!found.is_empty()).then(|| {
        Value::Bool(
            found
                .iter()
                .any(|(_, v)| !v.as_str().is_some_and(|w| w.eq_ignore_ascii_case("off"))),
        )
    })
}

/// Writes `on`/`off` to each of `keys` the TV has (writing a key it lacks may add it).
fn write_switch(
    luna: &impl Luna,
    keys: &[(&'static str, &'static str)],
    value: &Value,
) -> Result<(), String> {
    let word = if value.as_bool() == Some(true) {
        "on"
    } else {
        "off"
    };
    let found = present(luna, keys);
    if found.is_empty() {
        return Err("This TV doesn't have this setting".into());
    }
    let mut errors = vec![];
    for ((category, key), _) in &found {
        if let Err(e) = settings_set(luna, category, json!({ *key: word })) {
            errors.push(e);
        }
    }
    if errors.len() == found.len() {
        Err(errors.remove(0))
    } else {
        Ok(())
    }
}

/// The Homebrew Channel's own switch for blocking TV software updates.
pub const BLOCK_UPDATES: &str = "/var/luna/preferences/webosbrew_block_updates";

/// `getSystemSettings` for some keys of a category. A key the TV does not have makes the reply
/// say `returnValue: false` but still carries the keys it has, so those are kept.
pub fn settings_get(luna: &impl Luna, category: &str, keys: &[&str]) -> Option<Map<String, Value>> {
    for service in SERVICES {
        if let Ok(reply) = luna.call(
            &format!("luna://{service}/getSystemSettings"),
            json!({"category": category, "keys": keys}),
        ) && let Some(settings) = reply["settings"].as_object()
        {
            return Some(settings.clone());
        }
    }
    None
}

/// `setSystemSettings` for one category.
pub fn settings_set(luna: &impl Luna, category: &str, settings: Value) -> Result<(), String> {
    let mut last = String::from("The TV did not answer");
    for service in SERVICES {
        match luna.call(
            &format!("luna://{service}/setSystemSettings"),
            json!({"category": category, "settings": settings}),
        ) {
            Ok(reply) if reply["returnValue"] == true => return Ok(()),
            Ok(reply) => {
                last = reply["errorText"]
                    .as_str()
                    .unwrap_or("The TV refused the change")
                    .to_owned()
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// A value from the settings service in the schema's form.
pub fn decode(form: Form, raw: &Value) -> Value {
    let text = raw
        .as_str()
        .map(str::to_owned)
        .or_else(|| raw.as_i64().map(|n| n.to_string()));
    match form {
        Form::OnOff => match text.as_deref() {
            Some("on") => Value::Bool(true),
            Some("off") => Value::Bool(false),
            _ => raw.as_bool().map_or(Value::Null, Value::Bool),
        },
        Form::Text => text.map_or(Value::Null, Value::from),
        Form::NumberText => match text {
            Some(t) => t.trim().parse::<i64>().map_or(Value::from(t), Value::from),
            None => Value::Null,
        },
        Form::Bool => match (raw.as_bool(), text.as_deref()) {
            (Some(b), _) => Value::Bool(b),
            (None, Some("true")) => Value::Bool(true),
            (None, Some("false")) => Value::Bool(false),
            _ => Value::Null,
        },
    }
}

/// A checked schema value in the settings service's own form.
pub fn encode(form: Form, value: &Value) -> Value {
    match form {
        Form::OnOff => Value::from(if value.as_bool() == Some(true) {
            "on"
        } else {
            "off"
        }),
        Form::Text => match value {
            Value::String(_) => value.clone(),
            other => Value::from(other.to_string()),
        },
        Form::NumberText => match value {
            Value::String(_) => value.clone(),
            other => Value::from(other.to_string()),
        },
        Form::Bool => Value::Bool(value.as_bool() == Some(true)),
    }
}

/// What a read found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    /// By setting id; a setting the TV does not have is left out.
    pub values: BTreeMap<&'static str, Value>,
    /// Root works (the Homebrew Channel's, or the caller's own).
    pub root: bool,
}

/// Reads the current value of every TV-side setting among `settings` (LG settings in one call
/// per category, then the special ones). Preferences and actions are skipped.
pub fn read<'a>(luna: &impl Luna, settings: impl IntoIterator<Item = &'a Setting>) -> Reading {
    let mut by_category: BTreeMap<&str, Vec<(&'static str, &'static str, Form)>> = BTreeMap::new();
    let mut special = vec![];
    for s in settings {
        match s.store {
            Store::Tv {
                category,
                key,
                form,
            } => by_category
                .entry(category)
                .or_default()
                .push((s.id, key, form)),
            Store::Special => special.push(s.id),
            _ => {}
        }
    }
    let mut out = Reading::default();
    for (category, entries) in by_category {
        let keys: Vec<&str> = entries.iter().map(|(_, k, _)| *k).collect();
        let Some(found) = settings_get(luna, category, &keys) else {
            continue;
        };
        for (id, key, form) in entries {
            if let Some(raw) = found.get(key) {
                let value = decode(form, raw);
                if !value.is_null() {
                    out.values.insert(id, value);
                }
            }
        }
    }
    for (id, keys) in [
        ("tv.promotions", &PROMOTION_KEYS[..]),
        ("tv.smart_tips", &SMART_TIP_KEYS[..]),
    ] {
        if special.contains(&id)
            && let Some(value) = read_switch(luna, keys)
        {
            out.values.insert(id, value);
        }
    }
    let system = special
        .iter()
        .any(|id| *id == "tv.block_updates" || *id == "tv.panel_hours");
    let privacy = special.contains(&"privacy.status");
    if system || privacy {
        // One root shell for all of them: through the Homebrew Channel each costs a process.
        let mut command = String::from("[ \"$(id -u)\" = 0 ] || exit 1; echo root; ");
        if system {
            command.push_str(&format!(
                "[ -e {BLOCK_UPDATES} ] && echo block; \
                 {LUNA} luna://com.webos.service.panelcontroller/getPanelUsageTime '{{\"subscribe\":false}}' 2>/dev/null; echo; \
                 {LUNA} luna://com.webos.service.tv.systemproperty/getSystemProperties '{{\"keys\":[\"panelUsageTime\"]}}' 2>/dev/null; echo; "
            ));
        }
        if privacy {
            command.push_str(&privacy_command());
        }
        if let Ok(text) = luna.root_shell(&command)
            && text.lines().any(|l| l.trim() == "root")
        {
            out.root = true;
            if system {
                out.values.insert(
                    "tv.block_updates",
                    Value::Bool(text.lines().any(|l| l.trim() == "block")),
                );
                if let Some(hours) = text
                    .lines()
                    .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
                    .find_map(|v| crate::telemetry::panel_hours(&v))
                {
                    out.values
                        .insert("tv.panel_hours", Value::from(format!("{hours:.0} h")));
                }
            }
            if privacy && let Some(status) = privacy_status(&text) {
                out.values.insert("privacy.status", Value::from(status));
            }
        }
    }
    out
}

const LUNA: &str = "/usr/bin/luna-send -n 1 -w 3000";

/// Reads what LG collects, as root: the consent flags (no category), the switches, and whether
/// the screen-recognition client runs. Its bus service is never asked: asking starts it.
fn privacy_command() -> String {
    use super::privacy::Kind;
    let mut by_category: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for kind in Kind::ALL {
        for (category, key, _) in kind.switches() {
            by_category.entry(category).or_default().push(key);
        }
    }
    let mut command = format!(
        "printf 'eula '; {LUNA} luna://com.webos.settingsservice/getSystemSettings '{{\"keys\":[\"eulaStatus\"]}}' 2>/dev/null; echo; "
    );
    for (category, keys) in by_category {
        let payload = json!({"category": category, "keys": keys}).to_string();
        command.push_str(&format!(
            "printf 'switches '; {LUNA} luna://com.webos.settingsservice/getSystemSettings '{payload}' 2>/dev/null; echo; "
        ));
    }
    command.push_str("grep -qsx acr2 /proc/[0-9]*/comm && echo acr-running; ");
    command
}

/// The "On now" text from [`privacy_command`]'s output; `None` when nothing was read.
fn privacy_status(text: &str) -> Option<String> {
    let mut eula = None;
    let mut switches = Map::new();
    let mut read = false;
    for line in text.lines() {
        if let Some(json) = line.strip_prefix("eula ")
            && let Ok(reply) = serde_json::from_str::<Value>(json)
            && let Some(flags) = reply["settings"]["eulaStatus"].as_object()
        {
            eula = Some(flags.clone());
            read = true;
        } else if let Some(json) = line.strip_prefix("switches ")
            && let Ok(reply) = serde_json::from_str::<Value>(json)
            && let Some(found) = reply["settings"].as_object()
        {
            switches.extend(found.clone());
            read = true;
        }
    }
    let running = text.lines().any(|l| l.trim() == "acr-running");
    read.then(|| {
        super::privacy::summary(&super::privacy::on_now(eula.as_ref(), &switches), running)
    })
}

/// Changes one TV-side setting, or does a TV action. `value` must already have passed
/// [`Setting::check`].
pub fn write(luna: &impl Luna, setting: &Setting, value: &Value) -> Result<(), String> {
    match (setting.store, setting.id) {
        (
            Store::Tv {
                category,
                key,
                form,
            },
            _,
        ) => settings_set(luna, category, json!({ key: encode(form, value) })),
        (Store::Special, "tv.promotions") => write_switch(luna, &PROMOTION_KEYS, value),
        (Store::Special, "tv.smart_tips") => write_switch(luna, &SMART_TIP_KEYS, value),
        (Store::Special, "tv.block_updates") => luna
            .root_shell(&if value.as_bool() == Some(true) {
                format!("[ \"$(id -u)\" = 0 ] && touch {BLOCK_UPDATES}")
            } else {
                format!("[ \"$(id -u)\" = 0 ] && rm -f {BLOCK_UPDATES}")
            })
            .map(|_| ()),
        (Store::Action { by: Actor::Tv }, id) => act(luna, id),
        _ => Err(format!("{} is not changed on the TV side", setting.name)),
    }
}

fn act(luna: &impl Luna, id: &str) -> Result<(), String> {
    let power = |method: &str, payload: Value| {
        luna.call(
            &format!("luna://com.webos.service.tvpower/power/{method}"),
            payload,
        )
        .and_then(|r| {
            if r["returnValue"] == true {
                Ok(())
            } else {
                Err(r["errorText"]
                    .as_str()
                    .unwrap_or("The TV refused")
                    .to_owned())
            }
        })
    };
    match id {
        "tv.screen_off" => power("turnOffScreen", json!({})),
        "tv.screen_saver" => power("turnOnScreenSaver", json!({})),
        "tv.power_off" => power("powerOff", json!({"reason": "remoteKey"})),
        // tvpower's reboot does not reboot on every set (GlassHouse): use the shell.
        "tv.restart" => luna
            .root_shell("[ \"$(id -u)\" = 0 ] && sync && /sbin/reboot")
            .map(|_| ()),
        other => Err(format!("No TV action {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Page, find, on_page};
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<(String, Value)>>,
        shell: RefCell<Vec<String>>,
    }
    impl Luna for Fake {
        fn call(&self, uri: &str, payload: Value) -> Result<Value, String> {
            self.calls.borrow_mut().push((uri.into(), payload.clone()));
            if uri.ends_with("getSystemSettings") {
                let settings = match payload["category"].as_str().unwrap() {
                    "picture" => {
                        json!({"pictureMode":"cinema","backlight":"85","energySaving":"off","screenShift":"on","logoLuminanceAdjust":"low"})
                    }
                    "sound" => json!({"soundOutput":"tv_speaker"}),
                    "time" => json!({"sleepTimer":"30"}),
                    // Quick Start+ missing on this TV: the reply still carries what it has.
                    "option" => return Ok(json!({"returnValue": false, "settings": {}})),
                    "general" => json!({"homePromotion":"off","screenSaverAd":"off"}),
                    _ => json!({"contentRecommendation":"on"}),
                };
                return Ok(json!({"returnValue": true, "settings": settings}));
            }
            Ok(json!({"returnValue": true}))
        }
        fn root_shell(&self, command: &str) -> Result<String, String> {
            self.shell.borrow_mut().push(command.into());
            Ok("root\nblock\n{\"returnValue\":true,\"panelUsageTime\":28614}\n".into())
        }
    }

    #[test]
    fn reads_every_tv_control_in_one_call_per_category() {
        let fake = Fake::default();
        let r = read(&fake, on_page(Page::TvControls));
        assert!(r.root);
        assert_eq!(r.values["tv.picture_mode"], json!("cinema"));
        assert_eq!(r.values["tv.backlight"], json!(85));
        assert_eq!(r.values["tv.sleep_timer"], json!(30));
        assert_eq!(r.values["tv.screen_shift"], json!(true));
        assert_eq!(r.values["tv.panel_hours"], json!("4769 h"));
        // One promotion switch still on: shown as on.
        assert_eq!(r.values["tv.promotions"], json!(true));
        assert_eq!(r.values["tv.block_updates"], json!(true));
        assert!(!r.values.contains_key("tv.quick_start"));
        let picture_reads = fake
            .calls
            .borrow()
            .iter()
            .filter(|(u, p)| u.ends_with("getSystemSettings") && p["category"] == "picture")
            .count();
        assert_eq!(picture_reads, 1);
        let sleep = find("tv.sleep_timer").unwrap();
        assert_eq!(sleep.label(&r.values["tv.sleep_timer"]), "30 min");
    }

    #[test]
    fn writes_in_the_services_own_form() {
        let fake = Fake::default();
        write(&fake, find("tv.sleep_timer").unwrap(), &json!(60)).unwrap();
        write(&fake, find("tv.screen_shift").unwrap(), &json!(false)).unwrap();
        let calls = fake.calls.borrow();
        assert_eq!(calls[0].1["settings"]["sleepTimer"], "60");
        assert_eq!(calls[1].1["settings"]["screenShift"], "off");
    }

    #[test]
    fn promotions_switch_every_key_and_power_uses_tvpower() {
        let fake = Fake::default();
        write(&fake, find("tv.promotions").unwrap(), &json!(false)).unwrap();
        let sets: Vec<_> = fake
            .calls
            .borrow()
            .iter()
            .filter(|(u, _)| u.ends_with("setSystemSettings"))
            .map(|(_, p)| p.clone())
            .collect();
        assert_eq!(sets.len(), 3);
        assert!(sets.iter().all(|p| {
            p["settings"]
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == "off")
        }));
        write(&fake, find("tv.screen_off").unwrap(), &Value::Null).unwrap();
        assert!(
            fake.calls
                .borrow()
                .last()
                .unwrap()
                .0
                .ends_with("tvpower/power/turnOffScreen")
        );
        write(&fake, find("tv.restart").unwrap(), &Value::Null).unwrap();
        assert!(fake.shell.borrow().last().unwrap().contains("/sbin/reboot"));
        assert!(write(&fake, find("general.hour_24").unwrap(), &json!(true)).is_err());
        // Smart Tips: this TV has neither key, so nothing is written.
        assert!(write(&fake, find("tv.smart_tips").unwrap(), &json!(false)).is_err());
    }

    #[test]
    fn privacy_status_reads_flags_switches_and_the_acr_client() {
        let command = privacy_command();
        assert!(command.contains(r#"'{"keys":["eulaStatus"]}'"#));
        assert!(command.contains(
            r#""category":"option","keys":["livePlus","dbgLogUpload","faultLogUpload"]"#
        ));
        assert!(command.contains(r#""category":"general","keys":["lmt"]"#));
        // The ACR client is looked for, its service never asked.
        assert!(!command.contains("com.webos.service.acr"));
        let text = concat!(
            "root\n",
            r#"eula {"returnValue":true,"settings":{"eulaStatus":{"acrAllowed":true,"customAdAllowed":false}}}"#,
            "\n",
            r#"switches {"returnValue":false,"settings":{"livePlus":"off","dbgLogUpload":false,"faultLogUpload":false}}"#,
            "\n",
            r#"switches {"returnValue":true,"settings":{"lmt":"off"}}"#,
            "\nacr-running\n",
        );
        assert_eq!(
            privacy_status(text).as_deref(),
            Some("Viewing information, ad tracking · ACR running")
        );
        assert_eq!(privacy_status("root\n"), None);
    }
}
