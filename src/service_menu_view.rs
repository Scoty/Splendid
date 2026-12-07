//! Settings › System › TV controls › Service menu.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::System,
        "Service menu",
        crate::service_menu::summary(state),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let rows = crate::service_menu::rows();
    let shown: Vec<(Option<String>, Option<String>)> = rows
        .iter()
        .map(|s| {
            (
                crate::service_menu::value(state, s),
                crate::service_menu::note(state, s),
            )
        })
        .collect();
    let entries = rows
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(i, (setting, (value, note)))| Entry {
            heading: setting.group,
            target: Target::ServiceRow(i),
            content: CellContent {
                name: setting.name,
                value: value.as_deref(),
                desc: note.as_deref(),
                chevron: false,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
