//! The agent's side of the settings schema (`splendid_protocol::settings`): `get-settings` and
//! `set-settings` from the server page.
//!
//! LG's settings and the TV's actions are done here, as root. Splendid's own preferences belong
//! to the launcher, which keeps them in memory and saves them: a change is handed to the running
//! launcher through [`REQUEST`] (in the run directory, which only root can write) and the
//! launcher answers in its inbox ([`DONE`]), so nothing writes preferences.json behind its back.
//! When no launcher runs, the agent changes the file itself.
use crate::{
    Result, safety,
    system::{self, System},
};
use serde_json::{Map, Value, json};
use splendid_protocol::settings::{self, Actor, SETTINGS, Setting, Store, tv};
use std::{collections::BTreeMap, time::Duration};

/// A change set for the launcher: `{"seq": n, "changes": {id: value}}`.
pub const REQUEST: &str = "/var/run/splendid/settings.json";
/// The launcher's answer: `{"seq": n, "results": {id: "ok" | error}}`.
pub const DONE: &str = "/var/run/splendid/inbox/settings-done";
/// How long the launcher has to answer (it looks every half second).
const WAIT: Duration = Duration::from_secs(6);
const NAP_MS: u64 = 150;

/// luna and the shell as root, for the shared TV code.
pub struct RootLuna<'a, S: System>(pub &'a S);

impl<S: System> tv::Luna for RootLuna<'_, S> {
    fn call(&self, uri: &str, payload: Value) -> std::result::Result<Value, String> {
        let (service, method) = uri
            .strip_prefix("luna://")
            .and_then(|rest| rest.split_once('/'))
            .ok_or_else(|| format!("Invalid luna address {uri}"))?;
        system::luna(self.0, service, method, &payload)
    }
    fn root_shell(&self, command: &str) -> std::result::Result<String, String> {
        let out = self.0.run(
            "/bin/sh",
            &["-c".into(), command.into()],
            Duration::from_secs(10),
            256 * 1024,
        )?;
        if out.success {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(240)
                .collect())
        }
    }
    fn nap(&self, ms: u64) {
        self.0.nap(ms);
    }
}

fn preferences(system: &impl System) -> Value {
    crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, &p).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Whether a launcher beat in the last few seconds.
fn launcher_running(system: &impl System) -> bool {
    safety::read_beat(system)
        .is_some_and(|beat| system.uptime_ms().saturating_sub(beat.at) < safety::STALE_MS)
}

