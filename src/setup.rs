//! Setup: a few questions over Home (language, navigation sounds, greeting, clock, weather
//! place, Home Assistant, favorite apps, Splendid as Home, privacy and unwanted apps).
//! It opens on the first start, when there is no settings file yet, and again from Settings ›
//! General › Run setup again. Every answer is saved as it is chosen, like in Settings, so a
//! setup left halfway keeps what was picked and carries on at the step it was left at;
//! finishing or skipping it marks it done.
//!
//! Splendid as Home is a step on a rooted TV whose webOS allows Home takeover. The privacy step
//! (the unwanted apps check of `src/unwanted.rs`, what LG collects, LG's ad servers) follows it
//! and shows while the root helper runs, which it does once Splendid is Home: chosen in a copy
//! opened as an app (where the helper may not run yet, or not be reachable from LG's jail), the
//! launcher that is Home then carries the setup on at the privacy step. The unwanted apps check
//! alone opens from Settings › System › Privacy › Found on this TV.
use crate::i18n::Language;
use crate::model::App;
use crate::smart_home::Command;
use crate::state::{Control, Direction, Effect, State, Target, TextField};
use crate::weather::Unit;
use crate::weather_phrases::GreetingStyle;
use serde::Serialize;
use std::time::Instant;

pub const OPEN_TIME: f32 = 0.32;
pub const CLOSE_TIME: f32 = 0.24;
/// A step's content glides in this long after Continue or Back.
pub const STEP_TIME: f32 = 0.28;
/// Favorite apps: the Apps page's six columns of Home-size cards.
pub const COLUMNS: usize = 6;
pub const CARD_W: f32 = crate::state::HOME_TILE_WIDTH;
pub const CARD_H: f32 = 154.4;
pub const PITCH_X: f32 = crate::state::HOME_TILE_PITCH;
/// A card and its name under it.
pub const PITCH_Y: f32 = CARD_H + 66.;
pub const GRID_LEFT: f32 = crate::state::HOME_STRIP_LEFT;
/// The grid scrolls between these lines; the title, hint and Home-row tray stay above and
/// the buttons below.
pub const GRID_TOP: f32 = 456.;
pub const GRID_BOTTOM: f32 = 900.;
/// How many favorites Home shows side by side; more scroll along the row.
pub const HOME_ROW: usize = 6;
/// Places found for the weather, at most.
pub const PLACES: usize = 4;
/// The step's preview fades to a new value this long (a choice, or the option in focus).
pub const PREVIEW_TIME: f32 = 0.18;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Step {
    Welcome,
    Sounds,
    Greeting,
    Clock,
    Weather,
    HomeAssistant,
    Favorites,
    /// Splendid as Home: Splendid takes over the Home button, or LG's Home stays.
    Home,
    /// Privacy: apps that sell the TV's internet connection or mine crypto (reported, removed
    /// on two presses of OK, and Block unwanted apps), then what LG collects and LG's ad
    /// servers. After Splendid as Home, as the root helper does it. Opened alone from Settings,
    /// only the unwanted apps check.
    Unwanted,
}

impl Step {
    pub const ALL: [Self; 9] = [
        Self::Welcome,
        Self::Sounds,
        Self::Greeting,
        Self::Clock,
        Self::Weather,
        Self::HomeAssistant,
        Self::Favorites,
        Self::Home,
        Self::Unwanted,
    ];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    /// The step's name in preferences.json (`setup_at`).
    pub fn key(self) -> &'static str {
        match self {
            Self::Welcome => "welcome",
            Self::Sounds => "sounds",
            Self::Greeting => "greeting",
            Self::Clock => "clock",
            Self::Weather => "weather",
            Self::HomeAssistant => "home-assistant",
            Self::Unwanted => "privacy",
            Self::Favorites => "favorites",
            Self::Home => "home",
        }
    }

    /// A step by its name; a name this build does not know is None (from the start).
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.key() == key)
    }
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub step: Step,
    /// Opened from Settings: Back on the first step returns there.
    pub from_settings: bool,
    pub opened: Instant,
    pub step_started: Instant,
    /// The last move was Continue (the new step comes from the right) or Back.
    pub forward: bool,
    /// Favorite apps grid offset, and where it glides to.
    pub scroll: f32,
    pub scroll_goal: f32,
    pub scrolled: Instant,
    /// The card Up from the buttons returns to.
    pub grid_focus: usize,
    /// What the preview shows (see `State::setup_preview_key`), and when that last changed
    /// within a step.
    pub preview_key: (Step, u64),
    pub preview_changed: Option<Instant>,
    /// Opened for this one step (from Settings): no other step, Done closes it.
    pub only: Option<Step>,
    /// Where focus returns when it closes, when not the Run setup again row.
    pub back_to: Option<Target>,
}

