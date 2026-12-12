//! Settings › System › Remote buttons: each button and what it opens (chosen from `pick_view`).
use super::settings_art::Art;
use super::*;

/// The page: what the helper found on the left, each button on the right.
pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Remote buttons",
        crate::remote_buttons::summary(state),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let rows = crate::remote_buttons::rows();
    let shown: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|setting| {
            (
                crate::shared_settings::label(state, setting),
                crate::remote_buttons::note(state, setting),
            )
        })
        .collect();
    let entries = rows
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(i, (setting, (value, note)))| Entry {
            heading: setting.group,
            target: Target::RemoteRow(i),
            content: CellContent {
                name: setting.name,
                value: Some(value),
                desc: note.as_deref(),
                chevron: true,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
