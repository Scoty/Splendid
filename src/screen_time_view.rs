//! Settings › System › Screen time: the limits on the right (lists open from them), today's time
//! on the left.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::screen_time::summary(state);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Screen time",
        &summary,
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let rows = crate::screen_time::rows(state);
    let shown: Vec<(String, Option<String>)> = rows
        .iter()
        .map(|s| {
            (
                crate::shared_settings::label(state, s),
                crate::screen_time::note(state, s),
            )
        })
        .collect();
    let entries = rows
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(i, (setting, (value, note)))| Entry {
            heading: setting.group,
            target: Target::ScreenTimeRow(i),
            content: CellContent {
                name: setting.name,
                value: Some(value.as_str()),
                desc: note.as_deref(),
                chevron: !matches!(setting.kind, splendid_protocol::settings::Kind::Toggle),
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}
