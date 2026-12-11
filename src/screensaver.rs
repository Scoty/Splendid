//! Splendid's screensaver: when it starts, which style and how it ends; and its page, Settings ›
//! Appearance › Screensaver. The drawn styles are in `saver.rs`.
//!
//! After the chosen minutes without the remote on a quiet Home, the interface clears away (as OK
//! on the video caption does). With the Wallpaper style that is all; with a drawn style the saver
//! fades in over it on black. Any key ends it. LG's own screen saver is never held back: it takes
//! over at the TV's own Start-after time, as it would over any app, which also lets the TV run
//! its panel care. So Splendid's shows only when its time is shorter than the TV's.
use crate::saver::{self, Frame, Showing, Style};
use crate::state::{Effect, State};
use splendid_protocol::settings::{self, Setting};
use std::time::Instant;

/// The page's rows, by the shared schema's ids (its Screensaver page): Splendid's screensaver,
/// then LG's own screen saver, which the TV starts at its own time.
const IDS: [&str; 6] = [
    "appearance.screensaver",
    "appearance.saver_style",
    "appearance.saver_brightness",
    "appearance.saver_preview",
    "home.tv_saver_handoff",
    "tv.screen_saver",
];
pub const ROWS: usize = IDS.len();
/// The Style row.
pub const STYLE_ROW: usize = 1;

pub fn row(i: usize) -> &'static Setting {
    settings::find(IDS[i.min(ROWS - 1)]).expect("the screensaver settings are in the schema")
}

pub fn activate(state: &mut State, i: usize) -> Vec<Effect> {
    let setting = row(i);
    // LG's own screen saver is the TV's to start.
    if setting.tv_control() {
        return state.tv_setting_activate(setting, &crate::state::Target::SaverRow(i));
    }
    if matches!(setting.kind, settings::Kind::Action { .. }) {
        return match crate::shared_settings::set(state, setting, &serde_json::Value::Null) {
            Ok(effects) => effects,
            Err(error) => {
                state.notify(error);
                vec![]
            }
        };
    }
    crate::shared_settings::activate(state, setting)
}

/// Left (-1) or Right (+1) on the Brightness row: one step down or up. Other rows: `None`.
pub fn nudge(state: &mut State, i: usize, by: i64) -> Option<Vec<Effect>> {
    let setting = row(i);
    let settings::Kind::Number { min, max, step, .. } = setting.kind else {
        return None;
    };
    if by == 0 {
        return None;
    }
    let now = crate::shared_settings::value(state, setting)
        .as_i64()
        .unwrap_or(max);
    let next = (now + by * step).clamp(min, max);
    if next == now {
        return Some(vec![]);
    }
    Some(
        crate::shared_settings::set(state, setting, &serde_json::Value::from(next))
            .unwrap_or_default(),
    )
}

/// The chosen style draws (not the wallpaper).
pub fn drawn(state: &State) -> bool {
    state.preferences.saver.style != "wallpaper"
}

/// A row's value, as the page shows it.
pub fn value(state: &State, i: usize) -> String {
    if row(i).is_action() {
        return String::new();
    }
    crate::shared_settings::label(state, row(i))
}

/// Under a row: the schema's note, or why it does nothing now.
pub fn note(state: &State, i: usize) -> String {
    let minutes = u32::from(state.preferences.screensaver_minutes);
    match i {
        0 if minutes == 0 => {
            "Off: Home stays as it is, and LG's screen saver comes at the TV's time".into()
        }
        // LG's own takes over at the TV's time, so Splendid's must come before it.
        0 if let Some(tv) = state.saver_minutes => {
            if minutes < tv {
                format!("Then LG's own screen saver at {tv} min, the TV's time")
            } else {
                format!("LG's own screen saver comes first, at {tv} min")
            }
        }
        STYLE_ROW => match Style::from_id(&state.preferences.saver.style) {
            Some(style) => style.about().into(),
            None if state.preferences.saver.style == "random" => {
                "A different drawn one each time".into()
            }
            None => row(i).description.unwrap_or_default().into(),
        },
        2..=3 if !drawn(state) => "For the drawn styles".into(),
        _ => row(i).description.unwrap_or_default().into(),
    }
}

