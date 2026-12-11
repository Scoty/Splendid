//! Setup (see setup.rs): one step at a time over a frosted Home, laid out like Settings. The
//! step's question at the top; under it the left glass shows a preview of only this step's
//! setting as Home will show it (the option in focus, else the one chosen), the right glass
//! holds its choices as Settings rows; Back and Continue at the bottom. The favorite apps step
//! needs the width for its grid: its preview is a tray with the Home row above the grid. Home
//! Assistant's step shows its sign-in QR code there until it is signed in. The privacy step
//! lists what the root helper found, then what LG collects and LG's ad servers, as a list that
//! keeps the row in focus in view; its preview is the row in focus and what it does. Splendid as
//! Home, the last step on a rooted TV, previews what the Home button will open.
use super::movie_view::{BUTTON_H, Button, button, button_width, two_state};
use super::tvos_settings_view::{self, CellContent, LEFT, LEFT_W, PANEL_RADIUS, RIGHT, WIDTH};
use super::*;
use crate::setup::{
    CARD_H, CARD_W, CLOSE_TIME, COLUMNS, GRID_BOTTOM, GRID_LEFT, GRID_TOP, HOME_ROW, PITCH_X,
    PITCH_Y, PLACES, Setup, Step,
};
use crate::weather_phrases::GreetingStyle;

const TITLE_Y: f32 = 150.;
const HINT_Y: f32 = 240.;
/// The two glass panels, at Settings' columns.
const PANEL_TOP: f32 = 312.;
const PANEL_H: f32 = 592.;
/// Rows in the right panel, as in Settings.
const ROW_X: f32 = RIGHT + 32.;
const ROW_W: f32 = WIDTH - 64.;
const ROW_TOP: f32 = PANEL_TOP + 32.;
const ROW_H: f32 = 80.;
const ROW_STEP: f32 = 92.;
/// The preview's stage in the left panel, and its caption under it.
const STAGE: Rect = Rect::new(LEFT + 32., PANEL_TOP + 32., LEFT_W - 64., 382.);
const CAPTION_Y: f32 = PANEL_TOP + PANEL_H - 154.;
const BUTTONS_Y: f32 = 944.;
const PILL_H: f32 = 64.;
/// Favorite apps: the Home row at two thirds of its size, in a tray above the grid.
const TRAY: Rect = Rect::new(LEFT, 296., 1920. - 2. * LEFT, 136.);
const SLOT_X: f32 = 376.;
const SLOT_W: f32 = CARD_W * 2. / 3.;
const SLOT_H: f32 = CARD_H * 2. / 3.;
const SLOT_PITCH: f32 = PITCH_X * 2. / 3.;
const SLOT_RADIUS: f32 = 14.;

pub(super) fn setup_page(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let reduced = state.preferences.reduced_motion;
    if let Some((closing, closed)) = &state.setup_closing {
        let t = 1. - motion::progress(closed.elapsed().as_secs_f32(), CLOSE_TIME);
        if t > 0. && !reduced {
            let controls = out.controls.len();
            let start = out.draw.len();
            draw(out, state, assets, closing, now, false);
            out.fade(start, t, 1.);
            out.controls.truncate(controls);
        }
    }
    if let Some(setup) = state.setup.as_ref() {
        let start = out.draw.len();
        draw(out, state, assets, setup, now, true);
        let t = setup.open_progress();
        if !reduced && t < 1. {
            out.fade(start, t, 1.);
        }
    }
}

fn draw(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    setup: &Setup,
    now: OffsetDateTime,
    live: bool,
) {
    if live {
        // Nothing behind the setup can be reached while it is open.
        out.controls.clear();
    }
    let screen = Rect::new(0., 0., 1920., 1080.);
    out.shape(screen, 0., c(0x050607, 0.62));
    out.glass_on_scrim(screen, 0., 0.4);
    if live {
        out.modal = Some(screen);
    }
    let reduced = state.preferences.reduced_motion;
    let language = state.preferences.language;
    let (number, total) = state.setup_position(setup.step);
    // One step opened alone from Settings has no place in a sequence.
    if setup.step != Step::Welcome && setup.only.is_none() {
        let label = language.format(
            "setupStep",
            &[("n", &number.to_string()), ("total", &total.to_string())],
        );
        out.text(
            label,
            Rect::new(0., 60., 1920., 32.),
            text(22., 600, 0.04),
            c(0xffffff, 0.6),
            true,
        );
        progress_dots(out, state, number, total);
    }
    // The glass stays put from step to step; it only fades between the panels and the
    // favorites tray.
    let t = setup.step_progress();
    let frames = out.draw.len();
    if setup.step == Step::Favorites {
        frame(out, TRAY);
    } else {
        frame(out, Rect::new(LEFT, PANEL_TOP, LEFT_W, PANEL_H));
        frame(out, Rect::new(RIGHT, PANEL_TOP, WIDTH, PANEL_H));
    }
    let switched = setup.step == Step::Favorites
        || (!setup.forward && state.setup_neighbour(setup.step, true) == Some(Step::Favorites))
        || (setup.forward && state.setup_neighbour(setup.step, false) == Some(Step::Favorites));
    if switched && !reduced && t < 1. {
        out.fade(frames, t, 1.);
    }
    let start = out.draw.len();
    match setup.step {
        Step::Welcome => welcome(out, state, assets),
        Step::Sounds => sounds(out, state, assets),
        Step::Greeting => greeting(out, state, assets),
        Step::Clock => clock(out, state, assets, now),
        Step::Weather => weather(out, state, assets),
        Step::HomeAssistant => home_assistant(out, state, assets),
        Step::Unwanted => unwanted(out, state, assets),
        Step::Favorites => favorites(out, state, assets, setup),
        Step::Home => home(out, state, assets),
    }
    let preview_start = out.draw.len();
    preview(out, state, assets, setup.step, now);
    let p = setup.preview_progress();
    if p < 1. {
        out.fade(preview_start, 0.35 + 0.65 * p, 1.);
    }
    // A new step glides in from the side it was asked from; the buttons stay put.
    if !reduced && t < 1. {
        let side = if setup.forward { 1. } else { -1. };
        motion::transform_group(&mut out.draw[start..], side * 40. * (1. - t), 0., t);
    }
    buttons(out, state, assets, setup.step);
}

/// A glass panel as in Settings, on the setup's own frost: a light fill, no second blur.
fn frame(out: &mut Scene, r: Rect) {
    out.shadow(r, PANEL_RADIUS, 24., 8., 0.18);
    out.shape(r, PANEL_RADIUS, c(0xffffff, 0.06));
    out.border(r, PANEL_RADIUS, 1., c(0xffffff, 0.08));
}

/// Where the step is: a dot per step, the current one long and in the accent.
fn progress_dots(out: &mut Scene, state: &State, current: usize, total: usize) {
    let (dot, long, gap) = (10., 32., 10.);
    let width = (total - 1) as f32 * (dot + gap) + long;
    let mut x = (1920. - width) / 2.;
    for n in 1..=total {
        let w = if n == current { long } else { dot };
        let rect = Rect::new(x, 104., w, dot);
        if n == current {
            accent_fill(out, rect, dot / 2., state);
        } else {
            out.shape(
                rect,
                dot / 2.,
                c(0xffffff, if n < current { 0.7 } else { 0.25 }),
            );
        }
        x += w + gap;
    }
}

fn title(out: &mut Scene, assets: &Assets, title: &str, hint: &str) {
    out.text(
        title,
        Rect::new(0., TITLE_Y, 1920., 84.),
        heading_fixed(assets, 60., 700).tracking(-0.02),
        WHITE,
        true,
    );
    // Two lines at most, in a translation that runs long.
    out.text(
        hint,
        Rect::new(240., HINT_Y, 1440., 90.),
        text(30., 500, 0.),
        c(0xffffff, 0.72),
        true,
    );
}

