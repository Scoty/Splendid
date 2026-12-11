//! Settings › System › Screen time: a daily limit, a bedtime and limits for up to three apps.
//! They are preferences (`screen_time`, in the shared settings schema); the root helper keeps
//! them (helper/src/screen_time.rs), counted from Record watch time, and publishes today's time
//! in `screen-time.json` in the run directory.
use crate::state::{Effect, State};
use serde::Deserialize;
use splendid_protocol::settings::{self, Kind, Page, Setting};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

/// Today's time as the helper counts it (helper/src/screen_time.rs `Status`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct HelperStatus {
    /// Seconds on screen today.
    pub watched: Option<u64>,
    /// Seconds left before the daily limit or bedtime.
    pub left: Option<u64>,
    /// Each limited app's seconds today.
    pub apps: BTreeMap<String, u64>,
    /// A limit reached now.
    pub due: Option<String>,
    /// Why the limits don't apply now.
    pub paused: Option<String>,
}

impl HelperStatus {
    pub fn read(run: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(run.join("screen-time.json")).ok()?).ok()
    }
}

/// While the page or one of its lists is open, the helper's count every 2 s (a small file on the
/// run directory's tmpfs). Closed, nothing is read.
pub fn tick(state: &mut State, run: Option<&Path>, at: &mut Option<Instant>) {
    let open = state.page == crate::state::Page::Settings
        && match state.settings_level {
            crate::state::SettingsLevel::ScreenTime => true,
            crate::state::SettingsLevel::Pick(id) => id.starts_with("screen_time."),
            _ => false,
        };
    if !open {
        *at = None;
        return;
    }
    if at.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
        return;
    }
    *at = Some(Instant::now());
    let status = run.and_then(HelperStatus::read);
    if status != state.screen_time_status {
        state.screen_time_status = status;
        state.dirty = true;
    }
}

/// The page's rows, in the schema's order: "Bedtime ends" only with a bedtime, an app's time
/// only with an app chosen, what happens at an app's limit only with one. Record watch time,
/// which the limits are counted with, is the last.
pub fn rows(state: &State) -> Vec<&'static Setting> {
    let limits = &state.preferences.screen_time;
    let apps = [&limits.app_1, &limits.app_2, &limits.app_3];
    let chosen = |app: &String| app != "nothing";
    settings::on_page(Page::ScreenTime)
        .filter(|s| match s.id {
            "screen_time.wake" => !limits.bedtime.is_empty(),
            "screen_time.app_1_minutes" => chosen(apps[0]),
            "screen_time.app_2_minutes" => chosen(apps[1]),
            "screen_time.app_3_minutes" => chosen(apps[2]),
            "screen_time.app_action" => apps.into_iter().any(chosen),
            _ => true,
        })
        .collect()
}

/// OK on a row: the switch turns over (bringing Record watch time with it), a list opens.
pub fn activate(state: &mut State, row: usize) -> Vec<Effect> {
    let Some(setting) = rows(state).get(row).copied() else {
        return vec![];
    };
    if !matches!(setting.kind, Kind::Toggle) {
        state.open_pick(setting);
        return vec![];
    }
    let mut effects = crate::shared_settings::activate(state, setting);
    // The limits are counted with Record watch time: on with them, as on the server page
    // (`settings::implied`).
    let on = crate::shared_settings::value(state, setting);
    if let Some((id, value)) = settings::implied(setting.id, &on)
        && let Some(implied) = settings::find(id)
        && crate::shared_settings::value(state, implied) != value
    {
        match crate::shared_settings::set(state, implied, &value) {
            Ok(more) => {
                for effect in more {
                    if !effects.contains(&effect) {
                        effects.push(effect);
                    }
                }
                state.notify(format!(
                    "{} is on too: the limits are counted with it",
                    implied.name
                ));
            }
            Err(error) => state.notify(error),
        }
    }
    effects
}

/// "1 h 05 min", "40 min" (as the helper writes them).
pub fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// The helper's count, while the limits are on.
fn status(state: &State) -> Option<&HelperStatus> {
    state
        .screen_time_status
        .as_ref()
        .filter(|_| state.preferences.screen_time.on)
}

/// Under a row: today's time under the switch and an app's row, else the schema's note.
pub fn note(state: &State, setting: &Setting) -> Option<String> {
    let status = status(state);
    match setting.id {
        "screen_time.on" => {
            if let Some(paused) = status.and_then(|s| s.paused.clone()) {
                return Some(paused);
            }
            let today = status.and_then(|s| s.watched).map(|w| {
                let mut text = format!("Today: {}", duration(w));
                if let Some(left) = status.and_then(|s| s.left) {
                    text.push_str(&format!(" · {} left", duration(left)));
                }
                text
            });
            today.or_else(|| setting.description.map(str::to_owned))
        }
        "screen_time.app_1" | "screen_time.app_2" | "screen_time.app_3" => {
            let app = crate::shared_settings::value(state, setting);
            let seconds = status.and_then(|s| s.apps.get(app.as_str()?).copied())?;
            Some(format!("Today: {}", duration(seconds)))
        }
        _ => setting.description.map(str::to_owned),
    }
}

/// The line under the page title.
pub fn summary(state: &State) -> String {
    if state.root.is_none() {
        return "Needs root (Homebrew Channel)".into();
    }
    if !state.preferences.screen_time.on {
        return "A daily limit, a bedtime and limits for apps".into();
    }
    match status(state) {
        Some(HelperStatus { due: Some(due), .. }) => due.clone(),
        Some(HelperStatus {
            paused: Some(paused),
            ..
        }) => paused.clone(),
        Some(HelperStatus {
            left: Some(left), ..
        }) => format!("{} left today", duration(*left)),
        _ => "The limits are on".into(),
    }
}

/// The System row's value: the limits in short ("2 h, bed 21:30, 1 app"), or how many when
/// that is too long for the row.
pub fn row_value(state: &State) -> String {
    let limits = &state.preferences.screen_time;
    if !limits.on {
        return "Off".into();
    }
    let mut parts = vec![];
    let mut count = 0;
    if limits.daily > 0 {
        let (h, m) = (limits.daily / 60, limits.daily % 60);
        parts.push(match (h, m) {
            (0, m) => format!("{m} min"),
            (h, 0) => format!("{h} h"),
            (h, m) => format!("{h} h {m:02}"),
        });
        count += 1;
    }
    if !limits.bedtime.is_empty() {
        parts.push(format!("bed {}", limits.bedtime));
        count += 1;
    }
    let apps = [&limits.app_1, &limits.app_2, &limits.app_3]
        .into_iter()
        .filter(|a| *a != "nothing")
        .count();
    count += apps;
    match apps {
        0 => {}
        1 => parts.push("1 app".into()),
        n => parts.push(format!("{n} apps")),
    }
    let text = parts.join(", ");
    match count {
        0 => "On, no limits set".into(),
        _ if text.chars().count() <= ROW_VALUE_CHARS => text,
        n => format!("{n} limits"),
    }
}

/// What fits in the System row's value.
const ROW_VALUE_CHARS: usize = 21;