impl Setup {
    fn new(from_settings: bool) -> Self {
        let now = Instant::now();
        Self {
            step: Step::Welcome,
            from_settings,
            opened: now,
            step_started: now,
            forward: true,
            scroll: 0.,
            scroll_goal: 0.,
            scrolled: now,
            grid_focus: 0,
            preview_key: (Step::Welcome, 0),
            preview_changed: None,
            only: None,
            back_to: None,
        }
    }

    pub fn open_progress(&self) -> f32 {
        crate::motion::progress(self.opened.elapsed().as_secs_f32(), OPEN_TIME)
    }

    pub fn step_progress(&self) -> f32 {
        crate::motion::progress(self.step_started.elapsed().as_secs_f32(), STEP_TIME)
    }

    /// How far the preview has faded to its new value: 1 once settled.
    pub fn preview_progress(&self) -> f32 {
        self.preview_changed.map_or(1., |at| {
            crate::motion::progress(at.elapsed().as_secs_f32(), PREVIEW_TIME)
        })
    }

    pub fn animating(&self) -> bool {
        self.opened.elapsed().as_secs_f32() < OPEN_TIME
            || self.step_started.elapsed().as_secs_f32() < STEP_TIME
            || (self.scroll - self.scroll_goal).abs() > 0.35
            || self.preview_progress() < 1.
    }

    /// Grid offset that keeps card `index` whole between the grid's lines.
    fn reveal(&mut self, index: usize, count: usize) {
        let row = (index / COLUMNS) as f32;
        let rows = count.div_ceil(COLUMNS) as f32;
        let top = row * PITCH_Y;
        // Room for the focused card's zoom and its name under it.
        let view = GRID_BOTTOM - GRID_TOP - 24.;
        if top < self.scroll_goal {
            self.scroll_goal = top;
        } else if top + PITCH_Y > self.scroll_goal + view {
            self.scroll_goal = top + PITCH_Y - view;
        }
        let max = (rows * PITCH_Y - view).max(0.);
        self.scroll_goal = self.scroll_goal.clamp(0., max);
    }
}

impl State {
    /// Opens the setup over whatever is in front; from Settings, Back on the first step and
    /// the last step's Done return to the Settings row.
    pub fn open_setup(&mut self, from_settings: bool) {
        self.overlay = None;
        self.moving = None;
        self.weather.cancel_search();
        self.setup = Some(Setup::new(from_settings));
        self.setup_closing = None;
        self.focus_tweens.clear();
        self.focus = Target::SetupNext;
        self.focus_started = Instant::now();
        self.pointer = false;
        self.dirty = true;
    }

    /// Opens the first-run setup where it was left (`setup_at`): at the step it showed last, or
    /// the nearest one this start offers. Splendid as Home chosen there carries on after that
    /// step once this copy is Home, and nothing following it ends the setup at once.
    pub fn resume_setup(&mut self) -> Vec<Effect> {
        let saved = self
            .preferences
            .setup_at
            .as_deref()
            .and_then(Step::from_key);
        let steps = self.setup_steps();
        let step = match saved {
            None | Some(Step::Welcome) => Some(Step::Welcome),
            Some(Step::Home) if self.setup_home_on() => steps
                .iter()
                .find(|step| step.index() > Step::Home.index())
                .copied(),
            Some(saved) => steps
                .iter()
                .find(|step| step.index() >= saved.index())
                .or(steps.last())
                .copied(),
        };
        let Some(step) = step else {
            // Every step is answered: done, as Done would end it.
            self.preferences.setup_pending = false;
            self.preferences.setup_at = None;
            let language = self.preferences.language;
            self.notify(language.t("setupSaved"));
            return vec![Effect::Save];
        };
        self.open_setup(false);
        if step == Step::Welcome {
            return vec![];
        }
        self.setup_go(step)
    }

    /// Opens one step alone over Settings (the unwanted apps check from the Privacy page);
    /// Back or Done returns to `back_to`.
    pub fn open_setup_step(&mut self, step: Step, back_to: Target) -> Vec<Effect> {
        self.open_setup(true);
        let Some(setup) = self.setup.as_mut() else {
            return vec![];
        };
        setup.only = Some(step);
        setup.back_to = Some(back_to);
        setup.step = step;
        setup.preview_key = (step, 0);
        let mut effects = vec![];
        if step == Step::Unwanted {
            effects.extend(self.unwanted_opened());
        }
        let entry = self.setup_entry();
        self.focus = entry;
        effects
    }

