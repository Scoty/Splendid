use crate::i18n::Language;
use crate::weather::{Location, Unit};
use crate::weather_phrases::{DayRecord, GreetingStyle};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const CATEGORIES: [&str; 4] = ["Streaming", "Music", "Gaming", "Utilities"];
// Only enable after verifying actual video compositing on the target TV.
// A running GStreamer process alone does not prove a working video wallpaper.
pub const VIDEO_WALLPAPER_SUPPORTED: bool = true;
pub const BACKGROUNDS: [(&str, &str); 9] = [
    ("slate", "Slate"),
    ("midnight", "Midnight"),
    ("prism", "Prism"),
    ("dunes", "Monument Valley"),
    ("san-francisco", "San Francisco"),
    ("summit", "Summit"),
    ("forest", "Forest"),
    ("yosemite", "Yosemite"),
    ("northern-lights", "Northern lights"),
];

// Generic artwork uses delimited words, so "game" does not match "endgame".
// Non-ASCII bytes count as boundaries for localized titles. Curated vector
// branding is selected separately by exact ID in branding.rs; the Apps tab
// comes from app_category.rs.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    haystack.match_indices(needle).any(|(start, matched)| {
        let end = start + matched.len();
        let before_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let after_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        before_ok && after_ok
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct App {
    pub id: String,
    pub title: String,
    pub brand: String,
    pub category: String,
    #[serde(skip)]
    pub icon: Option<crate::app_artwork::Source>,
}

impl App {
    pub fn new(id: &str, title: &str) -> Self {
        Self::with_hints(id, title, crate::app_category::Hints::default())
    }

