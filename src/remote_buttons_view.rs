//! Settings › System › Remote buttons: each button and what it opens, then a list to pick from.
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
        Art::System,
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
                crate::remote_buttons::label(state, setting),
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

/// One button's choices: LG's own, Splendid, nothing, the inputs, then the TV's apps by name.
pub(super) fn pick(out: &mut Scene, state: &State, assets: &Assets, row: usize) {
    let Some(setting) = crate::remote_buttons::rows().get(row).copied() else {
        return;
    };
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::System,
        setting.name,
        "Press OK to choose",
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let current = crate::shared_settings::value(state, setting);
    clip_list(out);
    for (k, (id, label)) in crate::remote_buttons::choices(state, setting)
        .iter()
        .enumerate()
    {
        cell(
            out,
            state,
            assets,
            Target::RemotePick(k),
            scrolled_cell(state, k),
            CellContent {
                name: label,
                value: None,
                desc: None,
                chevron: false,
                checked: current == id.as_str(),
                partial: false,
            },
        );
    }
    out.draw.push(Draw::Clip(None));
}
