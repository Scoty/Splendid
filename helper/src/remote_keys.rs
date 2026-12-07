//! Remote buttons (Settings › System › Remote buttons): what the Magic Remote's app buttons,
//! Guide, Home Hub and ? open, carried out as root in LG's own places, the way GlassHouse does
//! on webOS 11 (its research, re-implemented):
//!
//! - app buttons: settings `other.mapping_info`, a list of `{name: {app_id, launch_param,
//!   isActive}}` that LG's native key filter reads at each press;
//! - Guide and Home Hub: configd `com.webos.keyaction.tvGuide` / `.inputHub`
//!   (`{"action": "launch", "id"}` or `{"action": "ignore", "accept": true}`);
//! - ? pressed and held: settings `other.customShortPress` / `customLongPress`.
//!
//! Only on webOS 11's native key filters (configd `com.webos.surfacemanager.keyFiltersCpp`, no
//! `/usr/lib/qt5/qml/KeyFilters`). Older TVs read these at compositor start or through
//! JavaScript filters, and are left alone. Nothing is patched, grabbed or stopped.
//!
//! LG's value for each button is saved in [`JOURNAL`] before the first change and given back
//! when the person chooses "As LG has it" again or Splendid is removed. LG writes its own app
//! list back at standby and power-on, so it is checked again after a wake (0, 3, 15, 60, 180
//! and 600 s), every 30 minutes and whenever the choices change, at most 12 writes a minute.
//! When nothing is chosen and nothing is held, this does nothing at all.
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};

/// What the launcher and the agent read: how this TV's buttons work, which are on it, and
/// which Splendid holds.
pub const STATUS: &str = "/var/run/splendid/remote-keys.json";
/// LG's own value for each button Splendid changed, to give it back.
pub const JOURNAL: &str = "/var/lib/splendid/remote-keys.json";

const KEY_FILTERS_CPP: &str = "com.webos.surfacemanager.keyFiltersCpp";
const JS_FILTERS: &str = "/usr/lib/qt5/qml/KeyFilters";
/// After a wake LG writes its list back up to a minute later; then the slower checks.
const AFTER_WAKE_MS: [u64; 6] = [0, 3_000, 15_000, 60_000, 180_000, 600_000];
const PERIODIC_MS: u64 = 30 * 60_000;
/// After a refused or timed-out write (a busy TV can take longer than luna-send waits).
const RETRY_MS: u64 = 60_000;
const WRITES_PER_MINUTE: usize = 12;

