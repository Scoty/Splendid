//! Settings › System › TV controls › Service menu: LG's In Start and EZ Adjust, and LG's lock on
//! them. Two confirmations: "Allow opening" (a preference, off by default) must be on, and each
//! open, or showing the full menu, asks for OK once more. The server page holds the same rows
//! back the same way (`settings::held_back`, helper/src/settings.rs) and asks before each open.
use crate::state::{Effect, State, Target};
use splendid_protocol::settings::{self, Page, Setting, Store};

/// The page's rows, in the schema's order.
pub fn rows() -> Vec<&'static Setting> {
    settings::on_page(Page::ServiceMenu).collect()
}

fn allowed(state: &State) -> bool {
    state.preferences.service_menu
}

/// Why a row can't be used yet.
fn held_back(state: &State, setting: &Setting) -> Option<String> {
    settings::held_back(setting, |needed| {
        crate::shared_settings::value(state, needed)
    })
}

/// OK on a row: the switch turns over; a TV row asks once more, then goes to the TV.
pub fn activate(state: &mut State, row: usize) -> Vec<Effect> {
    let Some(setting) = rows().get(row).copied() else {
        return vec![];
    };
    if matches!(setting.store, Store::Pref { .. }) {
        return crate::shared_settings::activate(state, setting);
    }
    if let Some(why) = held_back(state, setting) {
        state.notify(why);
        return vec![];
    }
    let Some(tv) = state.tv.clone() else {
        return vec![Effect::Tv(None)];
    };
    if !setting.is_action() && tv.get(setting.id).is_null() {
        return vec![];
    }
    let Some(change) = tv.next_change(setting) else {
        return vec![];
    };
    let prompt = match setting.id {
        "service.locked" if change.value == false => {
            Some("Press OK again to show every page of LG's service menu".to_owned())
        }
        "service.locked" => None,
        _ => Some(format!("Press OK again: {}", setting.name)),
    };
    if let Some(prompt) = prompt
        && !state.confirmed(&Target::ServiceRow(row), &prompt)
    {
        return vec![];
    }
    vec![Effect::Tv(Some(change))]
}

/// A row's value: the switch, or LG's lock as the TV has it; nothing for an open.
pub fn value(state: &State, setting: &Setting) -> Option<String> {
    match setting.store {
        Store::Pref { .. } => Some(crate::shared_settings::label(state, setting)),
        _ if setting.is_action() => None,
        _ => Some(match &state.tv {
            None => "…".into(),
            Some(tv) if tv.get(setting.id).is_null() && tv.root => "Not on this TV".into(),
            Some(tv) => tv.value(setting).unwrap_or_default(),
        }),
    }
}

/// Under a row: what it waits for, or the schema's note.
pub fn note(state: &State, setting: &Setting) -> Option<String> {
    if setting.id == "service.locked"
        && state
            .tv
            .as_ref()
            .is_some_and(|tv| tv.root && tv.get(setting.id).is_null())
    {
        return Some("This TV doesn't lock its service menu".into());
    }
    if setting.is_action() && !allowed(state) {
        return Some("Turn on Allow opening first".into());
    }
    setting.description.map(str::to_owned)
}

/// The line under the page title.
pub fn summary(state: &State) -> &'static str {
    if state.tv.as_ref().is_some_and(|tv| !tv.root) {
        "Needs root (Homebrew Channel)"
    } else if allowed(state) {
        "Each menu asks once more before it opens"
    } else {
        "Closed until Allow opening is on"
    }
}

/// The TV controls row's value.
pub fn row_value(state: &State) -> &'static str {
    if allowed(state) { "Allowed" } else { "Closed" }
}
