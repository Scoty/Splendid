//! Settings › Appearance › Screensaver: when it starts, which style, how bright, and a preview;
//! then LG's own screen saver. The left glass shows the chosen style live; Random takes each in
//! turn.
use super::*;
use crate::saver::Style;
use crate::screensaver::{self, ROWS};

/// Random's preview shows each style this long.
const RANDOM_TURN: f32 = 8.;

pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    preview(out, state, assets);
    out.settings_sidebar_range = start..out.draw.len();
    let values: Vec<String> = (0..ROWS).map(|i| screensaver::value(state, i)).collect();
    let notes: Vec<String> = (0..ROWS).map(|i| screensaver::note(state, i)).collect();
    let entries = (0..ROWS)
        .map(|i| Entry {
            heading: screensaver::row(i).group,
            target: Target::SaverRow(i),
            content: CellContent {
                name: screensaver::row(i).name,
                value: (!values[i].is_empty()).then_some(values[i].as_str()),
                desc: Some(notes[i].as_str()),
                chevron: false,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}

/// The chosen style in a 16:9 frame, with its name and what it shows.
fn preview(out: &mut Scene, state: &State, assets: &Assets) {
    let frame = Rect::new(
        LEFT + S32,
        TOP + S32 + BACK_SIZE + S16,
        LEFT_W - 2. * S32,
        (LEFT_W - 2. * S32) * 9. / 16.,
    );
    let started = crate::screensaver::preview_start();
    let elapsed = started.elapsed().as_secs_f32();
    let choice = state.preferences.saver.style.as_str();
    let style = match choice {
        "random" => {
            let turn = (elapsed / RANDOM_TURN) as usize;
            Some(Style::ALL[turn % Style::ALL.len()])
        }
        id => Style::from_id(id),
    };
    let (name, about) = match style {
        Some(style) => {
            // Each style starts again when Random moves on, so it fades in like on Home.
            let started = if choice == "random" {
                started
                    + std::time::Duration::from_secs_f32(
                        (elapsed / RANDOM_TURN).floor() * RANDOM_TURN,
                    )
            } else {
                started
            };
            let started = if state.preferences.reduced_motion {
                // A still: well into the saver, as it looks after a while.
                std::time::Instant::now() - std::time::Duration::from_secs(20)
            } else {
                started
            };
            screensaver::draw_style(
                &mut out.draw,
                state,
                style,
                started,
                0x5eed,
                1.,
                frame,
                MEDIA_RADIUS,
                super::settings_art::now(),
            );
            out.settings_sidebar_key = 0x5341_5645_0000 + style as u64 + 1;
            if choice == "random" {
                ("Random".to_owned(), format!("Now: {}", style.name()))
            } else {
                (style.name().to_owned(), style.about().to_owned())
            }
        }
        None => {
            let still = if state.effective_background() == "video" {
                assets.path(format!(
                    "video-stills/{}.jpg",
                    state.preferences.video_index
                ))
            } else {
                assets.path(format!("wallpapers/{}.jpg", state.effective_background()))
            };
            out.image(still, frame, MEDIA_RADIUS, false);
            out.settings_sidebar_key = 0;
            (
                "Wallpaper".to_owned(),
                "Home clears away to the wallpaper".to_owned(),
            )
        }
    };
    let y = frame.y + frame.h + S32;
    out.text(
        trunc(assets, &name, text(31., 600, 0.), frame.w),
        Rect::new(frame.x, y, frame.w, 44.),
        text(31., 600, 0.),
        WHITE,
        false,
    );
    out.text(
        trunc(assets, &about, text(25., 500, 0.), frame.w),
        Rect::new(frame.x, y + 50., frame.w, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        false,
    );
    if state.preferences.screensaver_minutes > 0 {
        let line = format!(
            "After {} min without the remote on Home",
            state.preferences.screensaver_minutes
        );
        out.text(
            trunc(assets, &line, text(25., 500, 0.), frame.w),
            Rect::new(frame.x, y + 94., frame.w, 40.),
            text(25., 500, 0.),
            c(0xffffff, 0.5),
            false,
        );
    }
}