/// The schema and every value: Splendid's from its preferences, LG's from the TV.
pub fn get(system: &impl System) -> Result<Value> {
    let prefs = preferences(system);
    let mut values = Map::new();
    for s in SETTINGS {
        if matches!(s.store, Store::Pref { .. }) {
            values.insert(s.id.into(), settings::pref_value(&prefs, s));
        }
    }
    let reading = tv::read(&RootLuna(system), SETTINGS);
    for (id, value) in reading.values {
        values.insert(id.into(), value);
    }
    if let Some(found) = crate::unwanted::summary(system) {
        values.insert("privacy.unwanted".into(), Value::from(found));
    }
    let mut notes = Map::new();
    if let Some(note) = crate::remote_keys::page_note(system) {
        notes.insert("remote-buttons".into(), Value::from(note));
    }
    let privacy: Vec<String> = [
        crate::privacy::page_note(system),
        crate::adblock::page_note(system),
        crate::unwanted::page_note(system),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !privacy.is_empty() {
        notes.insert("privacy".into(), Value::from(privacy.join(" · ")));
    }
    if let Some(note) = crate::game::page_note(system) {
        notes.insert("game".into(), Value::from(note));
    }
    if let Some(note) = crate::screen_time::page_note(system) {
        notes.insert("screen-time".into(), Value::from(note));
    }
    Ok(json!({
        "schema": settings::schema(),
        "values": values,
        "root": reading.root,
        "launcher": launcher_running(system),
        // For settings that open an app (remote buttons).
        "apps": crate::remote_keys::apps(system),
        "pageNotes": notes,
    }))
}

fn by_launcher(s: &Setting) -> bool {
    matches!(
        s.store,
        Store::Pref { .. }
            | Store::Action {
                by: Actor::Launcher
            }
    )
}

/// Checks every change against the schema, then makes them. One result per id: `"ok"` or why
/// not. The call itself fails only when nothing could be checked.
pub fn set(system: &impl System, changes: &BTreeMap<String, Value>) -> Result<Value> {
    let checked = settings::check_changes(changes)?;
    let mut results = Map::new();
    let mut for_launcher = BTreeMap::new();
    // Read once, for a change that waits for one of Splendid's own (the service menu).
    let mut preferences: Option<Value> = None;
    for (s, value) in checked {
        if by_launcher(s) {
            for_launcher.insert(s.id.to_owned(), value);
            continue;
        }
        if settings::needs(s.id).is_some() {
            let prefs = preferences.get_or_insert_with(|| {
                crate::agent::preferences_path(system)
                    .and_then(|p| system::json(system, p).ok())
                    .unwrap_or_default()
            });
            if let Some(why) = settings::held_back(s, |n| settings::pref_value(prefs, n)) {
                results.insert(s.id.into(), Value::from(why));
                continue;
            }
        }
        let result = tv::write(&RootLuna(system), s, &value);
        results.insert(s.id.into(), outcome(result));
    }
    if !for_launcher.is_empty() {
        let answers = if launcher_running(system) {
            ask_launcher(system, &for_launcher)
        } else {
            write_preferences(system, &for_launcher)
        };
        match answers {
            Ok(answers) => results.extend(answers),
            Err(e) => {
                for id in for_launcher.keys() {
                    results.insert(id.clone(), Value::from(e.clone()));
                }
            }
        }
    }
    Ok(json!({ "results": results }))
}

fn outcome(result: std::result::Result<(), String>) -> Value {
    match result {
        Ok(()) => Value::from("ok"),
        Err(e) => Value::from(e),
    }
}

/// Hands the changes to the running launcher and waits for its answer.
fn ask_launcher(
    system: &impl System,
    changes: &BTreeMap<String, Value>,
) -> Result<Map<String, Value>> {
    let seq = crate::agent::random_hex(8);
    let _ = system::remove(system, DONE);
    write_request(system, &seq, changes)?;
    for _ in 0..WAIT.as_millis() / NAP_MS as u128 {
        system.nap(NAP_MS);
        if let Some(results) = read_done(system, &seq) {
            let _ = system::remove(system, REQUEST);
            let _ = system::remove(system, DONE);
            return Ok(results);
        }
    }
    // Too late now: the launcher must not apply it after this answer.
    let _ = system::remove(system, REQUEST);
    Err("Splendid did not answer. Try again in a moment".into())
}

pub fn write_request(
    system: &impl System,
    seq: &str,
    changes: &BTreeMap<String, Value>,
) -> Result<()> {
    let bytes =
        serde_json::to_vec(&json!({"seq": seq, "changes": changes})).map_err(|e| e.to_string())?;
    system::write(system, REQUEST, &bytes, 0o644)
}

/// The launcher's answer to request `seq`, when the launcher itself (or root) wrote it.
pub fn read_done(system: &impl System, seq: &str) -> Option<Map<String, Value>> {
    let (text, owner) = system::text_and_owner(system, DONE)?;
    let beat = safety::read_beat(system)?;
    if !safety::written_by(system, owner, beat.pid) {
        return None;
    }
    let done: Value = serde_json::from_str(&text).ok()?;
    if done["seq"] != seq {
        return None;
    }
    let results = done["results"].as_object()?;
    Some(
        results
            .iter()
            .map(|(id, r)| {
                let text = r.as_str().unwrap_or("Splendid refused");
                (
                    id.clone(),
                    Value::from(text.chars().take(240).collect::<String>()),
                )
            })
            .collect(),
    )
}

/// With no launcher running, the agent changes preferences.json itself (keeping its owner).
fn write_preferences(
    system: &impl System,
    changes: &BTreeMap<String, Value>,
) -> Result<Map<String, Value>> {
    let mut prefs = preferences(system);
    let mut results = Map::new();
    let mut changed = false;
    for (id, value) in changes {
        let Some(s) = settings::find(id) else {
            continue;
        };
        let result = if matches!(s.store, Store::Pref { .. }) {
            changed = true;
            settings::set_pref(&mut prefs, s, value.clone())
        } else {
            Err("Splendid isn't running on the TV".into())
        };
        results.insert(id.clone(), outcome(result));
    }
    if changed {
        crate::agent::save_preferences(system, &prefs)?;
    }
    Ok(results)
}
