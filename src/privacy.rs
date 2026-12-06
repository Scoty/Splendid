//! Settings › System › Privacy: what LG collects (viewing information, ad tracking, usage
//! reports, log uploads), each as LG has it or kept off. The choices are preferences in the
//! shared settings schema; the root helper keeps them off (helper/src/privacy.rs) and says how
//! it went in `privacy.json` in the run directory. "On now" is read from the TV each time the
//! page opens (`settings::tv`, as root).
use crate::state::{Effect, State};
use serde::Deserialize;
use splendid_protocol::settings::{self, Kind as SettingKind, Page, Setting, privacy::Kind};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// The page's rows: the four kinds, then "On now".
pub const ROWS: usize = 5;

/// What the helper last did (helper/src/privacy.rs `Status`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct HelperStatus {
    pub held: Vec<String>,
    pub notes: BTreeMap<String, String>,
}

impl HelperStatus {
    pub fn read(run: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(run.join("privacy.json")).ok()?;
        serde_json::from_str(&text).ok()
    }
}

pub fn rows() -> Vec<&'static Setting> {
    settings::on_page(Page::Privacy).collect()
}

fn kind(setting: &Setting) -> Option<Kind> {
    Kind::from_key(setting.id.strip_prefix("privacy.")?)
}

/// OK on a row: the next choice, or "On now" read again.
pub fn activate(state: &mut State, row: usize) -> Vec<Effect> {
    let Some(setting) = rows().get(row).copied() else {
        return vec![];
    };
    if matches!(setting.kind, SettingKind::Info) {
        return vec![Effect::Tv(None)];
    }
    crate::shared_settings::activate(state, setting)
}

/// A row's value as shown.
pub fn value(state: &State, setting: &Setting) -> String {
    if matches!(setting.store, settings::Store::Special) {
        return match &state.tv {
            Some(tv) => tv.value(setting).unwrap_or_default(),
            None => "…".into(),
        };
    }
    crate::shared_settings::label(state, setting)
}

/// Under a row: what the helper last found for it, or the schema's note.
pub fn note(state: &State, setting: &Setting) -> Option<String> {
    if let Some(kind) = kind(setting)
        && crate::shared_settings::value(state, setting) == "off"
        && let Some(note) = state
            .privacy_status
            .as_ref()
            .and_then(|s| s.notes.get(kind.key()))
    {
        return Some(note.clone());
    }
    setting.description.map(str::to_owned)
}

fn kept_off(state: &State) -> usize {
    rows()
        .into_iter()
        .filter(|s| kind(s).is_some() && crate::shared_settings::value(state, s) == "off")
        .count()
}

/// The line under the page title.
pub fn summary(state: &State) -> String {
    if state.root.is_none() {
        return "Needs root (Homebrew Channel)".into();
    }
    match kept_off(state) {
        0 => "Choose what to keep off; LG's menus turn it on again".into(),
        n => format!("{n} kept off, checked again after each switch-on"),
    }
}

/// The System row's value.
pub fn row_value(state: &State) -> String {
    match kept_off(state) {
        0 => "As LG has it".into(),
        n => format!("{n} kept off"),
    }
}

/// While the page is open, the helper's findings every 2 s. Closed, nothing is read.
pub fn tick(state: &mut State, run: Option<&Path>, at: &mut Option<Instant>) {
    let open = state.page == crate::state::Page::Settings
        && state.settings_level == crate::state::SettingsLevel::Privacy;
    if !open {
        *at = None;
        return;
    }
    if at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        return;
    }
    *at = Some(Instant::now());
    let status = run.and_then(HelperStatus::read);
    if status != state.privacy_status {
        state.privacy_status = status;
        state.dirty = true;
    }
}