    /// An app as the TV lists it, with what its `appinfo.json` says about it (vendor,
    /// description, game controller) to choose its Apps tab.
    pub fn with_hints(id: &str, title: &str, hints: crate::app_category::Hints) -> Self {
        let identity = format!("{id} {title}").to_lowercase();
        let generic = [
            ("kodi", "kodi"),
            ("moonlight", "gaming"),
            ("limelight", "gaming"),
            ("game", "gaming"),
            ("hbchannel", "homebrew"),
        ]
        .into_iter()
        .find_map(|(needle, brand)| contains_word(&identity, needle).then_some(brand))
        .unwrap_or("generic");
        let brand = crate::branding::for_app(id).map_or(generic, |brand| brand.key);
        Self {
            id: id.into(),
            title: title.into(),
            brand: brand.into(),
            category: crate::app_category::category(id, title, hints).into(),
            icon: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Input {
    pub id: String,
    pub title: String,
    pub port: String,
    pub connected: Option<bool>,
    /// The source is sending a picture (eim getHDMISignalInfo); a sleeping
    /// device keeps the cable's 5 V but stops the signal.
    pub signal: Option<bool>,
    /// A device answers on the port over HDMI-CEC (eim's SIMPLINK `subList`). It can be
    /// asleep: switching to the input wakes it, so Auto keeps the input on Home.
    pub cec: bool,
}

impl Input {
    /// The number in the port's name ("HDMI 2" is 2); a port without one sorts last.
    pub fn port_number(&self) -> u32 {
        self.port
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(u32::MAX)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub apps: Vec<App>,
    pub inputs: Vec<Input>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
pub enum InputMode {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct SmartHomePreferences {
    pub server_url: String,
    pub server_name: String,
    pub show_tab: bool,
    pub selected_entities: Vec<String>,
    pub selected_cameras: Vec<String>,
    pub selected_scenes: Vec<String>,
    /// 1: an empty selection means "recommended" instead of "everything".
    pub selection_version: u8,
    /// Cameras whose tile shows the picture only blurred.
    pub hidden_cameras: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Accent {
    pub kind: String,
    pub id: String,
    pub use_focus: bool,
    pub use_nav: bool,
    pub use_headline: bool,
}
impl Default for Accent {
    fn default() -> Self {
        Self {
            kind: "gradient".into(),
            id: "Citrus".into(),
            use_focus: true,
            use_nav: true,
            use_headline: true,
        }
    }
}
// Final 18:55 palette (replaces all earlier neon values).
pub const ACCENT_SOLIDS: [(&str, u32); 8] = [
    ("Blue", 0x4D9DF7),
    ("Indigo", 0x7F7DE8),
    ("Purple", 0xC77FEA),
    ("Pink", 0xF2677F),
    ("Orange", 0xF5B04A),
    ("Green", 0x5CCB79),
    ("Teal", 0x7FCDEB),
    ("White", 0xF2F2F5),
];
pub const PHRASE_PCT_MIN: u8 = 70;
pub const PHRASE_PCT_MAX: u8 = 150;
pub const ACCENT_GRADIENTS: [(&str, u32, u32); 8] = [
    ("Aurora", 0xA978FF, 0x3FA2FF),
    ("Sunset", 0xF95B7D, 0xFAB942),
    ("Mint", 0x46E5AF, 0x42ADF1),
    ("Flamingo", 0xF760A8, 0xFCBB97),
    ("Citrus", 0xFFE94A, 0x3FD3FF),
    ("Ruby", 0xEC447B, 0x8E54DC),
    ("Gold", 0xFAD750, 0xF79445),
    ("Silver", 0xF7F8FA, 0x9EABBA),
];
impl Accent {
    pub fn normalized(&mut self) {
        let valid = if self.kind == "gradient" {
            ACCENT_GRADIENTS.iter().any(|(id, _, _)| *id == self.id)
        } else {
            ACCENT_SOLIDS.iter().any(|(id, _)| *id == self.id)
        };
        if !valid {
            self.kind = "gradient".into();
            self.id = "Aurora".into();
        }
    }
    pub fn colors(&self) -> (u32, u32) {
        if self.kind == "gradient" {
            ACCENT_GRADIENTS
                .iter()
                .find(|(id, _, _)| *id == self.id)
                .map(|(_, a, b)| (*a, *b))
                .unwrap_or((0xA978FF, 0x3FA2FF))
        } else {
            let color = ACCENT_SOLIDS
                .iter()
                .find(|(id, _)| *id == self.id)
                .map(|(_, n)| *n)
                .unwrap_or(0xffffff);
            (color, color)
        }
    }
    pub fn choose(&mut self, index: usize) {
        if index < ACCENT_SOLIDS.len() {
            self.kind = "solid".into();
            self.id = ACCENT_SOLIDS[index].0.into();
        } else if let Some((name, _, _)) = ACCENT_GRADIENTS.get(index - ACCENT_SOLIDS.len()) {
            self.kind = "gradient".into();
            self.id = (*name).into();
        }
    }
}
/// TV surface density. Layout is always authored at 1920×1080.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum UiResolution {
    #[default]
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "4k")]
    Uhd,
    #[serde(rename = "1440p")]
    Qhd,
    #[serde(rename = "1080p")]
    Hd,
}
impl UiResolution {
    /// The choices Settings offers. 1440p is only Auto's step between 4K and 1080p: a start with
    /// it chosen by hand draws at 1920x1080 on the TV, exactly like 1080p.
    pub const OFFERED: [Self; 3] = [Self::Auto, Self::Uhd, Self::Hd];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Uhd => "4K (3840×2160)",
            Self::Qhd => "1440p (2560×1440)",
            Self::Hd => "1080p (1920×1080)",
        }
    }
    pub const fn short(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Uhd => "4K",
            Self::Qhd => "1440p",
            Self::Hd => "1080p",
        }
    }
    pub const fn pixels(self) -> crate::raster::Size {
        match self {
            Self::Auto | Self::Uhd => crate::raster::Size::UHD,
            Self::Qhd => crate::raster::Size::new(2560, 1440),
            Self::Hd => crate::raster::Size::HD,
        }
    }
    pub const fn lower(self) -> Self {
        match self {
            Self::Auto | Self::Uhd => Self::Qhd,
            Self::Qhd => Self::Hd,
            Self::Hd => Self::Hd,
        }
    }
}
/// Each button's choice: `lg` (LG's own), `splendid`, `nothing`, or an app id. See
/// `splendid_protocol::settings::BUTTON_TARGETS`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct RemoteKeys {
    pub netflix: String,
    pub amazon: String,
    pub disneyplus: String,
    pub lgchannels: String,
    pub rakutentv: String,
    pub movies: String,
    pub guide: String,
    pub home_hub: String,
    pub help: String,
    pub help_hold: String,
}

