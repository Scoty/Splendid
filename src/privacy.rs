//! Settings › System › Privacy: what LG collects (viewing information, ad tracking, usage
//! reports, log uploads), each as LG has it or kept off. The choices are preferences in the
//! shared settings schema; the root helper keeps them off (helper/src/privacy.rs) and says how
//! it went in `privacy.json` in the run directory. The ad blocker is the helper's too
//! (helper/src/adblock.rs, `adblock.json`). "On now" is read from the TV each time the page
//! opens (`settings::tv`, as root). Unwanted apps are the helper's too (helper/src/unwanted.rs):
//! "Block unwanted apps" is a preference, "Found on this TV" opens the setup's check alone
//! (`src/unwanted.rs`). LG's own switches for its promotions and Smart Tips are here too, with
//! the ad blocker: they are the TV's settings, read and changed like the TV controls.
use crate::state::{Effect, State};
use serde::Deserialize;
use splendid_protocol::settings::{self, Kind as SettingKind, Page, Setting, privacy::Kind};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// The page's rows: the four kinds, the ad blocker with LG's own switches for its ads and
/// tips, "On now", then Block unwanted apps and Found on this TV.
pub const ROWS: usize = 10;
/// "Found on this TV".
pub const UNWANTED: &str = "privacy.unwanted";

/// What the helper last did (helper/src/privacy.rs `Status`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct HelperStatus {
    pub held: Vec<String>,
    pub notes: BTreeMap<String, String>,
    /// The ad blocker's own status (`adblock.json`).
    #[serde(skip)]
    pub blocker: Option<BlockerStatus>,
}

/// helper/src/adblock.rs `Status`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BlockerStatus {
    pub on: bool,
    pub names: usize,
    pub error: Option<String>,
}

impl HelperStatus {
    /// Both files; `None` when the helper has written neither.
    pub fn read(run: &Path) -> Option<Self> {
        let file = |name: &str| std::fs::read_to_string(run.join(name)).ok();
        let blocker = file("adblock.json").and_then(|t| serde_json::from_str(&t).ok());
        let mut status: Self = match file("privacy.json") {
            Some(text) => serde_json::from_str(&text).ok()?,
            None if blocker.is_some() => Self::default(),
            None => return None,
        };
        status.blocker = blocker;
        Some(status)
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
    if setting.id == UNWANTED {
        if state.safety.is_none() && state.unwanted.is_none() {
            return vec![];
        }
        return state.open_setup_step(
            crate::setup::Step::Unwanted,
            crate::state::Target::PrivacyRow(row),
        );
    }
    if matches!(setting.kind, SettingKind::Info) {
        return vec![Effect::Tv(None)];
    }
    // LG's own switches for its ads and tips are the TV's to change.
    if setting.tv_control() {
        return state.tv_setting_activate(setting, &crate::state::Target::PrivacyRow(row));
    }
    crate::shared_settings::activate(state, setting)
}

/// A row's value as shown.
pub fn value(state: &State, setting: &Setting) -> String {
    if setting.id == UNWANTED {
        if state.safety.is_none() && state.unwanted.is_none() {
            return "Needs Splendid's root helper".into();
        }
        return crate::unwanted::found_value(state);
    }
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
    if setting.id == UNWANTED
        && let Some(note) = crate::unwanted::found_note(state)
    {
        return Some(note);
    }
    if setting.id == "privacy.blocker"
        && state.preferences.privacy.blocker
        && let Some(blocker) = state
            .privacy_status
            .as_ref()
            .and_then(|s| s.blocker.as_ref())
    {
        return Some(match (&blocker.error, blocker.on) {
            (Some(error), _) => format!("Couldn't block: {error}"),
            (None, true) => format!(
                "Blocking {} names · apps already open may take a minute",
                blocker.names
            ),
            (None, false) => "Starting…".into(),
        });
    }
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
    let blocker = if state.preferences.privacy.blocker {
        " · ad blocker on"
    } else {
        ""
    };
    match kept_off(state) {
        0 if blocker.is_empty() => "Choose what to keep off; LG's menus turn it on again".into(),
        0 => "Ad blocker on".into(),
        n => format!("{n} kept off, checked after each switch-on{blocker}"),
    }
}

/// The System row's value.
pub fn row_value(state: &State) -> String {
    match (kept_off(state), state.preferences.privacy.blocker) {
        (0, false) => "As LG has it".into(),
        (0, true) => "Ad blocker on".into(),
        (n, false) => format!("{n} kept off"),
        (n, true) => format!("{n} kept off · ad blocker"),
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