/// A row of the right panel, as in Settings.
fn row(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    target: Target,
    y: f32,
    h: f32,
    content: CellContent,
) {
    tvos_settings_view::cell(
        out,
        state,
        assets,
        target,
        Rect::new(ROW_X, y, ROW_W, h),
        content,
    );
}

fn welcome(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupWelcome"),
        language.t("setupWelcomeHint"),
    );
    // Each language in its own words.
    for (index, option) in Language::ALL.iter().enumerate() {
        row(
            out,
            state,
            assets,
            Target::SetupChoice(index),
            ROW_TOP + index as f32 * ROW_STEP,
            ROW_H,
            CellContent {
                name: option.name(),
                value: None,
                desc: None,
                chevron: false,
                checked: *option == language,
                partial: false,
            },
        );
    }
}

/// A centred row of pills; the chosen one has the accent edge and a check.
fn pills(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    center: f32,
    y: f32,
    options: &[(Target, &str, bool)],
    style: TextStyle,
) {
    let gap = 16.;
    let check = 28. + 10.;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label, selected)| {
            label_width(assets, label, style).ceil() + 56. + if *selected { check } else { 0. }
        })
        .collect();
    let total = widths.iter().sum::<f32>() + gap * (widths.len() as f32 - 1.);
    let mut x = center - total / 2.;
    for ((target, label, selected), w) in options.iter().zip(widths) {
        let rect = Rect::new(x, y, w, PILL_H);
        let level = state.focus_level(target);
        let ink = two_state(out, state, rect, PILL_H / 2., level);
        if *selected && level < 0.5 {
            accent_outline(out, state, rect, PILL_H / 2.);
        }
        let mut label_x = x + 28.;
        if *selected {
            out.icon(
                assets,
                "check",
                Rect::new(label_x, y + (PILL_H - 28.) / 2., 28., 28.),
                ink,
            );
            label_x += check;
        }
        out.text(
            *label,
            line_box(
                Rect::new(label_x, y, w - (label_x - x) - 20., PILL_H),
                style,
            ),
            style,
            ink,
            false,
        );
        out.control(target.clone(), rect, false);
        x += w + gap;
    }
}

/// A label's width. The width table knows Latin letters only, and guesses a Chinese one half
/// as wide as it is: those count as a whole em here.
fn label_width(assets: &Assets, label: &str, style: TextStyle) -> f32 {
    let wide = label.chars().filter(|c| *c >= '\u{2e80}').count() as f32;
    assets.width(label, style) + wide * 0.47 * style.size
}

/// Words of `value` in at most `lines` lines of `width`; the last one cut with an ellipsis.
pub(super) fn wrap(
    assets: &Assets,
    value: &str,
    style: TextStyle,
    width: f32,
    lines: usize,
) -> Vec<String> {
    let mut out: Vec<String> = vec![String::new()];
    let mut words = value.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let last = out.last().cloned().unwrap_or_default();
        let candidate = if last.is_empty() {
            word.to_owned()
        } else {
            format!("{last} {word}")
        };
        if assets.width(&candidate, style) <= width || last.is_empty() {
            *out.last_mut().unwrap() = candidate;
        } else if out.len() < lines {
            out.push(word.to_owned());
        } else {
            let rest: Vec<&str> = std::iter::once(word).chain(words).collect();
            let full = format!("{last} {}", rest.join(" "));
            *out.last_mut().unwrap() =
                tvos_settings_view::ellipsis_for_smart(assets, &full, style, width);
            break;
        }
    }
    out
}

fn sounds(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupSoundsTitle"),
        language.t("setupSoundsHint"),
    );
    for (index, (name, desc, on)) in [
        (language.t("stateOn"), language.t("setupSoundsOnDesc"), true),
        (
            language.t("stateOff"),
            language.t("setupSoundsOffDesc"),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        row(
            out,
            state,
            assets,
            Target::SetupChoice(index),
            ROW_TOP + index as f32 * 116.,
            104.,
            CellContent {
                name,
                value: None,
                desc: Some(desc),
                chevron: false,
                checked: state.preferences.ui_sounds == on,
                partial: false,
            },
        );
    }
}

fn greeting(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupGreetingTitle"),
        language.t("setupGreetingHint"),
    );
    let rude = state.preferences.greeting_style == GreetingStyle::Rude;
    for (index, (name, desc, chosen)) in [
        ("Classic", language.t("setupClassicDesc"), !rude),
        ("Rude", language.t("setupRudeDesc"), rude),
    ]
    .into_iter()
    .enumerate()
    {
        row(
            out,
            state,
            assets,
            Target::SetupChoice(index),
            ROW_TOP + index as f32 * 116.,
            104.,
            CellContent {
                name,
                value: None,
                desc: Some(desc),
                chevron: false,
                checked: chosen,
                partial: false,
            },
        );
    }
    // The name the greeting adds ("Good evening, Ana.").
    let typing = state.text_input_active() && state.keyboard_field == TextField::Name;
    let value = if typing {
        state.greeting_name_draft.clone()
    } else if state.preferences.greeting_name.trim().is_empty() {
        language.t("setupNameHint").to_owned()
    } else {
        state.preferences.greeting_name.clone()
    };
    row(
        out,
        state,
        assets,
        Target::SetupName,
        ROW_TOP + 232.,
        ROW_H,
        CellContent {
            name: language.t("setupName"),
            value: Some(&value),
            desc: None,
            chevron: true,
            checked: false,
            partial: false,
        },
    );
}

fn clock(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupClockTitle"),
        language.t("setupClockHint"),
    );
    for (index, hour_24) in [false, true].into_iter().enumerate() {
        let sample = language.clock(now, hour_24, state.preferences.show_seconds);
        row(
            out,
            state,
            assets,
            Target::SetupChoice(index),
            ROW_TOP + index as f32 * ROW_STEP,
            ROW_H,
            CellContent {
                name: language.t(if hour_24 { "hour24" } else { "hour12" }),
                value: Some(&sample),
                desc: None,
                chevron: false,
                checked: state.preferences.hour_24 == hour_24,
                partial: false,
            },
        );
    }
}