impl Default for RemoteKeys {
    fn default() -> Self {
        let lg = || "lg".to_owned();
        Self {
            netflix: lg(),
            amazon: lg(),
            disneyplus: lg(),
            lgchannels: lg(),
            rakutentv: lg(),
            movies: lg(),
            guide: lg(),
            home_hub: lg(),
            help: lg(),
            help_hold: lg(),
        }
    }
}

impl RemoteKeys {
    /// A value from an older or hand-edited file that is no choice goes back to LG's.
    fn sanitize(&mut self) {
        for (id, value) in [
            ("remote.netflix", &mut self.netflix),
            ("remote.amazon", &mut self.amazon),
            ("remote.disneyplus", &mut self.disneyplus),
            ("remote.lgchannels", &mut self.lgchannels),
            ("remote.rakutentv", &mut self.rakutentv),
            ("remote.movies", &mut self.movies),
            ("remote.guide", &mut self.guide),
            ("remote.home_hub", &mut self.home_hub),
            ("remote.help", &mut self.help),
            ("remote.help_hold", &mut self.help_hold),
        ] {
            let checked = splendid_protocol::settings::find(id)
                .and_then(|s| s.check(&serde_json::Value::from(value.as_str())).ok());
            *value = match checked {
                Some(serde_json::Value::String(v)) => v,
                _ => "lg".to_owned(),
            };
        }
    }
}

/// Settings › Appearance › Screensaver: what Splendid's own screensaver draws (`src/saver.rs`),
/// until LG's own screen saver takes over at the TV's time. (`run_minutes`, how long a drawn one
/// kept LG's away, is gone: files that have it still read.)
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Saver {
    /// `wallpaper` (Home clears away), a drawn style's id (Starfield unless chosen), or `random`.
    pub style: String,
    /// Brightness of the drawn styles, 20-100 %.
    pub brightness: u8,
}

impl Default for Saver {
    fn default() -> Self {
        Self {
            style: "starfield".into(),
            brightness: 100,
        }
    }
}

impl Saver {
    fn sanitize(&mut self) {
        let known = |id: &str| {
            splendid_protocol::settings::SAVER_STYLES
                .iter()
                .any(|c| c.value.matches(&serde_json::Value::from(id)))
        };
        if !known(&self.style) {
            self.style = Self::default().style;
        }
        self.style = self.style.to_ascii_lowercase();
        self.brightness = (self.brightness.clamp(20, 100) / 5) * 5;
    }
}

/// Settings › TV › Screen time: limits the root helper keeps (helper/src/screen_time.rs).
/// Minutes, times as "HH:MM" ("" for no bedtime), app ids ("nothing" for an empty slot).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct ScreenTime {
    pub on: bool,
    pub daily: u16,
    pub bedtime: String,
    pub wake: String,
    pub action: String,
    pub app_1: String,
    pub app_1_minutes: u16,
    pub app_2: String,
    pub app_2_minutes: u16,
    pub app_3: String,
    pub app_3_minutes: u16,
    pub app_action: String,
}

impl Default for ScreenTime {
    fn default() -> Self {
        let nothing = || "nothing".to_owned();
        Self {
            on: false,
            daily: 0,
            bedtime: String::new(),
            wake: "07:00".into(),
            action: "off".into(),
            app_1: nothing(),
            app_1_minutes: 60,
            app_2: nothing(),
            app_2_minutes: 60,
            app_3: nothing(),
            app_3_minutes: 60,
            app_action: "home".into(),
        }
    }
}

impl ScreenTime {
    /// A value from an older or hand-edited file that is no choice goes back to its default.
    fn sanitize(&mut self) {
        use serde_json::Value;
        let defaults = Self::default();
        let check = |id: &str, value: Value| {
            splendid_protocol::settings::find(id).and_then(|s| s.check(&value).ok())
        };
        for (id, value, default) in [
            ("screen_time.bedtime", &mut self.bedtime, &defaults.bedtime),
            ("screen_time.wake", &mut self.wake, &defaults.wake),
            ("screen_time.action", &mut self.action, &defaults.action),
            ("screen_time.app_1", &mut self.app_1, &defaults.app_1),
            ("screen_time.app_2", &mut self.app_2, &defaults.app_2),
            ("screen_time.app_3", &mut self.app_3, &defaults.app_3),
            (
                "screen_time.app_action",
                &mut self.app_action,
                &defaults.app_action,
            ),
        ] {
            *value = match check(id, Value::from(value.as_str())) {
                Some(Value::String(v)) => v,
                _ => default.clone(),
            };
        }
        for (id, value, default) in [
            ("screen_time.daily", &mut self.daily, defaults.daily),
            (
                "screen_time.app_1_minutes",
                &mut self.app_1_minutes,
                defaults.app_1_minutes,
            ),
            (
                "screen_time.app_2_minutes",
                &mut self.app_2_minutes,
                defaults.app_2_minutes,
            ),
            (
                "screen_time.app_3_minutes",
                &mut self.app_3_minutes,
                defaults.app_3_minutes,
            ),
        ] {
            if check(id, Value::from(*value)).is_none() {
                *value = default;
            }
        }
    }
}

