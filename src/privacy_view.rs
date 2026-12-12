//! Settings › System › Privacy: each kind of collection and what is on now.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::privacy::summary(state);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Privacy",
        &summary,
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let rows = crate::privacy::rows();
    // "On now" can be long: it takes the line under the name, where the description goes.
    let shown: Vec<(Option<String>, Option<String>)> = rows
        .iter()
        .map(|s| {
            let value = crate::privacy::value(state, s);
            if s.id == crate::privacy::UNWANTED {
                // Short, beside its name; what was found goes under it, and OK opens the check.
                (Some(value), crate::privacy::note(state, s))
            } else if matches!(s.kind, splendid_protocol::settings::Kind::Info) {
                (None, Some(value))
            } else {
                (Some(value), crate::privacy::note(state, s))
            }
        })
        .collect();
    let entries = rows
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(i, (setting, (value, note)))| Entry {
            heading: setting.group,
            target: Target::PrivacyRow(i),
            content: CellContent {
                name: setting.name,
                value: value.as_deref(),
                desc: note.as_deref(),
                chevron: setting.id == crate::privacy::UNWANTED,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
