//! Game Optimizer for Moonlight (Settings › System › Game): while Moonlight is in front, the
//! picture mode is LG's Game Optimizer, for the input lag a game stream needs; the mode it had
//! comes back afterwards. LG switches to it by itself only for an HDMI source asking for low
//! latency (ALLM), never for an app.
//!
//! LG keeps one picture mode for all apps (each input has its own), and a write without a
//! dimension lands on what is in front. So the mode Moonlight replaced is journalled
//! (`/var/lib/splendid/game.json`), and it is put back only while an app is in front (never an
//! HDMI input or live TV, whose own mode it would change), and only if the mode is still the one
//! Splendid set: a mode chosen meanwhile in LG's menu stays.
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const MOONLIGHT: &str = "com.limelight.webos";
pub const JOURNAL: &str = "/var/lib/splendid/game.json";
/// What the launcher and the agent read.
pub const STATUS: &str = "/var/run/splendid/game.json";
const SETTINGS: &str = "com.webos.settingsservice";

/// The picture mode Moonlight replaced, and the one Splendid set.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Journal {
    pub was: String,
    pub set: String,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    /// Game Optimizer is on for Moonlight now.
    pub on: bool,
    /// The mode that comes back after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The launcher's choice; off in safe mode.
pub fn wanted(system: &impl System) -> bool {
    crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .is_some_and(|p| p["game"]["moonlight"] == true)
        && crate::safety::safe_mode(system).is_none()
}

fn journal(system: &impl System) -> Option<Journal> {
    serde_json::from_value(system::json(system, JOURNAL).ok()?).ok()
}

pub fn read_status(system: &impl System) -> Option<Status> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// What the server page says above the Game page.
pub fn page_note(system: &impl System) -> Option<String> {
    let status = read_status(system)?;
    match (status.error, status.on) {
        (Some(e), _) => Some(format!("Moonlight: {e}")),
        (None, true) => Some("Moonlight is playing in Game Optimizer".into()),
        _ => None,
    }
}

/// An input (HDMI, live TV, other sources): it has its own picture mode.
pub fn is_input(app: &str) -> bool {
    [
        "com.webos.app.hdmi",
        "com.webos.app.livetv",
        "com.webos.app.externalinput",
        "com.webos.app.inputcommon",
        "com.webos.app.tvinput",
    ]
    .iter()
    .any(|p| app.starts_with(p))
}

fn is_game(mode: &str) -> bool {
    mode.to_ascii_lowercase().contains("game")
}

/// Game Optimizer's name for the kind of picture a mode is for (SDR, HDR, Dolby Vision).
pub fn game_mode(current: &str) -> &'static str {
    let lower = current.to_ascii_lowercase();
    if lower.starts_with("dolby") {
        "dolbyHdrGame"
    } else if lower.starts_with("hdr") {
        "hdrGame"
    } else {
        "game"
    }
}

fn mode(system: &impl System) -> crate::Result<String> {
    let reply = system::luna(
        system,
        SETTINGS,
        "getSystemSettings",
        &json!({"category": "picture", "keys": ["pictureMode"]}),
    )?;
    reply["settings"]["pictureMode"]
        .as_str()
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "the TV did not say its picture mode".into())
}

fn set_mode(system: &impl System, mode: &str) -> crate::Result<()> {
    system::luna(
        system,
        SETTINGS,
        "setSystemSettings",
        &json!({"category": "picture", "settings": {"pictureMode": mode}}),
    )
    .and_then(crate::accepted)
    .map(|_| ())
}

/// The picture modes LG offers for what is in front, when it lists them.
fn offered(system: &impl System) -> Option<Vec<String>> {
    let reply = system::luna(
        system,
        SETTINGS,
        "getSystemSettingDesc",
        &json!({"category": "picture", "keys": ["pictureMode"]}),
    )
    .ok()?;
    let desc = reply["results"]
        .get(0)
        .filter(|d| d["key"] == "pictureMode")?;
    let values = &desc["values"];
    let list: Vec<String> = match values["arrayExt"].as_array() {
        Some(ext) => ext
            .iter()
            .filter(|v| v["visible"] != false && v["active"] != false)
            .filter_map(|v| v["value"].as_str().map(str::to_owned))
            .collect(),
        None => values["array"]
            .as_array()?
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
    };
    (!list.is_empty()).then_some(list)
}