/// Settings › TV › Game.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Game {
    /// Game Optimizer picture mode while Moonlight is in front (helper/src/game.rs).
    pub moonlight: bool,
}

/// Settings › TV › Privacy: each kind of collection as LG has it (`lg`) or kept off by the
/// root helper (`off`, helper/src/privacy.rs).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Privacy {
    pub viewing: String,
    pub ads: String,
    pub reports: String,
    pub logs: String,
    /// LG's ad servers blocked through the hosts file (helper/src/adblock.rs).
    pub blocker: bool,
    /// An app that sells the TV's connection or mines crypto is removed as it installs
    /// (helper/src/unwanted.rs).
    pub block_unwanted: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        let lg = || "lg".to_owned();
        Self {
            viewing: lg(),
            ads: lg(),
            reports: lg(),
            logs: lg(),
            blocker: false,
            block_unwanted: true,
        }
    }
}

impl Privacy {
    /// Anything but `off` is LG's.
    fn sanitize(&mut self) {
        for value in [
            &mut self.viewing,
            &mut self.ads,
            &mut self.reports,
            &mut self.logs,
        ] {
            if value != "off" {
                *value = "lg".to_owned();
            }
        }
    }
}

/// The settings in preferences.json. Every field is always written (no `skip_serializing_if`,
/// no `alias`): `storage::save` tells a setting this build doesn't know by its key being absent
/// from what this build writes.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Preferences {
    pub favorites: Option<Vec<String>>,
    pub hidden: Vec<String>,
    pub background: String,
    pub video_index: usize,
    /// Bitset for Apple, Amazon, Aerial Community, RobinFrcd.
    pub video_sources_mask: u8,
    pub video_excluded: BTreeSet<String>,
    pub video_shuffle: bool,
    pub video_shuffle_seed: u64,
    pub show_home_names: bool,
    pub show_app_names: bool,
    pub hour_24: bool,
    pub reduced_motion: bool,
    pub show_seconds: bool,
    /// Optional name appended to the Home greeting ("Good evening, Ana."). Empty = plain greeting.
    pub greeting_name: String,
    pub heading_font: crate::typography::HeadingFont,
    pub text_font: crate::typography::TextFont,
    /// Relative UI sizes in percent. Bounds prevent a font change from breaking layout.
    pub heading_size_pct: u8,
    pub text_size_pct: u8,
    /// Home headline phrase and its subtitle, on top of the global sizes.
    pub phrase_title_pct: u8,
    pub phrase_subtitle_pct: u8,
    /// Soft clicks on remote focus moves and OK.
    pub ui_sounds: bool,
    /// Minutes without the remote before Home clears to the wallpaper
    /// (0 = never).
    pub screensaver_minutes: u8,
    /// Which screensaver, how bright, and for how long.
    pub saver: Saver,
    /// User-requested UI surface density. Auto uses auto_ui_cap.
    pub ui_resolution: UiResolution,
    /// Last stable Auto ceiling for this particular TV. Lowered only; no oscillation.
    pub auto_ui_cap: UiResolution,

    pub greeting_style: GreetingStyle,
    pub weather_day_history: Vec<DayRecord>,
    pub input_modes: BTreeMap<String, InputMode>,
    /// Custom names by input app ID; the TV's port and label stay visible as detail.
    pub input_names: BTreeMap<String, String>,
    /// The last name the TV gave each input (its HDMI-CEC device, else LG's label), by input app
    /// ID: a box that is off or asleep names itself to no one, and keeps this name and its icon
    /// until another device shows up on that port. Not a setting.
    pub seen_input_names: BTreeMap<String, String>,
    #[serde(deserialize_with = "crate::weather::deserialize_enabled")]
    pub show_weather: bool,
    #[serde(deserialize_with = "crate::weather::deserialize_location")]
    pub weather_location: Option<Location>,
    #[serde(deserialize_with = "crate::weather::deserialize_unit")]
    pub temperature_unit: Unit,
    #[serde(deserialize_with = "crate::i18n::deserialize_language")]
    pub language: Language,
    pub smart_home: SmartHomePreferences,
    pub accent: Accent,
    /// Home stack rows (Settings › Media › Stacks).
    pub stacks: Vec<crate::stacks::StackConfig>,
    /// Jellyfin sign-in (Quick Connect). The token is never logged.
    pub jellyfin: crate::jellyfin::JellyfinLink,
    /// Plex sign-in (plex.tv PIN). Tokens are never logged.
    pub plex: crate::plex::PlexLink,
    /// Last playback position, keyed by media item ID; never stores URLs or tokens.
    pub playback_progress: BTreeMap<String, u64>,
    /// Optional YouTube sign-in for Continue watching (never logged). The root helper's
    /// get-preferences hides its secrets, like the Jellyfin and Plex tokens, from the server page.
    pub youtube: crate::youtube_account::Account,
    /// Play opens Splendid's own player instead of the TV's (Settings › Media › Playback).
    pub luma_player: bool,
    /// Home widgets right of the headline (Settings › Home screen › Widgets).
    pub widgets: crate::widgets::WidgetPrefs,
    /// Built-in add-ons switched on or off (Settings › System › Add-ons); absent ids use the
    /// add-on's default.
    pub addons: std::collections::BTreeMap<String, bool>,
    /// Settings › Media › Playback: player, skip segments, ratings.
    pub playback: crate::playback::Playback,
    /// The Magic Remote's battery after the date on Home.
    pub remote_battery: crate::home_care::RemoteBattery,
    /// Home moves by a couple of pixels every two minutes, so nothing stays on the same OLED
    /// pixels for hours.
    pub pixel_shift: bool,
    /// At the TV's own screen-saver time the video wallpaper stops and the TV's screen saver
    /// starts (a playing video keeps LG's saver away).
    pub tv_saver_handoff: bool,
    /// Hours without the remote on Home before the TV turns itself off (0 = never).
    pub idle_off_hours: u8,
    /// The root helper records how long each app and input is on screen (helper/src/watch.rs),
    /// for the server's Metrics › Watch time. Off deletes the record.
    pub watch_time: bool,
    /// What the remote's app buttons, Guide, Home Hub and ? open (Settings › TV › Remote
    /// buttons); the root helper carries it out (helper/src/remote_keys.rs).
    pub remote_keys: RemoteKeys,
    /// Settings › TV › Privacy (helper/src/privacy.rs keeps the kinds set to "off" off).
    pub privacy: Privacy,
    /// Settings › TV › Game.
    pub game: Game,
    /// Settings › TV › Screen time.
    pub screen_time: ScreenTime,
    /// Settings › System › Service menu: LG's service menu opens (and its lock
    /// changes) only while this is on, and each open is confirmed besides.
    pub service_menu: bool,
    /// Ready apps: how many of the last apps used the root helper keeps loaded in the background,
    /// in place of LG's preload list (0: LG's own list).
    pub ready_apps: u8,
    /// Ready apps load only while used memory stays under this % of the RAM, and close when the
    /// app in front takes it over.
    pub ready_limit: u8,
    /// The first-run setup is still to be done: Splendid started without a settings file, and
    /// the setup was neither finished nor skipped. A file saved before the setup existed reads
    /// as false, so an update never asks again.
    pub setup_pending: bool,
    /// The step that setup shows when it opens again (`setup::Step::key`): it carries on where
    /// it was, in the copy that is Home after Splendid as Home was chosen in a copy opened as an
    /// app. None: from the start.
    pub setup_at: Option<String>,
    /// The names earlier builds saved for HDMI 1 and 2 at every start have been taken out
    /// ([`Preferences::drop_old_input_names`]). A file saved before reads as false.
    pub old_input_names_dropped: bool,
    /// The file as this build read it (not a setting): what a newer build saved stays in it.
    #[serde(skip)]
    pub as_read: crate::storage::AsRead,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            favorites: None,
            hidden: vec![],
            background: "dunes".into(),
            video_index: 0,
            video_sources_mask: crate::video_catalog::ALL_SOURCES,
            video_excluded: BTreeSet::new(),
            video_shuffle: true,
            video_shuffle_seed: 0,
            show_home_names: false,
            show_app_names: true,
            hour_24: true,
            reduced_motion: false,
            show_seconds: true,
            greeting_name: String::new(),
            heading_font: crate::typography::HeadingFont::Nunito,
            text_font: crate::typography::TextFont::Manrope,
            heading_size_pct: 130,
            text_size_pct: 90,
            phrase_title_pct: 100,
            phrase_subtitle_pct: 130,
            ui_sounds: true,
            screensaver_minutes: 2,
            saver: Saver::default(),
            ui_resolution: UiResolution::Hd,
            auto_ui_cap: UiResolution::Uhd,

            greeting_style: GreetingStyle::Classic,
            weather_day_history: Vec::new(),
            input_modes: BTreeMap::new(),
            input_names: BTreeMap::new(),
            seen_input_names: BTreeMap::new(),
            show_weather: true,
            weather_location: None,
            temperature_unit: Unit::Celsius,
            language: Language::En,
            smart_home: SmartHomePreferences::default(),
            accent: Accent::default(),
            stacks: vec![],
            jellyfin: Default::default(),
            plex: Default::default(),
            playback_progress: BTreeMap::new(),
            youtube: Default::default(),
            luma_player: true,
            widgets: Default::default(),
            addons: Default::default(),
            playback: Default::default(),
            remote_battery: Default::default(),
            pixel_shift: true,
            tv_saver_handoff: true,
            idle_off_hours: 0,
            watch_time: false,
            remote_keys: RemoteKeys::default(),
            privacy: Privacy::default(),
            game: Game::default(),
            screen_time: ScreenTime::default(),
            service_menu: false,
            ready_apps: 3,
            ready_limit: 80,
            setup_pending: false,
            setup_at: None,
            old_input_names_dropped: false,
            as_read: Default::default(),
        }
    }
}

