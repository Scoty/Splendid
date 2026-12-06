//! Privacy (Settings › System › Privacy): what LG collects, kept off as root for each kind the
//! person set to "Kept off": Live Plus and the screen-recognition consents, ad tracking, usage
//! reports, and LG's log uploads. Which settings and flags, and the agreement rules, are in
//! `splendid_protocol::settings::privacy` (GlassHouse's research, re-implemented).
//!
//! LG switches some of these on again by itself: its log daemon at each start, and the consent
//! flags whose agreements stay accepted. So each kind kept off is read again a minute and five
//! minutes after a wake, then hourly, and written only when a read finds it on. Setting a kind
//! back to "LG's setting" stops that and changes nothing: turning one on is for LG's menus,
//! where its agreement is shown. With nothing kept off this reads and writes nothing.
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use splendid_protocol::settings::privacy::{self as rules, Kind};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What the launcher and the agent read: what is kept off, and how the last check went.
pub const STATUS: &str = "/var/run/splendid/privacy.json";

const AFTER_WAKE_MS: [u64; 2] = [60_000, 300_000];
const PERIODIC_MS: u64 = 60 * 60_000;
const WRITES_PER_MINUTE: usize = 6;
const SETTINGS: &str = "com.webos.settingsservice";

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    /// Kinds kept off, by their preference key.
    pub held: Vec<String>,
    /// By preference key: what the last check found or did, when worth saying.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notes: BTreeMap<String, String>,
}

/// The kinds set to "Kept off" in the launcher's preferences.
pub fn wanted(system: &impl System) -> BTreeSet<Kind> {
    let prefs = crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .unwrap_or_default();
    Kind::ALL
        .into_iter()
        .filter(|k| prefs["privacy"][k.key()].as_str() == Some("off"))
        .collect()
}

pub fn read_status(system: &impl System) -> Option<Status> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// What the server page says above the Privacy page: the notes of the last check.
pub fn page_note(system: &impl System) -> Option<String> {
    let status = read_status(system)?;
    let lines: Vec<String> = Kind::ALL
        .into_iter()
        .filter_map(|k| Some(format!("{}: {}", k.name(), status.notes.get(k.key())?)))
        .collect();
    (!lines.is_empty()).then(|| lines.join(" · "))
}

#[derive(Default)]
pub struct Keeper {
    applied: Option<BTreeSet<Kind>>,
    /// Uptimes (ms) of the checks due after a wake.
    checks: VecDeque<u64>,
    next_periodic: u64,
    writes: VecDeque<u64>,
}

fn get(system: &impl System, payload: Value) -> Option<Map<String, Value>> {
    // A key the TV lacks makes the answer `returnValue: false` with the keys it has.
    system::luna(system, SETTINGS, "getSystemSettings", &payload)
        .ok()?
        .get("settings")?
        .as_object()
        .cloned()
}

fn set(system: &impl System, payload: Value) -> crate::Result<()> {
    system::luna(system, SETTINGS, "setSystemSettings", &payload)
        .and_then(crate::accepted)
        .map(|_| ())
}

impl Keeper {
    /// The TV just woke (or the helper started).
    pub fn woke(&mut self, now: u64) {
        self.checks = AFTER_WAKE_MS.iter().map(|d| now + d).collect();
    }

    /// Called every few seconds by the supervisor.
    pub fn step(&mut self, system: &impl System, now: u64) {
        let wanted = wanted(system);
        if wanted.is_empty() {
            if self.applied.as_ref().is_none_or(|a| !a.is_empty()) {
                let _ = system::remove(system, STATUS);
            }
            self.applied = Some(wanted);
            return;
        }
        let mut due = self.applied.as_ref() != Some(&wanted) || now >= self.next_periodic;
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
        self.next_periodic = now + PERIODIC_MS;
        if apply(system, &wanted) {
            self.writes.push_back(now);
        }
        self.applied = Some(wanted);
    }

    /// Splendid removed: nothing is held any more. What was switched off stays off: LG's menus
    /// switch it on again.
    pub fn give_back(&mut self, system: &impl System) {
        let _ = system::remove(system, STATUS);
    }
}