/// Where LG keeps one button's action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// An entry of settings `other.mapping_info`.
    Mapping(&'static str),
    /// A configd value.
    KeyAction(&'static str),
    /// A settings key in category `other`.
    Custom(&'static str),
}

/// Each button: its key in the launcher's `remote_keys` preferences and LG's place for it.
pub const BUTTONS: &[(&str, Slot)] = &[
    ("netflix", Slot::Mapping("netflix")),
    ("amazon", Slot::Mapping("amazon")),
    ("disneyplus", Slot::Mapping("disneyplus")),
    ("lgchannels", Slot::Mapping("lgchannels")),
    ("rakutentv", Slot::Mapping("rakutentv")),
    ("movies", Slot::Mapping("movies")),
    ("guide", Slot::KeyAction("com.webos.keyaction.tvGuide")),
    ("home_hub", Slot::KeyAction("com.webos.keyaction.inputHub")),
    ("help", Slot::Custom("customShortPress")),
    ("help_hold", Slot::Custom("customLongPress")),
];

/// LG's value and the one written in its place.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct Held {
    lg: Value,
    ours: Value,
}

/// Keyed by the button's key in [`BUTTONS`].
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
struct Journal {
    #[serde(default)]
    held: BTreeMap<String, Held>,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    /// `native` (webOS 11: changed here), `filter` (older JavaScript key filters: left alone),
    /// `none` (neither found).
    pub mechanism: String,
    /// Buttons this TV has a place for, by their preference key.
    pub buttons: Vec<String>,
    /// Buttons Splendid holds now.
    pub held: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The person's choices: button key → `splendid`, `nothing` or an app id (`lg` left out).
pub fn wanted(system: &impl System) -> BTreeMap<String, String> {
    let prefs = crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .unwrap_or_default();
    BUTTONS
        .iter()
        .filter_map(|(key, slot)| {
            let value = prefs["remote_keys"][*key].as_str()?.trim();
            let help = matches!(slot, Slot::Custom(_));
            let ok = match value {
                "lg" | "" => false,
                // LG has no "nothing" for the ? button.
                "nothing" => !help,
                "splendid" => true,
                id => crate::valid_app_id(id),
            };
            ok.then(|| ((*key).to_owned(), value.to_owned()))
        })
        .collect()
}

pub fn read_status(system: &impl System) -> Option<Status> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// What the server page says above the Remote buttons page, if anything.
pub fn page_note(system: &impl System) -> Option<String> {
    let status = read_status(system)?;
    match status.mechanism.as_str() {
        "filter" => Some(
            "This TV handles its remote buttons the older way (webOS 10 and earlier): Splendid \
             changes them only on webOS 11 for now."
                .into(),
        ),
        "none" => Some("This TV doesn't say how its remote buttons work: left as they are.".into()),
        _ => status
            .error
            .map(|e| format!("The last change didn't reach the TV: {e}")),
    }
}

#[derive(Default)]
pub struct Keeper {
    /// The choices and Splendid's id when last applied.
    applied: Option<(BTreeMap<String, String>, &'static str)>,
    /// Uptimes (ms) of the checks due after a wake.
    checks: VecDeque<u64>,
    next_periodic: u64,
    writes: VecDeque<u64>,
    /// The first write after a wake goes twice (see [`Keeper::apply`]).
    woke: bool,
}

fn app_entry(id: &str) -> Value {
    json!({"launch_param": null, "app_id": id, "isActive": true})
}

/// The value LG's place takes for a choice, given LG's own value there.
fn ours(slot: Slot, choice: &str, splendid: &str, lg: &Value) -> Option<Value> {
    let id = if choice == "splendid" {
        splendid
    } else {
        choice
    };
    Some(match slot {
        Slot::Mapping(_) if choice == "nothing" => {
            // LG's own entry switched off: the button shows LG's "not supported" notice.
            let mut off = lg.clone();
            off.as_object_mut()?
                .insert("isActive".into(), Value::Bool(false));
            off
        }
        Slot::Mapping(_) => app_entry(id),
        Slot::KeyAction(_) => {
            let mut value = if choice == "nothing" {
                json!({"action": "ignore", "accept": true})
            } else {
                json!({"action": "launch", "id": id})
            };
            // Apps LG lets keep the key (an input's own guide) stay as LG listed them.
            if let Some(bypass) = lg.get("fgAppIdsForByPass") {
                value["fgAppIdsForByPass"] = bypass.clone();
            }
            value
        }
        Slot::Custom(_) if choice == "nothing" => return None,
        Slot::Custom(_) => json!({"id": id, "type": "app", "params": {}}),
    })
}

/// Whether two of LG's values are the same, as LG reads them back. Asked for several keys at once
/// (as here), the settings service leaves out an entry's null fields (`"launch_param": null`),
/// which a one-key read keeps; so a value written with them reads back without them.
fn same(a: &Value, b: &Value) -> bool {
    fn kept(value: &Value) -> Value {
        match value {
            Value::Object(map) => Value::Object(
                map.iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k.clone(), kept(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    kept(a) == kept(b)
}

/// `{name: entry}` objects of `mapping_info`, by name.
fn mapping_entry<'a>(list: &'a [Value], name: &str) -> Option<(usize, &'a Value)> {
    list.iter()
        .enumerate()
        .find_map(|(i, item)| item.get(name).map(|entry| (i, entry)))
}

impl Keeper {
    /// The TV just woke (or the helper started): check now and at the times LG writes back.
    pub fn woke(&mut self, now: u64) {
        self.checks = AFTER_WAKE_MS.iter().map(|d| now + d).collect();
        self.woke = true;
    }

    /// Called every few seconds by the supervisor. `mounted`: Splendid is Home, so "Splendid"
    /// opens Home's id (a second launcher would start under its own id).
    pub fn step(&mut self, system: &impl System, now: u64, mounted: bool) {
        let wanted = wanted(system);
        let splendid = if mounted {
            crate::home::HOME
        } else {
            crate::APP
        };
        let holding = system::exists(system, JOURNAL);
        if wanted.is_empty() && !holding {
            self.applied = Some((wanted, splendid));
            return;
        }
        let changed = self
            .applied
            .as_ref()
            .is_none_or(|(w, s)| *w != wanted || *s != splendid);
        let mut due = changed || now >= self.next_periodic;
        while self.checks.front().is_some_and(|t| now >= *t) {
            self.checks.pop_front();
            due = true;
        }
        if !due {
            return;
        }
        while self
            .writes
            .front()
            .is_some_and(|t| now.saturating_sub(*t) > 60_000)
        {
            self.writes.pop_front();
        }
        if self.writes.len() >= WRITES_PER_MINUTE {
            return;
        }
        let (wrote, failed) = self.apply(system, &wanted, splendid);
        self.next_periodic = now + if failed { RETRY_MS } else { PERIODIC_MS };
        if wrote {
            self.writes.push_back(now);
        }
        self.applied = Some((wanted, splendid));
    }

    /// Gives every button back to LG (Splendid removed).
    pub fn give_back(&mut self, system: &impl System) {
        if system::exists(system, JOURNAL) {
            let _ = self.apply(system, &BTreeMap::new(), crate::APP);
        }
        let _ = system::remove(system, STATUS);
    }

    /// Reads LG's places, works out what each should hold, saves LG's values, then writes.
    /// Returns whether anything was written to the TV, and whether something failed.
    fn apply(
        &mut self,
        system: &impl System,
        wanted: &BTreeMap<String, String>,
        splendid: &str,
    ) -> (bool, bool) {
        let woke = std::mem::take(&mut self.woke);
        let mut status = Status::default();
        let mut journal: Journal = system::json(system, JOURNAL)
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();

        let config_names: Vec<&str> = std::iter::once(KEY_FILTERS_CPP)
            .chain(BUTTONS.iter().filter_map(|(_, slot)| match slot {
                Slot::KeyAction(name) => Some(*name),
                _ => None,
            }))
            .collect();
        let configs = system::luna(
            system,
            "com.webos.service.config",
            "getConfigs",
            &json!({ "configNames": config_names }),
        )
        .map(|r| r["configs"].clone())
        .unwrap_or_default();
        let native = !system::exists(system, JS_FILTERS)
            && configs[KEY_FILTERS_CPP]
                .as_array()
                .is_some_and(|a| !a.is_empty());
        if !native {
            status.mechanism = if system::exists(system, JS_FILTERS) {
                "filter"
            } else {
                "none"
            }
            .into();
            let _ = system::write_json(system, STATUS, &status);
            return (false, false);
        }
        status.mechanism = "native".into();

        let custom_keys: Vec<&str> = BUTTONS
            .iter()
            .filter_map(|(_, slot)| match slot {
                Slot::Custom(key) => Some(*key),
                _ => None,
            })
            .chain(["mapping_info"])
            .collect();
        // A key this TV lacks makes the answer `returnValue: false` with the keys it has.
        let other = match system::luna(
            system,
            "com.webos.settingsservice",
            "getSystemSettings",
            &json!({"category": "other", "keys": custom_keys}),
        ) {
            Ok(reply) => reply["settings"].clone(),
            Err(e) => {
                status.error = Some(e);
                let _ = system::write_json(system, STATUS, &status);
                return (false, true);
            }
        };
        let mut mapping: Vec<Value> = other["mapping_info"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mapping_before = mapping.clone();
        let mut settings_out = serde_json::Map::new();
        let mut configs_out = serde_json::Map::new();
        // Buttons whose LG value goes back now: they leave the journal only once LG took it.
        let mut giving_back: Vec<(&str, Slot)> = vec![];

        for (key, slot) in BUTTONS {
            let current = match slot {
                Slot::Mapping(name) => mapping_entry(&mapping, name).map(|(_, e)| e.clone()),
                Slot::KeyAction(name) => Some(configs[*name].clone()).filter(Value::is_object),
                Slot::Custom(name) => Some(other[*name].clone()).filter(Value::is_object),
            };
            let Some(current) = current else {
                // Not on this TV: nothing of LG's to keep.
                journal.held.remove(*key);
                continue;
            };
            status.buttons.push((*key).to_owned());
            let held = journal.held.get(*key).cloned();
            let target = match wanted.get(*key) {
                Some(choice) => {
                    // LG wrote a value of its own since: that is what to give back now.
                    let lg = match &held {
                        Some(h) if !same(&current, &h.ours) && !same(&current, &h.lg) => {
                            current.clone()
                        }
                        Some(h) => h.lg.clone(),
                        None => current.clone(),
                    };
                    match ours(*slot, choice, splendid, &lg) {
                        Some(value) => {
                            journal.held.insert(
                                (*key).to_owned(),
                                Held {
                                    lg,
                                    ours: value.clone(),
                                },
                            );
                            status.held.push((*key).to_owned());
                            value
                        }
                        None => continue,
                    }
                }
                None => match journal.held.get(*key) {
                    // Still ours: LG's goes back. Otherwise LG already put its own back.
                    Some(h) if same(&current, &h.ours) => {
                        giving_back.push((key, *slot));
                        h.lg.clone()
                    }
                    Some(_) => {
                        journal.held.remove(*key);
                        continue;
                    }
                    None => continue,
                },
            };
            if same(&target, &current) {
                continue;
            }
            match slot {
                Slot::Mapping(name) => {
                    if let Some((i, _)) = mapping_entry(&mapping, name) {
                        mapping[i] = json!({ *name: target });
                    }
                }
                Slot::KeyAction(name) => {
                    configs_out.insert((*name).into(), target);
                }
                Slot::Custom(name) => {
                    settings_out.insert((*name).into(), target);
                }
            }
        }

        // LG's values are on flash before anything of theirs is replaced.
        if journal.held.is_empty() {
            let _ = system::remove(system, JOURNAL);
        } else if let Err(e) = write_private(system, JOURNAL, &journal) {
            status.error = Some(e);
            let _ = system::write_json(system, STATUS, &status);
            return (false, true);
        }

        let mut wrote = false;
        let mut errors = vec![];
        let held_mapping = BUTTONS
            .iter()
            .any(|(key, slot)| matches!(slot, Slot::Mapping(_)) && journal.held.contains_key(*key));
        // After a wake LG's key library can keep acting on an old list while the setting reads
        // right; a different list first makes it read again.
        let nudged = woke && held_mapping;
        if nudged {
            let mut nudge = mapping.clone();
            for item in &mut nudge {
                // Read back, an item can hold its row's `_id` beside the entry.
                if let Some(entry) = item
                    .as_object_mut()
                    .and_then(|o| o.values_mut().find(|v| v.is_object()))
                    && entry.get("isActive") == Some(&Value::Bool(true))
                {
                    let flipped = if entry["launch_param"].is_null() {
                        json!("")
                    } else {
                        Value::Null
                    };
                    entry["launch_param"] = flipped;
                }
            }
            if let Err(e) = set_other(system, json!({"mapping_info": nudge})) {
                errors.push(e);
            }
        }
        if mapping != mapping_before || nudged {
            settings_out.insert("mapping_info".into(), Value::Array(mapping));
        }
        let mut settings_ok = true;
        if !settings_out.is_empty() {
            wrote = true;
            if let Err(e) = set_other(system, Value::Object(settings_out)) {
                settings_ok = false;
                errors.push(e);
            }
        }
        let mut configs_ok = true;
        if !configs_out.is_empty() {
            wrote = true;
            if let Err(e) = system::luna(
                system,
                "com.webos.service.config",
                "setConfigs",
                &json!({ "configs": configs_out }),
            )
            .and_then(crate::accepted)
            {
                configs_ok = false;
                errors.push(e);
            }
        }
        // A refused write keeps LG's value in the journal, to be given back at the next check.
        let mut given_back = false;
        for (key, slot) in giving_back {
            let ok = match slot {
                Slot::KeyAction(_) => configs_ok,
                Slot::Mapping(_) | Slot::Custom(_) => settings_ok,
            };
            if ok {
                journal.held.remove(key);
                given_back = true;
            } else {
                status.held.push(key.to_owned());
            }
        }
        if given_back {
            let saved = if journal.held.is_empty() {
                system::remove(system, JOURNAL)
            } else {
                write_private(system, JOURNAL, &journal)
            };
            if let Err(e) = saved {
                errors.push(e);
            }
        }
        if !errors.is_empty() {
            status.error = Some(errors.join("; "));
        }
        let failed = !errors.is_empty();
        if journal.held.is_empty() && wanted.is_empty() && !failed {
            let _ = system::remove(system, STATUS);
        } else {
            let _ = system::write_json(system, STATUS, &status);
        }
        (wrote, failed)
    }
}

fn set_other(system: &impl System, settings: Value) -> crate::Result<Value> {
    system::luna(
        system,
        "com.webos.settingsservice",
        "setSystemSettings",
        &json!({"category": "other", "settings": settings}),
    )
    .and_then(crate::accepted)
}

/// LG's values are nobody else's business: root's alone.
fn write_private(system: &impl System, path: &str, value: &impl Serialize) -> crate::Result<()> {
    let mut bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    system::write(system, path, &bytes, 0o600)
}

/// The TV's own apps, for choosing what a button opens: `[{id, title}]` by title, without
/// hidden and system ones.
pub fn apps(system: &impl System) -> Vec<Value> {
    let Ok(reply) = system::luna(
        system,
        "com.webos.applicationManager",
        "listApps",
        &json!({}),
    ) else {
        return vec![];
    };
    let mut apps: Vec<(String, String)> = reply["apps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let id = a["id"].as_str()?;
            // The same apps as the launcher's Apps page: visible ones, and LG's own only when
            // LG shows them. Inputs and Live TV are among the fixed choices.
            let visible = a["visible"] == true || a["visible"] == "true";
            let hidden = a["visible"] == false || a["visible"] == "false";
            let lg = ["com.webos.", "com.palm.", "com.lge."]
                .iter()
                .any(|p| id.starts_with(p));
            if hidden || (lg && !visible) || id.starts_with("com.webos.app.hdmi") {
                return None;
            }
            let title = splendid_protocol::metrics::clean(a["title"].as_str().unwrap_or(id), 60)?;
            crate::valid_app_id(id).then(|| (id.to_owned(), title))
        })
        .filter(|(id, _)| id != crate::APP && id != crate::home::HOME)
        .collect();
    apps.sort_by_key(|a| a.1.to_lowercase());
    apps.dedup_by(|a, b| a.0 == b.0);
    apps.truncate(400);
    apps.into_iter()
        .map(|(id, title)| json!({"id": id, "title": title}))
        .collect()
}