/// The Appearance row's value.
pub fn row_value(state: &State) -> String {
    match state.preferences.screensaver_minutes {
        0 => "Off".into(),
        m => {
            let style = crate::shared_settings::label(state, row(STYLE_ROW));
            format!("{style}, {m} min")
        }
    }
}

/// A seed for a new saver.
fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

impl State {
    /// Starts the chosen drawn style, if one is chosen; `random` never repeats the last one.
    pub fn start_saver(&mut self) -> bool {
        let seed = seed();
        let Some(style) = saver::pick(&self.preferences.saver.style, seed, self.saver_last) else {
            return false;
        };
        self.saver_last = Some(style);
        self.saver = Some(Showing::new(style, seed));
        self.dirty = true;
        true
    }

    /// Settings › Appearance › Screensaver › Preview, on the TV or from the server page.
    pub fn preview_saver(&mut self) -> Result<(), String> {
        if !drawn(self) {
            return Err("Choose a drawn style to preview".into());
        }
        if !self.on_screen {
            return Err("Splendid isn't on screen".into());
        }
        self.start_saver();
        self.ambient = Some((true, Instant::now()));
        Ok(())
    }

    /// A key, a click or the screen going away: the saver fades out.
    pub fn end_saver(&mut self) {
        if let Some(showing) = self.saver.as_mut()
            && showing.ended.is_none()
        {
            showing.ended = Some(Instant::now());
            self.dirty = true;
        }
    }

    /// Splendid's window is back in front after an app, an input or LG's screen saver: that
    /// counts as use, and Home shows as it was at once, with no saver and nothing cleared away.
    pub fn back_in_front(&mut self) {
        self.input_seen();
        if self.ambient.is_some() || self.saver.is_some() {
            self.ambient = None;
            self.saver = None;
            self.dirty = true;
        }
    }

    /// Clears a faded-out saver; ends one a player or the setup has come over.
    pub fn saver_tick(&mut self) {
        if self.saver.is_none() {
            return;
        }
        if self.playback.is_some() || self.setup.is_some() {
            self.end_saver();
        }
        if self.saver.as_ref().is_some_and(Showing::gone) {
            self.saver = None;
            self.dirty = true;
        }
    }

    /// A drawn saver shows (and no key has ended it).
    #[cfg(test)]
    pub fn saver_showing(&self) -> bool {
        self.saver.as_ref().is_some_and(|s| s.ended.is_none())
    }
}

/// Draws the saver on screen over `area`.
pub fn draw(
    out: &mut Vec<crate::renderer::Draw>,
    state: &State,
    showing: &Showing,
    area: crate::state::Rect,
    now: time::OffsetDateTime,
) {
    let alpha = showing.alpha(state.preferences.reduced_motion);
    draw_style(
        out,
        state,
        showing.style,
        showing.started,
        showing.seed,
        alpha,
        area,
        0.,
        now,
    );
}

/// When the Settings preview's styles started: they run on from there.
pub fn preview_start() -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// Draws `style` as if started at `started`: on screen, and in the Settings preview.
#[allow(clippy::too_many_arguments)]
pub fn draw_style(
    out: &mut Vec<crate::renderer::Draw>,
    state: &State,
    style: Style,
    started: Instant,
    seed: u64,
    alpha: f32,
    area: crate::state::Rect,
    radius: f32,
    now: time::OffsetDateTime,
) {
    let language = state.preferences.language;
    let clock = language.clock(
        now,
        state.preferences.hour_24,
        state.preferences.show_seconds,
    );
    let date = language.date(now);
    let minute = now.unix_timestamp().div_euclid(60);
    let second = now.second() as f32 + now.nanosecond() as f32 / 1e9;
    let frame = Frame {
        t: started.elapsed().as_secs_f32(),
        seed,
        brightness: f32::from(state.preferences.saver.brightness) / 100.,
        alpha,
        clock: &clock,
        date: &date,
        minute,
        second,
        heading_scale: f32::from(state.preferences.heading_size_pct) / 100.,
        text_scale: f32::from(state.preferences.text_size_pct) / 100.,
    };
    saver::draw(out, area, radius, style, &frame);
}