/// Reads each kind kept off and switches off what is on. Returns whether anything was written.
fn apply(system: &impl System, wanted: &BTreeSet<Kind>) -> bool {
    let mut notes: BTreeMap<String, String> = BTreeMap::new();
    let mut wrote = false;

    // LG's switches, one read per category.
    let mut by_category: BTreeMap<&str, Vec<(Kind, &str, rules::Off)>> = BTreeMap::new();
    for kind in wanted {
        for (category, key, off) in kind.switches() {
            by_category
                .entry(category)
                .or_default()
                .push((*kind, key, *off));
        }
    }
    for (category, switches) in by_category {
        let keys: Vec<&str> = switches.iter().map(|(_, k, _)| *k).collect();
        let Some(found) = get(system, json!({"category": category, "keys": keys})) else {
            continue;
        };
        let mut out = Map::new();
        for (_, key, off) in &switches {
            if found.get(*key).is_some_and(|v| !off.is(v)) {
                out.insert((*key).to_owned(), off.value());
            }
        }
        if out.is_empty() {
            continue;
        }
        wrote = true;
        let names: Vec<String> = out.keys().cloned().collect();
        match set(system, json!({"category": category, "settings": out})) {
            Ok(()) => crate::safety::log(
                system,
                &format!("privacy: switched off {}", names.join(", ")),
            ),
            Err(e) => {
                for (kind, key, _) in &switches {
                    if names.iter().any(|n| n == key) {
                        notes.insert(kind.key().into(), format!("LG's {key} didn't change: {e}"));
                    }
                }
            }
        }
    }

    // The consent flags, with the agreements they need.
    let targets: Vec<&str> = wanted.iter().flat_map(|k| k.flags()).copied().collect();
    if !targets.is_empty() {
        wrote |= consents(system, wanted, &targets, &mut notes);
    }

    let status = Status {
        held: wanted.iter().map(|k| k.key().to_owned()).collect(),
        notes,
    };
    let _ = system::write_json(system, STATUS, &status);
    wrote
}

/// Switches the consent flags among `targets` that are on off. Returns whether it wrote.
fn consents(
    system: &impl System,
    wanted: &BTreeSet<Kind>,
    targets: &[&str],
    notes: &mut BTreeMap<String, String>,
) -> bool {
    let read_flags = || {
        get(system, json!({"keys": ["eulaStatus"]}))
            .and_then(|s| s.get("eulaStatus")?.as_object().cloned())
    };
    let Some(flags) = read_flags() else {
        return false;
    };
    let on: Vec<&str> = targets
        .iter()
        .copied()
        .filter(|t| flags.get(*t) == Some(&Value::Bool(true)))
        .collect();
    if on.is_empty() {
        return false;
    }
    let note_for = |notes: &mut BTreeMap<String, String>, flags: &[&str], text: &str| {
        for kind in wanted {
            if kind.flags().iter().any(|f| flags.contains(f)) {
                notes.insert(kind.key().into(), text.to_owned());
            }
        }
    };
    let needs = rules::mapping(&system::text(system, rules::MAPPING).unwrap_or_default());
    if needs.is_empty() {
        // Without LG's map a flag would come back at the next start, and the documents can't
        // be told apart: nothing is written.
        note_for(
            notes,
            &on,
            "This TV doesn't map its agreements: change them in LG's menus",
        );
        return false;
    }
    let Some(docs) = get(system, json!({"keys": ["eulaInfoNetwork"]}))
        .and_then(|s| s.get("eulaInfoNetwork").cloned())
    else {
        note_for(notes, &on, "LG's agreements couldn't be read");
        return false;
    };
    let Some(plan) = rules::plan_off(&on, &flags, &docs, &needs) else {
        return false;
    };
    let result = set(
        system,
        json!({"settings": {"eulaInfoNetwork": plan.docs, "eulaStatus": plan.flags}}),
    );
    if let Err(e) = result {
        note_for(notes, &on, &format!("LG refused the change: {e}"));
        return true;
    }
    // The answer alone doesn't prove it was stored.
    let still_on: Vec<&str> = read_flags()
        .map(|now| {
            plan.switched
                .iter()
                .map(String::as_str)
                .filter(|f| now.get(*f) != Some(&Value::Bool(false)))
                .collect()
        })
        .unwrap_or_else(|| plan.switched.iter().map(String::as_str).collect());
    crate::safety::log(
        system,
        &format!(
            "privacy: consents off {}; agreements withdrawn {}{}",
            plan.switched.join(", "),
            if plan.withdrawn.is_empty() {
                "none".to_owned()
            } else {
                plan.withdrawn.join(", ")
            },
            if still_on.is_empty() {
                String::new()
            } else {
                format!("; still on {}", still_on.join(", "))
            }
        ),
    );
    if !still_on.is_empty() {
        note_for(notes, &still_on, "The TV took the change but kept it on");
    } else if !plan.kept_docs.is_empty() {
        let kept: Vec<&str> = plan.kept_docs.iter().map(String::as_str).collect();
        note_for(
            notes,
            &kept,
            "Off; LG may turn it back on at a restart, Splendid turns it off again",
        );
    }
    true
}