impl Preferences {
    /// Whether a built-in add-on is switched on (ignores safe start; see `State::addon_on`).
    pub fn addon(&self, addon: crate::addons::Addon) -> bool {
        addon.enabled_in(&self.addons)
    }

    /// The favorites chosen, else the default six: these brands where installed, then other
    /// apps in the TV's order. Disney+ and Live TV are left out of the default ones.
    pub fn favorites(&self, apps: &[App]) -> Vec<String> {
        self.favorites.clone().unwrap_or_else(|| {
            let mut ids = Vec::new();
            for brand in [
                "netflix",
                "youtube",
                "apple-tv",
                "hbo-max",
                "prime-video",
                "skyshowtime",
            ] {
                if let Some(app) = apps.iter().find(|app| app.brand == brand) {
                    ids.push(app.id.clone());
                }
            }
            for app in apps {
                if ids.len() >= 6 {
                    break;
                }
                let left_out = matches!(app.brand.as_str(), "disney-plus" | "live-tv");
                if !left_out && !ids.contains(&app.id) {
                    ids.push(app.id.clone());
                }
            }
            ids
        })
    }

    pub fn input_visible(&self, input: &Input) -> bool {
        match self.input_modes.get(&input.id).copied().unwrap_or_default() {
            InputMode::On => true,
            InputMode::Off => false,
            // Auto: shown while the device sends a picture, or while a device that
            // HDMI-CEC can wake answers on it (a Fire TV or console asleep sends no
            // picture); without a signal report, while the cable is plugged in.
            InputMode::Auto => {
                input.signal == Some(true)
                    || (input.cec && input.connected != Some(false))
                    || (input.signal.is_none() && input.connected == Some(true))
            }
        }
    }