fn weather(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupWeatherTitle"),
        language.t("setupWeatherHint"),
    );
    // The search field and its button.
    let field = Rect::new(ROW_X, ROW_TOP, ROW_W - ROW_H - 16., ROW_H);
    let typing = state.text_input_active() && state.keyboard_field == TextField::Location;
    let query = if typing {
        state.weather.query.clone()
    } else if state.weather.query.is_empty() {
        language.t("cityPostcode").to_owned()
    } else {
        state.weather.query.clone()
    };
    let level = state.focus_level(&Target::SetupQuery);
    let ink = two_state(out, state, field, ROW_H / 2., level);
    out.icon(
        assets,
        "location",
        Rect::new(field.x + 28., field.y + (ROW_H - 30.) / 2., 30., 30.),
        [ink[0], ink[1], ink[2], ink[3] * 0.8],
    );
    let style = text(31., 500, 0.);
    let placeholder = !typing && state.weather.query.is_empty();
    let shown = if typing {
        tvos_settings_view::trunc_tail(assets, &query, style, field.w - 110.)
    } else {
        tvos_settings_view::ellipsis_for_smart(assets, &query, style, field.w - 110.)
    };
    let line = line_box(
        Rect::new(field.x + 76., field.y, field.w - 110., ROW_H),
        style,
    );
    if typing {
        caret(
            out,
            state,
            assets,
            line.x + assets.width(&shown, style),
            line.y,
            style,
            (level > 0.5).then_some(ink),
        );
    }
    out.text(
        shown,
        line,
        style,
        [
            ink[0],
            ink[1],
            ink[2],
            ink[3] * if placeholder { 0.6 } else { 1. },
        ],
        false,
    );
    out.control(Target::SetupQuery, field, false);
    let search = Rect::new(field.x + field.w + 16., field.y, ROW_H, ROW_H);
    let level = state.focus_level(&Target::SetupSearch);
    let ink = two_state(out, state, search, ROW_H / 2., level);
    out.icon(
        assets,
        if state.weather.searching {
            "refresh"
        } else {
            "search"
        },
        search.inset(24.),
        ink,
    );
    out.control(Target::SetupSearch, search, false);
    // What the search found, or the place already chosen.
    let mut y = ROW_TOP + ROW_H + 16.;
    if state.weather.searching || state.weather.message.is_some() {
        let message = if state.weather.searching {
            language.t("searching")
        } else {
            language.t(state.weather.message.as_deref().unwrap_or(""))
        };
        out.text(
            message,
            Rect::new(ROW_X, y + 12., ROW_W, 44.),
            text(28., 500, 0.),
            c(0xffffff, 0.7),
            true,
        );
    } else if !state.weather.results.is_empty() {
        for (index, place) in state.weather.results.iter().take(PLACES).enumerate() {
            let detail = place.detail();
            row(
                out,
                state,
                assets,
                Target::SetupPlace(index),
                y,
                ROW_H,
                CellContent {
                    name: &place.name,
                    value: None,
                    desc: Some(&detail),
                    chevron: false,
                    checked: false,
                    partial: false,
                },
            );
            y += 88.;
        }
    } else if let Some(place) = &state.preferences.weather_location {
        let rect = Rect::new(ROW_X, y, ROW_W, ROW_H + 16.);
        out.shape(rect, 20., c(0xffffff, 0.07));
        accent_outline(out, state, rect, 20.);
        let badge = Rect::new(rect.x + 28., rect.y + (rect.h - 40.) / 2., 40., 40.);
        accent_fill(out, badge, 20., state);
        out.icon(assets, "check", badge.inset(8.), accent_ink(state));
        let x = badge.x + badge.w + 24.;
        let w = rect.w - (x - rect.x) - 32.;
        out.text(
            tvos_settings_view::ellipsis_for_smart(assets, &place.name, text(31., 600, 0.), w),
            Rect::new(x, rect.y + 10., w, 42.),
            text(31., 600, 0.),
            WHITE,
            false,
        );
        out.text(
            tvos_settings_view::ellipsis_for_smart(assets, &place.detail(), text(25., 500, 0.), w),
            Rect::new(x, rect.y + 52., w, 34.),
            text(25., 500, 0.),
            c(0xffffff, 0.62),
            false,
        );
    } else {
        out.text(
            language.t("setupNoPlace"),
            Rect::new(ROW_X, y + 12., ROW_W, 72.),
            text(28., 500, 0.),
            c(0xffffff, 0.55),
            true,
        );
    }
    // Celsius or Fahrenheit, at the foot of the panel.
    let unit = state.preferences.temperature_unit;
    let options = [
        (
            Target::SetupUnit(0),
            language.t("celsius"),
            unit == crate::weather::Unit::Celsius,
        ),
        (
            Target::SetupUnit(1),
            language.t("fahrenheit"),
            unit == crate::weather::Unit::Fahrenheit,
        ),
    ];
    pills(
        out,
        state,
        assets,
        RIGHT + WIDTH / 2.,
        PANEL_TOP + PANEL_H - 32. - PILL_H,
        &options,
        text(28., 600, 0.),
    );
}

/// Home Assistant: the servers found on the network and the address field, as in Settings ›
/// Smart Home › Connect, with token sign-in and a new QR code at the foot; once signed in, the
/// connection and the Smart Home tab.
fn home_assistant(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupHaTitle"),
        language.t("setupHaHint"),
    );
    if state.setup_ha_connected() {
        super::smart_home_settings_view::summary(out, state, assets, ROW_TOP);
        let shown = state.preferences.smart_home.show_tab;
        row(
            out,
            state,
            assets,
            Target::SetupHaTab,
            ROW_TOP + 132. + 24.,
            ROW_H,
            CellContent {
                name: language.t("setupHaShowTab"),
                value: Some(language.t(if shown { "stateOn" } else { "stateOff" })),
                desc: None,
                chevron: false,
                checked: false,
                partial: false,
            },
        );
        return;
    }
    let mut y = ROW_TOP;
    if state.ha_servers.is_empty() {
        // Searching (with a spinner), or found nothing: then the address row below.
        let searching = state.ha_searching != Some(false);
        let ink = c(0xffffff, 0.7);
        let mut x = ROW_X + 4.;
        if searching {
            tvos_settings_view::spinner(out, x, y + 26., state.ha_spinner(), ink);
            x += 40.;
        }
        out.text(
            language.t(if searching {
                "setupHaSearching"
            } else {
                "setupHaNotFound"
            }),
            Rect::new(x, y + 16., ROW_X + ROW_W - 4. - x, 44.),
            text(28., 500, 0.),
            ink,
            false,
        );
        y += ROW_STEP;
    }
    for (index, server) in state.ha_servers.iter().take(2).enumerate() {
        row(
            out,
            state,
            assets,
            Target::SetupHaServer(index),
            y,
            ROW_H,
            CellContent {
                name: &server.name,
                value: (!server.version.is_empty()).then_some(server.version.as_str()),
                desc: None,
                chevron: false,
                checked: state.ha_address_draft == server.url,
                partial: false,
            },
        );
        y += ROW_STEP;
    }
    let address = state.ha_address_draft.as_str();
    row(
        out,
        state,
        assets,
        Target::SetupHaAddress,
        y,
        ROW_H,
        CellContent {
            name: language.t("setupHaAddress"),
            value: (!address.is_empty()).then_some(address),
            desc: None,
            chevron: true,
            checked: false,
            partial: false,
        },
    );
    let token = language.t(if state.ha_token_qr {
        "setupHaSignIn"
    } else {
        "setupHaToken"
    });
    pills(
        out,
        state,
        assets,
        RIGHT + WIDTH / 2.,
        PANEL_TOP + PANEL_H - 32. - PILL_H,
        &[
            (Target::SetupHaToken, token, false),
            (Target::SetupHaRetry, language.t("setupHaNewQr"), false),
        ],
        text(28., 600, 0.),
    );
}

/// Rows of the unwanted apps check that fit above Block unwanted apps; more scroll.
const UNWANTED_ROWS: usize = 3;
const UNWANTED_ROW_H: f32 = 104.;
const UNWANTED_STEP: f32 = 116.;

/// The unwanted apps check: what the root helper found, each removed on two presses of OK, and
/// Block unwanted apps at the bottom of the panel.
fn unwanted(out: &mut Scene, state: &State, assets: &Assets) {
    if state.setup_privacy_full() {
        return privacy(out, state, assets);
    }
    let language = state.preferences.language;
    let rows = state.unwanted_rows();
    let found = state.unwanted.as_ref().map(|b| b.apps.len());
    let (title_key, hint_key) = match found {
        None if state.unwanted_unanswered() => ("setupUnwantedFailed", "setupUnwantedHintFailed"),
        None => ("setupUnwantedChecking", "setupUnwantedHintChecking"),
        Some(0) => ("setupUnwantedNone", "setupUnwantedHintNone"),
        Some(1) => ("setupUnwantedOne", "setupUnwantedHintFound"),
        Some(_) => ("setupUnwantedMany", "setupUnwantedHintFound"),
    };
    let count = found.unwrap_or(0).to_string();
    let heading = language.format(title_key, &[("n", &count)]);
    title(out, assets, &heading, language.t(hint_key));
    // A window of rows that keeps the one in focus in view.
    let focused = match state.focus {
        Target::SetupUnwanted(index) => index,
        _ => 0,
    };
    let first = focused
        .saturating_sub(UNWANTED_ROWS - 1)
        .min(rows.len().saturating_sub(UNWANTED_ROWS));
    let mut y = ROW_TOP;
    if rows.is_empty()
        && let Some(board) = state.unwanted.as_ref()
    {
        let checked = language.format("setupUnwantedChecked", &[("n", &board.checked.to_string())]);
        out.text(
            checked,
            Rect::new(ROW_X + 4., y + 16., ROW_W - 8., 44.),
            text(28., 500, 0.),
            c(0xffffff, 0.7),
            false,
        );
    }
    for (index, entry) in rows.iter().enumerate().skip(first).take(UNWANTED_ROWS) {
        let (name, value, desc, checked) = unwanted_cell(state, entry);
        row(
            out,
            state,
            assets,
            Target::SetupUnwanted(index),
            y,
            UNWANTED_ROW_H,
            CellContent {
                name: &name,
                value,
                desc: desc.as_deref(),
                chevron: false,
                checked,
                partial: false,
            },
        );
        y += UNWANTED_STEP;
    }
    let block = state.preferences.privacy.block_unwanted;
    row(
        out,
        state,
        assets,
        Target::SetupBlock,
        PANEL_TOP + PANEL_H - 32. - UNWANTED_ROW_H,
        UNWANTED_ROW_H,
        CellContent {
            name: language.t("setupUnwantedBlock"),
            value: Some(language.t(if block { "stateOn" } else { "stateOff" })),
            desc: Some(language.t("setupUnwantedBlockDesc")),
            chevron: false,
            checked: false,
            partial: false,
        },
    );
}