    /// Leaves the setup, finished or skipped: it is done either way and is not asked again.
    fn close_setup(&mut self) -> Vec<Effect> {
        let Some(setup) = self.setup.take() else {
            return vec![];
        };
        let mut effects = vec![Effect::Save];
        if setup.step == Step::HomeAssistant {
            effects.push(Effect::HomeAssistant(Command::EndPairing));
        }
        self.weather.cancel_search();
        self.focus_tweens.clear();
        self.unwanted_confirm = None;
        self.focus = if let Some(target) = setup.back_to.clone() {
            target
        } else if setup.from_settings {
            Target::Setting(crate::state::RUN_SETUP_ROW)
        } else {
            self.first_content()
        };
        self.focus_started = Instant::now();
        // One step opened alone is not the setup: it is neither finished nor announced.
        if setup.only.is_none() {
            self.preferences.setup_pending = false;
            self.preferences.setup_at = None;
            let language = self.preferences.language;
            self.notify(language.t("setupSaved"));
        }
        self.setup_closing = Some((Box::new(setup), Instant::now()));
        self.dirty = true;
        effects
    }

    /// The steps this setup goes through: Home Assistant only while its add-on is on, Splendid
    /// as Home only where it can be, privacy only while the root helper runs (running as Home,
    /// it does: it made Splendid Home, though it may not have said so yet).
    pub fn setup_steps(&self) -> Vec<Step> {
        if let Some(only) = self.setup.as_ref().and_then(|s| s.only) {
            return vec![only];
        }
        Step::ALL
            .into_iter()
            .filter(|step| match step {
                Step::HomeAssistant => self.addon_on(crate::addons::Addon::SmartHome),
                Step::Unwanted => self.as_home || self.safety.is_some() || self.unwanted.is_some(),
                Step::Home => self.setup_home_offered(),
                _ => true,
            })
            .collect()
    }

    /// Splendid as Home can be offered: a rooted TV (the root helper runs, or root features
    /// answer) whose webOS allows Home takeover, as far as the helper says. Running as Home, it
    /// is, before the helper says anything.
    pub fn setup_home_offered(&self) -> bool {
        self.as_home
            || match &self.safety {
                Some(status) => status.takeover_supported(),
                None => self.root.is_some(),
            }
    }

    /// Splendid is Home now (or is becoming it).
    pub fn setup_home_on(&self) -> bool {
        self.as_home || self.safety.as_ref().is_some_and(|status| status.enabled)
    }

    /// The privacy step opened in the setup, not alone from Settings: it lists what LG collects
    /// and LG's ad servers after the unwanted apps check.
    pub fn setup_privacy_full(&self) -> bool {
        self.setup
            .as_ref()
            .is_some_and(|setup| setup.step == Step::Unwanted && setup.only.is_none())
    }

    /// The privacy step's rows from the top: the unwanted apps check's rows, Block unwanted
    /// apps, then (in the setup) what LG collects and LG's ad servers.
    pub fn setup_privacy_list(&self) -> Vec<Target> {
        let mut list: Vec<Target> = (0..self.unwanted_rows().len())
            .map(Target::SetupUnwanted)
            .collect();
        list.push(Target::SetupBlock);
        if self.setup_privacy_full() {
            list.extend((0..PRIVACY.len()).map(Target::SetupPrivacy));
        }
        list
    }

    /// The step after `step` (or before it, not `forward`) in this setup.
    pub fn setup_neighbour(&self, step: Step, forward: bool) -> Option<Step> {
        let steps = self.setup_steps();
        let at = steps.iter().position(|s| *s == step)?;
        if forward {
            steps.get(at + 1).copied()
        } else {
            at.checked_sub(1).map(|i| steps[i])
        }
    }

    /// Where `step` is in this setup, Welcome being 0, and how many steps follow Welcome.
    pub fn setup_position(&self, step: Step) -> (usize, usize) {
        let steps = self.setup_steps();
        let at = steps.iter().position(|s| *s == step).unwrap_or(0);
        (at, steps.len() - 1)
    }

    /// The apps offered as favorites: every app on the TV, in the Apps page's order.
    pub fn setup_apps(&self) -> &[App] {
        &self.inventory.apps
    }

    /// The favorites as Home lists them, apps that are no longer installed left out.
    pub fn setup_chosen(&self) -> Vec<String> {
        self.preferences
            .favorites(&self.inventory.apps)
            .into_iter()
            .filter(|id| self.inventory.apps.iter().any(|app| &app.id == id))
            .collect()
    }