    pub fn input_name(&self, input: &Input) -> Option<&str> {
        self.input_names.get(&input.id).map(String::as_str)
    }

    /// The custom name if one is saved, otherwise what the TV calls it: the HDMI-CEC device,
    /// LG's label or the port ("HDMI 2").
    pub fn input_title<'a>(&'a self, input: &'a Input) -> &'a str {
        self.input_name(input).unwrap_or(&input.title)
    }

    /// Inputs as the TV reports them now. A name it gives (the HDMI-CEC device, LG's label) is
    /// remembered for that port, in place of the one before (another device showed up there);
    /// an input it gives no name now (a box off or asleep, a port LG left as "HDMI 4") takes the
    /// name remembered for it. Returns whether the remembered names changed (to be saved).
    pub fn remember_input_names(&mut self, inputs: &mut [Input]) -> bool {
        let mut changed = false;
        for input in inputs.iter_mut().filter(|i| valid_app_id(&i.id)) {
            if input.title != input.port {
                let name = clean_input_name(&input.title);
                if !name.is_empty() && self.seen_input_names.get(&input.id) != Some(&name) {
                    self.seen_input_names.insert(input.id.clone(), name);
                    changed = true;
                }
            } else if let Some(name) = self.seen_input_names.get(&input.id) {
                input.title = name.clone();
            }
        }
        changed
    }

