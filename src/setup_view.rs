//! Setup (see setup.rs): one step at a time over a frosted Home. The step's question at the
//! top, its choices in the middle, Back and Continue at the bottom. The choices are big cards
//! that show what Home will look like (the greeting, the clock), so nothing needs explaining.
use super::movie_view::{BUTTON_H, Button, button, button_width, two_state};
use super::tvos_settings_view::{self, CellContent};
use super::*;
use crate::setup::{
    CARD_H, CARD_W, CLOSE_TIME, COLUMNS, GRID_BOTTOM, GRID_LEFT, GRID_TOP, HOME_ROW, PITCH_X,
    PITCH_Y, PLACES, Setup, Step,
};
use crate::weather_phrases::GreetingStyle;

const TITLE_Y: f32 = 150.;
const HINT_Y: f32 = 240.;
/// Two choice cards side by side, centred.
const CHOICE_W: f32 = 560.;
const CHOICE_H: f32 = 300.;
const CHOICE_GAP: f32 = 48.;
const CHOICE_Y: f32 = 352.;
const CHOICE_RADIUS: f32 = 32.;
/// The column of rows under the cards (name, place search, places found).
const COLUMN_X: f32 = (1920. - 2. * CHOICE_W - CHOICE_GAP) / 2.;
const COLUMN_W: f32 = 2. * CHOICE_W + CHOICE_GAP;
const ROW_H: f32 = 80.;
const ROW_STEP: f32 = 88.;
const BUTTONS_Y: f32 = 944.;
const PILL_H: f32 = 64.;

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
    let language = state.preferences.language;
    if setup.step != Step::Welcome {
        let total = Step::ALL.len() - 1;
        let label = language.format(
            "setupStep",
            &[
                ("n", &setup.step.index().to_string()),
                ("total", &total.to_string()),
            ],
        );
        out.text(
            label,
            Rect::new(0., 60., 1920., 32.),
            text(22., 600, 0.04),
            c(0xffffff, 0.6),
            true,
        );
        progress_dots(out, state, setup.step.index(), total);
    }
    let start = out.draw.len();
    match setup.step {
        Step::Welcome => welcome(out, state, assets),
        Step::Greeting => greeting(out, state, assets, now),
        Step::Clock => clock(out, state, assets, now),
        Step::Weather => weather(out, state, assets),
        Step::Favorites => favorites(out, state, assets, setup),
    }
    // A new step glides in from the side it was asked from; the buttons stay put.
    let t = setup.step_progress();
    if !state.preferences.reduced_motion && t < 1. {
        let side = if setup.forward { 1. } else { -1. };
        motion::transform_group(&mut out.draw[start..], side * 40. * (1. - t), 0., t);
    }
    buttons(out, state, assets, setup.step);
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

fn welcome(out: &mut Scene, state: &State, assets: &Assets) {
    let language = state.preferences.language;
    out.text(
        language.t("setupWelcome"),
        Rect::new(0., 300., 1920., 110.),
        heading_fixed(assets, 84., 700).tracking(-0.03),
        WHITE,
        true,
    );
    out.text(
        language.t("setupWelcomeHint"),
        Rect::new(160., 424., 1600., 44.),
        text(30., 500, 0.),
        c(0xffffff, 0.72),
        true,
    );
    out.text(
        language.t("language").to_uppercase(),
        Rect::new(0., 560., 1920., 32.),
        text(22., 600, 0.04),
        c(0xffffff, 0.55),
        true,
    );
    let style = text(28., 600, 0.);
    let options: Vec<(Target, &str, bool)> = Language::ALL
        .iter()
        .enumerate()
        .map(|(i, option)| (Target::SetupChoice(i), option.name(), *option == language))
        .collect();
    pills(out, state, assets, 608., &options, style);
}