    /// Where focus starts on a step: the current choice, the search field, the first app.
    pub fn setup_entry(&self) -> Target {
        let Some(setup) = self.setup.as_ref() else {
            return Target::SetupNext;
        };
        match setup.step {
            Step::Welcome => Target::SetupNext,
            Step::Sounds => Target::SetupChoice(usize::from(!self.preferences.ui_sounds)),
            Step::Greeting => Target::SetupChoice(usize::from(
                self.preferences.greeting_style == GreetingStyle::Rude,
            )),
            Step::Clock => Target::SetupChoice(usize::from(self.preferences.hour_24)),
            Step::Weather => Target::SetupQuery,
            Step::HomeAssistant if self.setup_ha_connected() => Target::SetupNext,
            Step::HomeAssistant if !self.ha_servers.is_empty() => Target::SetupHaServer(0),
            Step::HomeAssistant => Target::SetupHaAddress,
            Step::Unwanted if !self.unwanted_rows().is_empty() => Target::SetupUnwanted(0),
            // In the setup, the first of its settings; alone, nothing was found: Done.
            Step::Unwanted if setup.only.is_none() => Target::SetupBlock,
            Step::Unwanted => Target::SetupNext,
            Step::Favorites if self.setup_apps().is_empty() => Target::SetupNext,
            Step::Favorites => Target::SetupApp(setup.grid_focus.min(self.setup_apps().len() - 1)),
            Step::Home => Target::SetupChoice(usize::from(!self.setup_home_on())),
        }
    }

    /// The option the preview shows on a step: the one in focus, else the one chosen.
    fn setup_focused_choice(&self, step: Step) -> Option<usize> {
        match (&self.focus, self.setup.as_ref()) {
            (Target::SetupChoice(index), Some(setup)) if setup.step == step => Some(*index),
            _ => None,
        }
    }

    pub fn setup_shown_language(&self) -> Language {
        self.setup_focused_choice(Step::Welcome)
            .and_then(|index| Language::ALL.get(index).copied())
            .unwrap_or(self.preferences.language)
    }

    /// Navigation sounds: On is the first choice, Off the second.
    pub fn setup_shown_sounds(&self) -> bool {
        self.setup_focused_choice(Step::Sounds)
            .map_or(self.preferences.ui_sounds, |index| index == 0)
    }

    /// Whether a remote press clicks now. On the sounds step the option in focus decides, so
    /// moving onto On plays a sample click and Off is silent, before either is chosen.
    pub fn ui_sounds_heard(&self) -> bool {
        match self.setup.as_ref() {
            Some(setup) if setup.step == Step::Sounds => self.setup_shown_sounds(),
            _ => self.preferences.ui_sounds,
        }
    }

    /// Whether the sound device is wanted open: while the sounds are on, and on the sounds step
    /// for its sample. With the sounds off it is never opened anywhere else.
    pub fn ui_sounds_wanted(&self) -> bool {
        self.preferences.ui_sounds
            || self
                .setup
                .as_ref()
                .is_some_and(|setup| setup.step == Step::Sounds)
    }

    pub fn setup_shown_rude(&self) -> bool {
        self.setup_focused_choice(Step::Greeting).map_or(
            self.preferences.greeting_style == GreetingStyle::Rude,
            |index| index == 1,
        )
    }

    pub fn setup_shown_hour_24(&self) -> bool {
        self.setup_focused_choice(Step::Clock)
            .map_or(self.preferences.hour_24, |index| index == 1)
    }

    /// A place found and in focus, else the place chosen.
    pub fn setup_shown_place(&self) -> Option<&crate::weather::Location> {
        match self.focus {
            Target::SetupPlace(index) => self.weather.results.get(index),
            _ => self.preferences.weather_location.as_ref(),
        }
    }

    pub fn setup_shown_unit(&self) -> Unit {
        match self.focus {
            Target::SetupUnit(1) => Unit::Fahrenheit,
            Target::SetupUnit(_) => Unit::Celsius,
            _ => self.preferences.temperature_unit,
        }
    }

    /// Home Assistant is signed in: the step shows the connection and the Smart Home tab.
    pub fn setup_ha_connected(&self) -> bool {
        !self.preferences.smart_home.server_url.trim().is_empty()
    }

    /// The Home Assistant step starts the phone sign-in as Settings › Smart Home › Connect does:
    /// a QR code once a server is chosen, or the token page's.
    fn setup_ha_begin(&mut self) -> Vec<Effect> {
        self.ha_address_draft = self.preferences.smart_home.server_url.clone();
        self.ha_discovery_since = Instant::now();
        self.ha_token_qr = false;
        self.ha_auth_status = "Starting phone sign-in…".into();
        self.ha_qr.clear();
        self.ha_fallback_qr.clear();
        vec![Effect::HomeAssistant(Command::BeginPairing {
            server: self.ha_address_draft.clone(),
        })]
    }

    /// Signed in to Home Assistant while the setup is open: on its step, Continue is next.
    pub(crate) fn setup_ha_signed_in(&mut self) {
        let on_step = self
            .setup
            .as_ref()
            .is_some_and(|setup| setup.step == Step::HomeAssistant);
        if on_step && self.overlay.is_none() {
            self.setup_focus(Target::SetupNext);
        }
    }