#[derive(Default)]
pub struct Keeper {
    /// Moonlight's start was refused this time in front: not asked again until it leaves.
    refused: bool,
}

impl Keeper {
    /// Whether [`Keeper::step`] needs the app in front (on, or a mode to put back).
    pub fn needs_front(&self, system: &impl System) -> bool {
        wanted(system) || system::exists(system, JOURNAL) || system::exists(system, STATUS)
    }

    /// Called every few seconds by the supervisor, with the app in front.
    pub fn step(&mut self, system: &impl System, front: Option<&str>) {
        let Some(front) = front.filter(|f| !f.is_empty()) else {
            return;
        };
        let wanted = wanted(system);
        let moonlight = front == MOONLIGHT;
        if !moonlight {
            self.refused = false;
        }
        if let Some(journal) = journal(system) {
            if (!moonlight || !wanted) && !is_input(front) {
                give_back(system, &journal);
                let _ = system::remove(system, STATUS);
            }
            return;
        }
        if !moonlight {
            if system::exists(system, STATUS) {
                let _ = system::remove(system, STATUS);
            }
            return;
        }
        if !wanted || self.refused {
            return;
        }
        match start(system) {
            Ok(status) => {
                let _ = system::write_json(system, STATUS, &status);
            }
            Err(e) => {
                self.refused = true;
                crate::safety::log(system, &format!("game: Moonlight: {e}"));
                let _ = system::write_json(
                    system,
                    STATUS,
                    &Status {
                        error: Some(e),
                        ..Status::default()
                    },
                );
            }
        }
    }

    /// Off, or Splendid removed: the old mode back now, unless an input is in front (its own
    /// mode would change); then the journal goes and the apps keep Game Optimizer.
    pub fn give_back(&mut self, system: &impl System, front: Option<&str>) {
        if let Some(journal) = journal(system) {
            if front.is_some_and(|f| !is_input(f)) {
                give_back(system, &journal);
            } else {
                crate::safety::log(
                    system,
                    &format!(
                        "game: {} left for apps (an input was in front)",
                        journal.set
                    ),
                );
                let _ = system::remove(system, JOURNAL);
            }
        }
        let _ = system::remove(system, STATUS);
    }
}

/// Game Optimizer for Moonlight, the old mode journalled first.
fn start(system: &impl System) -> crate::Result<Status> {
    let was = mode(system)?;
    if is_game(&was) {
        // Already a game mode (LG's own choice, or the person's): nothing to put back.
        return Ok(Status {
            on: true,
            ..Status::default()
        });
    }
    let target = game_mode(&was);
    if offered(system).is_some_and(|list| !list.iter().any(|m| m == target)) {
        return Err("this TV has no Game Optimizer for apps".into());
    }
    system::mkdir(system, crate::STATE)?;
    let journal = Journal {
        was: was.clone(),
        set: target.into(),
    };
    system::write_json(system, JOURNAL, &journal)?;
    if let Err(e) = set_mode(system, target).and_then(|()| {
        let now = mode(system)?;
        if now == target {
            Ok(())
        } else {
            Err(format!("the TV kept {now}"))
        }
    }) {
        let _ = system::remove(system, JOURNAL);
        return Err(e);
    }
    crate::safety::log(system, &format!("game: Moonlight in {target}, {was} after"));
    Ok(Status {
        on: true,
        was: Some(was),
        error: None,
    })
}

/// Puts the journalled mode back if the mode is still Splendid's, then forgets it.
fn give_back(system: &impl System, journal: &Journal) {
    match mode(system) {
        Ok(now) if now == journal.set => match set_mode(system, &journal.was) {
            Ok(()) => crate::safety::log(system, &format!("game: {} back", journal.was)),
            Err(e) => {
                // Tried again at the next step.
                crate::safety::log(system, &format!("game: {} not back: {e}", journal.was));
                return;
            }
        },
        Ok(now) => crate::safety::log(system, &format!("game: {now} chosen meanwhile, kept")),
        // The TV did not answer: tried again at the next step.
        Err(_) => return,
    }
    let _ = system::remove(system, JOURNAL);
}
