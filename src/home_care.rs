//! Home-screen care ported from GlassHouse (MIT, Rory Gallagher), in Splendid's own settings:
//! the apps-in-memory panel on Back, the remote's battery after the date, a slow pixel shift
//! for OLED panels, handing a playing video wallpaper over to the TV's screen saver, and
//! turning the TV off after hours without the remote.
use crate::state::{Effect, Overlay, Page, State, Target};
use crate::tv_controls::Change;
use crate::view::Scene;
use serde::{Deserialize, Serialize};
use splendid_protocol::settings::{self as schema, Setting};
use std::time::Instant;

/// When the remote's battery shows after the date on Home.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum RemoteBattery {
    Off,
    /// Only once it is low (20 % or under, or LG's "Low" step).
    #[default]
    Low,
    Always,
}

/// Idle power-off choices in hours (0 = never).
pub const IDLE_OFF_HOURS: [u8; 4] = [0, 1, 2, 4];

/// A Settings page whose rows are a page of the settings schema, the TV's own settings and
/// Splendid's side by side: `SettingsLevel::Tv(page)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TvPage {
    /// Settings › TV › Picture and sound.
    Picture,
    /// Settings › TV › Power.
    Power,
    /// Settings › TV › Screen care.
    ScreenCare,
    /// Settings › System › Apps.
    Apps,
}

impl TvPage {
    pub const ALL: [Self; 4] = [Self::Picture, Self::Power, Self::ScreenCare, Self::Apps];

    /// The schema page its rows come from.
    pub fn schema(self) -> schema::Page {
        match self {
            Self::Picture => schema::Page::Picture,
            Self::Power => schema::Page::Power,
            Self::ScreenCare => schema::Page::ScreenCare,
            Self::Apps => schema::Page::Apps,
        }
    }

    /// The menu row (`Target::Setting`) that opens it, and that Back returns to.
    pub fn row(self) -> usize {
        match self {
            Self::Picture => crate::state::PICTURE_ROW,
            Self::Power => crate::state::POWER_ROW,
            Self::ScreenCare => crate::state::SCREEN_CARE_ROW,
            Self::Apps => crate::state::APPS_ROW,
        }
    }

    /// The page a menu row opens.
    pub fn of_row(row: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|page| page.row() == row)
    }

    /// One of its rows asks the TV: opening the page reads the TV's settings.
    pub fn reads_tv(self) -> bool {
        tv_page(self).any(|row| matches!(row, TvPageRow::Setting(s) if s.tv_control()))
    }
}