    /// The preview shows an option in focus that is not the chosen one: OK would choose it.
    pub fn setup_preview_pending(&self) -> bool {
        let Some(setup) = self.setup.as_ref() else {
            return false;
        };
        match setup.step {
            Step::Welcome => self.setup_shown_language() != self.preferences.language,
            Step::Sounds => self.setup_shown_sounds() != self.preferences.ui_sounds,
            Step::Greeting => {
                self.setup_shown_rude() != (self.preferences.greeting_style == GreetingStyle::Rude)
            }
            Step::Clock => self.setup_shown_hour_24() != self.preferences.hour_24,
            Step::Weather => {
                matches!(self.focus, Target::SetupPlace(_))
                    || self.setup_shown_unit() != self.preferences.temperature_unit
            }
            Step::Home => self.setup_shown_home() != self.setup_home_on(),
            Step::HomeAssistant | Step::Unwanted | Step::Favorites => false,
        }
    }

    /// Splendid as Home: the choice in focus (Splendid first, LG's Home second), else Home now.
    pub fn setup_shown_home(&self) -> bool {
        self.setup_focused_choice(Step::Home)
            .map_or(self.setup_home_on(), |index| index == 0)
    }

    /// Identity of what the step's preview shows; a change fades it in. Typing a name is
    /// left out, so the greeting follows each letter at once.
    fn setup_preview_key(&self) -> Option<(Step, u64)> {
        use std::hash::{Hash, Hasher};
        let step = self.setup.as_ref()?.step;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match step {
            Step::Welcome => self.setup_shown_language().code().hash(&mut h),
            Step::Sounds => self.setup_shown_sounds().hash(&mut h),
            Step::Greeting => self.setup_shown_rude().hash(&mut h),
            Step::Clock => self.setup_shown_hour_24().hash(&mut h),
            Step::Weather => {
                self.setup_shown_place()
                    .map(|place| place.key())
                    .hash(&mut h);
                (self.setup_shown_unit() == Unit::Fahrenheit).hash(&mut h);
            }
            Step::HomeAssistant => {
                self.setup_ha_connected().hash(&mut h);
                self.preferences.smart_home.show_tab.hash(&mut h);
                self.ha_token_qr.hash(&mut h);
                self.ha_qr.is_empty().hash(&mut h);
            }
            Step::Unwanted => {
                // The row in focus and what it says.
                format!("{:?}", self.focus).hash(&mut h);
                format!("{:?}", self.preferences.privacy).hash(&mut h);
                if let Target::SetupUnwanted(index) = self.focus
                    && let Some(row) = self.unwanted_rows().get(index)
                {
                    format!("{row:?}").hash(&mut h);
                    self.unwanted_confirming(row).hash(&mut h);
                }
            }
            Step::Favorites => self.setup_chosen().hash(&mut h),
            Step::Home => self.setup_shown_home().hash(&mut h),
        }
        Some((step, h.finish()))
    }

    pub(crate) fn setup_focus(&mut self, target: Target) {
        if self.focus != target {
            self.focus_started = Instant::now();
            // Moving away from a row that asked "remove?" takes the question back.
            self.unwanted_confirm = None;
        }
        self.pointer = false;
        self.change_focus(target.clone());
        if let Target::SetupApp(index) = target {
            let count = self.setup_apps().len();
            if let Some(setup) = self.setup.as_mut() {
                setup.grid_focus = index;
                setup.reveal(index, count);
            }
        }
        // The privacy row Up from the buttons returns to.
        if let Some(at) = self.setup_privacy_list().iter().position(|t| *t == target)
            && let Some(setup) = self.setup.as_mut()
            && setup.step == Step::Unwanted
        {
            setup.grid_focus = at;
        }
        self.dirty = true;
    }

    fn setup_go(&mut self, step: Step) -> Vec<Effect> {
        let Some(setup) = self.setup.as_mut() else {
            return vec![];
        };
        let mut effects = vec![];
        if setup.step == Step::Weather {
            self.weather.cancel_search();
        }
        // The sign-in listener lives only while its step shows, as on Settings' Connect page.
        if setup.step == Step::HomeAssistant {
            effects.push(Effect::HomeAssistant(Command::EndPairing));
        }
        setup.forward = step.index() > setup.step.index();
        setup.step = step;
        setup.step_started = Instant::now();
        setup.scroll = 0.;
        setup.scroll_goal = 0.;
        setup.grid_focus = 0;
        let alone = setup.only.is_some();
        self.focus_tweens.clear();
        // A setup still to finish opens again at this step (`resume_setup`).
        if self.preferences.setup_pending
            && !alone
            && self.preferences.setup_at.as_deref() != Some(step.key())
        {
            self.preferences.setup_at = Some(step.key().into());
            effects.push(Effect::Save);
        }
        if step == Step::HomeAssistant && !self.setup_ha_connected() {
            effects.extend(self.setup_ha_begin());
        }
        if step == Step::Unwanted {
            effects.extend(self.unwanted_opened());
        }
        let entry = self.setup_entry();
        self.setup_focus(entry);
        effects
    }

