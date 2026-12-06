//! Settings › System › Remote buttons: what the Magic Remote's app buttons, Guide, Home Hub and
//! ? open. The choices are preferences (`remote_keys`, in the shared settings schema); the root
//! helper writes them into LG's own settings and keeps them there (helper/src/remote_keys.rs),
//! and publishes how it went in `remote-keys.json` in the run directory.
use crate::state::State;
use serde::Deserialize;
use splendid_protocol::settings::{self, Kind, Page, Setting};
use std::path::Path;
use std::time::{Duration, Instant};

/// What the helper last found (helper/src/remote_keys.rs `Status`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct HelperStatus {
    /// `native`: changed in LG's settings; `filter`: an older TV, left alone; `none`.
    pub mechanism: String,
    /// Buttons this TV has, by preference key (`netflix`, `guide` …).
    pub buttons: Vec<String>,
    pub held: Vec<String>,
    pub error: Option<String>,
}

impl HelperStatus {
    /// The status file in the run directory; `None` until the helper has had something to do.
    pub fn read(run: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(run.join("remote-keys.json")).ok()?;
        serde_json::from_str(&text).ok()
    }
}

/// While the page or a button's list is open, the helper's findings every 2 s (a small file on
/// the run directory's tmpfs). Closed, nothing is read.
pub fn tick(state: &mut State, run: Option<&Path>, at: &mut Option<Instant>) {
    let open = state.page == crate::state::Page::Settings
        && matches!(
            state.settings_level,
            crate::state::SettingsLevel::RemoteButtons | crate::state::SettingsLevel::RemotePick(_)
        );
    if !open {
        *at = None;
        return;
    }
    if at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        return;
    }
    *at = Some(Instant::now());
    let status = run.and_then(HelperStatus::read);
    if status != state.remote_status {
        state.remote_status = status;
        state.dirty = true;
    }
}

/// The page's rows, in the schema's order.
pub fn rows() -> Vec<&'static Setting> {
    settings::on_page(Page::RemoteButtons).collect()
}

/// The preference key of a row (`remote.netflix` → `netflix`).
fn key(setting: &Setting) -> &str {
    setting.id.trim_start_matches("remote.")
}

/// What a row can be set to: its fixed choices, then the TV's apps by name.
pub fn choices(state: &State, setting: &Setting) -> Vec<(String, String)> {
    let Kind::App { options } = setting.kind else {
        return vec![];
    };
    let mut out: Vec<(String, String)> = options
        .iter()
        .map(|o| {
            (
                o.value.to_value().as_str().unwrap_or("").to_owned(),
                o.label.to_owned(),
            )
        })
        .collect();
    // The same apps as the server page's list (helper/src/remote_keys.rs `apps`): by name,
    // without Splendid itself (a choice above) and the inputs (choices too).
    let mut apps: Vec<(String, String)> = state
        .inventory
        .apps
        .iter()
        .filter(|app| {
            app.id != crate::platform::APP_ID
                && !app.id.starts_with("com.webos.app.hdmi")
                && settings::valid_app_id(&app.id)
                && !out.iter().any(|(id, _)| *id == app.id)
        })
        .map(|app| (app.id.clone(), app.title.clone()))
        .collect();
    apps.sort_by_key(|(_, title)| title.to_lowercase());
    apps.dedup_by(|a, b| a.0 == b.0);
    out.extend(apps);
    out
}

/// A row's value as shown: the choice's label, the app's name, or its id.
pub fn label(state: &State, setting: &Setting) -> String {
    let value = crate::shared_settings::value(state, setting);
    let id = value.as_str().unwrap_or("lg");
    choices(state, setting)
        .into_iter()
        .find(|(v, _)| v == id)
        .map(|(_, l)| l)
        .unwrap_or_else(|| id.to_owned())
}

/// Under a row: the schema's note, or that this TV has no such button.
pub fn note(state: &State, setting: &Setting) -> Option<String> {
    if let Some(status) = &state.remote_status
        && status.mechanism == "native"
        && !status.buttons.iter().any(|b| b == key(setting))
    {
        return Some("Not on this TV's remote settings".into());
    }
    setting.description.map(str::to_owned)
}

/// The line under the page title.
pub fn summary(state: &State) -> &'static str {
    if state.root.is_none() {
        return "Needs root (Homebrew Channel)";
    }
    match &state.remote_status {
        Some(s) if s.mechanism == "filter" => {
            "Needs webOS 11: this TV's buttons work the older way"
        }
        Some(s) if s.mechanism == "none" => "This TV doesn't say how its buttons work",
        Some(s) if s.error.is_some() => "The last change didn't reach the TV",
        _ => "Changes reach the remote within seconds",
    }
}

/// The System row's value: how many buttons are changed.
pub fn row_value(state: &State) -> String {
    let changed = rows()
        .into_iter()
        .filter(|s| crate::shared_settings::value(state, s) != "lg")
        .count();
    match changed {
        0 => "As LG has them".into(),
        1 => "1 changed".into(),
        n => format!("{n} changed"),
    }
}
