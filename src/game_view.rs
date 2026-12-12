//! Settings › System › Game: Moonlight in Game Optimizer, and where LG's Game Optimizer is.
use super::settings_art::Art;
use super::*;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::game::summary(state);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Game",
        &summary,
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let moonlight = crate::game::moonlight();
    let value = crate::shared_settings::label(state, moonlight);
    let note = crate::game::moonlight_note(state);
    let entries = vec![
        Entry {
            heading: moonlight.group,
            target: Target::GameRow(0),
            content: CellContent {
                name: moonlight.name,
                value: Some(value.as_str()),
                desc: Some(note.as_str()),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("GAME OPTIMIZER"),
            target: Target::GameRow(1),
            content: CellContent {
                name: "Frame rate, VRR and Game Optimizer",
                value: Some("Server page"),
                desc: Some("They follow the HDMI input on screen: change them while you play"),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
    ];
    described_list(out, state, assets, entries);
}