/// A centred row of pills; the chosen one has the accent edge and a check.
fn pills(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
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
    let mut x = (1920. - total) / 2.;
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

/// A big choice card: its name in the corner, a check when chosen, and a preview drawn by
/// `content` inside the card in the given ink.
fn choice_card(
    out: &mut Scene,
    state: &State,
    assets: &Assets,
    index: usize,
    label: &str,
    selected: bool,
    content: impl FnOnce(&mut Scene, Rect, Color),
) {
    let target = Target::SetupChoice(index);
    let rect = Rect::new(
        COLUMN_X + index as f32 * (CHOICE_W + CHOICE_GAP),
        CHOICE_Y,
        CHOICE_W,
        CHOICE_H,
    );
    let level = state.focus_level(&target);
    let ink = two_state(out, state, rect, CHOICE_RADIUS, level);
    if selected && level < 0.5 {
        accent_outline(out, state, rect, CHOICE_RADIUS);
    }
    let faint = [ink[0], ink[1], ink[2], ink[3] * 0.62];
    out.text(
        label,
        Rect::new(rect.x + 32., rect.y + 24., rect.w - 120., 36.),
        text(26., 600, 0.02),
        faint,
        false,
    );
    if selected {
        let badge = Rect::new(rect.x + rect.w - 32. - 40., rect.y + 22., 40., 40.);
        if level < 0.5 {
            accent_fill(out, badge, 20., state);
            out.icon(assets, "check", badge.inset(8.), accent_ink(state));
        } else {
            out.icon(assets, "check", badge.inset(6.), ink);
        }
    }
    content(
        out,
        Rect::new(rect.x + 32., rect.y + 76., rect.w - 64., rect.h - 100.),
        ink,
    );
    out.control(target, rect, false);
}

/// Words of `value` in at most `lines` lines of `width`; the last one cut with an ellipsis.
fn wrap(assets: &Assets, value: &str, style: TextStyle, width: f32, lines: usize) -> Vec<String> {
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

fn greeting(out: &mut Scene, state: &State, assets: &Assets, now: OffsetDateTime) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupGreetingTitle"),
        language.t("setupGreetingHint"),
    );
    let rude = state.preferences.greeting_style == GreetingStyle::Rude;
    let classic = language.greeting(now.hour(), &state.preferences.greeting_name);
    choice_card(out, state, assets, 0, "Classic", !rude, |out, r, ink| {
        let style = heading_fixed(assets, 52., 700).tracking(-0.02);
        let lines = wrap(assets, &classic, style, r.w, 2);
        let line_h = 64.;
        let top = r.y + (r.h - lines.len() as f32 * line_h) / 2.;
        for (n, line) in lines.iter().enumerate() {
            out.text(
                line.as_str(),
                Rect::new(r.x, top + n as f32 * line_h, r.w, line_h),
                style,
                ink,
                false,
            );
        }
    });
    // Rude follows the weather; until there is some, one of its lines shows what it is like.
    let (rude_title, rude_subtitle) = match &state.rude_weather.current {
        Some(phrase) => (phrase.title.clone(), phrase.subtitle.clone()),
        None => crate::weather_phrases::templates()
            .first()
            .map(|t| (t.title.clone(), t.subtitle.clone()))
            .unwrap_or_default(),
    };
    choice_card(out, state, assets, 1, "Rude", rude, |out, r, ink| {
        let style = heading_fixed(assets, 44., 700).tracking(-0.02);
        let lines = wrap(assets, &rude_title, style, r.w, 2);
        let line_h = 54.;
        let sub = text(25., 500, 0.);
        let block = lines.len() as f32 * line_h + 40.;
        let top = r.y + (r.h - block) / 2.;
        for (n, line) in lines.iter().enumerate() {
            out.text(
                line.as_str(),
                Rect::new(r.x, top + n as f32 * line_h, r.w, line_h),
                style,
                ink,
                false,
            );
        }
        out.text(
            tvos_settings_view::ellipsis_for_smart(assets, &rude_subtitle, sub, r.w),
            Rect::new(r.x, top + lines.len() as f32 * line_h + 6., r.w, 34.),
            sub,
            [ink[0], ink[1], ink[2], ink[3] * 0.72],
            false,
        );
    });
    // The name the greeting adds ("Good evening, Ana.").
    let typing = state.text_input_active() && state.keyboard_field == TextField::Name;
    let value = if typing {
        format!("{}|", state.greeting_name_draft)
    } else if state.preferences.greeting_name.trim().is_empty() {
        language.t("setupNameHint").to_owned()
    } else {
        state.preferences.greeting_name.clone()
    };
    tvos_settings_view::cell(
        out,
        state,
        assets,
        Target::SetupName,
        Rect::new(COLUMN_X, CHOICE_Y + CHOICE_H + 48., COLUMN_W, ROW_H),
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
        let label = language.t(if hour_24 { "hour24" } else { "hour12" });
        let sample = language.clock(now, hour_24, false);
        let selected = state.preferences.hour_24 == hour_24;
        choice_card(out, state, assets, index, label, selected, |out, r, ink| {
            let style = heading_fixed(assets, 84., 700).tracking(-0.03);
            out.text(
                sample.as_str(),
                Rect::new(r.x, r.y + (r.h - 104.) / 2., r.w, 104.),
                style,
                ink,
                true,
            );
        });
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
    let field = Rect::new(COLUMN_X, CHOICE_Y, COLUMN_W - ROW_H - 16., ROW_H);
    let typing = state.text_input_active() && state.keyboard_field == TextField::Location;
    let query = if typing {
        format!("{}|", state.weather.query)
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
    out.text(
        tvos_settings_view::ellipsis_for_smart(assets, &query, style, field.w - 110.),
        line_box(
            Rect::new(field.x + 76., field.y, field.w - 110., ROW_H),
            style,
        ),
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
    let mut y = CHOICE_Y + ROW_H + 24.;
    if state.weather.searching || state.weather.message.is_some() {
        let message = if state.weather.searching {
            language.t("searching")
        } else {
            language.t(state.weather.message.as_deref().unwrap_or(""))
        };
        out.text(
            message,
            Rect::new(COLUMN_X, y + 12., COLUMN_W, 44.),
            text(28., 500, 0.),
            c(0xffffff, 0.7),
            true,
        );
    } else if !state.weather.results.is_empty() {
        for (index, place) in state.weather.results.iter().take(PLACES).enumerate() {
            let detail = place.detail();
            tvos_settings_view::cell(
                out,
                state,
                assets,
                Target::SetupPlace(index),
                Rect::new(COLUMN_X, y, COLUMN_W, ROW_H),
                CellContent {
                    name: &place.name,
                    value: None,
                    desc: Some(&detail),
                    chevron: false,
                    checked: false,
                    partial: false,
                },
            );
            y += ROW_STEP;
        }
    } else if let Some(place) = &state.preferences.weather_location {
        let rect = Rect::new(COLUMN_X, y, COLUMN_W, ROW_H + 16.);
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
            Rect::new(COLUMN_X, y + 12., COLUMN_W, 44.),
            text(28., 500, 0.),
            c(0xffffff, 0.55),
            true,
        );
    }
    // Celsius or Fahrenheit.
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
    pills(out, state, assets, 820., &options, text(28., 600, 0.));
}

fn favorites(out: &mut Scene, state: &State, assets: &Assets, setup: &Setup) {
    let language = state.preferences.language;
    title(
        out,
        assets,
        language.t("setupFavoritesTitle"),
        language.t("setupFavoritesHint"),
    );
    let chosen = state.setup_chosen();
    let count = chosen.len().to_string();
    out.text(
        language.format("setupChosen", &[("n", &count)]),
        Rect::new(0., 290., 1920., 36.),
        text(25., 600, 0.02),
        if chosen.len() >= HOME_ROW {
            WHITE
        } else {
            c(0xffffff, 0.7)
        },
        true,
    );
    let apps = state.setup_apps();
    if apps.is_empty() {
        out.text(
            language.t(if state.loading {
                "setupLoadingApps"
            } else {
                "setupNoApps"
            }),
            Rect::new(0., 560., 1920., 44.),
            text(30., 500, 0.),
            c(0xffffff, 0.72),
            true,
        );
        return;
    }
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
    let primary = match step {
        Step::Welcome => language.t("setupStart"),
        Step::Favorites => language.t("done"),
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