    /// Earlier builds saved "BEAST" for HDMI 1 and "Apple TV" for HDMI 2 at every start, as if
    /// they had been typed in. Takes them out once, so those inputs show what the TV detects;
    /// the same name typed in later stays.
    pub fn drop_old_input_names(&mut self) {
        if std::mem::replace(&mut self.old_input_names_dropped, true) {
            return;
        }
        for (id, name) in [
            ("com.webos.app.hdmi1", "BEAST"),
            ("com.webos.app.hdmi2", "Apple TV"),
        ] {
            if self.input_names.get(id).is_some_and(|saved| saved == name) {
                self.input_names.remove(id);
            }
        }
    }

    /// Earlier builds offered 1440p, which starts at the same 1920x1080 on the TV as 1080p: a
    /// saved choice of it is 1080p. Auto's own step (`auto_ui_cap`) stays as saved.
    pub fn drop_old_ui_resolution(&mut self) {
        if self.ui_resolution == UiResolution::Qhd {
            self.ui_resolution = UiResolution::Hd;
        }
    }

    /// Saves a cleaned name; an empty name restores the port title.
    pub fn set_input_name(&mut self, id: &str, name: &str) -> bool {
        if !valid_app_id(id) {
            return false;
        }
        let name = clean_input_name(name);
        if name.is_empty() {
            self.input_names.remove(id).is_some()
        } else {
            self.input_names.insert(id.into(), name.clone()) != Some(name)
        }
    }

    pub fn resolved_ui_resolution(&self) -> UiResolution {
        if self.ui_resolution == UiResolution::Auto {
            match self.auto_ui_cap {
                UiResolution::Auto => UiResolution::Uhd,
                other => other,
            }
        } else {
            self.ui_resolution
        }
    }
    pub fn resolved_ui_size(&self) -> crate::raster::Size {
        self.resolved_ui_resolution().pixels()
    }
    pub fn ui_resolution_value(&self) -> String {
        if self.ui_resolution == UiResolution::Auto {
            format!("Auto · {}", self.resolved_ui_resolution().short())
        } else {
            self.ui_resolution.short().into()
        }
    }
    pub fn sanitize(&mut self) {
        self.remote_keys.sanitize();
        self.privacy.sanitize();
        self.saver.sanitize();
        self.screen_time.sanitize();
        if self.auto_ui_cap == UiResolution::Auto {
            self.auto_ui_cap = UiResolution::Uhd;
        }
        self.heading_size_pct = self.heading_size_pct.clamp(85, 170);
        self.text_size_pct = self.text_size_pct.clamp(90, 150);
        self.phrase_title_pct = self.phrase_title_pct.clamp(PHRASE_PCT_MIN, PHRASE_PCT_MAX);
        self.phrase_subtitle_pct = self
            .phrase_subtitle_pct
            .clamp(PHRASE_PCT_MIN, PHRASE_PCT_MAX);
        // Discard unsupported saved row sources while preserving linked media services.
        self.stacks
            .retain(|stack| matches!(stack.source.as_str(), "jellyfin" | "plex"));
        let catalog = crate::video_catalog::all();
        self.video_excluded
            .retain(|id| catalog.iter().any(|v| &v.id == id));
        if crate::video_catalog::selected_count(&self.video_excluded) == 0 {
            self.video_excluded.clear();
        }
        self.video_sources_mask &= crate::video_catalog::ALL_SOURCES;
        if self.video_sources_mask == 0 {
            self.video_sources_mask = crate::video_catalog::ALL_SOURCES;
        }
        if (self.background == "video" && !VIDEO_WALLPAPER_SUPPORTED)
            || (self.background != "video"
                && !BACKGROUNDS.iter().any(|(id, _)| *id == self.background))
        {
            self.background = "dunes".into();
        }
        fn clean(ids: &mut Vec<String>) {
            let mut seen = HashSet::new();
            ids.retain(|id| valid_app_id(id) && seen.insert(id.clone()));
            ids.truncate(1000);
        }
        if let Some(ids) = &mut self.favorites {
            clean(ids);
        }
        clean(&mut self.hidden);
        self.input_modes.retain(|id, _| valid_app_id(id));
        for names in [&mut self.input_names, &mut self.seen_input_names] {
            *names = std::mem::take(names)
                .into_iter()
                .filter(|(id, _)| valid_app_id(id))
                .map(|(id, name)| (id, clean_input_name(&name)))
                .filter(|(_, name)| !name.is_empty())
                .take(128)
                .collect();
        }
        if !crate::home_care::IDLE_OFF_HOURS.contains(&self.idle_off_hours) {
            self.idle_off_hours = 0;
        }
    }
}

