use super::settings_art::{self, Art};
use super::*;
use crate::state::SettingsLevel;
#[path = "ambient_view.rs"]
mod ambient;
#[path = "game_view.rs"]
mod game;
#[path = "pick_view.rs"]
mod pick;
#[path = "privacy_view.rs"]
mod privacy;
#[path = "remote_buttons_view.rs"]
mod remote_buttons;
#[path = "screen_time_view.rs"]
mod screen_time;
#[path = "screensaver_view.rs"]
mod screensaver;
#[path = "service_menu_view.rs"]
mod service_menu;
#[path = "tv_status_view.rs"]
mod tv_status;
#[path = "widgets_settings_view.rs"]
mod widgets_settings;
// Unified living-room geometry. All panel/component spacing uses the 8px scale.
pub(super) const S8: f32 = 8.;
pub(super) const S16: f32 = 16.;
pub(super) const S24: f32 = 24.;
pub(super) const S32: f32 = 32.;
pub(super) const S48: f32 = 48.;
pub(super) const S64: f32 = 64.;
// Home, Apps and Settings share exactly the same horizontal safe area.
pub(super) const EDGE: f32 = crate::state::HOME_STRIP_LEFT;
pub(super) const LEFT: f32 = EDGE;
pub(super) const LEFT_W: f32 = 700.;
pub(super) const RIGHT: f32 = LEFT + LEFT_W + S48;
pub(super) const WIDTH: f32 = 1920. - EDGE - RIGHT;
pub(super) const TOP: f32 = 184.;
pub(super) const MAX_HEIGHT: f32 = 808.;
pub(super) const ROW_HEIGHT: f32 = 80.;
pub(super) const STEP: f32 = ROW_HEIGHT + S8;
pub(super) const PANEL_RADIUS: f32 = 28.;
pub(super) const CELL_RADIUS: f32 = 16.;
pub(super) const MEDIA_RADIUS: f32 = 12.;
// Root: 32 top + six 80px rows + five 12px gaps + 32 bottom.
const ROOT_HEIGHT: f32 = 2. * S32
    + crate::state::SECTION_COUNT as f32 * ROW_HEIGHT
    + (crate::state::SECTION_COUNT - 1) as f32 * 12.;
const PREVIEW_MIN: f32 = 568.;
const BACK_SIZE: f32 = 56.;

// Only the two permanent glass backdrops take this signature. They never rise,
// slide, fade or zoom with content; height may ease when navigating.
pub(crate) fn backdrop_rect(draw: &Draw) -> Option<Rect> {
    let (r, radius, top) = match draw {
        Draw::Shape(r, radius, _, _) => (r, radius, TOP),
        Draw::Shadow(r, radius, _, _) => (r, radius, TOP + S8),
        _ => return None,
    };
    if (*radius - PANEL_RADIUS).abs() > 0.01 || (r.y - top).abs() > 0.01 {
        return None;
    }
    let standard_left = (r.x - LEFT).abs() < 0.01 && (r.w - LEFT_W).abs() < 0.01;
    let standard_right = (r.x - RIGHT).abs() < 0.01 && (r.w - WIDTH).abs() < 0.01;
    let category = (r.x - LEFT).abs() < 0.01 && (r.w - (1920. - 2. * EDGE)).abs() < 0.01;
    (standard_left || standard_right || category).then_some(*r)
}
fn glass(out: &mut Scene, r: Rect) {
    out.shadow(r, PANEL_RADIUS, S24, S8, 0.20);
    out.glass(r, PANEL_RADIUS);
}
fn panels(out: &mut Scene, requested: f32) {
    let h = requested.clamp(PREVIEW_MIN, MAX_HEIGHT);
    glass(out, Rect::new(LEFT, TOP, LEFT_W, h));
    glass(out, Rect::new(RIGHT, TOP, WIDTH, h));
}
/// A list row moved by the page scroll, for lists that can outgrow the panel.
fn scrolled_cell(state: &State, index: usize) -> Rect {
    let r = list_cell(index);
    Rect::new(r.x, r.y - state.scroll, r.w, r.h)
}
/// Rows that scroll stay inside the right glass panel.
fn clip_list(out: &mut Scene) {
    out.draw.push(Draw::Clip(Some(Rect::new(
        RIGHT + S16,
        TOP + S16,
        WIDTH - S32,
        MAX_HEIGHT - S32,
    ))));
}
fn list_cell(index: usize) -> Rect {
    Rect::new(
        RIGHT + S32,
        TOP + S32 + index as f32 * 92.,
        WIDTH - 2. * S32,
        ROW_HEIGHT,
    )
}
fn trunc(assets: &Assets, value: &str, style: TextStyle, w: f32) -> String {
    if assets.width(value, style) <= w {
        return value.into();
    }
    let mut s = value.to_string();
    while s.chars().count() > 1 && assets.width(&(s.clone() + "…"), style) > w {
        s.pop();
    }
    s.push('…');
    s
}
/// Like `trunc`, but keeps the end: text being typed shows its last characters, beside the
/// caret.
pub(super) fn trunc_tail(assets: &Assets, value: &str, style: TextStyle, w: f32) -> String {
    if assets.width(value, style) <= w {
        return value.into();
    }
    let mut tail: Vec<char> = value.chars().collect();
    while tail.len() > 1 && assets.width(&format!("…{}", String::from_iter(&tail)), style) > w {
        tail.remove(0);
    }
    format!("…{}", String::from_iter(tail))
}
pub(super) fn ellipsis_for_smart(
    assets: &Assets,
    value: &str,
    style: TextStyle,
    width: f32,
) -> String {
    trunc(assets, value, style, width)
}
fn focus(state: &State, target: &Target, r: Rect, amplitude: f32) -> (Rect, f32) {
    let t = state.focus_level(target);
    let _ = (state, amplitude);
    let scale = 1.;
    (
        Rect::new(
            r.x - r.w * (scale - 1.) / 2.,
            r.y - r.h * (scale - 1.) / 2.,
            r.w * scale,
            r.h * scale,
        ),
        t,
    )
}
fn focus_ink(state: &State) -> Color {
    if state.preferences.accent.use_focus {
        accent_ink(state)
    } else {
        c(0x15171b, 1.)
    }
}
/// Focused Settings surface: one solid accent fill (no white cell, no outline).
/// Returns the ink to blend toward. Without accent focus the cell turns white.
pub(super) fn focus_fill(out: &mut Scene, state: &State, r: Rect, radius: f32, t: f32) -> Color {
    if t <= 0. {
        return if state.preferences.accent.use_focus {
            accent_ink(state)
        } else {
            c(0x15171b, 1.)
        };
    }
    out.shadow(r, radius, S24, S8, t * 0.3);
    if state.preferences.accent.use_focus {
        let start = out.draw.len();
        accent_fill(out, r, radius, state);
        out.fade(start, t, 1.);
        accent_ink(state)
    } else {
        out.shape(r, radius, c(0xffffff, t));
        c(0x15171b, 1.)
    }
}
fn swatch_ring(out: &mut Scene, state: &State, r: Rect) {
    let gap = r.inset(-5.);
    let outer = r.inset(-10.);
    out.border(gap, gap.w / 2., 5., c(0x181a1e, 1.));
    if state.preferences.accent.use_focus {
        let (a, b) = state.accent_colors();
        out.draw.push(Draw::DiagonalGradientBorder(
            outer,
            outer.w / 2.,
            4.,
            c(a, 1.),
            c(b, 1.),
        ));
    } else {
        out.border(outer, outer.w / 2., 4., WHITE);
    }
}
fn dot(out: &mut Scene, state: &State, x: f32, y: f32, selected: bool, partial: bool, dark: bool) {
    let r = Rect::new(x, y, 36., 36.);
    // Only the focused row is filled: on a plain row the mark is an accent
    // ring with a white tick; on the focused accent row it turns dark.
    let fg = if dark { c(0x15171b, 1.) } else { WHITE };
    if (selected || partial) && !dark {
        crate::view::accent_outline(out, state, r, r.w / 2.);
    } else {
        out.border(r, r.w / 2., 3., fg);
    }
    if selected || partial {
        out.text(
            if selected { "✓" } else { "−" },
            Rect::new(x, y - 1., 36., 38.),
            text(29., 600, 0.),
            fg,
            true,
        );
    }
}
/// What a settings cell shows: its label, optional value and description,
/// and the trailing chevron and check marks.
pub(super) struct CellContent<'a> {
    pub name: &'a str,
    pub value: Option<&'a str>,
    pub desc: Option<&'a str>,
    pub chevron: bool,
    pub checked: bool,
    pub partial: bool,
}
pub(super) fn cell(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    target: Target,
    r: Rect,
    content: CellContent,
) {
    let CellContent {
        name,
        value,
        desc,
        chevron,
        checked,
        partial,
    } = content;
    let (active, t) = focus(state, &target, r, 0.04);
    // A field being typed in shows its text, and the caret after it, as the value, or as the
    // description of a cell without a value.
    let typing = state.typing_target().as_ref() == Some(&target);
    let typed_desc = typing && value.is_none() && desc.is_some();
    let fit = |text: &str, style: TextStyle, w: f32| {
        if typing {
            trunc_tail(assets, text, style, w)
        } else {
            trunc(assets, text, style, w)
        }
    };
    out.shape(r, CELL_RADIUS, c(0xffffff, 0.07));
    if checked && t < 0.5 {
        crate::view::accent_outline(out, state, r, CELL_RADIUS);
    }
    let ink = focus_fill(out, state, active, CELL_RADIUS, t);
    let primary = blend(WHITE, ink, t);
    let secondary = blend(c(0xffffff, 0.62), [ink[0], ink[1], ink[2], 0.62], t);
    let label_w = if value.is_some() {
        (r.w - 390.).max(90.)
    } else {
        (r.w - 108.).max(90.)
    };
    out.text(
        trunc(assets, name, text(31., 500, -0.015), label_w),
        Rect::new(
            r.x + S32,
            if desc.is_some() {
                r.y + 17.
            } else {
                r.y + (r.h - 42.) / 2.
            },
            label_w,
            42.,
        ),
        text(31., 500, -0.015),
        primary,
        false,
    );
    if let Some(desc) = desc {
        let baseline = r.y + if r.h > 90. { 61. } else { 47. };
        if state.section == crate::state::INPUTS_SECTION
            && desc.ends_with("Connected")
            && !desc.contains("No device connected")
        {
            let prefix = desc.strip_suffix("Connected").unwrap_or(desc);
            let style = text(25., 500, 0.);
            let prefix = trunc(assets, prefix, style, r.w - 145.);
            out.text(
                &prefix,
                Rect::new(r.x + S32, baseline, r.w - 120., 34.),
                style,
                secondary,
                false,
            );
            let start = r.x + S32 + assets.width(&prefix, style);
            out.text(
                "Connected",
                Rect::new(start, baseline, 170., 34.),
                style,
                c(0x30d158, 1.),
                false,
            );
        } else if typed_desc {
            let style = text(25., 500, 0.);
            let shown = fit(desc, style, r.w - 120.);
            let end = r.x + S32 + assets.width(&shown, style);
            out.text(
                shown,
                Rect::new(r.x + S32, baseline, r.w - 120., 34.),
                style,
                secondary,
                false,
            );
            caret(
                out,
                state,
                assets,
                end,
                baseline,
                style,
                (t > 0.5).then_some(ink),
            );
        } else {
            out.text(
                trunc(assets, desc, text(25., 500, 0.), r.w - 120.),
                Rect::new(r.x + S32, baseline, r.w - 120., 34.),
                text(25., 500, 0.),
                secondary,
                false,
            );
        }
    }
    let trailing = chevron || checked || partial;
    let value_w = if trailing { 295. } else { 325. };
    let value_box = Rect::new(
        r.x + r.w - value_w - if trailing { 83. } else { 29. },
        r.y + 19.,
        value_w,
        42.,
    );
    if let Some(value) = value {
        out.text(
            fit(value, text(29., 500, 0.), value_w),
            value_box,
            text(29., 500, 0.).right(),
            secondary,
            false,
        );
    }
    if typing && !typed_desc {
        // Right-aligned text ends at the box's edge, empty or not.
        caret(
            out,
            state,
            assets,
            value_box.x + value_box.w,
            value_box.y,
            text(29., 500, 0.),
            (t > 0.5).then_some(ink),
        );
    }
    if checked || partial {
        dot(
            out,
            state,
            r.x + r.w - if chevron { 94. } else { 64. },
            r.y + 22.,
            checked,
            partial,
            t > 0.5,
        );
    }
    if chevron {
        out.text(
            "›",
            Rect::new(r.x + r.w - 51., r.y + 15., 31., 48.),
            text(37., 500, 0.),
            blend(c(0xffffff, 0.45), c(0x15171b, 0.55), t),
            true,
        );
    }
    out.control(target, r, true);
}
// No title or breadcrumbs: the permanent navigation and preview identify the page.
// The 56px Back control sits 24px inside the preview panel and never overlaps content.
fn back_button(out: &mut Scene, state: &State, assets: &Assets) {
    if state.settings_level == SettingsLevel::Root && state.subpage.is_none() {
        return;
    }
    let r = Rect::new(LEFT + S24, TOP + S24, BACK_SIZE, BACK_SIZE);
    let (active, t) = focus(state, &Target::SettingsBack, r, 0.);
    out.shadow(active, r.h / 2., S16, S8, 0.20);
    out.shape(active, r.h / 2., c(0xffffff, 0.07));
    out.border(active, r.h / 2., 1., c(0xffffff, 0.08));
    let ink = focus_fill(out, state, active, r.h / 2., t);
    out.icon(
        assets,
        "left",
        Rect::new(r.x + S16, r.y + S16, S24, S24),
        blend(WHITE, ink, t),
    );
    out.control(Target::SettingsBack, r, false);
}
pub(super) fn page_head(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    title: &str,
    _icon: &str,
    detail: &str,
) {
    // Legacy sections and subpages share exactly the same panel size.
    let height = if state.section == crate::state::SMARTHOME_SECTION {
        if state.subpage.is_some() {
            MAX_HEIGHT
        } else if state.preferences.smart_home.server_url.is_empty() {
            PREVIEW_MIN
        } else {
            744.
        }
    } else if state.section == crate::state::INPUTS_SECTION && state.subpage.is_none() {
        let groups = [true, false]
            .into_iter()
            .filter(|connected| {
                state
                    .inventory
                    .inputs
                    .iter()
                    .any(|input| input.connected.unwrap_or(false) == *connected)
            })
            .count() as f32;
        let requested =
            2. * S32 + 80. + groups * (48. + 32.) + state.inventory.inputs.len() as f32 * 116.;
        requested.clamp(PREVIEW_MIN, MAX_HEIGHT)
    } else if matches!(
        state.subpage,
        Some(crate::state::Subpage::WeatherLocation | crate::state::Subpage::Greeting)
    ) {
        MAX_HEIGHT
    } else {
        PREVIEW_MIN
    };
    panels(out, height);
    let first = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        title,
        detail,
        height,
    );
    out.settings_sidebar_range = first..out.draw.len();
    back_button(out, state, assets);
}