/// A row of a [`TvPage`].
#[derive(Clone, Copy, Debug)]
pub enum TvPageRow {
    /// One of the TV's own settings (`Setting::tv_control`) or one of Splendid's.
    Setting(&'static Setting),
    /// Apps: opens the apps-in-memory panel.
    RunningApps,
}

/// A page's rows, in order. The picture mode is not one: LG's list of modes depends on the
/// model, the input and the kind of picture, and holds the modes people save, so Home's TV
/// settings button opens LG's own picture settings for it (the server page reads it out).
pub fn tv_page(page: TvPage) -> impl Iterator<Item = TvPageRow> {
    (page == TvPage::Apps)
        .then_some(TvPageRow::RunningApps)
        .into_iter()
        .chain(
            schema::on_page(page.schema())
                .filter(|s| s.id != "tv.picture_mode")
                .map(TvPageRow::Setting),
        )
}

pub fn tv_page_rows(page: TvPage) -> usize {
    tv_page(page).count()
}

pub fn tv_page_row(page: TvPage, index: usize) -> Option<TvPageRow> {
    tv_page(page).nth(index)
}

/// What the root helper is asked for ready apps (`inbox/warmup`, see helper/src/warmup.rs): how
/// many of the last apps used to keep loaded, the memory limit, and Home's favourite apps in
/// order, which fill the places while too few apps were used.
pub fn ready_plan(state: &State) -> String {
    let p = &state.preferences;
    let favourites: Vec<String> = p
        .favorites(&state.inventory.apps)
        .into_iter()
        .filter(|id| !crate::tv_apps::internal(id))
        .take(8)
        .collect();
    serde_json::json!({
        "apps": p.ready_apps,
        "limit": p.ready_limit,
        "favourites": favourites,
    })
    .to_string()
}

/// The apps the root helper keeps ready now (`warmup.json` in the run directory).
pub fn ready_now(dir: Option<&std::path::Path>) -> Vec<String> {
    let Some(status) = dir
        .and_then(|d| std::fs::read(d.join("warmup.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
    else {
        return vec![];
    };
    if status["on"] != true {
        return vec![];
    }
    status["ready"]
        .as_array()
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .take(16)
                .collect()
        })
        .unwrap_or_default()
}

/// Pixel-shift offsets: a slow orbit around the true position, one step every two minutes.
const ORBIT: [(f32, f32); 8] = [
    (0., 0.),
    (2., 0.),
    (2., 2.),
    (0., 2.),
    (-2., 2.),
    (-2., 0.),
    (-2., -2.),
    (0., -2.),
];
pub const SHIFT_PERIOD_S: i64 = 120;

/// Moves every draw by (dx, dy) except full-screen layers (wallpaper, scrims), which already
/// cover the screen and would only uncover an edge.
pub fn shift_scene(scene: &mut Scene, dx: f32, dy: f32) {
    use crate::renderer::Draw;
    let full = |r: &crate::state::Rect| r.x <= 0. && r.y <= 0. && r.w >= 1920. && r.h >= 1080.;
    let shift = |r: &mut crate::state::Rect| {
        if !full(r) {
            r.x += dx;
            r.y += dy;
        }
    };
    for draw in &mut scene.draw {
        match draw {
            Draw::Shape(r, ..)
            | Draw::RoundedGradient(r, ..)
            | Draw::DiagonalGradient(r, ..)
            | Draw::HGradient(r, ..)
            | Draw::DiagonalGradientBorder(r, ..)
            | Draw::Shadow(r, ..)
            | Draw::Sheen(r, ..)
            | Draw::Text(_, r, ..)
            | Draw::Image(_, r, ..)
            | Draw::TintedImage(_, r, ..)
            | Draw::AppImage(_, r, _)
            | Draw::Clip(Some(r))
            | Draw::RoundClip(Some((r, _))) => shift(r),
            Draw::Segment(from, to, ..) => {
                for p in [from, to] {
                    p[0] += dx;
                    p[1] += dy;
                }
            }
            Draw::EdgeFade(Some(edges)) => {
                for y in edges.iter_mut() {
                    *y += dy;
                }
            }
            Draw::Clip(None) | Draw::RoundClip(None) | Draw::EdgeFade(None) => {}
        }
    }
}

impl State {
    /// The pixel-shift offset for this moment, (0, 0) when off or away from Home.
    pub fn pixel_offset(&self, unix_seconds: i64) -> (f32, f32) {
        if !self.preferences.pixel_shift || self.page != Page::Home || self.playback.is_some() {
            return (0., 0.);
        }
        ORBIT[(unix_seconds.div_euclid(SHIFT_PERIOD_S) as usize) % ORBIT.len()]
    }

    /// Text after the date on Home, and whether it is low.
    pub fn remote_badge(&self) -> Option<(String, bool)> {
        let battery = self.remote?;
        match self.preferences.remote_battery {
            RemoteBattery::Off => None,
            RemoteBattery::Low if !battery.low() => None,
            _ => Some((format!("Remote {}", battery.label()), battery.low())),
        }
    }

    /// A key, click or Splendid coming back to front.
    pub fn input_seen(&mut self) {
        self.last_input = Instant::now();
        // Keys only reach the window that has the remote.
        self.focused = true;
        self.idle_warned = false;
        self.tv_covered = false;
        if self.rested {
            self.rested = false;
            self.dirty = true;
        }
    }

    /// Nothing open over Home: no player, title, album, panel or dialog.
    pub fn home_quiet(&self) -> bool {
        self.page == Page::Home
            && self.playback.is_none()
            && self.movie.is_none()
            && self.album.is_none()
            && self.library.is_none()
            && self.overlay.is_none()
            && self.ha_detail.is_none()
            && self.ha_camera.is_none()
            && self.widget_detail.is_none()
            && self.widget_edit.is_none()
            && self.moving.is_none()
    }

    /// Timed Home care, once per loop: the screen-saver hand-off and the idle power-off.
    pub fn idle_tick(&mut self, visible: bool) -> Vec<Effect> {
        let idle = self.last_input.elapsed().as_secs();
        let mut out = vec![];
        if visible
            && !self.rested
            && self.preferences.tv_saver_handoff
            && self.effective_background() == "video"
            && self.home_quiet()
            && let Some(minutes) = self.saver_minutes
            && idle >= u64::from(minutes) * 60
        {
            self.rested = true;
            self.dirty = true;
            out.push(Effect::Tv(Some(Change::screen_saver())));
        }
        let hours = u64::from(self.preferences.idle_off_hours);
        // Splendid in front and not playing, or behind the screen saver Splendid started.
        let watching = (visible && self.playback.is_none()) || self.rested;
        if hours > 0 && watching {
            let limit = hours * 3600;
            // Only Splendid's own notice: an LG toast over the TV's screen saver ends the saver,
            // and that return to Splendid would count as use and cancel the power-off.
            if idle + 60 >= limit && !self.idle_warned {
                self.idle_warned = true;
                self.notify("The TV turns off in a minute. Press any key to keep it on.");
            }
            if idle >= limit {
                // Counted again from now, should the TV stay on (another app in front).
                self.last_input = Instant::now();
                self.idle_warned = false;
                out.push(Effect::IdleOff);
            }
        }
        out
    }

    /// Back on Home, or the Apps in memory row: open the panel and read the list.
    pub fn open_running(&mut self) -> Vec<Effect> {
        if self.overlay.is_some() {
            return vec![];
        }
        self.overlay = Some(Overlay::Running {
            restore: self.focus.clone(),
        });
        self.running = None;
        self.focus = Target::CloseDialog;
        if !self.preferences.reduced_motion {
            self.panel_started = Some(Instant::now());
        }
        self.dirty = true;
        vec![Effect::Running(None)]
    }

    /// OK in the panel: close one app or all of them.
    pub fn running_activate(&mut self, target: &Target) -> Vec<Effect> {
        let Some(apps) = self.running.as_ref() else {
            return vec![];
        };
        let ids: Vec<String> = match target {
            Target::RunningApp(i) => apps.get(*i).map(|a| vec![a.id.clone()]).unwrap_or_default(),
            Target::RunningAll => apps.iter().map(|a| a.id.clone()).collect(),
            _ => vec![],
        };
        if ids.is_empty() {
            return vec![];
        }
        self.running = None;
        self.dirty = true;
        vec![Effect::Running(Some(ids))]
    }

    /// The list arrived (after a close, when one was asked for).
    pub fn accept_running(
        &mut self,
        result: Result<Vec<crate::tv_apps::RunningApp>, String>,
        error: Option<String>,
    ) {
        if !matches!(self.overlay, Some(Overlay::Running { .. })) {
            return;
        }
        if let Some(error) = error {
            self.notify(format!("The TV would not close it: {error}"));
        }
        let mut apps = match result {
            Ok(apps) => apps,
            Err(error) => {
                self.notify(error);
                vec![]
            }
        };
        for app in &mut apps {
            if let Some(known) = self.inventory.apps.iter().find(|a| a.id == app.id) {
                app.title = known.title.clone();
            }
        }
        let n = apps.len();
        self.running = Some(apps);
        self.focus = match &self.focus {
            Target::RunningApp(i) if n > 0 => Target::RunningApp((*i).min(n - 1)),
            Target::RunningAll if n > 0 => Target::RunningAll,
            _ if n > 0 => Target::RunningApp(0),
            _ => Target::CloseDialog,
        };
        self.dirty = true;
    }

    /// OK on a row of a [`TvPage`].
    pub fn tv_row_activate(&mut self, page: TvPage, index: usize) -> Vec<Effect> {
        match tv_page_row(page, index) {
            None => vec![],
            Some(TvPageRow::RunningApps) => self.open_running(),
            Some(TvPageRow::Setting(setting)) if setting.tv_control() => {
                self.tv_setting_activate(setting, &Target::TvRow(index))
            }
            Some(TvPageRow::Setting(setting)) => crate::shared_settings::activate(self, setting),
        }
    }

    /// OK on one of the TV's own settings, on whichever page its row (`target`) is: the next
    /// value, or the action, asked twice when it can't be undone. An action needs no reading of
    /// the TV first.
    pub fn tv_setting_activate(
        &mut self,
        setting: &'static Setting,
        target: &Target,
    ) -> Vec<Effect> {
        let change = if setting.is_action() {
            Change {
                id: setting.id,
                value: serde_json::Value::Null,
            }
        } else {
            let Some(tv) = self.tv.as_ref() else {
                return vec![Effect::Tv(None)];
            };
            let Some(change) = tv.next_change(setting) else {
                return vec![];
            };
            change
        };
        if setting.destructive()
            && !self.confirmed(target, &format!("Press OK again: {}", setting.name))
        {
            return vec![];
        }
        vec![Effect::Tv(Some(change))]
    }

    /// OK on "Remove app" in an app's menu: asks once more, then removes it.
    pub fn uninstall_activate(&mut self, id: &str, title: &str) -> Vec<Effect> {
        if !crate::tv_apps::removable(id) {
            self.notify(format!("{title} is part of the TV and can't be removed"));
            return vec![];
        }
        if !self.confirmed(
            &Target::Option(2),
            &format!("Press OK again to remove {title} from the TV"),
        ) {
            return vec![];
        }
        self.notify(format!("Removing {title}…"));
        vec![Effect::Uninstall(id.to_owned())]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{renderer::Draw, state::Rect};

    #[test]
    fn shift_moves_everything_but_full_screen_layers() {
        let mut scene = Scene::new();
        scene.draw = vec![
            Draw::Image("w".into(), Rect::new(0., 0., 1920., 1080.), 0., false),
            Draw::Shape(Rect::new(10., 20., 30., 40.), 0., 0., [1.; 4]),
            Draw::EdgeFade(Some([150., 206., 2000., 2001.])),
            Draw::Clip(None),
        ];
        shift_scene(&mut scene, 2., -2.);
        assert!(matches!(&scene.draw[0], Draw::Image(_, r, ..) if r.x == 0. && r.y == 0.));
        assert!(matches!(&scene.draw[1], Draw::Shape(r, ..) if r.x == 12. && r.y == 18.));
        assert!(matches!(&scene.draw[2], Draw::EdgeFade(Some(e)) if e[0] == 148.));
    }

    #[test]
    fn orbit_steps_every_two_minutes_on_home_only() {
        let mut state = State::new(crate::model::Preferences::default());
        assert_eq!(state.pixel_offset(0), (0., 0.));
        assert_eq!(state.pixel_offset(SHIFT_PERIOD_S), (2., 0.));
        assert_eq!(state.pixel_offset(SHIFT_PERIOD_S * 9), (2., 0.));
        state.page = Page::Settings;
        assert_eq!(state.pixel_offset(SHIFT_PERIOD_S), (0., 0.));
        state.page = Page::Home;
        state.preferences.pixel_shift = false;
        assert_eq!(state.pixel_offset(SHIFT_PERIOD_S), (0., 0.));
    }

    #[test]
    fn badge_follows_the_choice() {
        use crate::tv_apps::Battery;
        let mut state = State::new(crate::model::Preferences::default());
        assert_eq!(state.remote_badge(), None);
        state.remote = Some(Battery::Percent(64));
        assert_eq!(state.remote_badge(), None);
        state.preferences.remote_battery = RemoteBattery::Always;
        assert_eq!(state.remote_badge(), Some(("Remote 64%".into(), false)));
        state.preferences.remote_battery = RemoteBattery::Low;
        state.remote = Some(Battery::Low);
        assert_eq!(state.remote_badge(), Some(("Remote Low".into(), true)));
        state.preferences.remote_battery = RemoteBattery::Off;
        assert_eq!(state.remote_badge(), None);
    }

    #[test]
    fn video_hands_over_to_the_tv_screen_saver_and_a_key_brings_it_back() {
        let mut state = State::new(crate::model::Preferences::default());
        state.preferences.background = "video".into();
        // No drawn screensaver in front of it (one runs first: screensaver tests).
        state.preferences.saver.style = "wallpaper".into();
        state.saver_minutes = Some(5);
        assert!(state.idle_tick(true).is_empty());
        state.last_input = Instant::now() - std::time::Duration::from_secs(5 * 60);
        if state.effective_background() != "video" {
            // Builds without video wallpapers have nothing to hand over.
            return;
        }
        assert_eq!(
            state.idle_tick(true),
            vec![Effect::Tv(Some(Change::screen_saver()))]
        );
        assert!(state.rested);
        assert!(state.idle_tick(true).is_empty());
        state.input_seen();
        assert!(!state.rested);
    }

    #[test]
    fn idle_power_off_warns_a_minute_before() {
        let mut state = State::new(crate::model::Preferences::default());
        state.preferences.idle_off_hours = 1;
        state.last_input = Instant::now() - std::time::Duration::from_secs(3600 - 30);
        assert!(state.idle_tick(true).is_empty());
        assert!(state.notice.is_some() && state.idle_warned);
        state.last_input = Instant::now() - std::time::Duration::from_secs(3600);
        assert_eq!(state.idle_tick(true), vec![Effect::IdleOff]);
        // Another app in front (Splendid hidden, no saver of ours): nothing happens.
        state.last_input = Instant::now() - std::time::Duration::from_secs(7200);
        assert!(state.idle_tick(false).is_empty());
    }

    #[test]
    fn ready_apps_ask_the_helper_for_the_last_three_under_80_percent_by_default() {
        let mut state = State::new(crate::model::Preferences::default());
        state.preferences.favorites = Some(vec![
            "netflix".into(),
            "com.webos.app.hdmi3".into(),
            "com.webos.app.livetv".into(),
            "youtube.leanback.v4".into(),
        ]);
        let plan: serde_json::Value = serde_json::from_str(&ready_plan(&state)).unwrap();
        // Inputs and Live TV are LG's to keep loaded: only apps fill the places.
        assert_eq!(
            plan,
            serde_json::json!({"apps": 3, "limit": 80, "favourites": ["netflix", "youtube.leanback.v4"]})
        );
        let row = |id| {
            tv_page(TvPage::Apps)
                .position(|r| matches!(r, TvPageRow::Setting(s) if s.id == id))
                .unwrap()
        };
        let value =
            |state: &State, id| crate::shared_settings::label(state, schema::find(id).unwrap());
        let (apps, limit) = (row("home.ready_apps"), row("home.ready_limit"));
        assert_eq!(value(&state, "home.ready_apps"), "Last 3 apps");
        assert_eq!(
            state.tv_row_activate(TvPage::Apps, apps),
            vec![Effect::Save]
        );
        assert_eq!(value(&state, "home.ready_apps"), "Last 2 apps");
        state.tv_row_activate(TvPage::Apps, apps);
        assert_eq!(value(&state, "home.ready_apps"), "Last app");
        state.tv_row_activate(TvPage::Apps, apps);
        assert_eq!(value(&state, "home.ready_apps"), "Off");
        state.tv_row_activate(TvPage::Apps, apps);
        assert_eq!(state.preferences.ready_apps, 3);
        assert_eq!(value(&state, "home.ready_limit"), "Up to 80 %");
        state.tv_row_activate(TvPage::Apps, limit);
        assert_eq!(state.preferences.ready_limit, 90);
        state.tv_row_activate(TvPage::Apps, limit);
        assert_eq!(state.preferences.ready_limit, 70);
        state.tv_row_activate(TvPage::Apps, limit);
        assert_eq!(state.preferences.ready_limit, 80);
    }

    #[test]
    fn ready_apps_are_read_from_the_helpers_status() {
        let dir = std::env::temp_dir().join(format!("splendid-ready-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(ready_now(Some(&dir)).is_empty());
        std::fs::write(
            dir.join("warmup.json"),
            r#"{"on": true, "limit": 80, "ready": ["netflix", "amazon"]}"#,
        )
        .unwrap();
        assert_eq!(ready_now(Some(&dir)), vec!["netflix", "amazon"]);
        std::fs::write(
            dir.join("warmup.json"),
            r#"{"on": false, "limit": 80, "ready": ["netflix"]}"#,
        )
        .unwrap();
        assert!(ready_now(Some(&dir)).is_empty());
        assert!(ready_now(None).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn running_panel_closes_one_or_all() {
        let mut state = State::new(crate::model::Preferences::default());
        assert_eq!(state.open_running(), vec![Effect::Running(None)]);
        state.accept_running(Ok(crate::tv_apps::demo_running()), None);
        assert_eq!(state.focus, Target::RunningApp(0));
        assert_eq!(
            state.running_activate(&Target::RunningApp(1)),
            vec![Effect::Running(Some(vec!["youtube.leanback.v4".into()]))]
        );
        state.accept_running(Ok(crate::tv_apps::demo_running()), None);
        let Effect::Running(Some(all)) = state.running_activate(&Target::RunningAll)[0].clone()
        else {
            panic!()
        };
        assert_eq!(all.len(), 4);
        state.accept_running(Ok(vec![]), None);
        assert_eq!(state.focus, Target::CloseDialog);
    }
}