    /// Up, Down, Left and Right inside the setup. The app grid moves by card; everything else
    /// moves to the nearest control that way, like the rest of Splendid.
    pub fn setup_direction(&mut self, direction: Direction, controls: &[Control]) -> Vec<Effect> {
        self.pointer = false;
        self.dirty = true;
        let Some(setup) = self.setup.as_ref() else {
            return vec![];
        };
        let count = self.setup_apps().len();
        if setup.step == Step::Favorites {
            let next = match (&self.focus, direction) {
                (Target::SetupApp(i), direction) => {
                    let i = *i;
                    let column = i % COLUMNS;
                    match direction {
                        Direction::Left => (column > 0).then(|| Target::SetupApp(i - 1)),
                        Direction::Right => {
                            (column + 1 < COLUMNS && i + 1 < count).then(|| Target::SetupApp(i + 1))
                        }
                        Direction::Up => (i >= COLUMNS).then(|| Target::SetupApp(i - COLUMNS)),
                        Direction::Down if i + COLUMNS < count => {
                            Some(Target::SetupApp(i + COLUMNS))
                        }
                        // The last row may be short: its last card.
                        Direction::Down if (i / COLUMNS + 1) * COLUMNS < count => {
                            Some(Target::SetupApp(count - 1))
                        }
                        Direction::Down => Some(Target::SetupNext),
                    }
                }
                (Target::SetupNext | Target::SetupBack, Direction::Up) if count > 0 => {
                    Some(Target::SetupApp(setup.grid_focus.min(count - 1)))
                }
                _ => None,
            };
            if let Some(next) = next {
                self.setup_focus(next);
                return vec![];
            }
            if matches!(self.focus, Target::SetupApp(_)) {
                return vec![];
            }
        }
        // The privacy rows are a list that scrolls: Up and Down go row by row, past the ones
        // out of view, and Down from the last row reaches Continue.
        if setup.step == Step::Unwanted {
            let list = self.setup_privacy_list();
            let back_to = setup.grid_focus.min(list.len().saturating_sub(1));
            let next = match (list.iter().position(|t| *t == self.focus), direction) {
                (Some(at), Direction::Up) => Some(list.get(at.wrapping_sub(1)).cloned()),
                (Some(at), Direction::Down) => {
                    Some(Some(list.get(at + 1).cloned().unwrap_or(Target::SetupNext)))
                }
                (Some(_), _) => Some(None),
                (None, Direction::Up) if !list.is_empty() => Some(list.get(back_to).cloned()),
                _ => None,
            };
            if let Some(next) = next {
                if let Some(next) = next {
                    self.setup_focus(next);
                }
                return vec![];
            }
        }
        let Some(current) = controls.iter().find(|c| c.target == self.focus) else {
            let entry = self.setup_entry();
            self.setup_focus(entry);
            return vec![];
        };
        let (x, y) = current.rect.center();
        let r = current.rect;
        // How far apart two spans are along the other axis (0 when they overlap), so a wide
        // row right below counts as straight below whatever part of it is under focus.
        let gap = |a: f32, a_len: f32, b: f32, b_len: f32| {
            (a.max(b) - (a + a_len).min(b + b_len)).max(0.)
        };
        let next = controls
            .iter()
            .filter(|c| c.target != self.focus)
            .filter_map(|candidate| {
                let c = candidate.rect;
                let (cx, cy) = c.center();
                let (primary, cross, apart, overlap) = match direction {
                    Direction::Up => (
                        y - cy,
                        (x - cx).abs(),
                        gap(r.x, r.w, c.x, c.w),
                        (r.w + c.w) / 2.,
                    ),
                    Direction::Down => (
                        cy - y,
                        (x - cx).abs(),
                        gap(r.x, r.w, c.x, c.w),
                        (r.w + c.w) / 2.,
                    ),
                    Direction::Left => (
                        x - cx,
                        (y - cy).abs(),
                        gap(r.y, r.h, c.y, c.h),
                        (r.h + c.h) / 2.,
                    ),
                    Direction::Right => (
                        cx - x,
                        (y - cy).abs(),
                        gap(r.y, r.h, c.y, c.h),
                        (r.h + c.h) / 2.,
                    ),
                };
                (primary > 1.).then(|| {
                    let off_line = if cross >= overlap { 10000. } else { 0. };
                    // Between two buttons as near, the step's main one.
                    let main = if candidate.target == Target::SetupNext {
                        -1.
                    } else {
                        0.
                    };
                    let score = primary + apart * 2. + cross * 0.1 + off_line + main;
                    (candidate.target.clone(), score)
                })
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(target, _)| target);
        // Down from the step's choices lands on its main button; Back is Left of it (and the
        // remote's own Back does the same).
        let buttons = [Target::SetupNext, Target::SetupBack, Target::SetupSkip];
        let next = match next {
            Some(Target::SetupBack | Target::SetupSkip)
                if matches!(direction, Direction::Down) && !buttons.contains(&self.focus) =>
            {
                Some(Target::SetupNext)
            }
            next => next,
        };
        if let Some(next) = next {
            self.setup_focus(next);
        }
        vec![]
    }

    /// OK on a setup control; None when focus is not on one (the keyboard's keys).
    pub fn setup_activate(&mut self) -> Option<Vec<Effect>> {
        let step = self.setup.as_ref()?.step;
        self.dirty = true;
        let effects = match self.focus.clone() {
            Target::SetupNext => match self.setup_neighbour(step, true) {
                Some(next) => self.setup_go(next),
                None => self.close_setup(),
            },
            Target::SetupBack => match self.setup_neighbour(step, false) {
                Some(previous) => self.setup_go(previous),
                None => vec![],
            },
            Target::SetupSkip => self.close_setup(),
            Target::SetupChoice(index) => {
                match step {
                    Step::Welcome => {
                        self.preferences.language =
                            Language::ALL[index.min(Language::ALL.len() - 1)];
                    }
                    Step::Sounds => self.preferences.ui_sounds = index == 0,
                    Step::Greeting => {
                        self.preferences.greeting_style = if index == 1 {
                            GreetingStyle::Rude
                        } else {
                            GreetingStyle::Classic
                        };
                    }
                    Step::Clock => self.preferences.hour_24 = index == 1,
                    Step::Home => return Some(self.setup_home_choose(index == 0)),
                    Step::Weather | Step::HomeAssistant | Step::Unwanted | Step::Favorites => {
                        return Some(vec![]);
                    }
                }
                vec![Effect::Save]
            }
            Target::SetupName => {
                self.open_keyboard(TextField::Name);
                vec![]
            }
            Target::SetupQuery => {
                self.weather.edit(String::new());
                self.open_keyboard(TextField::Location);
                vec![]
            }
            Target::SetupSearch => self
                .weather
                .search(self.preferences.language)
                .map(|command| vec![Effect::Weather(command)])
                .unwrap_or_default(),
            Target::SetupPlace(index) => {
                let Some(place) = self.weather.results.get(index).cloned() else {
                    return Some(vec![]);
                };
                self.preferences.weather_location = Some(place);
                self.weather.invalidate_forecast();
                self.weather.cancel_search();
                self.setup_focus(Target::SetupNext);
                vec![Effect::Save]
            }
            Target::SetupUnit(index) => {
                self.preferences.temperature_unit = if index == 1 {
                    Unit::Fahrenheit
                } else {
                    Unit::Celsius
                };
                vec![Effect::Save]
            }
            Target::SetupHaServer(index) => {
                let Some(server) = self.ha_servers.get(index) else {
                    return Some(vec![]);
                };
                self.ha_address_draft = server.url.clone();
                self.ha_auth_status = "Starting phone sign-in…".into();
                self.ha_qr.clear();
                self.ha_fallback_qr.clear();
                vec![Effect::HomeAssistant(Command::BeginPairing {
                    server: self.ha_address_draft.clone(),
                })]
            }
            Target::SetupHaAddress => {
                self.open_keyboard(TextField::HomeAddress);
                vec![]
            }
            Target::SetupHaToken => {
                self.ha_token_qr = !self.ha_token_qr;
                vec![]
            }
            Target::SetupHaRetry => {
                self.ha_auth_status = "Starting phone sign-in…".into();
                self.ha_qr.clear();
                self.ha_fallback_qr.clear();
                vec![Effect::HomeAssistant(Command::BeginPairing {
                    server: self.ha_address_draft.clone(),
                })]
            }
            Target::SetupHaTab => {
                self.preferences.smart_home.show_tab = !self.preferences.smart_home.show_tab;
                vec![Effect::Save]
            }
            Target::SetupUnwanted(index) => self.unwanted_activate(index),
            Target::SetupBlock => {
                self.preferences.privacy.block_unwanted = !self.preferences.privacy.block_unwanted;
                vec![Effect::Save]
            }
            Target::SetupPrivacy(index) => match privacy_setting(index) {
                Some(setting) => crate::shared_settings::activate(self, setting),
                None => vec![],
            },
            Target::SetupApp(index) => {
                let Some(id) = self.setup_apps().get(index).map(|app| app.id.clone()) else {
                    return Some(vec![]);
                };
                let mut chosen = self.preferences.favorites(&self.inventory.apps);
                if chosen.contains(&id) {
                    chosen.retain(|item| item != &id);
                } else {
                    chosen.push(id.clone());
                    // A favorite is on Home, so it is not hidden.
                    self.preferences.hidden.retain(|item| item != &id);
                }
                self.preferences.favorites = Some(chosen);
                vec![Effect::Save]
            }
            _ => return None,
        };
        Some(effects)
    }

    /// Splendid as Home chosen (or LG's Home), as Settings › System › Splendid as Home does it:
    /// taking over at once, giving Home back to LG only on a second OK.
    ///
    /// Taking over starts a new launcher as Home, beside this copy opened as an app: the setup
    /// carries on there after this step (a setup run again from Settings too), so it is saved
    /// as still to finish, at this step, and handed over to Home before Home starts.
    fn setup_home_choose(&mut self, splendid: bool) -> Vec<Effect> {
        let on = self.setup_home_on();
        if splendid && !on {
            let language = self.preferences.language;
            self.notify(language.t("setupHomeMaking"));
            if self
                .setup
                .as_ref()
                .is_some_and(|setup| setup.only.is_none())
            {
                self.preferences.setup_pending = true;
                self.preferences.setup_at = Some(Step::Home.key().into());
            }
            vec![Effect::Save, Effect::HomeHandOver]
        } else if !splendid && on {
            let language = self.preferences.language;
            if self.confirmed(&Target::SetupChoice(1), language.t("setupHomeGiveBack")) {
                vec![Effect::Safety("disable")]
            } else {
                vec![]
            }
        } else {
            vec![]
        }
    }

    /// Back: the step before; on the first step, back to Settings when opened from there. On
    /// the first start it stays: Skip is the way out.
    pub fn setup_back(&mut self) -> Vec<Effect> {
        let Some(setup) = self.setup.as_ref() else {
            return vec![];
        };
        let (step, from_settings) = (setup.step, setup.from_settings);
        self.dirty = true;
        match self.setup_neighbour(step, false) {
            Some(previous) => self.setup_go(previous),
            None if from_settings => self.close_setup(),
            None => vec![],
        }
    }

    /// The keyboard closed on a setup field: a typed place is looked for at once.
    pub(crate) fn setup_text_done(&mut self) -> Vec<Effect> {
        if self.setup.is_none() || self.keyboard_field != TextField::Location {
            return vec![];
        }
        if self.weather.query.trim().is_empty() {
            return vec![];
        }
        self.weather
            .search(self.preferences.language)
            .map(|command| vec![Effect::Weather(command)])
            .unwrap_or_default()
    }

    /// Where focus goes while the keyboard is open, and after it closes.
    pub(crate) fn setup_text_target(&self, field: TextField) -> Option<Target> {
        self.setup.as_ref()?;
        match field {
            TextField::Name => Some(Target::SetupName),
            TextField::Location => Some(Target::SetupQuery),
            TextField::HomeAddress => Some(Target::SetupHaAddress),
            _ => None,
        }
    }

    /// The wheel over the app grid.
    pub fn setup_wheel(&mut self, pixels: f32) {
        let count = self.setup_apps().len();
        if let Some(setup) = self.setup.as_mut()
            && setup.step == Step::Favorites
        {
            let view = GRID_BOTTOM - GRID_TOP - 24.;
            let max = (count.div_ceil(COLUMNS) as f32 * PITCH_Y - view).max(0.);
            setup.scroll_goal = (setup.scroll_goal + pixels).clamp(0., max);
            self.dirty = true;
        }
    }

    pub fn setup_tick(&mut self) {
        if self
            .setup_closing
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed().as_secs_f32() >= CLOSE_TIME)
        {
            self.setup_closing = None;
        }
        if self.setup_closing.is_some() {
            self.dirty = true;
        }
        let reduced = self.preferences.reduced_motion;
        let key = self.setup_preview_key();
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
        if let Some(key) = key
            && key != setup.preview_key
        {
            // A new step brings its own preview in with its content; within a step, a new
            // value fades in.
            if key.0 == setup.preview_key.0 && setup.preview_key.1 != 0 && !reduced {
                setup.preview_changed = Some(Instant::now());
            }
            setup.preview_key = key;
            self.dirty = true;
        }
        let dt = setup.scrolled.elapsed().as_secs_f32().min(0.05);
        setup.scrolled = Instant::now();
        let next = crate::motion::chase(setup.scroll, setup.scroll_goal, dt, reduced);
        if next != setup.scroll {
            setup.scroll = next;
            self.dirty = true;
        }
        if setup.animating() {
            self.dirty = true;
        }
    }

    pub fn setup_animating(&self) -> bool {
        self.setup.as_ref().is_some_and(Setup::animating) || self.setup_closing.is_some()
    }
}

/// What LG collects and LG's ad servers, as the setup's privacy step lists them (ids in the
/// shared settings schema, Settings › System › Privacy).
pub const PRIVACY: [&str; 5] = [
    "privacy.viewing",
    "privacy.ads",
    "privacy.reports",
    "privacy.logs",
    "privacy.blocker",
];

/// The schema's setting for privacy row `index`.
pub fn privacy_setting(index: usize) -> Option<&'static splendid_protocol::settings::Setting> {
    splendid_protocol::settings::find(PRIVACY.get(index)?)
}