/// A wallpaper picture (a clip's still, a photo) with its caption, or the Wallpaper illustration
/// without one.
fn wallpaper_preview(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    picture: Option<String>,
    name: &str,
    detail: &str,
    h: f32,
) {
    let Some(picture) = picture else {
        art_preview(out, state, assets, Art::Wallpaper, name, detail, h);
        return;
    };
    let y = TOP;
    let poster_offset = if name != "Wallpaper" {
        BACK_SIZE + S16
    } else {
        0.
    };
    let image = Rect::new(
        LEFT + S32,
        y + S32 + poster_offset,
        LEFT_W - 2. * S32,
        357.75,
    );
    out.image(picture, image, MEDIA_RADIUS, false);
    let label_y = if h >= 700. {
        y + h - S32 - 44. - 6. - 40.
    } else {
        image.y + image.h + S24
    };
    out.text(
        trunc(assets, name, text(31., 600, 0.), LEFT_W - 2. * S32),
        Rect::new(LEFT + S32, label_y, LEFT_W - 2. * S32, 44.),
        text(31., 600, 0.),
        WHITE,
        false,
    );
    out.text(
        trunc(assets, detail, text(25., 500, 0.), LEFT_W - 2. * S32),
        Rect::new(LEFT + S32, label_y + 44. + 6., LEFT_W - 2. * S32, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        false,
    );
}
/// The section's animated illustration with a centered caption below it.
/// The stage keeps clear of the Back control and never grows past 1:1.
fn art_preview(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    art: Art,
    name: &str,
    detail: &str,
    h: f32,
) {
    use settings_art::{STAGE_H, STAGE_W};
    let y = TOP;
    let back = !(state.settings_level == SettingsLevel::Root && state.subpage.is_none());
    let title_y = y + h - 154.;
    let bottom = title_y - S24;
    let fit = |top: f32| {
        ((bottom - top) / STAGE_H)
            .min((LEFT_W - 2. * S32) / STAGE_W)
            .min(1.)
    };
    let mut top = y + S32;
    let mut s = fit(top);
    if back && (LEFT_W - STAGE_W * s) / 2. < S24 + BACK_SIZE + S16 {
        top = y + S24 + BACK_SIZE + S16;
        s = fit(top);
    }
    let (w, sh) = (STAGE_W * s, STAGE_H * s);
    let stage = Rect::new(
        LEFT + (LEFT_W - w) / 2.,
        top + (bottom - top - sh) / 2.,
        w,
        sh,
    );
    settings_art::draw(out, state, assets, art, stage);
    out.settings_sidebar_key = settings_art::key(art, name, detail);
    let text_w = LEFT_W - 2. * S24;
    out.text(
        trunc(assets, name, text(31., 600, 0.), text_w),
        Rect::new(LEFT + S24, title_y, text_w, 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        trunc(assets, detail, text(25., 500, 0.), text_w),
        Rect::new(LEFT + S24, title_y + 52., text_w, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
}
fn root(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, ROOT_HEIGHT);
    // The row the focus is on, or the one the open section is under.
    let selected = match state.focus {
        Target::Sidebar(n) => n,
        _ => crate::settings_hub::top(state.section),
    };
    let value = |section: usize| match section {
        1 => Some(if state.preferences.background == "video" {
            "Video"
        } else {
            "Photo"
        }),
        crate::state::SYSTEM_SECTION => Some(assets.version.trim()),
        crate::state::APPEARANCE_SECTION => Some(state.preferences.accent.id.as_str()),
        _ => None,
    };
    let preview_start = out.draw.len();
    let (name, hint) = crate::settings_hub::title(selected);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(selected),
        name,
        hint,
        ROOT_HEIGHT,
    );
    out.settings_sidebar_range = preview_start..out.draw.len();
    // A section keeps its id wherever it is in the list, so every route into it holds.
    for (pos, &i) in crate::state::SECTION_ORDER.iter().enumerate() {
        cell(
            out,
            state,
            assets,
            Target::Sidebar(i),
            list_cell(pos),
            CellContent {
                name: crate::settings_hub::title(i).0,
                value: value(i),
                desc: None,
                chevron: true,
                checked: false,
                partial: false,
            },
        );
    }
}
fn wallpaper(out: &mut Scene, state: &State, assets: &Assets) {
    let h = 732.;
    panels(out, h);
    let selected = crate::video_catalog::selected(&state.preferences.video_excluded);
    let items = [
        (
            Target::WallpaperMenu(0),
            "Type",
            if state.preferences.background == "video" {
                "Video".to_owned()
            } else {
                "Photo".to_owned()
            },
            true,
        ),
        (
            Target::WallpaperMenu(1),
            "Photo",
            state
                .preferences
                .language
                .wallpaper(BACKGROUNDS[state.photo_choice()].0)
                .to_owned(),
            true,
        ),
        (
            Target::WallpaperMenu(2),
            "Videos",
            format!(
                "{} of {}",
                selected.len(),
                crate::video_catalog::all().len()
            ),
            true,
        ),
        (
            Target::VideoShuffle,
            "Shuffle",
            if state.preferences.video_shuffle {
                "On".to_owned()
            } else {
                "Off".to_owned()
            },
            false,
        ),
        (Target::VideoNext, "Play Next Clip", String::new(), true),
        // The same clips in their own app, with nothing over them.
        (
            Target::Setting(crate::state::FULL_SCREEN_VIDEOS_ROW),
            "Play Videos Full Screen",
            String::new(),
            true,
        ),
    ];
    for (i, (target, name, value, arrow)) in items.into_iter().enumerate() {
        cell(
            out,
            state,
            assets,
            target,
            list_cell(i),
            CellContent {
                name,
                value: if value.is_empty() { None } else { Some(&value) },
                desc: None,
                chevron: arrow,
                checked: false,
                partial: false,
            },
        );
    }
    // With a photo on Home, how to get to the videos; else what the clips' ticks do.
    let help = if state.preferences.background == "video" {
        [
            "Choose whole sources, single categories or individual clips.",
            "Only selected clips play.",
        ]
    } else {
        [
            "Home shows a photo now.",
            "Pick a clip in Videos, or set Type to Video, to play videos.",
        ]
    };
    let help_y = list_cell(6).y;
    out.shape(
        Rect::new(RIGHT + S24, help_y, WIDTH - S48, 120.),
        CELL_RADIUS,
        c(0xffffff, 0.07),
    );
    out.text(
        help[0],
        Rect::new(RIGHT + S48, help_y + S16, WIDTH - S48 - S48, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.74),
        false,
    );
    out.text(
        help[1],
        Rect::new(RIGHT + S48, help_y + S64, WIDTH - S48 - S48, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.74),
        false,
    );
    let preview_start = out.draw.len();
    // On the Photo row the preview shows that photo; elsewhere the clips in rotation.
    if state.focus == Target::WallpaperMenu(1) {
        let (id, _) = BACKGROUNDS[state.photo_choice()];
        wallpaper_preview(
            out,
            state,
            assets,
            Some(photo_path(assets, id)),
            state.preferences.language.wallpaper(id),
            if state.preferences.background == id {
                "On Home now"
            } else {
                "Used when Type is Photo"
            },
            h,
        );
        out.settings_sidebar_range = preview_start..out.draw.len();
        return;
    }
    let thumb_w = (LEFT_W - S48 - 2. * S8) / 3.;
    let thumb_h = thumb_w * 9. / 16.;
    for (pos, index) in selected.iter().take(6).enumerate() {
        out.image(
            assets.path(format!("video-thumbnails/{index}.jpg")),
            Rect::new(
                LEFT + S24 + (pos % 3) as f32 * (thumb_w + S8),
                TOP + S24 + BACK_SIZE + S16 + (pos / 3) as f32 * (thumb_h + S16),
                thumb_w,
                thumb_h,
            ),
            MEDIA_RADIUS,
            false,
        );
    }
    let summary_y = TOP + S24 + BACK_SIZE + S16 + 2. * (thumb_h + S16) + S16;
    out.text(
        format!("{} clips in rotation", selected.len()),
        Rect::new(LEFT + S24, summary_y, LEFT_W - S48, 48.),
        text(31., 600, 0.),
        WHITE,
        false,
    );
    for (i, (label, source)) in crate::video_catalog::FILTERS.iter().skip(1).enumerate() {
        let count = selected
            .iter()
            .filter(|&&j| crate::video_catalog::all()[j].source == *source)
            .count();
        out.text(
            format!("{label}: {count}"),
            Rect::new(
                LEFT + S24,
                summary_y + S48 + i as f32 * 40.,
                LEFT_W - S48,
                38.,
            ),
            text(25., 500, 0.),
            c(0xffffff, 0.68),
            false,
        );
    }
    out.settings_sidebar_range = preview_start..out.draw.len();
}
/// A photo wallpaper's picture for a preview: the small copy, which decodes in a moment.
fn photo_path(assets: &Assets, id: &str) -> String {
    assets.path(format!("thumbnails/{id}.jpg"))
}

/// Settings › Wallpaper › Photo: the photos in a list, the focused one large on the left. OK makes
/// it the wallpaper (Type becomes Photo).
fn photos(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let focused = match state.focus {
        Target::Background(i) if i < BACKGROUNDS.len() => i,
        _ => state.photo_choice(),
    };
    let (id, _) = BACKGROUNDS[focused];
    let start = out.draw.len();
    wallpaper_preview(
        out,
        state,
        assets,
        Some(photo_path(assets, id)),
        state.preferences.language.wallpaper(id),
        if state.preferences.background == id {
            "On Home now"
        } else {
            "Press OK to use this photo"
        },
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let chosen = state.photo_choice();
    clip_list(out);
    for (i, (id, _)) in BACKGROUNDS.iter().enumerate() {
        cell(
            out,
            state,
            assets,
            Target::Background(i),
            scrolled_cell(state, i),
            CellContent {
                name: state.preferences.language.wallpaper(id),
                value: None,
                desc: None,
                chevron: false,
                checked: i == chosen,
                partial: false,
            },
        );
    }
    out.draw.push(Draw::Clip(None));
}

fn videos(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let catalog = crate::video_catalog::all();
    let groups = state.video_groups_for_filter(0);
    let top = TOP + S32;
    let mut y = top - state.scroll;
    let row_x = RIGHT + S32;
    let row_width = WIDTH - 2. * S32;
    let pitch = ROW_HEIGHT + 12.;
    out.draw.push(Draw::Clip(Some(Rect::new(
        RIGHT + S8,
        TOP + S8,
        WIDTH - 2. * S8,
        MAX_HEIGHT - 2. * S8,
    ))));
    for (filter, (display, source)) in crate::video_catalog::FILTERS.iter().enumerate().skip(1) {
        let categories = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.0 == *source)
            .collect::<Vec<_>>();
        if categories.is_empty() {
            continue;
        }
        let indices = crate::video_catalog::display_filter(filter);
        let selected = indices
            .iter()
            .filter(|&&i| !state.preferences.video_excluded.contains(&catalog[i].id))
            .count();
        let all = selected == indices.len();
        let partial = selected > 0 && !all;
        let block_y = y - S16;
        let block_h = ROW_HEIGHT + categories.len() as f32 * pitch - 12. + S32;
        out.shape(
            Rect::new(RIGHT + S16, block_y, WIDTH - S32, block_h),
            CELL_RADIUS,
            c(0xffffff, 0.045),
        );
        // Provider row is the ONLY control for selecting an entire source.
        let r = Rect::new(row_x, y, row_width, ROW_HEIGHT);
        let target = Target::VideoSource(filter);
        let t = state.focus_level(&target);
        // The same focus as every Settings row: the accent fill, never white.
        out.shape(r, CELL_RADIUS, c(0xffffff, 0.07));
        let ink = focus_fill(out, state, r, CELL_RADIUS, t);
        out.text(
            *display,
            Rect::new(r.x + S32, r.y + 18., r.w - 320., 44.),
            text(31., 500, 0.),
            blend(WHITE, ink, t),
            false,
        );
        out.text(
            format!("{selected} of {}", indices.len()),
            Rect::new(r.x + r.w - 300., r.y + 19., 205., 42.),
            text(29., 500, 0.).right(),
            blend(c(0xffffff, 0.70), [ink[0], ink[1], ink[2], 0.65], t),
            false,
        );
        dot(
            out,
            state,
            r.x + r.w - 66.,
            r.y + 22.,
            all,
            partial,
            t > 0.5,
        );
        out.control(target, r, true);
        y += pitch;
        for (group_index, (_, category, items)) in categories {
            let count = items
                .iter()
                .filter(|&&i| !state.preferences.video_excluded.contains(&catalog[i].id))
                .count();
            let rect = Rect::new(row_x, y, row_width, ROW_HEIGHT);
            let target = Target::VideoGroup(group_index);
            let t = state.focus_level(&target);
            if y + ROW_HEIGHT > TOP && y < TOP + MAX_HEIGHT {
                out.shape(rect, CELL_RADIUS, c(0xffffff, 0.07));
                let ink = focus_fill(out, state, rect, CELL_RADIUS, t);
                out.image(
                    assets.path(format!(
                        "video-thumbnails/{}.jpg",
                        items.first().copied().unwrap_or(0)
                    )),
                    Rect::new(rect.x + S24, rect.y + 13., 96., 54.),
                    10.,
                    false,
                );
                out.text(
                    trunc(assets, category, text(31., 500, 0.), 340.),
                    Rect::new(rect.x + 140., rect.y + 18., 340., 44.),
                    text(31., 500, 0.),
                    blend(WHITE, ink, t),
                    false,
                );
                let counter = if count == items.len() {
                    format!("✓ {count} of {}", items.len())
                } else {
                    format!("{count} of {}", items.len())
                };
                out.text(
                    counter,
                    Rect::new(rect.x + rect.w - 275., rect.y + 20., 220., 42.),
                    text(29., 500, 0.).right(),
                    blend(
                        c(0xffffff, if count == 0 { 0.40 } else { 0.90 }),
                        [ink[0], ink[1], ink[2], 0.65],
                        t,
                    ),
                    false,
                );
                out.text(
                    "›",
                    Rect::new(rect.x + rect.w - 44., rect.y + 17., 26., 46.),
                    text(35., 500, 0.),
                    blend(c(0xffffff, 0.65), [ink[0], ink[1], ink[2], 0.75], t),
                    true,
                );
            }
            out.control(target, rect, true);
            y += pitch;
        }
        y += S32;
    }
    out.draw.push(Draw::Clip(Some(Rect::new(
        0.,
        0.,
        1920.,
        state.main_bottom(),
    ))));
    let chosen = match state.focus {
        Target::VideoSource(filter) => groups.iter().find(|g| {
            g.0 == crate::video_catalog::FILTERS
                .get(filter)
                .map(|v| v.1)
                .unwrap_or("")
        }),
        Target::VideoGroup(i) => groups.get(i),
        _ => groups.first(),
    };
    if let Some((source, name, items)) = chosen {
        let count = items
            .iter()
            .filter(|&&i| !state.preferences.video_excluded.contains(&catalog[i].id))
            .count();
        let preview_start = out.draw.len();
        wallpaper_preview(
            out,
            state,
            assets,
            items
                .first()
                .map(|&index| super::video_still_path(assets, index)),
            &format!("{source} · {name}"),
            &format!("{count} of {} selected", items.len()),
            MAX_HEIGHT,
        );
        out.settings_sidebar_range = preview_start..out.draw.len();
    }
}

fn font_gallery(out: &mut Scene, state: &State, assets: &Assets, heading: bool) {
    use crate::typography::{HeadingFont, TextFont};
    panels(out, MAX_HEIGHT);
    let first = out.draw.len();
    // One centered stack, like every other preview: live specimen, then the
    // setting name and the chosen font. No icon, so nothing can overlap it.
    let w = LEFT_W - 2. * S32;
    let x = LEFT + S32;
    let (big, big_style, small, small_style) = if heading {
        (
            "Good Evening",
            TextStyle::new(61.).weight(800).display(true).leading(1.15),
            "A beautiful day on your television",
            TextStyle::new(27.).weight(500).display(false).leading(1.3),
        )
    } else {
        (
            "21:45 · 18°",
            TextStyle::new(51.).weight(700).display(true).leading(1.15),
            "Netflix · YouTube · HDMI 1",
            TextStyle::new(30.).weight(500).display(false).leading(1.3),
        )
    };
    let big_h = big_style.size * big_style.line_height;
    let small_h = small_style.size * small_style.line_height;
    let title_h = 44.;
    let detail_h = 40.;
    let group_h = big_h + S8 + small_h + S48 + title_h + S8 + detail_h;
    let mut y = TOP + (MAX_HEIGHT - group_h) / 2.;
    out.text(big, Rect::new(x, y, w, big_h + 2.), big_style, WHITE, true);
    y += big_h + S8;
    out.text(
        trunc(assets, small, small_style, w),
        Rect::new(x, y, w, small_h + 2.),
        small_style,
        c(0xffffff, 0.86),
        true,
    );
    y += small_h + S48;
    out.text(
        if heading { "Heading font" } else { "Text font" },
        Rect::new(x, y, w, title_h),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        if heading {
            state.preferences.heading_font.name()
        } else {
            state.preferences.text_font.name()
        },
        Rect::new(x, y + title_h + S8, w, detail_h),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
    out.settings_sidebar_range = first..out.draw.len();
    out.draw.push(Draw::Clip(Some(Rect::new(
        RIGHT + S16,
        TOP + S16,
        WIDTH - S32,
        MAX_HEIGHT - S32,
    ))));
    if heading {
        for (i, &font) in HeadingFont::ALL.iter().enumerate() {
            let r = list_cell(i);
            let r = Rect::new(r.x, r.y - state.scroll, r.w, r.h);
            let target = Target::HeadingFontPick(i);
            cell(
                out,
                state,
                assets,
                target.clone(),
                r,
                CellContent {
                    name: "",
                    value: None,
                    desc: None,
                    chevron: false,
                    checked: font == state.preferences.heading_font,
                    partial: false,
                },
            );
            let style = TextStyle::new(34.).weight(700).display(true).heading(font);
            let color = blend(WHITE, focus_ink(state), state.focus_level(&target));
            out.text(
                trunc(assets, font.name(), style, r.w - 146.),
                Rect::new(r.x + S32, r.y + 16., r.w - 146., 48.),
                style,
                color,
                false,
            );
        }
    } else {
        for (i, &font) in TextFont::ALL.iter().enumerate() {
            let r = list_cell(i);
            let r = Rect::new(r.x, r.y - state.scroll, r.w, r.h);
            let target = Target::TextFontPick(i);
            cell(
                out,
                state,
                assets,
                target.clone(),
                r,
                CellContent {
                    name: "",
                    value: None,
                    desc: None,
                    chevron: false,
                    checked: font == state.preferences.text_font,
                    partial: false,
                },
            );
            let style = TextStyle::new(31.).weight(500).display(false).body(font);
            let color = blend(WHITE, focus_ink(state), state.focus_level(&target));
            out.text(
                trunc(assets, font.name(), style, r.w - 146.),
                Rect::new(r.x + S32, r.y + 17., r.w - 146., 46.),
                style,
                color,
                false,
            );
        }
    }
    out.draw.push(Draw::Clip(None));
}

fn ui_resolution_gallery(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::model::UiResolution;
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::Appearance,
        "UI resolution",
        &format!("Now {}", state.preferences.ui_resolution_value()),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    for (i, choice) in UiResolution::OFFERED.iter().copied().enumerate() {
        let target = Target::UiResolutionPick(i);
        let checked = state.preferences.ui_resolution == choice;
        // Auto names the step it is on only while it is the choice.
        let name = if checked && choice == UiResolution::Auto {
            state.preferences.ui_resolution_value()
        } else {
            choice.label().into()
        };
        cell(
            out,
            state,
            assets,
            target,
            list_cell(i),
            CellContent {
                name: &name,
                value: None,
                desc: None,
                chevron: false,
                checked,
                partial: false,
            },
        );
    }
}

fn appearance(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::model::{ACCENT_GRADIENTS, ACCENT_SOLIDS};
    // The glass panel never exceeds the 1080p safe area; ONLY its content scrolls.
    panels(out, MAX_HEIGHT);
    let accent = &state.preferences.accent;
    let (first, second) = accent.colors();
    let x = RIGHT + S32;
    let y = TOP + S32 - state.scroll;
    out.draw.push(Draw::Clip(Some(Rect::new(
        RIGHT + S16,
        TOP + S16,
        WIDTH - S32,
        MAX_HEIGHT - S32,
    ))));
    // Seven equal intervals fill the right glass exactly, leaving 32px
    // at each edge in BOTH rows.
    let swatch_step = (WIDTH - 2. * S32 - 72.) / 7.;
    let clip_top = TOP + S16 + 12.;
    let row_alpha = |row_y: f32| ((row_y - clip_top) / 24.).clamp(0., 1.);
    let color_start = out.draw.len();
    out.text(
        "COLOR",
        Rect::new(x + S8, y, WIDTH - 2. * S32, 40.),
        text(25., 600, 0.03),
        c(0xffffff, 0.55),
        false,
    );
    for (index, (name, color)) in ACCENT_SOLIDS.iter().enumerate() {
        let r = Rect::new(x + index as f32 * swatch_step, y + 58., 72., 72.);
        let selected = accent.kind == "solid" && accent.id == *name;
        let target = Target::AccentChoice(index);
        let t = if state.focus == target {
            state.focus_level(&target)
        } else {
            0.
        };
        let r = Rect::new(
            r.x - 72. * 0.06 * t,
            r.y - 72. * 0.06 * t,
            72. * (1. + 0.12 * t),
            72. * (1. + 0.12 * t),
        );
        out.shadow(r, 36., 14., 4., 0.26);
        out.shape(r, r.w / 2., c(*color, 1.));
        if t > 0. {
            swatch_ring(out, state, r);
        }
        if selected {
            out.icon(
                assets,
                "check",
                r.inset(23.),
                if *name == "White" {
                    c(0x15171b, 1.)
                } else {
                    WHITE
                },
            );
        }
        out.control(
            Target::AccentChoice(index),
            Rect::new(x + index as f32 * swatch_step, y + 58., 72., 72.),
            true,
        );
    }
    out.fade(color_start, row_alpha(y + 58. - 10.), 1.);
    let grad_y = y + 58. + 72. + 44.;
    let grad_start = out.draw.len();
    out.text(
        "GRADIENT",
        Rect::new(x + S8, grad_y, WIDTH - 2. * S32, 40.),
        text(25., 600, 0.03),
        c(0xffffff, 0.55),
        false,
    );
    for (index, (name, start, end)) in ACCENT_GRADIENTS.iter().enumerate() {
        let original = Rect::new(x + index as f32 * swatch_step, grad_y + 58., 72., 72.);
        let selected = accent.kind == "gradient" && accent.id == *name;
        let target = Target::AccentChoice(index + 8);
        // Focus ring is unique to the CURRENT target. During focus tween the
        // outgoing swatch must not retain the second white ring.
        let t = if state.focus == target {
            state.focus_level(&target)
        } else {
            0.
        };
        let size = 72. * (1. + 0.12 * t);
        let r = Rect::new(
            original.x - (size - 72.) / 2.,
            original.y - (size - 72.) / 2.,
            size,
            size,
        );
        out.shadow(r, r.w / 2., 14., 4., 0.26);
        out.draw.push(Draw::DiagonalGradient(
            r,
            r.w / 2.,
            c(*start, 1.),
            c(*end, 1.),
        ));
        if t > 0. {
            swatch_ring(out, state, r);
        }
        if selected {
            out.icon(
                assets,
                "check",
                r.inset(23.),
                crate::view::contrast_text_for_accent(*start, *end),
            );
        }
        out.control(target, original, true);
    }
    out.fade(grad_start, row_alpha(grad_y + 58. - 10.), 1.);
    // Exactly 44px between swatch row and toggle group title.
    let opt_y = grad_y + 58. + 72. + 44.;
    out.text(
        "USE ACCENT FOR",
        Rect::new(x + S8, opt_y, WIDTH - 2. * S32, 40.),
        text(25., 600, 0.03),
        c(0xffffff, 0.55),
        false,
    );
    for (i, (title, enabled)) in [
        ("Focus ring", accent.use_focus),
        ("Navigation", accent.use_nav),
        ("Headline word", accent.use_headline),
    ]
    .iter()
    .enumerate()
    {
        cell(
            out,
            state,
            assets,
            Target::AccentOption(i),
            Rect::new(x, opt_y + 44. + i as f32 * 92., WIDTH - 2. * S32, 80.),
            CellContent {
                name: title,
                value: Some(if *enabled { "On" } else { "Off" }),
                desc: None,
                chevron: false,
                checked: false,
                partial: false,
            },
        );
    }
    // The rows under the accent's, in groups, in the same component system. Their order is
    // `State::appearance_rows`, which the remote follows.
    let heading_size = format!("{}%  •  85–170%", state.preferences.heading_size_pct);
    let text_size = format!("{}%  •  90–150%", state.preferences.text_size_pct);
    let title_size = format!(
        "{}%  •  {}–{}%",
        state.preferences.phrase_title_pct,
        crate::model::PHRASE_PCT_MIN,
        crate::model::PHRASE_PCT_MAX
    );
    let subtitle_size = format!(
        "{}%  •  {}–{}%",
        state.preferences.phrase_subtitle_pct,
        crate::model::PHRASE_PCT_MIN,
        crate::model::PHRASE_PCT_MAX
    );
    let screensaver = crate::screensaver::row_value(state);
    let selected_resolution = state.preferences.ui_resolution_value();
    let on_off = |on: bool| if on { "On" } else { "Off" };
    let entry = |heading, target, name, value, chevron| Entry {
        heading,
        target,
        content: CellContent {
            name,
            value: Some(value),
            desc: None,
            chevron,
            checked: false,
            partial: false,
        },
    };
    let entries = [
        entry(
            Some("TEXT"),
            Target::HeadingFontOpen,
            "Heading font",
            state.preferences.heading_font.name(),
            true,
        ),
        entry(
            None,
            Target::TextFontOpen,
            "Text font",
            state.preferences.text_font.name(),
            true,
        ),
        entry(
            None,
            Target::HeadingSize,
            "Heading size",
            &heading_size,
            false,
        ),
        entry(None, Target::TextSize, "Text size", &text_size, false),
        entry(
            None,
            Target::PhraseTitleSize,
            "Headline size",
            &title_size,
            false,
        ),
        entry(
            None,
            Target::PhraseSubtitleSize,
            "Subtitle size",
            &subtitle_size,
            false,
        ),
        entry(
            Some("MOTION AND SOUND"),
            Target::Setting(crate::state::REDUCED_MOTION_ROW),
            state.preferences.language.t("reducedMotion"),
            on_off(state.preferences.reduced_motion),
            false,
        ),
        entry(
            None,
            Target::UiSounds,
            "Navigation sounds",
            on_off(state.preferences.ui_sounds),
            false,
        ),
        entry(
            Some("SCREEN"),
            Target::Screensaver,
            "Screensaver",
            &screensaver,
            true,
        ),
        entry(
            None,
            Target::UiResolutionOpen,
            "UI resolution",
            &selected_resolution,
            true,
        ),
    ];
    // 44px between a group's last row and the next title, as above the accent's rows.
    let mut row_y = opt_y + 44. + 3. * 92.;
    for entry in entries {
        if let Some(title) = entry.heading {
            row_y += 32.;
            out.text(
                title,
                Rect::new(x + S8, row_y, WIDTH - 2. * S32, 40.),
                text(25., 600, 0.03),
                c(0xffffff, 0.55),
                false,
            );
            row_y += 44.;
        }
        cell(
            out,
            state,
            assets,
            entry.target,
            Rect::new(x, row_y, WIDTH - 2. * S32, ROW_HEIGHT),
            entry.content,
        );
        row_y += 92.;
    }
    // Clip only Appearance content; miniature preview and Back stay unaffected.
    out.draw.push(Draw::Clip(None));
    // Live 16:9 miniature with current wallpaper, tvOS navigation and Rude
    // accent highlight. The miniature never overflows the glass safe inset.
    let start = out.draw.len();
    let p = Rect::new(
        LEFT + S32,
        TOP + S32 + BACK_SIZE + S16,
        LEFT_W - 2. * S32,
        357.75,
    );
    out.image(
        assets.path(format!(
            "wallpapers/{}.jpg",
            if state.preferences.background == "video" {
                "dunes"
            } else {
                &state.preferences.background
            }
        )),
        p,
        18.,
        false,
    );
    out.shape(p, 18., c(0x000000, 0.35));
    // This is a scaled layout thumbnail, not a second full-size UI:
    // all typography and controls are sized for the 636x358 preview.
    // Settings text never goes below 25 px, so the miniature nav is laid out
    // with that same size (measured == rendered) at 0.7 of the real geometry.
    let k = 0.7;
    let nav_style = TextStyle::new(25.).weight(600).leading(1.2);
    let labels = ["Home", "Apps", "Settings"];
    let pad = 8. * k;
    let widths: Vec<f32> = labels
        .iter()
        .map(|l| (assets.width(l, nav_style) + 56. * k).max(104. * k))
        .collect();
    let bar_w = widths.iter().sum::<f32>() + 2. * pad + 4. * k * 2.;
    let bar_h = 68. * k;
    let bar = Rect::new(p.x + (p.w - bar_w) / 2., p.y + 18., bar_w, bar_h);
    out.shape(bar, bar_h / 2., c(0x151719, 0.76));
    out.border(bar, bar_h / 2., 1., c(0xffffff, 0.07));
    let mut tx = bar.x + pad;
    let pill_h = bar_h - 2. * pad;
    for (i, label) in labels.iter().enumerate() {
        let tab = Rect::new(tx, bar.y + pad, widths[i], pill_h);
        let selected = i == 2;
        let ink = if selected {
            if accent.use_nav {
                out.draw.push(Draw::DiagonalGradient(
                    tab,
                    pill_h / 2.,
                    c(first, 1.),
                    c(second, 1.),
                ));
                crate::view::contrast_text_for_accent(first, second)
            } else {
                out.shape(tab, pill_h / 2., WHITE);
                c(0x15171b, 1.)
            }
        } else {
            c(0xffffff, 0.82)
        };
        let line = nav_style.size * nav_style.line_height;
        out.text(
            *label,
            Rect::new(tab.x, tab.y + (tab.h - line) / 2., tab.w, line + 1.),
            nav_style,
            ink,
            true,
        );
        tx += widths[i] + 4. * k;
    }
    let headline_y = p.y + 112.;
    let headline_style = crate::view::heading_fixed(assets, 31., 800).tracking(-0.03);
    let lead = "It's ";
    out.text(
        lead,
        Rect::new(p.x + 32., headline_y, 90., 44.),
        headline_style,
        WHITE,
        false,
    );
    let text_x = p.x + 32. + assets.width(lead, headline_style);
    out.text(
        "fucking alright.",
        Rect::new(text_x, headline_y, p.w - (text_x - p.x) - 24., 44.),
        headline_style,
        if accent.use_headline {
            c(first, 1.)
        } else {
            WHITE
        },
        false,
    );
    // Four representative tiles at miniature scale; the accent-ring specimen
    // is the first and never extends beyond the thumbnail margins.
    for i in 0..4 {
        let tile = Rect::new(p.x + 34. + i as f32 * 145., p.y + 221., 126., 75.);
        out.shape(tile, 14., c(0x17191c, 0.84));
        if i == 0 {
            if accent.use_focus && accent.kind == "gradient" {
                let outer = tile.inset(-2.);
                out.draw.push(Draw::DiagonalGradientBorder(
                    outer,
                    16.,
                    4.,
                    c(first, 1.),
                    c(second, 1.),
                ));
            } else {
                out.border(
                    tile.inset(-2.),
                    16.,
                    3.,
                    if accent.use_focus {
                        c(first, 1.)
                    } else {
                        WHITE
                    },
                );
            }
        }
    }
    // Caption hugs the actual miniature rather than the bottom of the glass.
    let label_y = TOP + S32 + BACK_SIZE + S16 + 357.75 + S16;
    out.text(
        &accent.id,
        Rect::new(LEFT + S32, label_y, LEFT_W - 2. * S32, 44.),
        text(31., 600, 0.),
        WHITE,
        false,
    );
    let enabled = [
        (accent.use_focus, "focus ring"),
        (accent.use_nav, "navigation"),
        (accent.use_headline, "headline"),
    ]
    .iter()
    .filter_map(|(on, label)| on.then_some(*label))
    .collect::<Vec<_>>();
    let summary = if enabled.is_empty() {
        "No UI highlights".into()
    } else {
        enabled.join(", ")
    };
    out.text(
        format!(
            "{} · {}",
            if accent.kind == "gradient" {
                "Gradient"
            } else {
                "Color"
            },
            summary
        ),
        Rect::new(LEFT + S32, label_y + 50., LEFT_W - 2. * S32, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.67),
        false,
    );
    out.settings_sidebar_range = start..out.draw.len();
}

/// One entry of a described list: an optional group heading above it, the cell.
struct Entry<'a> {
    heading: Option<&'a str>,
    target: Target,
    content: CellContent<'a>,
}

/// A scrolling list of described cells (104 px, 12 px apart) with caps group headings, inside
/// the right glass panel.
fn described_list(out: &mut Scene, state: &State, assets: &Assets, entries: Vec<Entry<'_>>) {
    clip_list(out);
    let x = RIGHT + S32;
    let w = WIDTH - 2. * S32;
    let mut y = TOP + S32 - state.scroll;
    for entry in entries {
        if let Some(heading) = entry.heading {
            out.text(
                heading,
                Rect::new(x + 32., y + 6., w - 64., 36.),
                text(25., 600, 0.04),
                c(0xffffff, 0.55),
                false,
            );
            y += 48.;
        }
        let h = if entry.content.desc.is_some() {
            104.
        } else {
            ROW_HEIGHT
        };
        cell(
            out,
            state,
            assets,
            entry.target,
            Rect::new(x, y, w, h),
            entry.content,
        );
        y += h + 12.;
    }
    out.draw.push(Draw::Clip(None));
}

/// A section's menu (`settings_hub`): its rows in one scrolling list. The caption beside the list
/// follows focus, saying what is behind the row before it is opened.
fn hub(out: &mut Scene, state: &State, assets: &Assets) {
    let rows = crate::settings_hub::rows(state);
    let content: f32 = rows
        .iter()
        .map(|row| {
            let heading = if row.heading.is_some() { 48. } else { 0. };
            heading + if row.desc.is_some() { 104. } else { ROW_HEIGHT } + 12.
        })
        .sum();
    let h = (2. * S32 + content - 12.).clamp(PREVIEW_MIN, MAX_HEIGHT);
    panels(out, h);
    let (title, detail) = crate::settings_hub::title(state.section);
    let focused = match state.focus {
        Target::Setting(id) => rows.iter().find(|row| row.id == id),
        _ => None,
    };
    let start = out.draw.len();
    if focused.is_some_and(|row| row.id == crate::state::WIDGETS_ROW) {
        // The widgets as Home shows them now.
        widgets_settings::preview(out, state, assets, None, h);
    } else {
        art_preview(
            out,
            state,
            assets,
            Art::for_section(state.section),
            focused.map_or(title, |row| row.name.as_str()),
            focused.map_or(detail, |row| row.hint),
            h,
        );
    }
    out.settings_sidebar_range = start..out.draw.len();
    let entries = rows
        .iter()
        .map(|row| Entry {
            heading: row.heading,
            target: Target::Setting(row.id),
            content: CellContent {
                name: &row.name,
                value: row.value.as_deref(),
                desc: row.desc,
                chevron: row.opens,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}

fn addons_page(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::addons::summary(&state.preferences.addons);
    art_preview(
        out,
        state,
        assets,
        Art::System,
        "Add-ons",
        if state.safe_start {
            "Paused for this safe start"
        } else {
            summary.as_str()
        },
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let infos: Vec<_> = crate::addons::Addon::ALL
        .iter()
        .map(|a| (a, a.info()))
        .collect();
    let descs: Vec<String> = infos
        .iter()
        .map(|(_, info)| format!("{} · {}", info.summary, info.cost))
        .collect();
    let mut previous = None;
    let mut entries = vec![];
    for (i, (addon, info)) in infos.iter().enumerate() {
        let group = info.group;
        let heading = (previous != Some(group)).then(|| group.heading());
        previous = Some(group);
        entries.push(Entry {
            heading,
            target: Target::AddonRow(i),
            content: CellContent {
                name: info.name,
                value: Some(if state.preferences.addon(**addon) {
                    "On"
                } else {
                    "Off"
                }),
                desc: Some(&descs[i]),
                chevron: false,
                checked: false,
                partial: false,
            },
        });
    }
    // Players: separate apps, downloaded from Splendid's GitHub release when wanted.
    let players: Vec<(String, String)> = state
        .packages
        .catalog
        .iter()
        .map(|p| crate::packages::row_text(p, &state.packages.status(&p.id, state.root.is_some())))
        .collect();
    for (k, (package, (value, desc))) in state.packages.catalog.iter().zip(&players).enumerate() {
        entries.push(Entry {
            heading: (k == 0).then_some("PLAYERS"),
            target: Target::AddonRow(infos.len() + k),
            content: CellContent {
                name: &package.title,
                value: Some(value),
                desc: Some(desc),
                chevron: false,
                checked: false,
                partial: false,
            },
        });
    }
    described_list(out, state, assets, entries);
}

fn home_page(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let status = state.safety.clone().unwrap_or_default();
    let known = state.safety.is_some();
    art_preview(
        out,
        state,
        assets,
        Art::System,
        "Splendid as Home",
        if !known {
            "Needs a rooted TV (Homebrew Channel)"
        } else if status.takeover_supported() {
            "Recovers by itself if something breaks"
        } else {
            "Home takeover needs webOS 25 or newer"
        },
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let version = match (&status.installed, &status.confirmed) {
        (Some(i), Some(c)) if i == c => format!("{i} · works"),
        (Some(i), _) => format!("{i} · on trial"),
        _ => env!("CARGO_PKG_VERSION").to_owned(),
    };
    let good = status.last_known_good.as_ref().map_or_else(
        || "No earlier build kept yet".to_owned(),
        |g| format!("Last build that worked: {g}"),
    );
    let safe = match (&status.safe_mode, &status.released, status.degraded) {
        (Some(_), ..) => "On",
        (None, Some(_), _) => "LG Home for now",
        (None, None, true) => "Safe start",
        _ => "Off",
    };
    let safe_desc = status
        .safe_mode
        .as_deref()
        .map(|r| format!("Paused: {r} · OK resumes"))
        .unwrap_or_else(|| "OK pauses Splendid and shows LG Home until you resume".into());
    let remote = match status.remote {
        Some(true) => "Connected",
        _ => "Off",
    };
    let language = state.preferences.language;
    let on_off = |on: bool| language.t(if on { "stateOn" } else { "stateOff" });
    let wake = state.root.map_or("", |root| on_off(root.wake));
    let auto_launch = state
        .root
        .map_or("", |root| root.home_auto_launch.map_or("?", on_off));
    let mut entries = vec![
        Entry {
            heading: None,
            target: Target::HomeRow(0),
            content: CellContent {
                name: "Splendid as Home",
                value: Some(if known {
                    status.summary()
                } else {
                    "Needs root"
                }),
                desc: Some("Hold Home 1.5 s for LG Home · press Home 5 times to pause"),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("SAFETY NET"),
            target: Target::HomeRow(1),
            content: CellContent {
                name: "Safe mode",
                value: Some(safe),
                desc: Some(&safe_desc),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: None,
            target: Target::HomeRow(2),
            content: CellContent {
                name: "Version",
                value: Some(&version),
                desc: Some(&good),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: None,
            target: Target::HomeRow(3),
            content: CellContent {
                name: "Open LG Home now",
                value: None,
                desc: Some(if status.mounted {
                    "Splendid takes Home back when you open another app"
                } else {
                    "LG's own Home, as it was before Splendid"
                }),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("REMOTE DEBUGGING"),
            target: Target::HomeRow(4),
            content: CellContent {
                name: "Splendid server",
                value: Some(remote),
                desc: Some("Logs, status and recovery from a server at home"),
                chevron: true,
                checked: false,
                partial: false,
            },
        },
    ];
    // The TV's own updates can take root away, and Splendid as Home with it.
    let updates = splendid_protocol::settings::find("tv.block_updates");
    let updates_value = match (&state.tv, updates) {
        (Some(tv), Some(setting)) => tv.value(setting),
        _ => Some("…".to_owned()),
    };
    if let Some(setting) = updates {
        let at = entries.len() - 1;
        entries.insert(
            at,
            Entry {
                heading: Some("TV UPDATES"),
                target: Target::HomeRow(crate::state::HOME_BLOCK_UPDATES_ROW),
                content: CellContent {
                    name: setting.name,
                    value: updates_value.as_deref(),
                    desc: setting.description,
                    chevron: false,
                    checked: false,
                    partial: false,
                },
            },
        );
    }
    // What the TV opens when it turns on: the Homebrew Channel's root does this, so the rows
    // are there only with it. They sit above the TV's updates, as `State::home_rows` has them.
    if state.root.is_some() {
        let at = entries.len() - 2;
        entries.splice(
            at..at,
            [
                Entry {
                    heading: Some("AT POWER ON"),
                    target: Target::HomeRow(crate::state::HOME_WAKE_ROW),
                    content: CellContent {
                        name: "Open Splendid at power on",
                        value: Some(wake),
                        desc: Some("Instead of the last input or LG Home"),
                        chevron: false,
                        checked: false,
                        partial: false,
                    },
                },
                Entry {
                    heading: None,
                    target: Target::HomeRow(crate::state::HOME_AUTO_LAUNCH_ROW),
                    content: CellContent {
                        name: "LG Home Auto Launch",
                        value: Some(auto_launch),
                        desc: Some(
                            "Keep Off · LG: General › System › Additional Settings › Home Settings",
                        ),
                        chevron: false,
                        checked: false,
                        partial: false,
                    },
                },
            ],
        );
    }
    described_list(out, state, assets, entries);
}

fn playback_page(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::playback::Row;
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let summary = crate::playback::summary(&state.preferences.playback);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Playback",
        summary.as_str(),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let playback = &state.preferences.playback;
    let entries = Row::ALL
        .iter()
        .enumerate()
        .map(|(i, row)| Entry {
            heading: row.heading(),
            target: Target::PlaybackRow(i),
            content: CellContent {
                name: row.name(),
                value: Some(row.value(playback)),
                desc: Some(row.description()),
                chevron: false,
                checked: false,
                partial: false,
            },
        })
        .collect();
    described_list(out, state, assets, entries);
}

fn watching_page(out: &mut Scene, state: &State, assets: &Assets) {
    use crate::continue_watching::row;
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let on = state.addon_on(crate::addons::Addon::ContinueWatching);
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        "Continue watching",
        "Up to three unfinished titles of the Favorites app you are on, as that app orders them",
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let tv_youtube = if state.typing_target() == Some(Target::WatchingRow(row::TV_YOUTUBE)) {
        // YouTube's Link with TV code, as it is typed.
        state.youtube_tv_code.as_str()
    } else if state.root.is_none() {
        "Needs root"
    } else if state.continue_sources.youtube_local.is_empty() {
        "Not seen yet"
    } else {
        "Following"
    };
    let account = if state.preferences.youtube.linked() {
        "Signed in"
    } else {
        "Sign in"
    };
    let jellyfin = &state.preferences.jellyfin;
    let (server_value, server_desc) = if !state.addon_on(crate::addons::Addon::Jellyfin) {
        (
            "Add-on off".to_owned(),
            "Turn on the Jellyfin add-on to show these titles".to_owned(),
        )
    } else if jellyfin.linked() {
        let server = if jellyfin.server_name.is_empty() {
            "Signed in".to_owned()
        } else {
            jellyfin.server_name.clone()
        };
        (
            server,
            format!(
                "Signed in as {}. Their unfinished titles show on Home",
                jellyfin.user_name
            ),
        )
    } else {
        (
            "Sign in".to_owned(),
            "Litefin's Continue watching is on this server. Sign in once with a code".to_owned(),
        )
    };
    let entries = vec![
        Entry {
            heading: None,
            target: Target::WatchingRow(row::ON),
            content: CellContent {
                name: "On Home",
                value: Some(if on { "On" } else { "Off" }),
                desc: Some("Off: the row goes and nothing is recorded"),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("LITEFIN AND JELLYFIN"),
            target: Target::WatchingRow(row::JELLYFIN),
            content: CellContent {
                name: "Your Jellyfin server",
                value: Some(&server_value),
                desc: Some(&server_desc),
                chevron: !jellyfin.linked(),
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("YOUTUBE"),
            target: Target::WatchingRow(row::TV_YOUTUBE),
            content: CellContent {
                name: "This TV's YouTube app",
                value: Some(tv_youtube),
                desc: Some("Found while it plays. If not: OK, then YouTube's Link with TV code"),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: None,
            target: Target::WatchingRow(row::YOUTUBE_ACCOUNT),
            content: CellContent {
                name: "Your YouTube account",
                value: Some(account),
                desc: Some("Adds what you watched on other devices · unofficial, may stop working"),
                chevron: !state.preferences.youtube.linked(),
                checked: false,
                partial: false,
            },
        },
        Entry {
            heading: Some("HISTORY"),
            target: Target::WatchingRow(row::FORGET),
            content: CellContent {
                name: "Forget what was watched",
                value: None,
                desc: Some("Clears the apps used and the YouTube videos noted on this TV"),
                chevron: false,
                checked: false,
                partial: false,
            },
        },
    ];
    described_list(out, state, assets, entries);
}

fn youtube_link(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    sign_in_qr(
        out,
        assets,
        &state.youtube_qr,
        "Scan with your phone",
        "Sign in with the Google account you use on YouTube",
    );
    out.settings_sidebar_range = start..out.draw.len();
    let url = state
        .youtube_url
        .trim_start_matches("https://")
        .trim_start_matches("www.");
    let heading = if url.is_empty() {
        "Sign in to YouTube".to_owned()
    } else {
        format!("Go to {url}")
    };
    let block_y = TOP + 120.;
    out.text(
        &heading,
        Rect::new(RIGHT + S32, block_y, WIDTH - 2. * S32, 64.),
        TextStyle::new(44.)
            .display(true)
            .weight(600)
            .tracking(-0.01),
        WHITE,
        true,
    );
    out.text(
        "and enter this code",
        Rect::new(RIGHT + S32, block_y + 64., WIDTH - 2. * S32, 40.),
        text(27., 500, 0.),
        c(0xffffff, 0.78),
        true,
    );
    let code = state.youtube_code.as_deref().unwrap_or("");
    let code_rect = Rect::new(RIGHT + S32, block_y + 128., WIDTH - 2. * S32, 136.);
    out.shape(code_rect, 28., c(0xffffff, 0.085));
    out.border(code_rect, 28., 1., c(0xffffff, 0.15));
    out.text(
        code,
        Rect::new(code_rect.x, code_rect.y + 26., code_rect.w, 90.),
        TextStyle::new(72.).display(true).weight(600).tabular(),
        WHITE,
        true,
    );
    let hint_y = code_rect.y + code_rect.h + S32;
    out.text(
        "Then allow YouTube on TV. Splendid reads only your watch history",
        Rect::new(RIGHT + S32, hint_y, WIDTH - 2. * S32, 44.),
        text(25., 500, 0.),
        c(0xffffff, 0.78),
        true,
    );
    if let Some(status) = state.youtube_status.as_deref() {
        sign_in_status(
            out,
            state,
            assets,
            status,
            state.youtube_error,
            hint_y + 44. + S24,
        );
    }
    sign_in_buttons(
        out,
        state,
        [
            (Target::YouTubeNewCode, "New code"),
            (Target::YouTubeCancel, "Cancel"),
        ],
    );
}

fn tv_page(out: &mut Scene, state: &State, assets: &Assets, page: crate::home_care::TvPage) {
    use crate::home_care::{TvPage, TvPageRow};
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    // The page's name and what is in it, as its row in the section's menu says them.
    let row = crate::settings_hub::row(state, page.row());
    art_preview(
        out,
        state,
        assets,
        Art::for_section(state.section),
        &row.name,
        match page {
            TvPage::Apps => row.hint,
            _ if state.tv.as_ref().is_some_and(|t| t.root) => row.hint,
            _ if state.tv.is_none() => row.hint,
            _ => "Some controls need a rooted TV",
        },
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let tv = state.tv.clone().unwrap_or_default();
    let rows: Vec<(TvPageRow, Option<String>)> = crate::home_care::tv_page(page)
        .map(|row| {
            let value = match row {
                TvPageRow::Setting(setting) if !setting.tv_control() => {
                    Some(crate::shared_settings::label(state, setting))
                }
                TvPageRow::Setting(setting) if state.tv.is_none() => {
                    (!setting.is_action()).then(|| "…".into())
                }
                TvPageRow::Setting(setting) => tv.value(setting),
                TvPageRow::RunningApps => None,
            };
            (row, value)
        })
        .collect();
    let entries = rows
        .iter()
        .enumerate()
        .map(|(i, (row, value))| {
            let (heading, name, desc) = match row {
                TvPageRow::Setting(s) => (s.group, s.name, s.description),
                TvPageRow::RunningApps => (
                    None,
                    "Apps in memory",
                    Some("See and close apps kept in memory · also Back on Home"),
                ),
            };
            Entry {
                heading,
                target: Target::TvRow(i),
                content: CellContent {
                    name,
                    value: value.as_deref(),
                    desc,
                    chevron: matches!(row, TvPageRow::RunningApps),
                    checked: false,
                    partial: false,
                },
            }
        })
        .collect();
    described_list(out, state, assets, entries);
}

fn stacks_list(out: &mut Scene, state: &State, assets: &Assets) {
    let n = state.preferences.stacks.len();
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::Stacks,
        "Stacks",
        "Rows under Favorites, top to bottom",
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    clip_list(out);
    for (i, stack) in state.preferences.stacks.iter().enumerate() {
        let detail = crate::stacks::row_title(stack);
        cell(
            out,
            state,
            assets,
            Target::StackRow(i),
            scrolled_cell(state, i),
            CellContent {
                name: &stack.name,
                value: Some(if stack.show { &detail } else { "Hidden" }),
                desc: None,
                chevron: true,
                checked: false,
                partial: false,
            },
        );
    }
    cell(
        out,
        state,
        assets,
        Target::StackRow(n),
        scrolled_cell(state, n),
        CellContent {
            name: "Add Stack",
            value: None,
            desc: None,
            chevron: true,
            checked: false,
            partial: false,
        },
    );
    out.draw.push(Draw::Clip(None));
}

fn stack_add(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::Stacks,
        "Add Stack",
        "Choose where the row comes from",
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    for (i, (_, name, ready)) in crate::stacks::SOURCES.iter().enumerate() {
        cell(
            out,
            state,
            assets,
            Target::StackSource(i),
            list_cell(i),
            CellContent {
                name,
                value: Some(if *ready { "" } else { "Soon" }),
                desc: None,
                chevron: *ready,
                checked: false,
                partial: false,
            },
        );
    }
}

// 24px animated circular spinner; never confuse it with a standalone status dot.
fn pin_spinner(out: &mut Scene, x: f32, y: f32, state: &State, ink: Color) {
    spinner(out, x, y, state.panel_started, ink);
}

/// A 24 px circular spinner turning since `since`; still when `None` (reduced motion).
pub(super) fn spinner(
    out: &mut Scene,
    x: f32,
    y: f32,
    since: Option<std::time::Instant>,
    ink: Color,
) {
    let phase = since
        .map(|at| (at.elapsed().as_millis() / 95) as usize % 12)
        .unwrap_or(0);
    for i in 0..12 {
        let angle = (i as f32 / 12.) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let fade = ((i + 12 - phase) % 12) as f32;
        let alpha = 0.14 + 0.86 * (1. - fade / 12.).powf(2.);
        let dot = Rect::new(
            x + 12. + 9. * angle.cos() - 2.,
            y + 12. + 9. * angle.sin() - 2.,
            4.,
            4.,
        );
        out.shape(dot, 2., [ink[0], ink[1], ink[2], alpha]);
    }
}

/// Jellyfin sign-in (approved mockup 25.10): a large QR fills the left
/// column; the right one lists servers, then the Quick Connect code.
fn jellyfin_link(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let (title, detail) = &state.jellyfin_qr_caption;
    sign_in_qr(
        out,
        assets,
        &state.jellyfin_qr,
        if title.is_empty() { "Jellyfin" } else { title },
        if detail.is_empty() {
            "Looking for your server"
        } else {
            detail
        },
    );
    out.settings_sidebar_range = start..out.draw.len();

    let x = RIGHT + S32;
    let w = WIDTH - 2. * S32;
    let shown = state.jellyfin_servers.len().min(3);
    for (k, server) in state.jellyfin_servers.iter().take(shown).enumerate() {
        let selected = state.jellyfin_selected.as_deref() == Some(server.address.as_str());
        let host = server
            .address
            .trim_start_matches("http://")
            .trim_start_matches("https://");
        let detail = host.to_owned();
        let name = if server.name.is_empty() {
            "Jellyfin"
        } else {
            server.name.as_str()
        };
        cell(
            out,
            state,
            assets,
            Target::JellyfinServer(k),
            list_cell(k),
            CellContent {
                name,
                value: Some(&detail),
                desc: None,
                chevron: false,
                checked: selected,
                partial: false,
            },
        );
    }
    cell(
        out,
        state,
        assets,
        Target::JellyfinServer(shown),
        list_cell(shown),
        CellContent {
            name: "Enter address with your phone",
            value: None,
            desc: None,
            chevron: true,
            checked: false,
            partial: false,
        },
    );

    // Code, hint and status: one centred group under the rows.
    let center = RIGHT + WIDTH / 2.;
    let top = list_cell(shown + 1).y + S16;
    let actions_y = TOP + MAX_HEIGHT - S32 - 84.;
    let tile_w = 96.;
    let tile_h = 124.;
    let gap = S16;
    let group_h = tile_h + S24 + 76. + S24 + 44.;
    let group_y = top + ((actions_y - S24 - top) - group_h).max(0.) / 2.;
    if let Some(code) = state.jellyfin_code.as_deref() {
        let digits = code.chars().collect::<Vec<_>>();
        let n = digits.len().max(1) as f32;
        let x0 = center - (n * tile_w + (n - 1.) * gap) / 2.;
        for (k, digit) in digits.iter().enumerate() {
            let r = Rect::new(x0 + k as f32 * (tile_w + gap), group_y, tile_w, tile_h);
            out.shape(r, 22., c(0xffffff, 0.085));
            out.border(r, 22., 1., c(0xffffff, 0.15));
            out.text(
                digit.to_string(),
                Rect::new(r.x, r.y + 18., r.w, 90.),
                TextStyle::new(76.).display(true).weight(600).tabular(),
                WHITE,
                true,
            );
        }
        out.text(
            "Scan the QR, or open Jellyfin › Profile › Quick Connect\nand enter this code. Splendid signs in by itself.",
            Rect::new(x, group_y + tile_h + S24, w, 76.),
            text(25., 500, 0.).leading(1.5),
            c(0xffffff, 0.78),
            true,
        );
    }
    if let Some(status) = state.jellyfin_status.as_deref() {
        let status_y = if state.jellyfin_code.is_some() {
            group_y + tile_h + S24 + 76. + S24
        } else {
            group_y + group_h / 2. - 22.
        };
        sign_in_status(out, state, assets, status, state.jellyfin_error, status_y);
    }
    sign_in_buttons(
        out,
        state,
        [
            (Target::JellyfinNewCode, "New code"),
            (Target::JellyfinCancel, "Cancel"),
        ],
    );
}

/// Splendid as Home › Splendid server: the server this TV is connected to (with Disconnect), or
/// the servers found and the code to approve on the server's page.
fn server_link(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    let link = &state.server_link;
    let connected = state.server_connected();
    art_preview(
        out,
        state,
        assets,
        Art::System,
        "Splendid server",
        if connected.is_some() {
            "Logs, status and recovery from your server"
        } else {
            "Approve this TV on your server's page"
        },
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();

    if let Some(url) = connected {
        let desc = format!(
            "Connected to {} · also remove the TV on the server's page",
            crate::server_link::host(&url)
        );
        described_list(
            out,
            state,
            assets,
            vec![Entry {
                heading: None,
                target: Target::ServerRow(0),
                content: CellContent {
                    name: "Disconnect",
                    value: None,
                    desc: Some(&desc),
                    chevron: false,
                    checked: false,
                    partial: false,
                },
            }],
        );
        return;
    }

    let x = RIGHT + S32;
    let w = WIDTH - 2. * S32;
    let shown = link.servers.len().min(3);
    for (k, server) in link.servers.iter().take(shown).enumerate() {
        cell(
            out,
            state,
            assets,
            Target::ServerRow(k),
            list_cell(k),
            CellContent {
                name: "Splendid server",
                value: Some(server.host()),
                desc: None,
                chevron: false,
                checked: link.selected.as_deref() == Some(server.url.as_str()),
                partial: false,
            },
        );
    }

    // Code, hint and status: one centred group under the rows (as on the Jellyfin page).
    let center = RIGHT + WIDTH / 2.;
    let top = list_cell(shown).y + S16;
    let actions_y = TOP + MAX_HEIGHT - S32 - 84.;
    let tile_w = 96.;
    let tile_h = 124.;
    let gap = S16;
    let group_h = tile_h + S24 + 76. + S24 + 44.;
    let group_y = top + ((actions_y - S24 - top) - group_h).max(0.) / 2.;
    let code = link.code();
    if let Some(code) = code {
        let digits = code.chars().collect::<Vec<_>>();
        let n = digits.len().max(1) as f32;
        let x0 = center - (n * tile_w + (n - 1.) * gap) / 2.;
        for (k, digit) in digits.iter().enumerate() {
            let r = Rect::new(x0 + k as f32 * (tile_w + gap), group_y, tile_w, tile_h);
            out.shape(r, 22., c(0xffffff, 0.085));
            out.border(r, 22., 1., c(0xffffff, 0.15));
            out.text(
                digit.to_string(),
                Rect::new(r.x, r.y + 18., r.w, 90.),
                TextStyle::new(76.).display(true).weight(600).tabular(),
                WHITE,
                true,
            );
        }
        out.text(
            "On your server's page, approve the TV that shows\nthis code. Splendid connects by itself.",
            Rect::new(x, group_y + tile_h + S24, w, 76.),
            text(25., 500, 0.).leading(1.5),
            c(0xffffff, 0.78),
            true,
        );
    }
    if let Some(status) = link.status.as_deref() {
        let status_y = if code.is_some() {
            group_y + tile_h + S24 + 76. + S24
        } else {
            group_y + group_h / 2. - 22.
        };
        sign_in_status(out, state, assets, status, link.error, status_y);
    }
    sign_in_buttons(
        out,
        state,
        [
            (Target::ServerSearch, "Look again"),
            (Target::ServerCancel, "Cancel"),
        ],
    );
}

/// Large QR (left column) and a two-button row shared by the media-server
/// sign-in pages.
fn sign_in_qr(out: &mut Scene, assets: &Assets, modules: &[Vec<bool>], title: &str, detail: &str) {
    // No QR yet (searching): only the caption, centred, no empty square.
    let qr = if modules.is_empty() { -S32 } else { 432. };
    let group_h = qr + S32 + 44. + S8 + 40.;
    let y = TOP + (MAX_HEIGHT - group_h) / 2.;
    let x = LEFT + (LEFT_W - qr) / 2.;
    if !modules.is_empty() {
        crate::phone_link::draw_qr(out, modules, Rect::new(x, y, qr, qr));
    }
    let w = LEFT_W - 2. * S24;
    out.text(
        trunc(assets, title, text(31., 600, 0.), w),
        Rect::new(LEFT + S24, y + qr + S32, w, 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        trunc(assets, detail, text(25., 500, 0.), w),
        Rect::new(LEFT + S24, y + qr + S32 + 44. + S8, w, 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
}

fn sign_in_status(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    status: &str,
    error: bool,
    y: f32,
) {
    let w = WIDTH - 2. * S32;
    let center = RIGHT + WIDTH / 2.;
    let style = text(27., 600, 0.);
    let ink = if error {
        c(0xff6961, 1.)
    } else {
        c(0xffffff, 0.85)
    };
    let icon = if error { 0. } else { 36. };
    let status = trunc(assets, status, style, w - icon);
    let text_w = assets.width(&status, style).min(w - icon);
    let text_x = center - (text_w + icon) / 2. + icon;
    if !error {
        pin_spinner(out, text_x - 36., y + 10., state, ink);
    }
    out.text(
        &status,
        Rect::new(text_x, y, text_w + 2., 44.),
        style,
        ink,
        false,
    );
}

fn sign_in_buttons(out: &mut Scene, state: &State, buttons: [(Target, &str); 2]) {
    let x = RIGHT + S32;
    let w = WIDTH - 2. * S32;
    let actions_y = TOP + MAX_HEIGHT - S32 - 84.;
    let button_w = (w - S24) / 2.;
    for (k, (target, label)) in buttons.into_iter().enumerate() {
        let rect = Rect::new(x + k as f32 * (button_w + S24), actions_y, button_w, 84.);
        let level = state.focus_level(&target);
        let ink = super::movie_view::two_state(out, state, rect, 42., level);
        out.text(
            label,
            Rect::new(rect.x, rect.y + 20., rect.w, 46.),
            text(31., 650, 0.),
            ink,
            true,
        );
        out.control(target, rect, false);
    }
}

/// Plex sign-in (approved mockup 25.10): QR left, plex.tv/link code right.
fn plex_link(out: &mut Scene, state: &State, assets: &Assets) {
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    sign_in_qr(
        out,
        assets,
        &state.plex_qr,
        "Scan with your phone",
        "The code is filled in for you",
    );
    out.settings_sidebar_range = start..out.draw.len();

    let center = RIGHT + WIDTH / 2.;
    let tile_w = 152.;
    let tile_h = 192.;
    let gap = S24;
    let actions_y = TOP + MAX_HEIGHT - S32 - 84.;
    let block_h = 64. + S32 + tile_h + S32 + 44. + S24 + 44.;
    let block_y = TOP + (actions_y - S24 - TOP - block_h) / 2.;
    out.text(
        "Go to plex.tv/link and enter",
        Rect::new(RIGHT + S32, block_y, WIDTH - 2. * S32, 64.),
        TextStyle::new(44.)
            .display(true)
            .weight(600)
            .tracking(-0.01),
        WHITE,
        true,
    );
    let tile_y = block_y + 64. + S32;
    let code = state.plex_code.as_deref().unwrap_or("");
    let letters = code.chars().collect::<Vec<_>>();
    let n = 4usize.max(letters.len());
    let x0 = center - (n as f32 * tile_w + (n - 1) as f32 * gap) / 2.;
    for k in 0..n {
        let r = Rect::new(x0 + k as f32 * (tile_w + gap), tile_y, tile_w, tile_h);
        out.shape(r, 28., c(0xffffff, 0.085));
        out.border(r, 28., 1., c(0xffffff, 0.15));
        let letter = letters.get(k).map(|l| l.to_string()).unwrap_or_default();
        out.text(
            &letter,
            Rect::new(r.x, r.y + 26., r.w, 140.),
            TextStyle::new(120.).display(true).weight(600).tabular(),
            WHITE,
            true,
        );
    }
    let hint_y = tile_y + tile_h + S32;
    out.text(
        "Sign in to Plex and press Link. The code works 15 minutes",
        Rect::new(RIGHT + S32, hint_y, WIDTH - 2. * S32, 44.),
        text(25., 500, 0.),
        c(0xffffff, 0.78),
        true,
    );
    if let Some(status) = state.plex_status.as_deref() {
        sign_in_status(
            out,
            state,
            assets,
            status,
            state.plex_error,
            hint_y + 44. + S24,
        );
    }
    sign_in_buttons(
        out,
        state,
        [
            (Target::PlexNewCode, "New code"),
            (Target::PlexCancel, "Cancel"),
        ],
    );
}

fn stack_config(out: &mut Scene, state: &State, assets: &Assets, i: usize) {
    let Some(stack) = state.preferences.stacks.get(i) else {
        return;
    };
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::Stacks,
        &stack.name,
        crate::stacks::source_name(&stack.source),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    let n = state.preferences.stacks.len();
    if crate::stacks::compact(&stack.source) {
        let jellyfin = stack.source == "jellyfin";
        let category = crate::stacks::collection_label(stack);
        let account = if stack.source == "plex" {
            format!(
                "{} · {}",
                state.preferences.plex.user_name, state.preferences.plex.server_name
            )
        } else {
            format!(
                "{} · {}",
                state.preferences.jellyfin.user_name, state.preferences.jellyfin.server_name
            )
        };
        let jellyfin = jellyfin || stack.source == "plex";
        let rows = [
            (
                if jellyfin { "Row" } else { "Category" },
                Some(category.as_str()),
                true,
            ),
            ("Card shape", Some(stack.shape.label()), true),
            (
                "Show on Home",
                Some(if stack.show { "On" } else { "Off" }),
                false,
            ),
            ("Move up", if i == 0 { Some("Top") } else { None }, false),
            (
                "Move down",
                if i + 1 == n { Some("Bottom") } else { None },
                false,
            ),
            if jellyfin {
                ("Sign out", Some(account.as_str()), false)
            } else {
                (
                    "Unpair Splendid",
                    Some("Delete Splendid credentials"),
                    false,
                )
            },
            ("Remove", None, false),
        ];
        for (k, (name, value, chevron)) in rows.into_iter().enumerate() {
            cell(
                out,
                state,
                assets,
                Target::StackOpt(k),
                list_cell(k),
                CellContent {
                    name,
                    value,
                    desc: None,
                    chevron,
                    checked: false,
                    partial: false,
                },
            );
        }
        return;
    }
    let collection = crate::stacks::collection_label(stack);
    let rows: [(&str, Option<&str>, bool); 7] = [
        ("Collection", Some(&collection), true),
        ("Card shape", Some(stack.shape.label()), true),
        ("Card shape", Some(stack.shape.label()), true),
        (
            "Show on Home",
            Some(if stack.show { "On" } else { "Off" }),
            false,
        ),
        ("Move up", if i == 0 { Some("Top") } else { None }, false),
        (
            "Move down",
            if i + 1 == n { Some("Bottom") } else { None },
            false,
        ),
        ("Remove", None, false),
    ];
    for (k, (name, value, chevron)) in rows.into_iter().enumerate() {
        cell(
            out,
            state,
            assets,
            Target::StackOpt(k),
            list_cell(k),
            CellContent {
                name,
                value,
                desc: None,
                chevron,
                checked: false,
                partial: false,
            },
        );
    }
}

/// Choice list of one stack option: 0 collection, 1 type, 2 card shape.
fn stack_choices(out: &mut Scene, state: &State, assets: &Assets, i: usize, mode: u8) {
    use crate::stacks::CardShape;
    let Some(stack) = state.preferences.stacks.get(i) else {
        return;
    };
    panels(out, MAX_HEIGHT);
    let start = out.draw.len();
    art_preview(
        out,
        state,
        assets,
        Art::Stacks,
        &stack.name,
        crate::stacks::source_name(&stack.source),
        MAX_HEIGHT,
    );
    out.settings_sidebar_range = start..out.draw.len();
    clip_list(out);
    if mode == 2 {
        for (k, choice) in CardShape::ALL.iter().enumerate() {
            cell(
                out,
                state,
                assets,
                Target::StackPick(k),
                scrolled_cell(state, k),
                CellContent {
                    name: choice.label(),
                    value: Some(choice.hint()),
                    desc: None,
                    chevron: false,
                    checked: stack.shape == *choice,
                    partial: false,
                },
            );
        }
    } else {
        for (k, (id, label)) in crate::stacks::collection_choices(state, i)
            .iter()
            .enumerate()
        {
            cell(
                out,
                state,
                assets,
                Target::StackPick(k),
                scrolled_cell(state, k),
                CellContent {
                    name: label,
                    value: None,
                    desc: None,
                    chevron: false,
                    checked: stack.collection == *id,
                    partial: false,
                },
            );
        }
    }
    out.draw.push(Draw::Clip(None));
}

fn category(out: &mut Scene, state: &State, assets: &Assets, group: usize) {
    let groups = state.video_groups_for_filter(0);
    let Some((_src, _name, items)) = groups.get(group) else {
        return;
    };
    glass(out, Rect::new(LEFT, TOP, 1920. - 2. * EDGE, MAX_HEIGHT));
    let catalog = crate::video_catalog::all();
    let count = items
        .iter()
        .filter(|&&i| !state.preferences.video_excluded.contains(&catalog[i].id))
        .count();
    out.text(
        format!("{count} of {} selected", items.len()),
        Rect::new(
            LEFT + S24 + BACK_SIZE + S16,
            TOP + S24 + (BACK_SIZE - 42.) / 2.,
            620.,
            42.,
        ),
        text(29., 500, 0.),
        WHITE,
        false,
    );
    // What OK does here: it changes with the wallpaper's type.
    out.text(
        if state.preferences.background == "video" {
            "OK adds or removes a clip. Hold OK plays it now."
        } else {
            "OK plays a clip as your wallpaper."
        },
        Rect::new(
            LEFT + S24 + BACK_SIZE + S16 + 340.,
            TOP + S24 + (BACK_SIZE - 38.) / 2.,
            1000.,
            38.,
        ),
        text(25., 500, 0.),
        c(0xffffff, 0.70),
        false,
    );
    // A 56px Select All control with vertically and horizontally centred copy.
    // The regular 80px list-cell renderer cannot be used for this short button.
    let target = Target::VideoSelectAll(group);
    let button = Rect::new(1920. - EDGE - S24 - 270., TOP + S24, 270., BACK_SIZE);
    let (focused, t) = focus(state, &target, button, 0.04);
    out.shape(button, CELL_RADIUS, c(0xffffff, 0.10));
    let ink = focus_fill(out, state, focused, CELL_RADIUS, t);
    out.text(
        if count == items.len() {
            "Deselect All"
        } else {
            "Select All"
        },
        Rect::new(button.x, button.y + S8, button.w, 40.),
        text(29., 500, 0.),
        blend(WHITE, ink, t),
        true,
    );
    out.control(target, button, true);
    out.draw.push(Draw::Clip(Some(Rect::new(
        LEFT + S8,
        TOP + 96.,
        1920. - 2. * EDGE - S16,
        MAX_HEIGHT - 96. - S8,
    ))));
    for (pos, index) in items.iter().enumerate() {
        let x = LEFT + S24 + (pos % 4) as f32 * (408. + S16);
        let y = TOP + 112. + (pos / 4) as f32 * (230. + S48) - state.scroll;
        out.control(
            Target::VideoPick(*index),
            Rect::new(x, y, 408., 230. + S48),
            true,
        );
        if !(TOP - 300. ..=TOP + MAX_HEIGHT).contains(&y) {
            continue;
        }
        let r = Rect::new(x, y, 408., 230.);
        let (r, t) = focus(state, &Target::VideoPick(*index), r, 0.06);
        let selected = !state
            .preferences
            .video_excluded
            .contains(&catalog[*index].id);
        if t > 0. {
            out.shadow(r, MEDIA_RADIUS, S24, S8, t * 0.35);
        }
        let path = assets.path(format!("video-thumbnails/{index}.jpg"));
        if selected {
            out.image(path, r, MEDIA_RADIUS, false);
        } else {
            out.draw.push(Draw::TintedImage(
                path,
                r,
                MEDIA_RADIUS,
                false,
                [1., 1., 1., 0.45],
            ));
        }
        // Focus wears the accent ring, like every card (never white).
        out.focus_ring(r, MEDIA_RADIUS, t, state);
        dot(
            out,
            state,
            r.x + r.w - 48.,
            r.y + S8,
            selected,
            false,
            false,
        );
        out.text(
            trunc(assets, &catalog[*index].name, text(25., 600, 0.), 408.),
            Rect::new(x, y + 230. + S8, 408., 40.),
            text(25., 600, 0.),
            WHITE,
            false,
        );
    }
    out.draw.push(Draw::Clip(Some(Rect::new(
        64.,
        0.,
        1792.,
        state.main_bottom(),
    ))));
}
pub(super) fn render(out: &mut Scene, state: &State, assets: &Assets) {
    match state.settings_level {
        SettingsLevel::Root => root(out, state, assets),
        SettingsLevel::Widgets(page) => widgets_settings::render(out, state, assets, page),
        SettingsLevel::HeadingFonts => font_gallery(out, state, assets, true),
        SettingsLevel::TextFonts => font_gallery(out, state, assets, false),
        SettingsLevel::UiResolution => ui_resolution_gallery(out, state, assets),
        SettingsLevel::Section if state.section == 1 => wallpaper(out, state, assets),
        SettingsLevel::Section if crate::settings_hub::is_hub(state.section) => {
            hub(out, state, assets)
        }
        SettingsLevel::Section if state.section == crate::state::APPEARANCE_SECTION => {
            appearance(out, state, assets)
        }
        SettingsLevel::Section if state.section == crate::state::STACKS_SECTION => {
            stacks_list(out, state, assets)
        }
        SettingsLevel::StackAdd => stack_add(out, state, assets),
        SettingsLevel::Addons => addons_page(out, state, assets),
        SettingsLevel::HomeTakeover => home_page(out, state, assets),
        SettingsLevel::Tv(page) => tv_page(out, state, assets, page),
        SettingsLevel::TvStatus => tv_status::render(out, state, assets),
        SettingsLevel::RemoteButtons => remote_buttons::render(out, state, assets),
        SettingsLevel::Pick(id) => pick::render(out, state, assets, id),
        SettingsLevel::Privacy => privacy::render(out, state, assets),
        SettingsLevel::Game => game::render(out, state, assets),
        SettingsLevel::Ambient => ambient::render(out, state, assets),
        SettingsLevel::ScreenTime => screen_time::render(out, state, assets),
        SettingsLevel::ServiceMenu => service_menu::render(out, state, assets),
        SettingsLevel::Screensaver => screensaver::render(out, state, assets),
        SettingsLevel::Playback => playback_page(out, state, assets),
        SettingsLevel::Watching => watching_page(out, state, assets),
        SettingsLevel::YouTubeLink => youtube_link(out, state, assets),
        SettingsLevel::JellyfinLink => jellyfin_link(out, state, assets),
        SettingsLevel::ServerLink => server_link(out, state, assets),
        SettingsLevel::PlexLink => plex_link(out, state, assets),
        SettingsLevel::StackConfig(i) => stack_config(out, state, assets, i),
        SettingsLevel::StackCollection(i) => stack_choices(out, state, assets, i, 0),
        SettingsLevel::StackShape(i) => stack_choices(out, state, assets, i, 2),
        SettingsLevel::WallpaperVideos => videos(out, state, assets),
        SettingsLevel::WallpaperCategory(group) => category(out, state, assets, group),
        SettingsLevel::WallpaperType => {
            panels(out, PREVIEW_MIN);
            let preview_start = out.draw.len();
            // The preview follows focus: the photo, or the clip, Home would show.
            let video = state.focus == Target::WallpaperTab(1)
                || (state.focus != Target::WallpaperTab(0)
                    && state.preferences.background == "video");
            if video {
                let clip = crate::video_catalog::all()
                    .get(state.preferences.video_index)
                    .map_or("", |v| v.name.trim());
                wallpaper_preview(
                    out,
                    state,
                    assets,
                    Some(super::video_still_path(
                        assets,
                        state.preferences.video_index,
                    )),
                    "Video",
                    clip,
                    PREVIEW_MIN,
                );
            } else {
                let (id, _) = BACKGROUNDS[state.photo_choice()];
                wallpaper_preview(
                    out,
                    state,
                    assets,
                    Some(photo_path(assets, id)),
                    "Photo",
                    state.preferences.language.wallpaper(id),
                    PREVIEW_MIN,
                );
            }
            out.settings_sidebar_range = preview_start..out.draw.len();
            for (i, name) in ["Photo", "Video"].into_iter().enumerate() {
                cell(
                    out,
                    state,
                    assets,
                    Target::WallpaperTab(i),
                    list_cell(i),
                    CellContent {
                        name,
                        value: None,
                        desc: None,
                        chevron: false,
                        checked: (state.preferences.background == "video") == (i == 1),
                        partial: false,
                    },
                );
            }
        }
        SettingsLevel::WallpaperPhotos => photos(out, state, assets),
        _ => {}
    }
    back_button(out, state, assets);
}
