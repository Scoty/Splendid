//! A setting's list of choices, opened from its row (remote buttons, screen time): its options,
//! then for an app the TV's apps by name. OK chooses and goes back to the row.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets, id: &str) {
    let Some(setting) = splendid_protocol::settings::find(id) else {
        return;
    };
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        crate::shared_settings::pick_title(setting),
        "Press OK to choose",
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let current = crate::shared_settings::value(state, setting);
    clip_list(out);
    for (k, (value, label)) in crate::shared_settings::choices(state, setting)
        .iter()
        .enumerate()
    {
        cell(
            out,
            state,
            assets,
            Target::Pick(k),
            scrolled_cell(state, k),
            CellContent {
                name: label,
                value: None,
                desc: None,
                chevron: false,
                checked: current == *value,
                partial: false,
            },
        );
    }
    out.draw.push(Draw::Clip(None));
}