pub const INPUT_NAME_LIMIT: usize = 40;

pub fn clean_input_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control()).collect();
    let clean: String = clean.trim().chars().take(INPUT_NAME_LIMIT).collect();
    clean.trim_end().into()
}

pub fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub fn demo_inventory() -> Inventory {
    let mut inventory = Inventory {
        apps: [
            ("com.webos.app.livetv", "Live TV"),
            ("netflix", "Netflix"),
            ("youtube.leanback.v4", "YouTube"),
            ("com.apple.appletv", "Apple TV"),
            ("com.disney.disneyplus-prod", "Disney+"),
            ("amazon", "Prime Video"),
            ("plex", "Plex"),
            ("spotify-beehive", "Spotify"),
            ("org.jellyfin.webos", "Jellyfin"),
            ("org.xbmc.kodi", "Kodi"),
            ("com.limelight.webos", "Moonlight"),
            ("org.webosbrew.hbchannel", "Homebrew Channel"),
            ("com.webos.app.browser", "Web Browser"),
            ("com.arte.tv", "ARTE"),
            ("de.zdf.app.zdfm3", "ZDF"),
            ("ard.mediathek", "Das Erste"),
            ("coupangplay", "Coupang Play"),
            ("com.frograms.watchaplay.webos", "Watcha Play"),
            ("pooq", "Wavve"),
            ("com.cmb.rainbowtv", "Rainbow TV"),
            ("com.lgtvod.kr.app", "LG TV VOD"),
            ("com.webos.app.igallery", "올레드 갤러리"),
            ("com.webos.app.roomconnect", "룸투룸 셰어"),
        ]
        .into_iter()
        .map(|(id, title)| App::new(id, title))
        .collect(),
        inputs: vec![
            Input {
                id: "com.webos.app.hdmi1".into(),
                title: "PlayStation 5".into(),
                port: "HDMI 1".into(),
                connected: Some(true),
                signal: None,
                cec: false,
            },
            Input {
                id: "com.webos.app.hdmi2".into(),
                title: "Apple TV".into(),
                port: "HDMI 2".into(),
                connected: Some(true),
                signal: None,
                cec: false,
            },
            Input {
                id: "com.webos.app.hdmi3".into(),
                title: "HDMI 3".into(),
                port: "HDMI 3".into(),
                connected: Some(false),
                signal: None,
                cec: false,
            },
        ],
    };
    // Desktop-only artwork gallery. TV inventory is always read from services.
    for brand in crate::branding::BRANDS {
        if !inventory.apps.iter().any(|app| app.brand == brand.key) {
            inventory.apps.push(App::new(brand.ids[0], brand.title));
        }
    }
    inventory
}

/// Store the latest picture report on each HDMI input; returns whether any
/// input changed.
pub fn apply_signals(inputs: &mut [Input], signals: &[(u8, bool)]) -> bool {
    let mut changed = false;
    for input in inputs {
        let number = input
            .id
            .strip_prefix("com.webos.app.hdmi")
            .and_then(|n| n.parse::<u8>().ok());
        if let Some(&(_, on)) = signals.iter().find(|(n, _)| Some(*n) == number)
            && input.signal != Some(on)
        {
            input.signal = Some(on);
            changed = true;
        }
    }
    changed
}