/// A row of the unwanted apps check: its name, value, line under it and whether it is ticked.
fn unwanted_cell(
    state: &State,
    entry: &crate::unwanted::Row,
) -> (String, Option<&'static str>, Option<String>, bool) {
    let language = state.preferences.language;
    let confirming = state.unwanted_confirming(entry);
    match entry {
        crate::unwanted::Row::All(n) => (
            language.format("setupUnwantedRemoveAll", &[("n", &n.to_string())]),
            Some(language.t(if *n == 0 {
                "setupUnwantedRemoving"
            } else if confirming {
                "setupUnwantedConfirm"
            } else {
                "setupUnwantedRemove"
            })),
            Some(language.t("setupUnwantedAllDesc").to_owned()),
            false,
        ),
        crate::unwanted::Row::App(app) => {
            let value = if state.unwanted_removing(app) {
                "setupUnwantedRemoving"
            } else if confirming {
                "setupUnwantedConfirm"
            } else if app.error.is_some() {
                "setupUnwantedRetry"
            } else {
                "setupUnwantedRemove"
            };
            let mut desc = sdk_names(state, &app.families);
            if app.running {
                desc = format!("{desc} · {}", language.t("setupUnwantedRunning"));
            }
            (
                app.title.clone(),
                Some(language.t(value)),
                Some(desc),
                false,
            )
        }
        crate::unwanted::Row::Removed(removed) => (
            removed.title.clone(),
            Some(language.t("setupUnwantedRemoved")),
            Some(sdk_names(state, &removed.families)),
            true,
        ),
    }
}

/// Rows of the setup's privacy step in view at once.
const PRIVACY_ROWS: usize = 4;
/// The privacy rows' names and the lines under them (`setup::PRIVACY`'s order).
const PRIVACY_TEXT: [(&str, &str); 5] = [
    ("setupPrivacyViewing", "setupPrivacyViewingDesc"),
    ("setupPrivacyAds", "setupPrivacyAdsDesc"),
    ("setupPrivacyReports", "setupPrivacyReportsDesc"),
    ("setupPrivacyLogs", "setupPrivacyLogsDesc"),
    ("setupPrivacyBlocker", "setupPrivacyBlockerDesc"),
];

/// Privacy row `index` is kept off (the ad blocker: on).
fn privacy_on(state: &State, index: usize) -> bool {
    match crate::setup::privacy_setting(index) {
        Some(setting) if setting.id == "privacy.blocker" => state.preferences.privacy.blocker,
        Some(setting) => crate::shared_settings::value(state, setting) == "off",
        None => false,
    }
}

/// Privacy row `index`'s value: kept off or LG's setting (the ad blocker: on or off).
fn privacy_value(state: &State, index: usize) -> &'static str {
    let language = state.preferences.language;
    let on = privacy_on(state, index);
    language.t(match (index + 1 == PRIVACY_TEXT.len(), on) {
        (true, true) => "stateOn",
        (true, false) => "stateOff",
        (false, true) => "setupPrivacyOff",
        (false, false) => "setupPrivacyLg",
    })
}

/// Under Block unwanted apps in the setup: what the check found, or what blocking does.
fn block_desc(state: &State) -> String {
    let language = state.preferences.language;
    match state.unwanted.as_ref() {
        Some(board) if board.apps.is_empty() => format!(
            "{} · {}",
            language.t("setupUnwantedNone"),
            language.format("setupUnwantedChecked", &[("n", &board.checked.to_string())])
        ),
        Some(_) => language.t("setupUnwantedBlockDesc").to_owned(),
        None if state.unwanted_unanswered() => language.t("setupUnwantedFailed").to_owned(),
        None => language.t("setupUnwantedChecking").to_owned(),
    }
}

/// The setup's privacy step: the unwanted apps the check found and Block unwanted apps, then
/// what LG collects and LG's ad servers. Four rows show at a time; the list keeps the row in
/// focus in view (or the last one, while focus is on the buttons).
fn privacy(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    // Apps found come first: the title says so until they are gone.
    match state.unwanted.as_ref().map(|b| b.apps.len()) {
        Some(found @ 1..) => {
            let key = if found == 1 {
                "setupUnwantedOne"
            } else {
                "setupUnwantedMany"
            };
            let heading = language.format(key, &[("n", &found.to_string())]);
            title(out, assets, &heading, language.t("setupUnwantedHintFound"));
        }
        _ => title(
            out,
            assets,
            language.t("setupPrivacyTitle"),
            language.t("setupPrivacyHint"),
        ),
    }
    let list = state.setup_privacy_list();
    let rows = state.unwanted_rows();
    let focused = list
        .iter()
        .position(|t| *t == state.focus)
        .or_else(|| state.setup.as_ref().map(|s| s.grid_focus))
        .unwrap_or(0);
    let first = focused
        .saturating_sub(PRIVACY_ROWS - 1)
        .min(list.len().saturating_sub(PRIVACY_ROWS));
    let mut y = ROW_TOP;
    for target in list.iter().skip(first).take(PRIVACY_ROWS) {
        let (name, value, desc, checked) = match target {
            Target::SetupUnwanted(index) => match rows.get(*index) {
                Some(entry) => unwanted_cell(state, entry),
                None => continue,
            },
            Target::SetupBlock => (
                language.t("setupUnwantedBlock").to_owned(),
                Some(language.t(if state.preferences.privacy.block_unwanted {
                    "stateOn"
                } else {
                    "stateOff"
                })),
                Some(block_desc(state)),
                false,
            ),
            Target::SetupPrivacy(index) => {
                let (name, desc) = PRIVACY_TEXT[*index];
                (
                    language.t(name).to_owned(),
                    Some(privacy_value(state, *index)),
                    Some(language.t(desc).to_owned()),
                    false,
                )
            }
            _ => continue,
        };
        row(
            out,
            state,
            assets,
            target.clone(),
            y,
            UNWANTED_ROW_H,
            CellContent {
                name: &name,
                value,
                desc: desc.as_deref(),
                chevron: false,
                checked,
                partial: false,
            },
        );
        y += UNWANTED_STEP;
    }
    // More rows below: a quiet arrow under the last one in view.
    if first + PRIVACY_ROWS < list.len() {
        let size = 32.;
        out.icon(
            assets,
            "chevron-down",
            Rect::new(
                ROW_X + (ROW_W - size) / 2.,
                PANEL_TOP + PANEL_H - 24. - size,
                size,
                size,
            ),
            c(0xffffff, 0.5),
        );
    }
}

