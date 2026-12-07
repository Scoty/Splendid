//! Settings › System › Ambient light: PicCap (screen capture for Hyperion) and LG's Philips Hue
//! Sync app, from GlassHouse's feature catalogue (MIT, Rory Gallagher). The rows come from the
//! shared settings schema; reading and changing them is `settings::ambient`, which the root
//! agent uses for the server page too. They are read when the page opens, on a worker of their
//! own (starting Hue Sync can take ten seconds); nothing runs while the page is closed, and an
//! app that is not installed is never asked.
use crate::state::{Effect, State};
use splendid_protocol::settings::{self, Kind, Page, Setting};

/// The two apps' own rows; Hue Sync's settings follow while it answers.
const APPS: [&str; 2] = ["ambient.piccap", "ambient.huesync"];

/// The rows shown now.
pub fn rows(state: &State) -> Vec<&'static Setting> {
    let hue = state
        .ambient_light
        .as_ref()
        .is_some_and(|tv| !tv.get("ambient.huesync").is_null());
    settings::on_page(Page::Ambient)
        .filter(|s| hue || APPS.contains(&s.id))
        .collect()
}

/// OK on a row: the next value, or read again when the row has none (not installed, no root,
/// information).
pub fn activate(state: &mut State, row: usize) -> Vec<Effect> {
    let Some(setting) = rows(state).get(row).copied() else {
        return vec![];
    };
    if state.ambient_light_busy.is_some() {
        state.notify("One moment: the last change is still on its way");
        return vec![];
    }
    let Some(tv) = state.ambient_light.clone() else {
        return vec![Effect::Ambient(None)];
    };
    if matches!(setting.kind, Kind::Info) || tv.get(setting.id).is_null() {
        return vec![Effect::Ambient(None)];
    }
    let Some(change) = tv.next_change(setting) else {
        return vec![];
    };
    state.ambient_light_busy = Some(change.clone());
    state.dirty = true;
    vec![Effect::Ambient(Some(change))]
}

/// A row's value as shown.
pub fn value(state: &State, setting: &Setting) -> String {
    if let Some(busy) = state
        .ambient_light_busy
        .as_ref()
        .filter(|c| c.id == setting.id)
    {
        return match (setting.id, busy.value.as_bool()) {
            ("ambient.huesync", Some(true)) => "Starting…".into(),
            ("ambient.huesync", _) => "Stopping…".into(),
            _ => setting.label(&busy.value),
        };
    }
    match &state.ambient_light {
        None => "…".into(),
        Some(tv) if tv.root && tv.get(setting.id).is_null() => "Not installed".into(),
        Some(tv) => tv.value(setting).unwrap_or_default(),
    }
}

/// Under a row: how to get an app that is missing, or the schema's note.
pub fn note(state: &State, setting: &Setting) -> Option<String> {
    let missing = state
        .ambient_light
        .as_ref()
        .is_some_and(|tv| tv.root && tv.get(setting.id).is_null());
    match setting.id {
        "ambient.piccap" if missing => {
            Some("Install PicCap from the Homebrew Channel; it feeds a Hyperion server".into())
        }
        "ambient.huesync" if missing => {
            Some("Install Hue Sync from LG's app store and pair your bridge there".into())
        }
        _ => setting.description.map(str::to_owned),
    }
}

/// Which of the two apps follow the picture now; `None` before the first read.
fn on(state: &State) -> Option<Vec<&'static str>> {
    let tv = state.ambient_light.as_ref()?;
    Some(
        [
            ("ambient.piccap", "PicCap"),
            ("ambient.huesync", "Hue Sync"),
        ]
        .into_iter()
        .filter(|(id, _)| tv.get(id) == true)
        .map(|(_, name)| name)
        .collect(),
    )
}

fn installed(state: &State) -> bool {
    state
        .ambient_light
        .as_ref()
        .is_some_and(|tv| APPS.iter().any(|id| !tv.get(id).is_null()))
}

/// The line under the page title.
pub fn summary(state: &State) -> String {
    if state.ambient_light.as_ref().is_some_and(|tv| !tv.root) {
        return "Needs root (Homebrew Channel)".into();
    }
    match on(state) {
        None => "Lights that follow the picture".into(),
        Some(_) if !installed(state) => "Neither PicCap nor Hue Sync is installed".into(),
        Some(on) if on.is_empty() => "Lights that follow the picture: off now".into(),
        Some(on) => format!("{} following the picture", on.join(" and ")),
    }
}

/// The System row's value.
pub fn row_value(state: &State) -> String {
    match on(state) {
        None => "PicCap, Hue Sync".into(),
        Some(_) if !installed(state) => "Not installed".into(),
        Some(on) if on.is_empty() => "Off".into(),
        Some(on) => format!("{} on", on.join(" and ")),
    }
}
