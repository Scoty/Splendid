//! Setup: a few questions over Home (language, greeting, clock, weather place, favorite apps).
//! It opens on the first start, when there is no settings file yet, and again from Settings ›
//! General › Run setup again. Every answer is saved as it is chosen, like in Settings, so a
//! setup left halfway keeps what was picked; finishing or skipping it marks it done.
use crate::i18n::Language;
use crate::model::App;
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
/// The grid scrolls between these lines; the title stays above and the buttons below.
pub const GRID_TOP: f32 = 348.;
pub const GRID_BOTTOM: f32 = 900.;
/// How many favorites Home shows side by side; more scroll along the row.
pub const HOME_ROW: usize = 6;
/// Places found for the weather, at most.
pub const PLACES: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Step {
    Welcome,
    Greeting,
    Clock,
    Weather,
    Favorites,
}

impl Step {
    pub const ALL: [Self; 5] = [
        Self::Welcome,
        Self::Greeting,
        Self::Clock,
        Self::Weather,
        Self::Favorites,
    ];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }
    fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }
    fn previous(self) -> Option<Self> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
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
        }
    }

    pub fn open_progress(&self) -> f32 {
        crate::motion::progress(self.opened.elapsed().as_secs_f32(), OPEN_TIME)
    }

    pub fn step_progress(&self) -> f32 {
        crate::motion::progress(self.step_started.elapsed().as_secs_f32(), STEP_TIME)
    }

    pub fn animating(&self) -> bool {
        self.opened.elapsed().as_secs_f32() < OPEN_TIME
            || self.step_started.elapsed().as_secs_f32() < STEP_TIME
            || (self.scroll - self.scroll_goal).abs() > 0.35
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

    /// Leaves the setup, finished or skipped: it is done either way and is not asked again.
    fn close_setup(&mut self) -> Vec<Effect> {
        let Some(setup) = self.setup.take() else {
            return vec![];
        };
        self.preferences.setup_pending = false;
        self.weather.cancel_search();
        self.focus_tweens.clear();
        self.focus = if setup.from_settings {
            Target::Setting(crate::state::RUN_SETUP_ROW)
        } else {
            self.first_content()
        };
        self.focus_started = Instant::now();
        let language = self.preferences.language;
        self.notify(language.t("setupSaved"));
        self.setup_closing = Some((Box::new(setup), Instant::now()));
        self.dirty = true;
        vec![Effect::Save]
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
            Step::Greeting => Target::SetupChoice(usize::from(
                self.preferences.greeting_style == GreetingStyle::Rude,
            )),
            Step::Clock => Target::SetupChoice(usize::from(self.preferences.hour_24)),
            Step::Weather => Target::SetupQuery,
            Step::Favorites if self.setup_apps().is_empty() => Target::SetupNext,
            Step::Favorites => Target::SetupApp(setup.grid_focus.min(self.setup_apps().len() - 1)),
        }
    }

    fn setup_focus(&mut self, target: Target) {
        if self.focus != target {
            self.focus_started = Instant::now();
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
        self.dirty = true;
    }

    fn setup_go(&mut self, step: Step) {
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
        if setup.step == Step::Weather {
            self.weather.cancel_search();
        }
        setup.forward = step.index() > setup.step.index();
        setup.step = step;
        setup.step_started = Instant::now();
        setup.scroll = 0.;
        setup.scroll_goal = 0.;
        setup.grid_focus = 0;
        self.focus_tweens.clear();
        let entry = self.setup_entry();
        self.setup_focus(entry);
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
            Target::SetupNext => match step.next() {
                Some(next) => {
                    self.setup_go(next);
                    vec![]
                }
                None => self.close_setup(),
            },
            Target::SetupBack => {
                if let Some(previous) = step.previous() {
                    self.setup_go(previous);
                }
                vec![]
            }
            Target::SetupSkip => self.close_setup(),
            Target::SetupChoice(index) => {
                match step {
                    Step::Welcome => {
                        self.preferences.language =
                            Language::ALL[index.min(Language::ALL.len() - 1)];
                    }
                    Step::Greeting => {
                        self.preferences.greeting_style = if index == 1 {
                            GreetingStyle::Rude
                        } else {
                            GreetingStyle::Classic
                        };
                    }
                    Step::Clock => self.preferences.hour_24 = index == 1,
                    Step::Weather | Step::Favorites => return Some(vec![]),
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

    /// Back: the step before; on the first step, back to Settings when opened from there. On
    /// the first start it stays: Skip is the way out.
    pub fn setup_back(&mut self) -> Vec<Effect> {
        let Some(setup) = self.setup.as_ref() else {
            return vec![];
        };
        self.dirty = true;
        match setup.step.previous() {
            Some(previous) => {
                self.setup_go(previous);
                vec![]
            }
            None if setup.from_settings => self.close_setup(),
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
        let Some(setup) = self.setup.as_mut() else {
            return;
        };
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