/// Privacy row `index` in the preview: kept off or LG's, and what that means.
fn privacy_preview(out: &mut Scene, state: &State, assets: &Assets, index: usize) {
    let language = state.preferences.language;
    let blocker = index + 1 == PRIVACY_TEXT.len();
    let on = privacy_on(state, index);
    let icon = match (blocker, on) {
        (true, _) => "shield",
        (false, true) => "eye-off",
        (false, false) => "eye",
    };
    badge(out, state, assets, icon, STAGE.y + 40., on);
    let what = match (blocker, on) {
        (true, true) => "setupPrivacyBlockerOn",
        (true, false) => "setupPrivacyBlockerOff",
        (false, true) => "setupPrivacyKeptOff",
        (false, false) => "setupPrivacyAsLg",
    };
    preview_lines(out, assets, language.t(what), STAGE.y + 232.);
    caption(
        out,
        assets,
        language.t(PRIVACY_TEXT[index].0),
        privacy_value(state, index),
    );
}

/// Up to three centred lines of `value` in the preview, from `y`.
fn preview_lines(out: &mut Scene, assets: &Assets, value: &str, y: f32) {
    let body = text(26., 500, 0.);
    for (n, line) in wrap(assets, value, body, STAGE.w - 32., 3)
        .iter()
        .enumerate()
    {
        out.text(
            line.as_str(),
            Rect::new(STAGE.x, y + n as f32 * 36., STAGE.w, 36.),
            body,
            c(0xffffff, 0.9),
            true,
        );
    }
}

