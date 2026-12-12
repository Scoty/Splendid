//! Settings › System › Ambient light: PicCap, Hue Sync and Hue Sync's own settings.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::ambient::summary(state);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Ambient light",
        &summary,
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let rows = crate::ambient::rows(state);
    let shown: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|s| {
            (
                crate::ambient::value(state, s),
                crate::ambient::note(state, s),
            )
        })
        .collect();
    let entries = rows
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(i, (setting, (value, note)))| Entry {
            heading: setting.group,
            target: Target::AmbientRow(i),
            content: CellContent {
                name: setting.name,
                value: Some(value.as_str()),
                desc: note.as_deref(),
                chevron: false,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
