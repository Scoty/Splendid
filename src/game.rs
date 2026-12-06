//! Settings › System › Game. While Splendid's Settings are open, Splendid is what is on screen,
//! so what an HDMI game input sends and LG's Game Optimizer for it (which act on the input in
//! front) are on the server page only, where they can be changed while the game plays. Here:
//! Game Optimizer for Moonlight, which the root helper carries out (helper/src/game.rs, status
//! in `game.json` in the run directory), and where to find the rest.
use crate::state::{Effect, State};
use serde::Deserialize;
use splendid_protocol::settings::{self, Setting};
use std::path::Path;
use std::time::{Duration, Instant};

pub const MOONLIGHT: &str = "com.limelight.webos";

/// The page's rows: Moonlight, then where LG's Game Optimizer is.
pub const ROWS: usize = 2;

/// What the helper last did (helper/src/game.rs `Status`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct HelperStatus {
    pub on: bool,
    pub was: Option<String>,
    pub error: Option<String>,
}

impl HelperStatus {
    pub fn read(run: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(run.join("game.json")).ok()?).ok()
    }
}

pub fn moonlight() -> &'static Setting {
    settings::find("game.moonlight").expect("game.moonlight is in the schema")
}

pub fn activate(state: &mut State, row: usize) -> Vec<Effect> {
    match row {
        0 => crate::shared_settings::activate(state, moonlight()),
        _ => vec![],
    }
}

/// Under the Moonlight row: how it went, or the schema's note.
pub fn moonlight_note(state: &State) -> String {
    let installed = state.inventory.apps.iter().any(|a| a.id == MOONLIGHT);
    let status = state
        .game_status
        .as_ref()
        .filter(|_| state.preferences.game.moonlight);
    match status {
        Some(HelperStatus {
            error: Some(error), ..
        }) => format!("Couldn't: {error}"),
        Some(HelperStatus {
            on: true,
            was: Some(was),
            ..
        }) => {
            let mode = settings::find("tv.picture_mode")
                .map(|s| s.label(&serde_json::Value::from(was.as_str())))
                .unwrap_or_else(|| was.clone());
            format!("In Game Optimizer now; {mode} comes back after")
        }
        Some(HelperStatus { on: true, .. }) => "In a game mode now".into(),
        _ if !installed => "Moonlight isn't installed on this TV".into(),
        _ => moonlight().description.unwrap_or_default().into(),
    }
}

/// The line under the page title.
pub fn summary(state: &State) -> String {
    if state.root.is_none() {
        return "Needs root (Homebrew Channel)".into();
    }
    if state.preferences.game.moonlight {
        "Moonlight plays in Game Optimizer".into()
    } else {
        "Moonlight, and where LG's Game Optimizer is".into()
    }
}

/// The System row's value.
pub fn row_value(state: &State) -> String {
    if state.preferences.game.moonlight {
        "Moonlight: game mode".into()
    } else {
        "As LG has it".into()
    }
}

/// While the page is open, the helper's findings every 2 s. Closed, nothing is read.
pub fn tick(state: &mut State, run: Option<&Path>, at: &mut Option<Instant>) {
    let open = state.page == crate::state::Page::Settings
        && state.settings_level == crate::state::SettingsLevel::Game;
    if !open {
        *at = None;
        return;
    }
    if at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        return;
    }
    *at = Some(Instant::now());
    let status = run.and_then(HelperStatus::read);
    if status != state.game_status {
        state.game_status = status;
        state.dirty = true;
    }
}