/// The preview's name and the line under it.
fn caption(out: &mut Scene, assets: &Assets, name: &str, detail: &str) {
    out.text(
        tvos_settings_view::ellipsis_for_smart(assets, name, text(31., 600, 0.), LEFT_W - 48.),
        Rect::new(LEFT + 24., CAPTION_Y, LEFT_W - 48., 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        tvos_settings_view::ellipsis_for_smart(assets, detail, text(25., 500, 0.), LEFT_W - 48.),
        Rect::new(LEFT + 24., CAPTION_Y + 52., LEFT_W - 48., 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
}

/// Splendid as Home: Splendid or LG's Home, as Settings › System › Splendid as Home turns it.
fn home(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupHomeTitle"),
        language.t("setupHomeHint"),
    );
    let on = state.setup_home_on();
    for (index, (name, desc, splendid)) in [
        ("setupHomeSplendid", "setupHomeSplendidDesc", true),
        ("setupHomeLg", "setupHomeLgDesc", false),
    ]
    .into_iter()
    .enumerate()
    {
        row(
            out,
            state,
            assets,
            Target::SetupChoice(index),
            ROW_TOP + index as f32 * 116.,
            104.,
            CellContent {
                name: language.t(name),
                value: None,
                desc: Some(language.t(desc)),
                chevron: false,
                checked: on == splendid,
                partial: false,
            },
        );
    }
}

/// What the Home button will open with the choice in focus.
fn home_preview(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let splendid = state.setup_shown_home();
    badge(out, state, assets, "tv", STAGE.y + 40., splendid);
    let what = if splendid {
        "setupHomeSplendidPreview"
    } else {
        "setupHomeLgPreview"
    };
    preview_lines(out, assets, language.t(what), STAGE.y + 232.);
}

/// "Bright Data", or "Crypto miner" in the person's language.
fn sdk_names(state: &State, families: &[String]) -> String {
    let language = state.preferences.language;
    families
        .iter()
        .map(|key| match key.as_str() {
            "miner" => language.t("setupUnwantedMiner").to_owned(),
            key => splendid_protocol::unwanted::names(&[key.to_owned()]),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The check's preview: the app in focus and what it does, what Block does, or what was found.
fn unwanted_preview(out: &mut Scene, state: &State, assets: &Assets) {
    if let Target::SetupPrivacy(index) = state.focus {
        return privacy_preview(out, state, assets, index);
    }
    let language = state.preferences.language;
    let rows = state.unwanted_rows();
    let row = match state.focus {
        Target::SetupUnwanted(index) => rows.get(index),
        _ => None,
    };
    let body = text(26., 500, 0.);
    let lines = |out: &mut Scene, value: &str, y: f32, alpha: f32| {
        for (n, line) in wrap(assets, value, body, STAGE.w - 32., 3)
            .iter()
            .enumerate()
        {
            out.text(
                line.as_str(),
                Rect::new(STAGE.x, y + n as f32 * 36., STAGE.w, 36.),
                body,
                c(0xffffff, alpha),
                true,
            );
        }
    };
    let (name, detail): (String, String) = match row {
        Some(crate::unwanted::Row::App(app)) => {
            let card = Rect::new(LEFT + (LEFT_W - CARD_W) / 2., STAGE.y + 12., CARD_W, CARD_H);
            match state.inventory.apps.iter().find(|a| a.id == app.id) {
                Some(found) => {
                    out.shadow(card, TILE_RADIUS, 26., 8., 0.2);
                    app_surface(out, assets, found, card);
                    out.border(card, TILE_RADIUS, 1., c(0xffffff, 0.063));
                    app_logo(out, assets, found, card, language);
                }
                None => badge(out, state, assets, "alert", card.y + 8., false),
            }
            let mining = app.families.iter().any(|k| {
                splendid_protocol::unwanted::family(k)
                    .is_some_and(|f| f.uses == splendid_protocol::unwanted::Use::Mining)
            });
            let what = if mining {
                language.t("setupUnwantedMining").to_owned()
            } else {
                let company = splendid_protocol::unwanted::names(
                    &app.families
                        .iter()
                        .filter(|k| k.as_str() != "miner")
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                language.format("setupUnwantedProxy", &[("company", &company)])
            };
            lines(out, &what, STAGE.y + CARD_H + 40., 0.9);
            let status = if app.running && app.memory_kb > 0 {
                language.format(
                    "setupUnwantedMemory",
                    &[("mb", &(app.memory_kb / 1024).max(1).to_string())],
                )
            } else if app.running {
                language.t("setupUnwantedRunningNow").to_owned()
            } else {
                language.t("setupUnwantedIdle").to_owned()
            };
            out.text(
                status,
                Rect::new(STAGE.x, STAGE.y + CARD_H + 160., STAGE.w, 34.),
                text(24., 600, 0.02),
                c(0xffffff, 0.62),
                true,
            );
            let detail = if state.unwanted_removing(app) {
                language.t("setupUnwantedRemoving")
            } else if state.unwanted_confirming(row.unwrap()) {
                language.t("setupUnwantedPressAgain")
            } else if let Some(error) = &app.error {
                error.as_str()
            } else {
                language.t("setupUnwantedPressOk")
            };
            (app.title.clone(), detail.to_owned())
        }
        Some(crate::unwanted::Row::All(n)) => {
            badge(out, state, assets, "trash", STAGE.y + 40., false);
            lines(out, language.t("setupUnwantedAllDesc"), STAGE.y + 232., 0.9);
            let detail = if state.unwanted_confirming(row.unwrap()) {
                "setupUnwantedPressAgain"
            } else {
                "setupUnwantedPressOk"
            };
            (
                language.format("setupUnwantedRemoveAll", &[("n", &n.to_string())]),
                language.t(detail).to_owned(),
            )
        }
        Some(crate::unwanted::Row::Removed(removed)) => {
            badge(out, state, assets, "check", STAGE.y + 40., true);
            (
                removed.title.clone(),
                language.t("setupUnwantedGone").to_owned(),
            )
        }
        None if state.focus == Target::SetupBlock => {
            let on = state.preferences.privacy.block_unwanted;
            badge(out, state, assets, "shield", STAGE.y + 40., on);
            let what = if on {
                "setupUnwantedBlockOn"
            } else {
                "setupUnwantedBlockOff"
            };
            lines(out, language.t(what), STAGE.y + 232., 0.9);
            (
                language.t("setupUnwantedBlock").to_owned(),
                language
                    .t(if on { "stateOn" } else { "stateOff" })
                    .to_owned(),
            )
        }
        None => {
            // What the check found, as a whole.
            let found = state.unwanted.as_ref().map(|b| b.apps.len());
            let clean = found == Some(0);
            let icon = if clean { "shield" } else { "alert" };
            badge(out, state, assets, icon, STAGE.y + 40., clean);
            let detail = match state.unwanted.as_ref() {
                Some(board) => {
                    language.format("setupUnwantedChecked", &[("n", &board.checked.to_string())])
                }
                None if state.unwanted_unanswered() => {
                    language.t("setupUnwantedHintFailed").to_owned()
                }
                None => language.t("setupUnwantedChecking").to_owned(),
            };
            let key = match found {
                None => "setupUnwantedTitle",
                Some(0) => "setupUnwantedNone",
                Some(1) => "setupUnwantedOne",
                Some(_) => "setupUnwantedMany",
            };
            let count = found.unwrap_or(0).to_string();
            (language.format(key, &[("n", &count)]), detail)
        }
    };
    out.text(
        tvos_settings_view::ellipsis_for_smart(assets, &name, text(31., 600, 0.), LEFT_W - 48.),
        Rect::new(LEFT + 24., CAPTION_Y, LEFT_W - 48., 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    out.text(
        tvos_settings_view::ellipsis_for_smart(assets, &detail, text(25., 500, 0.), LEFT_W - 48.),
        Rect::new(LEFT + 24., CAPTION_Y + 52., LEFT_W - 48., 40.),
        text(25., 500, 0.),
        c(0xffffff, 0.68),
        true,
    );
}

/// A round badge in the preview with an icon: in the accent when `lit`, else quiet.
fn badge(out: &mut Scene, state: &State, assets: &Assets, icon: &str, y: f32, lit: bool) {
    let size = 160.;
    let circle = Rect::new(LEFT + (LEFT_W - size) / 2., y, size, size);
    if lit {
        out.shadow(circle, size / 2., 24., 6., 0.25);
        accent_fill(out, circle, size / 2., state);
        out.icon(assets, icon, circle.inset(40.), accent_ink(state));
    } else {
        out.shape(circle, size / 2., c(0xffffff, 0.1));
        out.border(circle, size / 2., 1., c(0xffffff, 0.12));
        out.icon(assets, icon, circle.inset(40.), c(0xffffff, 0.9));
    }
}

fn favorites(out: &mut Scene, state: &State, assets: &Assets, setup: &Setup) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupFavoritesTitle"),
        language.t("setupFavoritesHint"),
    );
    // Ready apps (Settings › System › TV controls › Keep apps ready): the first favourites stay
    // loaded until enough apps were used, which is also why the TV's memory looks full.
    let ready = state.preferences.ready_apps;
    if ready > 0 {
        out.text(
            language.format("setupReadyNote", &[("n", &ready.to_string())]),
            Rect::new(GRID_LEFT, BUTTONS_Y - 2., 600., 100.),
            text(21., 500, 0.).leading(1.35),
            c(0xffffff, 0.6),
            false,
        );
    }
    let apps = state.setup_apps();
    if apps.is_empty() {
        out.text(
            language.t(if state.loading {
                "setupLoadingApps"
            } else {
                "setupNoApps"
            }),
            Rect::new(0., 600., 1920., 44.),
            text(30., 500, 0.),
            c(0xffffff, 0.72),
            true,
        );
        return;
    }
    let chosen = state.setup_chosen();
    // Cards dissolve at the grid's edges instead of being cut.
    out.draw.push(Draw::EdgeFade(Some([
        GRID_TOP - 28.,
        GRID_TOP - 4.,
        GRID_BOTTOM - 36.,
        GRID_BOTTOM,
    ])));
    let first_row = (setup.scroll / PITCH_Y).floor().max(0.) as usize;
    let last_row = ((setup.scroll + GRID_BOTTOM - GRID_TOP) / PITCH_Y).ceil() as usize;
    for (index, app) in apps.iter().enumerate() {
        let row = index / COLUMNS;
        if row < first_row || row > last_row {
            continue;
        }
        let rect = Rect::new(
            GRID_LEFT + (index % COLUMNS) as f32 * PITCH_X,
            GRID_TOP + row as f32 * PITCH_Y - setup.scroll,
            CARD_W,
            CARD_H,
        );
        let order = chosen.iter().position(|id| id == &app.id).map(|i| i + 1);
        app_card(out, state, assets, app, index, rect, order);
    }
    out.draw.push(Draw::EdgeFade(None));
}

/// The step's preview: only its own setting, as Home shows it, with a caption that says
/// whether that is what Home shows now or what OK would choose.
fn preview(out: &mut Scene, state: &State, assets: &Assets, step: Step, now: OffsetDateTime) {
    let language = state.preferences.language;
    let name = match step {
        Step::Welcome => language.t("language"),
        Step::Sounds => language.t("setupSoundsTitle"),
        Step::Greeting => language.t("greeting"),
        Step::Clock => language.t("clock"),
        Step::Weather => language.t("weather"),
        Step::HomeAssistant => "Home Assistant",
        Step::Unwanted => return unwanted_preview(out, state, assets),
        Step::Favorites => return home_row(out, state, assets),
        Step::Home => language.t("setupHomeName"),
    };
    match step {
        Step::Welcome => language_preview(out, state, assets, now),
        Step::Sounds => sounds_preview(out, state, assets),
        Step::Home => home_preview(out, state, assets),
        Step::HomeAssistant => ha_preview(out, state, assets),
        Step::Greeting => greeting_preview(out, state, assets, now),
        Step::Clock => clock_preview(out, state, assets, now),
        _ => {
            let card = Rect::new(
                LEFT + (LEFT_W - 322.) / 2.,
                STAGE.y + (STAGE.h - 322.) / 2.,
                322.,
                322.,
            );
            super::widgets_view::setup_weather(
                out,
                state,
                assets,
                card,
                state.setup_shown_place(),
                state.setup_shown_unit(),
            );
        }
    }
    let detail = if state.setup_preview_pending() {
        language.t("setupPressOk")
    } else if step == Step::Sounds {
        // Sounds are heard all over Splendid, not seen on Home.
        language.t("setupSoundsNow")
    } else if step == Step::HomeAssistant && !state.setup_ha_connected() {
        // How the sign-in goes, as Settings › Smart Home says it.
        state.ha_auth_status.as_str()
    } else if step == Step::Home {
        language.t(if state.setup_home_on() {
            "stateOn"
        } else {
            "stateOff"
        })
    } else {
        language.t("setupOnHome")
    };
    out.text(
        name,
        Rect::new(LEFT + 24., CAPTION_Y, LEFT_W - 48., 44.),
        text(31., 600, 0.),
        WHITE,
        true,
    );
    // The sign-in's status can say what went wrong: two lines.
    let style = text(25., 500, 0.);
    let lines = if step == Step::HomeAssistant { 2 } else { 1 };
    for (n, line) in wrap(assets, detail, style, LEFT_W - 48., lines)
        .iter()
        .enumerate()
    {
        out.text(
            line.as_str(),
            Rect::new(
                LEFT + 24.,
                CAPTION_Y + 52. + n as f32 * 34.,
                LEFT_W - 48.,
                40.,
            ),
            style,
            c(0xffffff, 0.68),
            true,
        );
    }
}

/// The language in focus: the date and greeting in it, and Home's tabs.
fn language_preview(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.setup_shown_language();
    let date = text(28., 600, 0.04);
    out.text(
        language.date(now).to_uppercase(),
        Rect::new(STAGE.x, STAGE.y + 40., STAGE.w, 40.),
        date,
        c(0xffffff, 0.68),
        true,
    );
    let style = heading_fixed(assets, 64., 700).tracking(-0.02);
    let greeting = language.greeting(now.hour(), &state.preferences.greeting_name);
    let lines = wrap(assets, &greeting, style, STAGE.w - 32., 2);
    let line_h = 78.;
    let top = STAGE.y + 100. + (2. - lines.len() as f32) * line_h / 2.;
    for (n, line) in lines.iter().enumerate() {
        out.text(
            line.as_str(),
            Rect::new(STAGE.x, top + n as f32 * line_h, STAGE.w, line_h),
            style,
            WHITE,
            true,
        );
    }
    // Home's tabs, the first one chosen.
    let labels = ["home", "apps", "settings"].map(|key| language.t(key));
    home_tabs(out, state, assets, &labels, 0, STAGE.y + 290.);
}

/// Home's tabs in a pill, centred in the preview, the `chosen` one in the accent.
fn home_tabs(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    labels: &[&str],
    chosen: usize,
    y: f32,
) {
    let tab = text(25., 600, 0.);
    let widths: Vec<f32> = labels
        .iter()
        .map(|label| label_width(assets, label, tab).ceil() + 56.)
        .collect();
    let pad = 8.;
    let total = widths.iter().sum::<f32>() + 2. * pad;
    let pill = Rect::new(LEFT + (LEFT_W - total) / 2., y, total, 72.);
    out.shape(pill, 36., c(0xffffff, 0.10));
    let mut x = pill.x + pad;
    for (n, (label, w)) in labels.iter().zip(widths).enumerate() {
        let r = Rect::new(x, pill.y + pad, w, pill.h - 2. * pad);
        let ink = if n == chosen {
            accent_fill(out, r, r.h / 2., state);
            accent_ink(state)
        } else {
            c(0xffffff, 0.75)
        };
        out.text(*label, line_box(r, tab), tab, ink, true);
        x += w;
    }
}

/// Home Assistant before sign-in: the QR code to scan with a phone, which is how this step is
/// done, in the preview's place. Signed in: Home's tabs, with Smart Home in the accent while the
/// tab is shown.
fn ha_preview(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    if state.setup_ha_connected() {
        let tabs_y = STAGE.y + (STAGE.h - 72.) / 2.;
        let (home, apps, settings) = (
            language.t("home"),
            language.t("apps"),
            language.t("settings"),
        );
        if state.preferences.smart_home.show_tab {
            home_tabs(
                out,
                state,
                assets,
                &[home, apps, "Smart Home", settings],
                2,
                tabs_y,
            );
        } else {
            home_tabs(out, state, assets, &[home, apps, settings], 0, tabs_y);
        }
        return;
    }
    let size = 264.;
    let qr = Rect::new(LEFT + (LEFT_W - size) / 2., STAGE.y + 8., size, size);
    let modules = if state.ha_token_qr {
        &state.ha_fallback_qr
    } else {
        &state.ha_qr
    };
    if modules.is_empty() {
        out.shape(qr, 18., c(0xffffff, 0.07));
        // A QR code on its way; none (the sign-in ended, or the TV can't use the address: the
        // caption says why); or no server chosen yet.
        let waiting = if !state.ha_address_draft.is_empty() || state.ha_token_qr {
            if state.ha_preparing {
                "setupHaPreparing"
            } else {
                "setupHaNoQr"
            }
        } else if !state.ha_servers.is_empty() {
            "setupHaChoose"
        } else if state.ha_searching != Some(false) {
            "searching"
        } else {
            "setupHaEnter"
        };
        out.text(
            language.t(waiting),
            Rect::new(qr.x, qr.y + size / 2. - 20., size, 40.),
            text(25., 600, 0.),
            c(0xffffff, 0.78),
            true,
        );
        return;
    }
    crate::phone_link::draw_qr(out, modules, qr);
    let style = text(25., 500, 0.);
    let how = language.t(if state.ha_token_qr {
        "setupHaScanToken"
    } else {
        "setupHaScan"
    });
    for (n, line) in wrap(assets, how, style, STAGE.w - 32., 2)
        .iter()
        .enumerate()
    {
        out.text(
            line.as_str(),
            Rect::new(STAGE.x, STAGE.y + 296. + n as f32 * 34., STAGE.w, 34.),
            style,
            c(0xffffff, 0.85),
            true,
        );
    }
}

/// Home's headline in the greeting in focus, with the name as it is typed.
fn greeting_preview(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    let typing = state.text_input_active() && state.keyboard_field == TextField::Name;
    let name = if typing {
        state.greeting_name_draft.as_str()
    } else {
        state.preferences.greeting_name.as_str()
    };
    let x = STAGE.x + 32.;
    let w = STAGE.w - 64.;
    if !state.setup_shown_rude() {
        let style = heading_fixed(assets, 64., 700).tracking(-0.02);
        let lines = wrap(assets, &language.greeting(now.hour(), name), style, w, 2);
        let line_h = 78.;
        let top = STAGE.y + (STAGE.h - lines.len() as f32 * line_h) / 2.;
        for (n, line) in lines.iter().enumerate() {
            out.text(
                line.as_str(),
                Rect::new(x, top + n as f32 * line_h, w, line_h),
                style,
                WHITE,
                false,
            );
        }
        return;
    }
    // Rude follows the weather; until there is some, one of its lines shows what it is like.
    let (title, subtitle) = match &state.rude_weather.current {
        Some(phrase) => (phrase.title.clone(), phrase.subtitle.clone()),
        None => crate::weather_phrases::templates()
            .first()
            .map(|t| (t.title.clone(), t.subtitle.clone()))
            .unwrap_or_default(),
    };
    let style = heading_fixed(assets, 56., 700).tracking(-0.02);
    let lines = wrap(assets, &title, style, w, 2);
    let sub = text(28., 500, 0.);
    let sub_lines = wrap(assets, &subtitle, sub, w, 2);
    let (line_h, sub_h) = (68., 38.);
    let block = lines.len() as f32 * line_h + 12. + sub_lines.len() as f32 * sub_h;
    let mut y = STAGE.y + (STAGE.h - block) / 2.;
    for line in &lines {
        out.text(
            line.as_str(),
            Rect::new(x, y, w, line_h),
            style,
            WHITE,
            false,
        );
        y += line_h;
    }
    y += 12.;
    for line in &sub_lines {
        out.text(
            line.as_str(),
            Rect::new(x, y, w, sub_h),
            sub,
            c(0xffffff, 0.72),
            false,
        );
        y += sub_h;
    }
}

/// The click in focus: a speaker over the move click's shape, in the accent while on (moving
/// onto On plays it); a flat, faint line under a dimmed speaker while off. Still, like the
/// other previews: nothing moves while it shows.
fn sounds_preview(out: &mut Scene, state: &State, assets: &Assets) {
    let on = state.setup_shown_sounds();
    let icon = 112.;
    out.icon(
        assets,
        "volume",
        Rect::new(LEFT + (LEFT_W - icon) / 2., STAGE.y + 48., icon, icon),
        c(0xffffff, if on { 1. } else { 0.4 }),
    );
    let shape = crate::ui_sound::click_shape();
    let (bar, gap, tallest) = (10., 8., 112.);
    let width = shape.len() as f32 * (bar + gap) - gap;
    let middle = STAGE.y + 270.;
    let mut x = LEFT + (LEFT_W - width) / 2.;
    for level in shape {
        let h = if on { (level * tallest).max(bar) } else { bar };
        let r = Rect::new(x, middle - h / 2., bar, h);
        if on {
            accent_fill(out, r, bar / 2., state);
        } else {
            out.shape(r, bar / 2., c(0xffffff, 0.22));
        }
        x += bar + gap;
    }
}

/// The time in the format in focus, and the date under it.
fn clock_preview(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    // As Home shows it: with seconds while they are on.
    let time = language.clock(
        now,
        state.setup_shown_hour_24(),
        state.preferences.show_seconds,
    );
    let style = heading_fixed(assets, 112., 700).tracking(-0.03);
    out.text(
        time,
        Rect::new(STAGE.x, STAGE.y + 100., STAGE.w, 136.),
        style,
        WHITE,
        true,
    );
    out.text(
        language.date(now).to_uppercase(),
        Rect::new(STAGE.x, STAGE.y + 250., STAGE.w, 40.),
        text(28., 600, 0.04),
        c(0xffffff, 0.68),
        true,
    );
}

/// The favorites as Home's row shows them, at two thirds of the size: six slots, numbered
/// while empty; more carry on to the right, faint and cut by the tray, as the row scrolls.
/// The app in focus below has a ring here, or a faint card where OK would add it.
fn home_row(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    let chosen = state.setup_chosen();
    let apps = state.setup_apps();
    let caption_x = TRAY.x + 32.;
    out.text(
        language.t("setupOnHome"),
        Rect::new(caption_x, TRAY.y + 30., 236., 34.),
        text(25., 600, 0.02),
        c(0xffffff, 0.68),
        false,
    );
    let count = chosen.len().to_string();
    out.text(
        language.format("setupChosen", &[("n", &count)]),
        Rect::new(caption_x, TRAY.y + 68., 236., 42.),
        text(31., 600, 0.),
        if chosen.len() >= HOME_ROW {
            WHITE
        } else {
            c(0xffffff, 0.8)
        },
        false,
    );
    let focused = match state.focus {
        Target::SetupApp(index) => apps.get(index),
        _ => None,
    };
    let focused_at = focused.and_then(|app| chosen.iter().position(|id| id == &app.id));
    let ghost = focused.filter(|_| focused_at.is_none());
    // The row scrolls by whole cards so the one in focus is among the six; the faint new one
    // waits in the space after the six, behind the last one chosen.
    let last = focused_at.unwrap_or(if ghost.is_some() {
        chosen.len().saturating_sub(1)
    } else {
        0
    });
    let first = last.saturating_sub(HOME_ROW - 1);
    let offset = first as f32 * SLOT_PITCH;
    let slots = chosen.len().max(HOME_ROW) + usize::from(ghost.is_some());
    let clip = Rect::new(
        SLOT_X - 12.,
        TRAY.y,
        TRAY.x + TRAY.w - (SLOT_X - 12.),
        TRAY.h,
    );
    out.draw.push(Draw::Clip(Some(clip)));
    let y = TRAY.y + (TRAY.h - SLOT_H) / 2.;
    for slot in 0..slots {
        let x = SLOT_X + slot as f32 * SLOT_PITCH - offset;
        if x > clip.x + clip.w || x + SLOT_W < clip.x {
            continue;
        }
        let r = Rect::new(x, y, SLOT_W, SLOT_H);
        let app = chosen
            .get(slot)
            .and_then(|id| apps.iter().find(|app| &app.id == id))
            .or(ghost.filter(|_| slot == chosen.len()));
        let Some(app) = app else {
            out.shape(r, SLOT_RADIUS, c(0xffffff, 0.04));
            out.border(r, SLOT_RADIUS, 1.5, c(0xffffff, 0.14));
            let style = text(25., 600, 0.);
            out.text(
                (slot + 1).to_string(),
                line_box(r, style),
                style,
                c(0xffffff, 0.35),
                true,
            );
            continue;
        };
        let start = out.draw.len();
        app_surface(out, assets, app, r);
        out.border(r, SLOT_RADIUS, 1., c(0xffffff, 0.063));
        app_logo(out, assets, app, r, language);
        if focused_at == Some(slot) {
            out.focus_ring(r, SLOT_RADIUS, 1., state);
        }
        // Faint: the card OK would add, and those past the six in view.
        if slot >= chosen.len() || slot >= first + HOME_ROW {
            out.fade(start, 0.45, 1.);
        }
    }
    out.draw.push(Draw::Clip(None));
}

/// An app as on Home, with its place among the favorites in the corner (or an empty ring
/// that says it can be picked) and its name under it.
fn app_card(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    app: &App,
    index: usize,
    rect: Rect,
    order: Option<usize>,
) {
    let target = Target::SetupApp(index);
    // Only cards inside the grid's lines can be pointed at.
    if rect.y + rect.h > GRID_TOP && rect.y < GRID_BOTTOM - 40. {
        out.control(
            target.clone(),
            Rect::new(rect.x, rect.y, rect.w, rect.h + 48.),
            true,
        );
    }
    let level = state.focus_level(&target);
    let (pop, sheen) = state.focus_pop(&target);
    let zoom = if state.preferences.reduced_motion {
        1.
    } else {
        1. + 0.06 * pop
    };
    let card = Rect::new(
        rect.x - rect.w * (zoom - 1.) / 2.,
        rect.y - rect.h * (zoom - 1.) / 2.,
        rect.w * zoom,
        rect.h * zoom,
    );
    out.shadow(
        card,
        TILE_RADIUS,
        26. + 14. * level,
        8. + 4. * level,
        0.14 + 0.1 * level,
    );
    out.accent_glow(card, TILE_RADIUS, level, state);
    app_surface(out, assets, app, card);
    out.border(card, TILE_RADIUS, 1., c(0xffffff, 0.063));
    out.focus_ring(card, TILE_RADIUS, level, state);
    app_logo(out, assets, app, card, state.preferences.language);
    if let Some(progress) = sheen {
        out.draw
            .push(Draw::Sheen(card, TILE_RADIUS, progress, c(0xffffff, 0.14)));
    }
    let badge = Rect::new(card.x + card.w - 14. - 40., card.y + 14., 40., 40.);
    match order {
        Some(n) => {
            out.shadow(badge, 20., 12., 3., 0.35);
            accent_fill(out, badge, 20., state);
            let style = text(22., 600, 0.);
            out.text(
                n.to_string(),
                line_box(badge, style),
                style,
                accent_ink(state),
                true,
            );
        }
        None => {
            out.shape(badge, 20., c(0x000000, 0.28));
            out.border(badge, 20., 2., c(0xffffff, 0.75));
        }
    }
    let focused = state.focus == target;
    out.text(
        app.title.as_str(),
        Rect::new(rect.x + 4., rect.y + rect.h + 14., rect.w - 8., 32.),
        text(22., if focused { 600 } else { 500 }, 0.),
        c(0xffffff, if focused { 1. } else { 0.7 }),
        true,
    );
}

/// Back (or Skip on the first step) and the step's main button, centred at the bottom.
fn buttons(out: &mut Scene, state: &State, assets: &Assets, step: Step) {
    let language = state.preferences.language;
    let (secondary, secondary_target) = if step == Step::Welcome {
        (language.t("setupSkip"), Target::SetupSkip)
    } else {
        (language.t("back"), Target::SetupBack)
    };
    let alone = state.setup.as_ref().is_some_and(|s| s.only.is_some());
    let last = state.setup_neighbour(step, true).is_none();
    let primary = match step {
        Step::Welcome => language.t("setupStart"),
        _ if alone || last => language.t("done"),
        _ => language.t("setupContinue"),
    };
    let items = [
        (
            secondary_target,
            Button {
                icon: None,
                label: secondary,
                chevron: false,
                primary: false,
                size: 28.,
            },
        ),
        (
            Target::SetupNext,
            Button {
                icon: None,
                label: primary,
                chevron: false,
                primary: true,
                size: 28.,
            },
        ),
    ];
    let gap = 24.;
    let widths: Vec<f32> = items
        .iter()
        .map(|(_, b)| button_width(assets, b).max(240.))
        .collect();
    let mut x = (1920. - widths.iter().sum::<f32>() - gap) / 2.;
    for ((target, b), w) in items.iter().zip(widths) {
        // Centre the label in the wider slot.
        let natural = button_width(assets, b);
        let level = state.focus_level(target);
        let slot = Rect::new(x, BUTTONS_Y, w, BUTTON_H);
        if natural < w {
            let ink = two_state(out, state, slot, BUTTON_H / 2., level);
            let style = super::movie_view::body(assets, b.size, if b.primary { 700 } else { 600 });
            out.text(
                b.label,
                super::movie_view::line_in(slot, b.size),
                style,
                ink,
                true,
            );
        } else {
            button(out, state, assets, b, x, BUTTONS_Y, level);
        }
        out.control(target.clone(), slot, false);
        x += w + gap;
    }
}
