//! One settings schema for every place a Splendid setting shows: the launcher's Settings pages,
//! the TV agent (`get-settings` / `set-settings`) and the server's Settings tabs.
//!
//! Each [`Setting`] says where its value lives ([`Store`]), what values it takes ([`Kind`]),
//! and how it is named and grouped. The launcher draws its schema pages from this table, the
//! agent reads and writes values by it, and the server page renders the schema the TV sends, so
//! a TV and the server can run different builds. **Add a setting here first, then wherever it
//! acts.** The launcher's tests check that every `Pref` entry names a real preference with the
//! same default, and that the choices match the launcher's own types.
pub mod ambient;
pub mod privacy;
pub mod tv;

use serde::Serialize;
use serde_json::{Map, Value};

/// Bumped when the shape of [`schema`] changes in a way an older page cannot read.
pub const SCHEMA: u32 = 1;

/// A settings page. The launcher shows each under the Settings section named in [`PageInfo`];
/// the server shows each as a tab.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum Page {
    HomeScreen,
    Widgets,
    Wallpaper,
    Appearance,
    Screensaver,
    Playback,
    Picture,
    Power,
    Game,
    RemoteButtons,
    Ambient,
    ScreenTime,
    Privacy,
    ScreenCare,
    System,
    Addons,
    Apps,
    ServiceMenu,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct PageInfo {
    pub page: Page,
    pub title: &'static str,
    /// The entry of Settings' first list that holds it on the TV. The server page lists its
    /// pages under these names, in the TV's order.
    pub section: &'static str,
    /// Where it is in the launcher's Settings.
    pub path: &'static str,
    pub summary: &'static str,
}

pub const PAGES: &[PageInfo] = &[
    PageInfo {
        page: Page::HomeScreen,
        title: "Home screen",
        section: "Home screen",
        path: "Settings › Home screen",
        summary: "Clock, greeting, app names and the remote's battery",
    },
    PageInfo {
        page: Page::Widgets,
        title: "Widgets",
        section: "Home screen",
        path: "Settings › Home screen › Widgets",
        summary: "Weather on Home",
    },
    PageInfo {
        page: Page::Wallpaper,
        title: "Wallpaper",
        section: "Wallpaper",
        path: "Settings › Wallpaper",
        summary: "Photo or video behind Home",
    },
    PageInfo {
        page: Page::Appearance,
        title: "Appearance",
        section: "Appearance",
        path: "Settings › Appearance",
        summary: "Accent, fonts, motion and sounds",
    },
    PageInfo {
        page: Page::Screensaver,
        title: "Screensaver",
        section: "Appearance",
        path: "Settings › Appearance › Screensaver",
        summary: "When Splendid's screensaver starts and how it looks, and LG's own screen saver",
    },
    PageInfo {
        page: Page::Playback,
        title: "Playback",
        section: "Media",
        path: "Settings › Media › Playback",
        summary: "Player and skipping intros, credits, recaps",
    },
    PageInfo {
        page: Page::Picture,
        title: "Picture and sound",
        section: "TV",
        path: "Settings › TV › Picture and sound",
        summary: "OLED light, picture mode, energy saving and where the sound plays",
    },
    PageInfo {
        page: Page::Power,
        title: "Power",
        section: "TV",
        path: "Settings › TV › Power",
        summary: "Sleep timer, idle power-off, Quick Start+, screen off, restart and off",
    },
    PageInfo {
        page: Page::Game,
        title: "Game",
        section: "TV",
        path: "Settings › TV › Game",
        summary: "Frame rate and VRR on screen, LG's Game Optimizer, Moonlight",
    },
    PageInfo {
        page: Page::RemoteButtons,
        title: "Remote buttons",
        section: "TV",
        path: "Settings › TV › Remote buttons",
        summary: "What the Magic Remote's app buttons, Guide and ? open",
    },
    PageInfo {
        page: Page::Ambient,
        title: "Ambient light",
        section: "TV",
        path: "Settings › TV › Ambient light",
        summary: "Lights that follow the picture: PicCap and Philips Hue Sync",
    },
    PageInfo {
        page: Page::ScreenTime,
        title: "Screen time",
        section: "TV",
        path: "Settings › TV › Screen time",
        summary: "Watch time, a daily limit, a bedtime and limits for apps",
    },
    PageInfo {
        page: Page::Privacy,
        title: "Privacy",
        section: "TV",
        path: "Settings › TV › Privacy",
        summary: "What LG collects: viewing, ad tracking, usage reports, log uploads; the ad blocker, LG's ads and tips; unwanted apps",
    },
    PageInfo {
        page: Page::ScreenCare,
        title: "Screen care",
        section: "TV",
        path: "Settings › TV › Screen care",
        summary: "What protects the OLED panel: screen shift, pixel shift on Home, logo dimming",
    },
    PageInfo {
        page: Page::System,
        title: "System",
        section: "System",
        path: "Settings › System",
        summary: "Language, the TV's updates and the first-run setup",
    },
    PageInfo {
        page: Page::Addons,
        title: "Add-ons",
        section: "System",
        path: "Settings › System › Add-ons",
        summary: "Features you can switch off entirely",
    },
    PageInfo {
        page: Page::Apps,
        title: "Apps",
        section: "System",
        path: "Settings › System › Apps",
        summary: "Apps kept ready in the background, and how much memory they may use",
    },
    PageInfo {
        page: Page::ServiceMenu,
        title: "Service menu",
        section: "System",
        path: "Settings › System › Service menu",
        summary: "LG's In Start and EZ Adjust, behind two confirmations",
    },
];

pub fn page_info(page: Page) -> &'static PageInfo {
    PAGES
        .iter()
        .find(|p| p.page == page)
        .expect("every page is listed in PAGES")
}

/// A literal value in the schema: a choice's value or a preference's default.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(untagged)]
pub enum Raw {
    Flag(bool),
    Number(i64),
    Text(&'static str),
}

impl Raw {
    pub fn to_value(self) -> Value {
        match self {
            Raw::Flag(b) => Value::Bool(b),
            Raw::Number(n) => Value::from(n),
            Raw::Text(s) => Value::from(s),
        }
    }

    /// Equal to a JSON value. Numbers also match their decimal text, as LG's settings service
    /// keeps numbers as strings ("30").
    pub fn matches(self, value: &Value) -> bool {
        match (self, value) {
            (Raw::Flag(a), Value::Bool(b)) => a == *b,
            (Raw::Number(a), Value::Number(b)) => b.as_i64() == Some(a),
            (Raw::Number(a), Value::String(b)) => b.trim().parse::<i64>().ok() == Some(a),
            (Raw::Text(a), Value::String(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Choice {
    pub value: Raw,
    pub label: &'static str,
}

const fn c(value: &'static str, label: &'static str) -> Choice {
    Choice {
        value: Raw::Text(value),
        label,
    }
}

const fn n(value: i64, label: &'static str) -> Choice {
    Choice {
        value: Raw::Number(value),
        label,
    }
}

/// What values a setting takes.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Kind {
    /// `true` / `false`.
    Toggle,
    /// One of `options`. OK on the TV moves to the next one.
    Choice { options: &'static [Choice] },
    /// A whole number in `min..=max` (multiples of `step`). OK on the TV moves to the next of
    /// `presets` above the current value; the server page offers the whole range.
    Number {
        min: i64,
        max: i64,
        step: i64,
        unit: &'static str,
        presets: &'static [i64],
    },
    /// Free text of at most `max` characters, no control characters.
    Text { max: usize },
    /// One of `options`, or an installed app (its id). The TV and the page offer a list: the
    /// options, then the TV's apps (`apps` in the `get-settings` answer).
    App { options: &'static [Choice] },
    /// Something to do rather than a value. `confirm` asks first, on the TV and the page.
    Action { confirm: Option<&'static str> },
    /// Shown, never set.
    Info,
}

/// How an LG setting's value is written in the TV's settings service.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Form {
    /// `"on"` / `"off"`, shown as a toggle.
    OnOff,
    /// A string, as is.
    Text,
    /// A number kept as a string (`"30"`).
    NumberText,
    /// A JSON boolean.
    Bool,
}

/// Who carries out an action.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Actor {
    /// The TV, through luna (the agent as root, or the launcher).
    Tv,
    /// The running launcher.
    Launcher,
}

/// Where a setting's value lives.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Store {
    /// The launcher's preferences.json, at a JSON pointer, with the launcher's default.
    Pref { pointer: &'static str, default: Raw },
    /// One of LG's system settings (`com.webos.settingsservice`).
    Tv {
        category: &'static str,
        key: &'static str,
        form: Form,
    },
    /// Worked out by code in [`tv`]: several keys at once, a file, a counter.
    Special,
    /// Done, not stored.
    Action { by: Actor },
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Setting {
    /// Stable id: `<area>.<name>`. Never reuse one for another meaning.
    pub id: &'static str,
    pub page: Page,
    /// Group heading shown above the first setting of a group (in capitals on the TV).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<&'static str>,
    pub name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<&'static str>,
    #[serde(flatten)]
    pub kind: Kind,
    pub store: Store,
    /// Needs root on the TV (the Homebrew Channel's).
    pub root: bool,
}

const fn pref(pointer: &'static str, default: Raw) -> Store {
    Store::Pref { pointer, default }
}

const fn lg(category: &'static str, key: &'static str, form: Form) -> Store {
    Store::Tv {
        category,
        key,
        form,
    }
}

/// A setting with the usual parts; `.group()`, `.desc()` and `.root()` add the rest.
const fn s(id: &'static str, page: Page, name: &'static str, kind: Kind, store: Store) -> Setting {
    Setting {
        id,
        page,
        group: None,
        name,
        description: None,
        kind,
        store,
        root: false,
    }
}

impl Setting {
    const fn group(mut self, group: &'static str) -> Self {
        self.group = Some(group);
        self
    }
    const fn desc(mut self, description: &'static str) -> Self {
        self.description = Some(description);
        self
    }
    const fn root(mut self) -> Self {
        self.root = true;
        self
    }
}

const TOGGLE: Kind = Kind::Toggle;
const fn choice(options: &'static [Choice]) -> Kind {
    Kind::Choice { options }
}
const fn action(confirm: Option<&'static str>) -> Kind {
    Kind::Action { confirm }
}

pub const LANGUAGES: &[Choice] = &[
    c("en", "English"),
    c("de", "Deutsch"),
    c("zh", "简体中文"),
    c("es", "Español"),
    c("pt", "Português (Brasil)"),
];
pub const GREETINGS: &[Choice] = &[c("classic", "Classic"), c("rude", "Rude")];
pub const WALLPAPERS: &[Choice] = &[
    c("video", "Video"),
    c("slate", "Slate"),
    c("midnight", "Midnight"),
    c("prism", "Prism"),
    c("dunes", "Monument Valley"),
    c("san-francisco", "San Francisco"),
    c("summit", "Summit"),
    c("forest", "Forest"),
    c("yosemite", "Yosemite"),
    c("northern-lights", "Northern lights"),
];
pub const ACCENTS: &[Choice] = &[
    c("Blue", "Blue"),
    c("Indigo", "Indigo"),
    c("Purple", "Purple"),
    c("Pink", "Pink"),
    c("Orange", "Orange"),
    c("Green", "Green"),
    c("Teal", "Teal"),
    c("White", "White"),
    c("Aurora", "Aurora"),
    c("Sunset", "Sunset"),
    c("Mint", "Mint"),
    c("Flamingo", "Flamingo"),
    c("Citrus", "Citrus"),
    c("Ruby", "Ruby"),
    c("Gold", "Gold"),
    c("Silver", "Silver"),
];
pub const HEADING_FONTS: &[Choice] = &[
    c("archivo", "Archivo Expanded"),
    c("inter", "Inter"),
    c("unbounded", "Unbounded"),
    c("montserrat", "Montserrat"),
    c("manrope", "Manrope"),
    c("onest", "Onest"),
    c("rubik", "Rubik"),
    c("exo2", "Exo 2"),
    c("raleway", "Raleway"),
    c("oswald", "Oswald"),
    c("russoone", "Russo One"),
    c("jost", "Jost"),
    c("playfairdisplay", "Playfair Display"),
    c("prata", "Prata"),
    c("fraunces", "Fraunces"),
    c("spacegrotesk", "Space Grotesk"),
    c("syne", "Syne"),
    c("bebasneue", "Bebas Neue"),
    c("nunito", "Nunito"),
];
pub const TEXT_FONTS: &[Choice] = &[
    c("inter", "Inter"),
    c("montserrat", "Montserrat"),
    c("manrope", "Manrope"),
    c("onest", "Onest"),
    c("rubik", "Rubik"),
    c("jost", "Jost"),
    c("golostext", "Golos Text"),
    c("ibmplexsans", "IBM Plex Sans"),
    c("notosans", "Noto Sans"),
    c("sourcesans3", "Source Sans 3"),
    c("roboto", "Roboto"),
    c("ptsans", "PT Sans"),
    c("opensans", "Open Sans"),
    c("nunitosans", "Nunito Sans"),
    c("nunito", "Nunito"),
];
/// Splendid's comes before LG's own screen saver at 2 minutes and less: LG's shortest Start-after
/// time, and the C4's out of the box, is 3 minutes.
pub const SCREENSAVER_MINUTES: &[Choice] = &[
    n(0, "Off"),
    n(1, "1 min"),
    n(2, "2 min"),
    n(5, "5 min"),
    n(10, "10 min"),
    n(15, "15 min"),
    n(20, "20 min"),
    n(30, "30 min"),
];
/// Splendid's screensavers: the wallpaper with Home cleared away, or one drawn on black
/// (`src/saver.rs`), or a different drawn one each time.
pub const SAVER_STYLES: &[Choice] = &[
    c("wallpaper", "Wallpaper"),
    c("clock", "Clock"),
    c("starfield", "Starfield"),
    c("bokeh", "Bokeh"),
    c("tesseract", "Tesseract"),
    c("filament", "Filament"),
    c("rain", "Rain"),
    c("random", "Random"),
];
pub const UI_RESOLUTIONS: &[Choice] = &[c("auto", "Auto"), c("4k", "4K"), c("1080p", "1080p")];
pub const UNITS: &[Choice] = &[c("celsius", "°C"), c("fahrenheit", "°F")];
pub const READY_APPS: &[Choice] = &[
    n(3, "Last 3 apps"),
    n(2, "Last 2 apps"),
    n(1, "Last app"),
    n(0, "Off"),
];
pub const READY_LIMITS: &[Choice] = &[
    n(80, "Up to 80 %"),
    n(90, "Up to 90 %"),
    n(70, "Up to 70 %"),
];
pub const REMOTE_BATTERY: &[Choice] =
    &[c("Low", "When low"), c("Always", "Always"), c("Off", "Off")];
pub const IDLE_OFF_HOURS: &[Choice] = &[
    n(0, "Never"),
    n(1, "1 hour"),
    n(2, "2 hours"),
    n(4, "4 hours"),
];
pub const PLAYERS: &[Choice] = &[
    c("auto", "Automatic"),
    c("native", "Splendid Player"),
    c("web", "Web player"),
];
pub const SKIP_ACTIONS: &[Choice] = &[c("off", "Off"), c("ask", "Ask"), c("auto", "Automatic")];
pub const SKIP_SOURCES: &[Choice] = &[
    c("both", "Server and chapters"),
    c("server", "Server only"),
    c("chapters", "Chapters only"),
];
/// The name of one of LG's picture mode ids, for reading out only. Which modes a TV offers
/// depends on the model, the input and the kind of picture (SDR, HDR10, Dolby Vision, HLG), and
/// a mode the person saved under a name of their own is only an id here: LG's own picture
/// settings are the place to choose one (Home's TV settings button opens them). An id this
/// table does not know is spelled out from its parts ("hdrCinemaBright": "HDR Cinema bright").
pub fn picture_mode_name(id: &str) -> String {
    let (kind, rest) = if let Some(rest) = id.strip_prefix("dolbyHdr") {
        ("Dolby Vision ", rest)
    } else if let Some(rest) = id.strip_prefix("hdr") {
        ("HDR ", rest)
    } else {
        ("", id)
    };
    let known = match rest.to_ascii_lowercase().as_str() {
        "standard" => Some("Standard"),
        "vivid" => Some("Vivid"),
        "eco" => Some("Eco"),
        "cinema" => Some("Cinema"),
        "cinemabright" => Some("Cinema Home"),
        "filmmaker" => Some("Filmmaker"),
        "game" => Some("Game Optimizer"),
        "sports" => Some("Sports"),
        "expert1" => Some("Expert (bright room)"),
        "expert2" => Some("Expert (dark room)"),
        "personal" | "user" => Some("Personal"),
        _ => None,
    };
    let base = known.map(str::to_owned).unwrap_or_else(|| {
        let mut words = String::new();
        for (i, ch) in rest.chars().enumerate() {
            if i > 0 && ch.is_uppercase() {
                words.push(' ');
                words.extend(ch.to_lowercase());
            } else if i == 0 {
                words.extend(ch.to_uppercase());
            } else {
                words.push(ch);
            }
        }
        words
    });
    if base.is_empty() {
        id.to_owned()
    } else {
        format!("{kind}{base}")
    }
}
pub const ENERGY: &[Choice] = &[
    c("auto", "Auto"),
    c("off", "Off"),
    c("min", "Minimum"),
    c("med", "Medium"),
    c("max", "Maximum"),
];
pub const SOUND_OUTPUTS: &[Choice] = &[
    c("tv_speaker", "TV speaker"),
    c("external_arc", "HDMI ARC"),
    c("external_optical", "Optical"),
    c("bt_soundbar", "Bluetooth"),
    c("headphone", "Headphones"),
];
pub const SLEEP: &[Choice] = &[
    n(0, "Off"),
    n(10, "10 min"),
    n(30, "30 min"),
    n(60, "60 min"),
    n(90, "90 min"),
    n(120, "120 min"),
];
pub const LOGO: &[Choice] = &[c("off", "Off"), c("low", "Low"), c("high", "High")];
/// What Splendid does about one kind of collection: nothing (LG's menus decide), or keep it off.
pub const PRIVACY: &[Choice] = &[c("lg", "LG's setting"), c("off", "Kept off")];
/// LG's Game Optimizer genres; each keeps its own stabilizer values.
pub const GAME_GENRES: &[Choice] = &[
    c("Standard", "Standard"),
    c("FPS", "First-person shooter"),
    c("RPG", "Role-playing"),
    c("RTS", "Real-time strategy"),
    c("Sports", "Sports"),
    c("USER", "User"),
];
pub const INPUT_DELAY: &[Choice] = &[c("auto", "Standard"), c("on", "Boost")];
pub const DARK_ROOM: &[Choice] = &[
    c("off", "Off"),
    c("level1", "Level 1"),
    c("level2", "Level 2"),
];
const STABILIZER: Kind = Kind::Number {
    min: 0,
    max: 20,
    step: 1,
    unit: "",
    presets: &[0, 5, 10, 13, 15, 20],
};
/// What a remote button can open besides an app. `lg` leaves LG's own choice in place.
pub const BUTTON_TARGETS: &[Choice] = &[
    c("lg", "As LG has it"),
    c("splendid", "Splendid"),
    c("nothing", "Nothing"),
    c("com.webos.app.quickinputpicker", "Input list"),
    c("com.webos.app.livetv", "Live TV"),
    c("com.webos.app.hdmi1", "HDMI 1"),
    c("com.webos.app.hdmi2", "HDMI 2"),
    c("com.webos.app.hdmi3", "HDMI 3"),
    c("com.webos.app.hdmi4", "HDMI 4"),
];
/// The ? button always opens something: LG has no "nothing" for it.
pub const HELP_TARGETS: &[Choice] = &[
    c("lg", "As LG has it"),
    c("splendid", "Splendid"),
    c("com.webos.app.quickinputpicker", "Input list"),
    c("com.webos.app.livetv", "Live TV"),
    c("com.webos.app.hdmi1", "HDMI 1"),
    c("com.webos.app.hdmi2", "HDMI 2"),
    c("com.webos.app.hdmi3", "HDMI 3"),
    c("com.webos.app.hdmi4", "HDMI 4"),
];

/// A day's screen time, in minutes (0: no limit).
pub const DAILY_LIMITS: &[Choice] = &[
    n(0, "No limit"),
    n(30, "30 min"),
    n(60, "1 hour"),
    n(90, "1 h 30 min"),
    n(120, "2 hours"),
    n(180, "3 hours"),
    n(240, "4 hours"),
    n(300, "5 hours"),
    n(360, "6 hours"),
    n(480, "8 hours"),
];
/// When bedtime starts ("": none).
pub const BEDTIMES: &[Choice] = &[
    c("", "No bedtime"),
    c("19:00", "19:00"),
    c("19:30", "19:30"),
    c("20:00", "20:00"),
    c("20:30", "20:30"),
    c("21:00", "21:00"),
    c("21:30", "21:30"),
    c("22:00", "22:00"),
    c("22:30", "22:30"),
    c("23:00", "23:00"),
    c("23:30", "23:30"),
    c("00:00", "00:00"),
    c("00:30", "00:30"),
    c("01:00", "01:00"),
];
/// When bedtime ends.
pub const WAKE_TIMES: &[Choice] = &[
    c("05:00", "05:00"),
    c("05:30", "05:30"),
    c("06:00", "06:00"),
    c("06:30", "06:30"),
    c("07:00", "07:00"),
    c("07:30", "07:30"),
    c("08:00", "08:00"),
    c("08:30", "08:30"),
    c("09:00", "09:00"),
    c("09:30", "09:30"),
    c("10:00", "10:00"),
];
/// What the TV does at its daily limit or bedtime.
pub const LIMIT_ACTIONS: &[Choice] = &[
    c("off", "Turn the TV off"),
    c("screen_off", "Turn the screen off"),
    c("warn", "Only warn"),
];
/// What happens at an app's own limit.
pub const APP_LIMIT_ACTIONS: &[Choice] = &[
    c("home", "Go to Home"),
    c("off", "Turn the TV off"),
    c("screen_off", "Turn the screen off"),
    c("warn", "Only warn"),
];
/// An app's time a day, in minutes.
pub const APP_LIMITS: &[Choice] = &[
    n(15, "15 min"),
    n(30, "30 min"),
    n(45, "45 min"),
    n(60, "1 hour"),
    n(90, "1 h 30 min"),
    n(120, "2 hours"),
    n(180, "3 hours"),
];
/// What an app limit can be for besides an installed app.
pub const LIMITED_INPUTS: &[Choice] = &[
    c("nothing", "No app"),
    c("com.webos.app.livetv", "Live TV"),
    c("com.webos.app.hdmi1", "HDMI 1"),
    c("com.webos.app.hdmi2", "HDMI 2"),
    c("com.webos.app.hdmi3", "HDMI 3"),
    c("com.webos.app.hdmi4", "HDMI 4"),
];
/// How many apps can have a limit of their own.
pub const APP_LIMIT_SLOTS: usize = 3;

/// An app id as webOS writes them: letters, digits, dots, dashes and underscores.
pub fn valid_app_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !id.contains("..")
}

use Page::*;

/// Hue Sync's `sync_mode` (the service keeps it as "0" / "1").
pub const HUE_MODES: &[Choice] = &[n(0, "Video"), n(1, "Game")];
/// Hue Sync's `intensity`.
pub const HUE_INTENSITY: &[Choice] = &[
    n(0, "Subtle"),
    n(1, "Moderate"),
    n(2, "High"),
    n(3, "Extreme"),
];

/// Every setting, in the order each page lists them.
pub const SETTINGS: &[Setting] = &[
    // Home screen
    s(
        "general.hour_24",
        HomeScreen,
        "24-hour clock",
        TOGGLE,
        pref("/hour_24", Raw::Flag(true)),
    )
    .group("CLOCK"),
    s(
        "general.show_seconds",
        HomeScreen,
        "Seconds",
        TOGGLE,
        pref("/show_seconds", Raw::Flag(true)),
    )
    .desc("HH:MM:SS on the clock"),
    s(
        "general.greeting_style",
        HomeScreen,
        "Greeting",
        choice(GREETINGS),
        pref("/greeting_style", Raw::Text("classic")),
    )
    .group("GREETING")
    .desc("The line under the clock: classic, or rude about the weather"),
    s(
        "general.greeting_name",
        HomeScreen,
        "Greeting name",
        Kind::Text { max: 40 },
        pref("/greeting_name", Raw::Text("")),
    )
    .desc("Added to the greeting (\"Good evening, Ana.\"); empty for none"),
    s(
        "general.show_home_names",
        HomeScreen,
        "App names on Home",
        TOGGLE,
        pref("/show_home_names", Raw::Flag(false)),
    )
    .group("APP NAMES"),
    s(
        "general.show_app_names",
        HomeScreen,
        "App names in Apps",
        TOGGLE,
        pref("/show_app_names", Raw::Flag(true)),
    ),
    s(
        "home.remote_battery",
        HomeScreen,
        "Remote battery on Home",
        choice(REMOTE_BATTERY),
        pref("/remote_battery", Raw::Text("Low")),
    )
    .group("REMOTE")
    .desc("Shown after the date"),
    // Wallpaper
    s(
        "wallpaper.background",
        Wallpaper,
        "Wallpaper",
        choice(WALLPAPERS),
        pref("/background", Raw::Text("dunes")),
    )
    .desc("Video plays the chosen video collection"),
    s(
        "wallpaper.shuffle",
        Wallpaper,
        "Shuffle videos",
        TOGGLE,
        pref("/video_shuffle", Raw::Flag(true)),
    )
    .desc("A new order, from a random clip, at every start"),
    // Appearance
    s(
        "appearance.accent",
        Appearance,
        "Accent",
        choice(ACCENTS),
        pref("/accent/id", Raw::Text("Citrus")),
    )
    .group("ACCENT"),
    s(
        "appearance.accent_focus",
        Appearance,
        "Accent on focus",
        TOGGLE,
        pref("/accent/use_focus", Raw::Flag(true)),
    ),
    s(
        "appearance.accent_nav",
        Appearance,
        "Accent on navigation",
        TOGGLE,
        pref("/accent/use_nav", Raw::Flag(true)),
    ),
    s(
        "appearance.accent_headline",
        Appearance,
        "Accent on the headline",
        TOGGLE,
        pref("/accent/use_headline", Raw::Flag(true)),
    ),
    s(
        "appearance.heading_font",
        Appearance,
        "Heading font",
        choice(HEADING_FONTS),
        pref("/heading_font", Raw::Text("nunito")),
    )
    .group("TEXT"),
    s(
        "appearance.text_font",
        Appearance,
        "Text font",
        choice(TEXT_FONTS),
        pref("/text_font", Raw::Text("manrope")),
    ),
    s(
        "appearance.heading_size",
        Appearance,
        "Heading size",
        Kind::Number {
            min: 85,
            max: 170,
            step: 5,
            unit: "%",
            presets: &[100, 115, 130, 150, 170, 85],
        },
        pref("/heading_size_pct", Raw::Number(130)),
    ),
    s(
        "appearance.text_size",
        Appearance,
        "Text size",
        Kind::Number {
            min: 90,
            max: 150,
            step: 5,
            unit: "%",
            presets: &[90, 100, 115, 130, 150],
        },
        pref("/text_size_pct", Raw::Number(90)),
    ),
    s(
        "general.reduced_motion",
        Appearance,
        "Reduced motion",
        TOGGLE,
        pref("/reduced_motion", Raw::Flag(false)),
    )
    .group("MOTION AND SOUND")
    .desc("Fades in place of slides and zooms"),
    s(
        "appearance.ui_sounds",
        Appearance,
        "Navigation sounds",
        TOGGLE,
        pref("/ui_sounds", Raw::Flag(true)),
    )
    .desc("Soft clicks on focus moves and OK"),
    s(
        "appearance.ui_resolution",
        Appearance,
        "UI resolution",
        choice(UI_RESOLUTIONS),
        pref("/ui_resolution", Raw::Text("1080p")),
    )
    .group("SCREEN")
    .desc("Sharper text costs memory and start-up time; takes effect at the next start"),
    // Screensaver: Splendid's, then LG's own, which comes at the TV's time whatever is chosen here.
    s(
        "appearance.screensaver",
        Screensaver,
        "Start after",
        choice(SCREENSAVER_MINUTES),
        pref("/screensaver_minutes", Raw::Number(2)),
    )
    .desc("Minutes without the remote before Splendid's screensaver starts on Home"),
    s(
        "appearance.saver_style",
        Screensaver,
        "Style",
        choice(SAVER_STYLES),
        pref("/saver/style", Raw::Text("starfield")),
    )
    .desc("Wallpaper clears Home away; the others are drawn on black"),
    s(
        "appearance.saver_brightness",
        Screensaver,
        "Brightness",
        Kind::Number {
            min: 20,
            max: 100,
            step: 5,
            unit: "%",
            presets: &[35, 50, 65, 80, 100],
        },
        pref("/saver/brightness", Raw::Number(100)),
    )
    .desc("Of the drawn screensavers"),
    s(
        "appearance.saver_preview",
        Screensaver,
        "Preview",
        action(None),
        Store::Action {
            by: Actor::Launcher,
        },
    )
    .group("TRY IT")
    .desc("Shows the chosen drawn screensaver on the TV now; any key ends it"),
    s(
        "home.tv_saver_handoff",
        Screensaver,
        "TV screen saver over video",
        TOGGLE,
        pref("/tv_saver_handoff", Raw::Flag(true)),
    )
    .group("LG'S SCREEN SAVER")
    .desc("Stops the video wallpaper and starts LG's saver at the TV's time"),
    s(
        "tv.screen_saver",
        Screensaver,
        "Start screen saver",
        action(None),
        Store::Action { by: Actor::Tv },
    )
    .desc("Shows LG's own screen saver now; any key ends it"),
    // Widgets
    s(
        "widgets.show_weather",
        Widgets,
        "Weather",
        TOGGLE,
        pref("/show_weather", Raw::Flag(true)),
    )
    .desc("Weather beside the clock on Home"),
    s(
        "widgets.temperature_unit",
        Widgets,
        "Temperature unit",
        choice(UNITS),
        pref("/temperature_unit", Raw::Text("celsius")),
    ),
    // Apps: the apps Splendid keeps ready (helper/src/warmup.rs).
    s(
        "home.ready_apps",
        Apps,
        "Keep apps ready",
        choice(READY_APPS),
        pref("/ready_apps", Raw::Number(3)),
    )
    .desc("Your last apps wait in the background and open at once, instead of LG's list")
    .root(),
    s(
        "home.ready_limit",
        Apps,
        "Memory for ready apps",
        choice(READY_LIMITS),
        pref("/ready_limit", Raw::Number(80)),
    )
    .desc("They load only below this memory use and close when the app in front needs it")
    .root(),
    // Remote buttons: kept in the launcher's preferences, carried out by the root helper.
    s(
        "remote.netflix",
        RemoteButtons,
        "Netflix",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/netflix", Raw::Text("lg")),
    )
    .group("APP BUTTONS")
    .root(),
    s(
        "remote.amazon",
        RemoteButtons,
        "Prime Video",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/amazon", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.disneyplus",
        RemoteButtons,
        "Disney+",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/disneyplus", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.lgchannels",
        RemoteButtons,
        "LG Channels",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/lgchannels", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.rakutentv",
        RemoteButtons,
        "Rakuten TV",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/rakutentv", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.movies",
        RemoteButtons,
        "Movies",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/movies", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.guide",
        RemoteButtons,
        "Guide",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/guide", Raw::Text("lg")),
    )
    .group("OTHER BUTTONS")
    .desc("On Live TV and HDMI inputs the input may take it first")
    .root(),
    s(
        "remote.home_hub",
        RemoteButtons,
        "Home Hub",
        Kind::App {
            options: BUTTON_TARGETS,
        },
        pref("/remote_keys/home_hub", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.help",
        RemoteButtons,
        "? button",
        Kind::App {
            options: HELP_TARGETS,
        },
        pref("/remote_keys/help", Raw::Text("lg")),
    )
    .root(),
    s(
        "remote.help_hold",
        RemoteButtons,
        "? button, held",
        Kind::App {
            options: HELP_TARGETS,
        },
        pref("/remote_keys/help_hold", Raw::Text("lg")),
    )
    .root(),
    // Playback
    s(
        "playback.player",
        Playback,
        "Player",
        choice(PLAYERS),
        pref("/playback/player", Raw::Text("auto")),
    )
    .desc("Splendid Player for Dolby Vision and Atmos; else the web player"),
    s(
        "playback.intro",
        Playback,
        "Intros",
        choice(SKIP_ACTIONS),
        pref("/playback/intro", Raw::Text("ask")),
    )
    .group("SKIP")
    .desc("Opening titles: ask with a Skip Intro button, skip on its own, or do nothing"),
    s(
        "playback.credits",
        Playback,
        "Credits",
        choice(SKIP_ACTIONS),
        pref("/playback/credits", Raw::Text("ask")),
    )
    .desc("End credits: Skip Credits goes to the next episode when there is one"),
    s(
        "playback.recap",
        Playback,
        "Recaps",
        choice(SKIP_ACTIONS),
        pref("/playback/recap", Raw::Text("off")),
    )
    .desc("\"Previously on\" recaps at the start of an episode"),
    s(
        "playback.preview",
        Playback,
        "Previews",
        choice(SKIP_ACTIONS),
        pref("/playback/preview", Raw::Text("off")),
    )
    .desc("Scenes from the next episode after the credits"),
    s(
        "playback.source",
        Playback,
        "Find segments in",
        choice(SKIP_SOURCES),
        pref("/playback/source", Raw::Text("both")),
    )
    .desc("Media Segments and Intro Skipper on the server, chapters named \"Intro\""),
    s(
        "playback.ratings",
        Playback,
        "Ratings",
        TOGGLE,
        pref("/playback/ratings", Raw::Flag(true)),
    )
    .group("TITLE PAGES")
    .desc("IMDb, Rotten Tomatoes and more, from your server's MDBList plugin"),
    // System
    s(
        "general.language",
        System,
        "Language",
        choice(LANGUAGES),
        pref("/language", Raw::Text("en")),
    ),
    s(
        "tv.block_updates",
        System,
        "Block TV updates",
        TOGGLE,
        Store::Special,
    )
    .group("TV UPDATES")
    .desc("Keeps root (and Splendid) working · Homebrew Channel")
    .root(),
    s(
        "general.run_setup",
        System,
        "Run setup again",
        action(None),
        Store::Action {
            by: Actor::Launcher,
        },
    )
    .group("SETUP")
    .desc("Opens the first-run setup on the TV"),
    // Add-ons (the launcher's `addons::Addon` list: same order, ids, names and defaults)
    s(
        "addons.video-wallpaper",
        Addons,
        "Video wallpapers",
        TOGGLE,
        pref("/addons/video-wallpaper", Raw::Flag(true)),
    )
    .group("HOME SCREEN")
    .desc("Aerial videos behind Home"),
    s(
        "addons.smart-home",
        Addons,
        "Home Assistant",
        TOGGLE,
        pref("/addons/smart-home", Raw::Flag(true)),
    )
    .desc("Smart Home tab, tiles, cameras"),
    s(
        "addons.continue-watching",
        Addons,
        "Continue watching",
        TOGGLE,
        pref("/addons/continue-watching", Raw::Flag(true)),
    )
    .desc("Unfinished titles from your apps, on Home"),
    s(
        "addons.jellyfin",
        Addons,
        "Jellyfin",
        TOGGLE,
        pref("/addons/jellyfin", Raw::Flag(true)),
    )
    .group("MEDIA")
    .desc("Rows, libraries and playback"),
    s(
        "addons.plex",
        Addons,
        "Plex",
        TOGGLE,
        pref("/addons/plex", Raw::Flag(true)),
    )
    .desc("Rows, libraries and playback"),
    s(
        "addons.weather",
        Addons,
        "Weather",
        TOGGLE,
        pref("/addons/weather", Raw::Flag(true)),
    )
    .group("WIDGETS")
    .desc("Forecast widget and headline"),
    s(
        "addons.telemetry",
        Addons,
        "TV status",
        TOGGLE,
        pref("/addons/telemetry", Raw::Flag(true)),
    )
    .desc("CPU, memory, temperature, panel hours"),
    s(
        "addons.crypto",
        Addons,
        "Crypto prices",
        TOGGLE,
        pref("/addons/crypto", Raw::Flag(false)),
    )
    .desc("Price widget with charts"),
    s(
        "addons.hdmi",
        Addons,
        "HDMI input",
        TOGGLE,
        pref("/addons/hdmi", Raw::Flag(true)),
    )
    .desc("Live preview tile of an HDMI input"),
    // Picture and sound: the TV's own settings, read from the TV and written to it.
    s(
        "tv.backlight",
        Picture,
        "OLED light",
        Kind::Number {
            min: 0,
            max: 100,
            step: 1,
            unit: "",
            presets: &[20, 40, 60, 80, 90, 100],
        },
        lg("picture", "backlight", Form::NumberText),
    )
    .group("PICTURE"),
    // Read out only (the server page and Home Assistant): a fixed list of LG's mode ids was
    // wrong for most TVs and pictures, and missed the modes people save. Its value is the mode's
    // name (`picture_mode_name`). The launcher leaves it out: Home's TV settings button opens
    // LG's own picture settings, which know this TV's modes.
    s(
        "tv.picture_mode",
        Picture,
        "Picture mode",
        Kind::Info,
        lg("picture", "pictureMode", Form::Text),
    )
    .desc("The mode of what is on screen now · change it in the TV's own picture settings"),
    s(
        "tv.energy_saving",
        Picture,
        "Energy saving",
        choice(ENERGY),
        lg("picture", "energySaving", Form::Text),
    ),
    s(
        "tv.sound_output",
        Picture,
        "Sound output",
        choice(SOUND_OUTPUTS),
        lg("sound", "soundOutput", Form::Text),
    )
    .group("SOUND"),
    // Power: when the TV turns off by itself, how it starts, and turning it off now.
    s(
        "tv.sleep_timer",
        Power,
        "Sleep timer",
        choice(SLEEP),
        lg("time", "sleepTimer", Form::NumberText),
    ),
    s(
        "home.idle_off_hours",
        Power,
        "Turn TV off when idle",
        choice(IDLE_OFF_HOURS),
        pref("/idle_off_hours", Raw::Number(0)),
    )
    .desc("After this long without the remote on Splendid"),
    s(
        "tv.quick_start",
        Power,
        "Quick Start+",
        TOGGLE,
        lg("option", "quickStartMode", Form::OnOff),
    )
    .desc("Faster power-on; Splendid's Home stays ready"),
    s(
        "tv.screen_off",
        Power,
        "Turn screen off",
        action(None),
        Store::Action { by: Actor::Tv },
    )
    .group("NOW")
    .desc("Picture off, sound keeps playing · any key turns it on"),
    s(
        "tv.restart",
        Power,
        "Restart TV",
        action(Some("Restart the TV now?")),
        Store::Action { by: Actor::Tv },
    )
    .root(),
    s(
        "tv.power_off",
        Power,
        "Turn TV off",
        action(Some("Turn the TV off now?")),
        Store::Action { by: Actor::Tv },
    ),
    // Screen care: what protects the OLED panel, LG's and Splendid's.
    s(
        "tv.screen_shift",
        ScreenCare,
        "Screen shift",
        TOGGLE,
        lg("picture", "screenShift", Form::OnOff),
    )
    .desc("Moves the picture slightly to protect the OLED panel"),
    s(
        "home.pixel_shift",
        ScreenCare,
        "Pixel shift on Home",
        TOGGLE,
        pref("/pixel_shift", Raw::Flag(true)),
    )
    .desc("Moves Home by 2 px every 2 minutes to protect the panel"),
    s(
        "tv.logo_luminance",
        ScreenCare,
        "Logo luminance",
        choice(LOGO),
        lg("picture", "logoLuminanceAdjust", Form::Text),
    )
    .desc("Dims static logos to protect the OLED panel"),
    s(
        "tv.panel_hours",
        ScreenCare,
        "Panel hours",
        Kind::Info,
        Store::Special,
    )
    .desc("Power-on time of the panel")
    .root(),
    // Privacy: kept in the launcher's preferences; the root helper keeps them off
    // (helper/src/privacy.rs). Turning one back on is LG's menus' job.
    s(
        "privacy.viewing",
        Privacy,
        "Viewing information",
        choice(PRIVACY),
        pref("/privacy/viewing", Raw::Text("lg")),
    )
    .group("WHAT LG COLLECTS")
    .desc("Live Plus and screen content recognition (ACR)")
    .root(),
    s(
        "privacy.ads",
        Privacy,
        "Ad tracking",
        choice(PRIVACY),
        pref("/privacy/ads", Raw::Text("lg")),
    )
    .desc("Personalised ads and ad cookies; Limit Ad Tracking on")
    .root(),
    s(
        "privacy.reports",
        Privacy,
        "Usage reports",
        choice(PRIVACY),
        pref("/privacy/reports", Raw::Text("lg")),
    )
    .desc("Extra usage data, sharing with other companies, remote diagnostics")
    .root(),
    s(
        "privacy.logs",
        Privacy,
        "Log uploads",
        choice(PRIVACY),
        pref("/privacy/logs", Raw::Text("lg")),
    )
    .desc("LG's debug and crash log uploads, not in LG's menus")
    .root(),
    s(
        "privacy.blocker",
        Privacy,
        "Block LG's ad servers",
        TOGGLE,
        pref("/privacy/blocker", Raw::Flag(false)),
    )
    .group("ADS AND TIPS")
    .desc("LG's ad, tracking and ACR servers, for every app, through the TV's hosts file")
    .root(),
    s(
        "tv.promotions",
        Privacy,
        "LG ads and promotions",
        TOGGLE,
        Store::Special,
    )
    .desc("Home and Live TV promotions, screen saver ads and recommendations"),
    s(
        "tv.smart_tips",
        Privacy,
        "Smart Tips",
        TOGGLE,
        Store::Special,
    )
    .desc("LG's suggestions over apps and in its Settings"),
    s(
        "privacy.status",
        Privacy,
        "On now",
        Kind::Info,
        Store::Special,
    )
    .group("ON THIS TV")
    .desc("Read from the TV each time this page opens")
    .root(),
    // Unwanted apps: the root helper finds them and, with blocking on, removes one as it installs
    // (helper/src/unwanted.rs, rules in `unwanted`). Apps already on the TV are removed only when
    // the person asks, in the setup's check or from "Found on this TV".
    s(
        "privacy.block_unwanted",
        Privacy,
        "Block unwanted apps",
        TOGGLE,
        pref("/privacy/block_unwanted", Raw::Flag(true)),
    )
    .group("UNWANTED APPS")
    .desc("Removes an app that sells this TV's internet connection or mines crypto as it installs")
    .root(),
    s(
        "privacy.unwanted",
        Privacy,
        "Found on this TV",
        Kind::Info,
        Store::Special,
    )
    .desc("Apps with Bright Data's, Honeygain's or Massive's SDK, or a crypto miner")
    .root(),
    // Game: what the input on screen sends, and LG's Game Optimizer for it. LG keeps these for
    // each game input and genre and uses them in Game Optimizer picture mode; they act on the
    // input on screen, so on the TV, where Splendid is on screen, only the server page shows
    // them (src/game.rs). A change LG's menu greys out is refused (`tv::write`).
    s(
        "game.now",
        Game,
        "Input in front",
        Kind::Info,
        Store::Special,
    )
    .group("ON SCREEN NOW")
    .desc("What it sends: frame rate, VRR, low-latency mode; read when this page opens")
    .root(),
    s(
        "game.genre",
        Game,
        "Game genre",
        choice(GAME_GENRES),
        lg("other", "gameGenre", Form::Text),
    )
    .group("GAME OPTIMIZER")
    .desc("For the game input on screen, in Game Optimizer picture mode"),
    s(
        "game.input_delay",
        Game,
        "Prevent input delay",
        choice(INPUT_DELAY),
        lg("other", "inputOptimization", Form::Text),
    )
    .desc("Boost matches the console's frame rate to cut input lag further"),
    s(
        "game.vrr",
        Game,
        "VRR & G-Sync",
        TOGGLE,
        lg("other", "gameOptimization", Form::OnOff),
    )
    .desc("Follows the frame rate the console or PC sends, without tearing"),
    s(
        "game.freesync",
        Game,
        "AMD FreeSync Premium",
        TOGGLE,
        lg("other", "freesync", Form::OnOff),
    ),
    s(
        "game.allm",
        Game,
        "Auto low-latency mode",
        TOGGLE,
        lg("other", "enableALLM", Form::OnOff),
    )
    .desc("Game mode by itself when a connected device starts a game (ALLM)"),
    s(
        "game.dark_room",
        Game,
        "Dark room mode",
        choice(DARK_ROOM),
        lg("other", "darkMode", Form::Text),
    ),
    s(
        "game.black_stabilizer",
        Game,
        "Black stabilizer",
        STABILIZER,
        lg("other", "blackStabilizer", Form::NumberText),
    )
    .desc("Lifts dark areas so shadow detail shows"),
    s(
        "game.white_stabilizer",
        Game,
        "White stabilizer",
        STABILIZER,
        lg("other", "whiteStabilizer", Form::NumberText),
    )
    .desc("Tames bright areas so highlight detail shows"),
    s(
        "game.ai_sound",
        Game,
        "AI Game Sound",
        TOGGLE,
        lg("sound", "aigamesound", Form::OnOff),
    ),
    s(
        "game.moonlight",
        Game,
        "Game Optimizer for Moonlight",
        TOGGLE,
        pref("/game/moonlight", Raw::Flag(false)),
    )
    .group("MOONLIGHT")
    .desc("Game Optimizer picture mode while Moonlight plays; your mode comes back after")
    .root(),
    s("ambient.piccap", Ambient, "PicCap", TOGGLE, Store::Special)
        .group("SCREEN CAPTURE")
        .desc("Lights behind the TV follow the picture through Hyperion (the PicCap app)")
        .root(),
    s(
        "ambient.huesync",
        Ambient,
        "Hue Sync",
        TOGGLE,
        Store::Special,
    )
    .group("PHILIPS HUE")
    .desc("Hue lights follow the picture (LG's Hue Sync app; pair the bridge there first)")
    .root(),
    s(
        "ambient.huesync_bridge",
        Ambient,
        "Bridge",
        Kind::Info,
        Store::Special,
    )
    .desc("The entertainment area is chosen in the Hue Sync app")
    .root(),
    s(
        "ambient.huesync_mode",
        Ambient,
        "Mode",
        choice(HUE_MODES),
        Store::Special,
    )
    .desc("Game reacts faster; Video moves more smoothly")
    .root(),
    s(
        "ambient.huesync_intensity",
        Ambient,
        "Intensity",
        choice(HUE_INTENSITY),
        Store::Special,
    )
    .desc("How strongly the lights follow changes in the picture")
    .root(),
    s(
        "ambient.huesync_brightness",
        Ambient,
        "Brightness",
        Kind::Number {
            min: 0,
            max: 100,
            step: 1,
            unit: "%",
            presets: &[25, 50, 75, 100],
        },
        Store::Special,
    )
    .root(),
    s(
        "ambient.huesync_background_video",
        Ambient,
        "Background lights with video",
        TOGGLE,
        Store::Special,
    )
    .desc("Lights of the area the picture doesn't reach glow softly too")
    .root(),
    s(
        "ambient.huesync_background_games",
        Ambient,
        "Background lights with games",
        TOGGLE,
        Store::Special,
    )
    .root(),
    s(
        "ambient.huesync_auto_start",
        Ambient,
        "Start with the TV",
        TOGGLE,
        Store::Special,
    )
    .root(),
    s(
        "ambient.huesync_notice",
        Ambient,
        "Notice when it starts",
        TOGGLE,
        Store::Special,
    )
    .desc("Hue Sync's own message when it starts with the TV")
    .root(),
    s(
        "screen_time.on",
        ScreenTime,
        "Limits",
        TOGGLE,
        pref("/screen_time/on", Raw::Flag(false)),
    )
    .group("SCREEN TIME")
    .desc("Turns on Record watch time too; a warning 5 minutes before")
    .root(),
    s(
        "screen_time.daily",
        ScreenTime,
        "Each day",
        choice(DAILY_LIMITS),
        pref("/screen_time/daily", Raw::Number(0)),
    )
    .desc("All apps and inputs together, from midnight")
    .root(),
    s(
        "screen_time.bedtime",
        ScreenTime,
        "Bedtime",
        choice(BEDTIMES),
        pref("/screen_time/bedtime", Raw::Text("")),
    )
    .root(),
    s(
        "screen_time.wake",
        ScreenTime,
        "Bedtime ends",
        choice(WAKE_TIMES),
        pref("/screen_time/wake", Raw::Text("07:00")),
    )
    .root(),
    s(
        "screen_time.action",
        ScreenTime,
        "Then",
        choice(LIMIT_ACTIONS),
        pref("/screen_time/action", Raw::Text("off")),
    )
    .desc("A minute after the limit; switched on again, 5 minutes later")
    .root(),
    s(
        "screen_time.app_1",
        ScreenTime,
        "App 1",
        Kind::App {
            options: LIMITED_INPUTS,
        },
        pref("/screen_time/app_1", Raw::Text("nothing")),
    )
    .group("APPS")
    .root(),
    s(
        "screen_time.app_1_minutes",
        ScreenTime,
        "App 1 each day",
        choice(APP_LIMITS),
        pref("/screen_time/app_1_minutes", Raw::Number(60)),
    )
    .root(),
    s(
        "screen_time.app_2",
        ScreenTime,
        "App 2",
        Kind::App {
            options: LIMITED_INPUTS,
        },
        pref("/screen_time/app_2", Raw::Text("nothing")),
    )
    .root(),
    s(
        "screen_time.app_2_minutes",
        ScreenTime,
        "App 2 each day",
        choice(APP_LIMITS),
        pref("/screen_time/app_2_minutes", Raw::Number(60)),
    )
    .root(),
    s(
        "screen_time.app_3",
        ScreenTime,
        "App 3",
        Kind::App {
            options: LIMITED_INPUTS,
        },
        pref("/screen_time/app_3", Raw::Text("nothing")),
    )
    .root(),
    s(
        "screen_time.app_3_minutes",
        ScreenTime,
        "App 3 each day",
        choice(APP_LIMITS),
        pref("/screen_time/app_3_minutes", Raw::Number(60)),
    )
    .root(),
    s(
        "screen_time.app_action",
        ScreenTime,
        "Then",
        choice(APP_LIMIT_ACTIONS),
        pref("/screen_time/app_action", Raw::Text("home")),
    )
    .desc("A minute after an app's limit")
    .root(),
    s(
        "home.watch_time",
        ScreenTime,
        "Record watch time",
        TOGGLE,
        pref("/watch_time", Raw::Flag(false)),
    )
    .group("WATCH TIME")
    .desc("Time per app and input, kept 35 days on the TV for the server's Metrics. Off deletes it")
    .root(),
    // Service menu: LG's own menus for service. Opening them, or changing their lock, only while
    // "Allow opening" is on ([`needs`]), and each open is confirmed besides.
    s(
        "service.allowed",
        ServiceMenu,
        "Allow opening",
        TOGGLE,
        pref("/service_menu", Raw::Flag(false)),
    )
    .group("SERVICE MENU")
    .desc("Its changes can harm the TV. LG asks for a PIN, often 0413"),
    s(
        "service.locked",
        ServiceMenu,
        "Cut-down menu",
        TOGGLE,
        lg("other", "svcMenuFlag", Form::Bool),
    )
    .desc("LG's lock: off shows every page, once the TV is switched off and on")
    .root(),
    s(
        "service.in_start",
        ServiceMenu,
        "Open In Start",
        action(Some("Open LG's In Start menu?")),
        Store::Action { by: Actor::Tv },
    )
    .group("OPEN")
    .desc("Diagnostics: power-on hours, firmware, error logs, OLED panel care")
    .root(),
    s(
        "service.ez_adjust",
        ServiceMenu,
        "Open EZ Adjust",
        action(Some("Open LG's EZ Adjust menu?")),
        Store::Action { by: Actor::Tv },
    )
    .desc("Hardware: Tool Options, model options, factory white balance")
    .root(),
];

pub fn find(id: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.id == id)
}

pub fn on_page(page: Page) -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(move |s| s.page == page)
}

/// The whole schema as JSON, as the agent sends it to the server page.
pub fn schema() -> Value {
    serde_json::json!({
        "schema": SCHEMA,
        "pages": PAGES,
        "settings": SETTINGS,
    })
}

impl Setting {
    /// One of the TV's own controls (picture, sound, power, screen care): the `tv.` ids,
    /// whichever page shows them.
    pub fn tv_control(&self) -> bool {
        self.id.starts_with("tv.")
    }

    /// Changing it asks first.
    pub fn destructive(&self) -> bool {
        matches!(self.kind, Kind::Action { confirm: Some(_) })
    }

    pub fn is_action(&self) -> bool {
        matches!(self.kind, Kind::Action { .. })
    }

    /// The value to store for `value`, or why it is refused. Choices also accept the decimal
    /// text of a number and any letter case of a text; numbers are rounded to a step.
    pub fn check(&self, value: &Value) -> Result<Value, String> {
        let refuse = || format!("{}: not a valid value", self.name);
        match self.kind {
            Kind::Toggle => value.as_bool().map(Value::Bool).ok_or_else(refuse),
            Kind::Choice { options } => {
                let replaced = replaced(self.id, value);
                let value = replaced.as_ref().unwrap_or(value);
                options
                    .iter()
                    .find(|o| o.value.matches(value))
                    .map(|o| o.value.to_value())
                    .ok_or_else(refuse)
            }
            Kind::Number { min, max, step, .. } => {
                let n = value
                    .as_i64()
                    .or_else(|| {
                        value
                            .as_f64()
                            .filter(|f| f.is_finite())
                            .map(|f| f.round() as i64)
                    })
                    .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
                    .ok_or_else(refuse)?;
                if !(min..=max).contains(&n) {
                    return Err(format!("{}: between {min} and {max}", self.name));
                }
                let step = step.max(1);
                Ok(Value::from(
                    (min + (n - min + step / 2) / step * step).min(max),
                ))
            }
            Kind::Text { max } => {
                let text = value.as_str().ok_or_else(refuse)?;
                if text.chars().count() > max {
                    return Err(format!("{}: at most {max} characters", self.name));
                }
                if text.chars().any(char::is_control) {
                    return Err(refuse());
                }
                Ok(Value::from(text.trim()))
            }
            Kind::App { options } => {
                if let Some(o) = options.iter().find(|o| o.value.matches(value)) {
                    return Ok(o.value.to_value());
                }
                // `lg`, `splendid` and `nothing` are choices, never app ids.
                match value.as_str().map(str::trim) {
                    Some(id)
                        if valid_app_id(id)
                            && !["lg", "splendid", "nothing"]
                                .iter()
                                .any(|w| w.eq_ignore_ascii_case(id)) =>
                    {
                        Ok(Value::from(id))
                    }
                    _ => Err(refuse()),
                }
            }
            Kind::Action { .. } => match value {
                Value::Null | Value::Bool(true) => Ok(Value::Null),
                _ => Err(refuse()),
            },
            Kind::Info => Err(format!("{} can't be changed", self.name)),
        }
    }

    /// The value OK sets on the TV: a toggle flips, a choice moves to the next option, a number
    /// to the next preset above it (both wrap round). `None` for actions and information.
    pub fn next(&self, current: &Value) -> Option<Value> {
        match self.kind {
            Kind::Toggle => Some(Value::Bool(current.as_bool() != Some(true))),
            Kind::Choice { options } => {
                let i = options
                    .iter()
                    .position(|o| o.value.matches(current))
                    .map_or(0, |i| (i + 1) % options.len());
                options.get(i).map(|o| o.value.to_value())
            }
            Kind::Number { presets, max, .. } => {
                let now = number(current).unwrap_or(max);
                let next = presets
                    .iter()
                    .copied()
                    .filter(|p| *p > now)
                    .min()
                    .or_else(|| presets.iter().copied().min())?;
                Some(Value::from(next))
            }
            // Chosen from a list, never stepped through.
            Kind::Text { .. } | Kind::App { .. } | Kind::Action { .. } | Kind::Info => None,
        }
    }

    /// How the value reads on the TV and the page: "On", an option's label, "80 %", "—" when
    /// unknown. A value that is not among the options shows as it is.
    pub fn label(&self, value: &Value) -> String {
        if value.is_null() {
            return "—".into();
        }
        match self.kind {
            Kind::Toggle => match value.as_bool() {
                Some(true) => "On".into(),
                Some(false) => "Off".into(),
                None => "—".into(),
            },
            // An app shows as its id here; the TV and the page put its name in its place.
            Kind::Choice { options } | Kind::App { options } => options
                .iter()
                .find(|o| o.value.matches(value))
                .map(|o| o.label.to_owned())
                .unwrap_or_else(|| plain(value)),
            Kind::Number { unit, .. } => match number(value) {
                Some(n) if unit.is_empty() => n.to_string(),
                Some(n) if unit == "%" => format!("{n} %"),
                Some(n) => format!("{n} {unit}"),
                None => plain(value),
            },
            Kind::Text { .. } | Kind::Info => plain(value),
            Kind::Action { .. } => String::new(),
        }
    }
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|f| f.round() as i64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => "—".into(),
        other => other.to_string(),
    }
}

/// The choice that took the place of one no longer offered, which a preferences file may still
/// hold and a page with an older list may still send.
fn replaced(id: &str, value: &Value) -> Option<Value> {
    match id {
        // A start at 1440p drew at 1920x1080 on the TV, exactly like 1080p.
        "appearance.ui_resolution" if Raw::Text("1440p").matches(value) => {
            Some(Value::from("1080p"))
        }
        _ => None,
    }
}

/// A preference's value in a preferences.json document, or its default when the file does not
/// have it (a file from an older build).
pub fn pref_value(preferences: &Value, setting: &Setting) -> Value {
    match setting.store {
        Store::Pref { pointer, default } => preferences
            .pointer(pointer)
            .filter(|v| !v.is_null())
            .map(|v| replaced(setting.id, v).unwrap_or_else(|| v.clone()))
            .unwrap_or_else(|| default.to_value()),
        _ => Value::Null,
    }
}

/// Sets a preference in a preferences.json document, creating the objects on the way.
pub fn set_pref(preferences: &mut Value, setting: &Setting, value: Value) -> Result<(), String> {
    let Store::Pref { pointer, .. } = setting.store else {
        return Err(format!("{} is not a Splendid preference", setting.name));
    };
    // The accent is named by its id; the launcher also keeps whether it is a solid colour (the
    // first eight) or a gradient.
    let kind = (setting.id == "appearance.accent").then(|| {
        let solid = ACCENTS.iter().take(8).any(|c| c.value.matches(&value));
        Value::from(if solid { "solid" } else { "gradient" })
    });
    if !preferences.is_object() {
        *preferences = Value::Object(Map::new());
    }
    let mut node = preferences;
    let mut parts = pointer.trim_start_matches('/').split('/').peekable();
    while let Some(part) = parts.next() {
        let object = node
            .as_object_mut()
            .ok_or_else(|| format!("{}: the preferences file has another shape", setting.name))?;
        if parts.peek().is_none() {
            object.insert(part.to_owned(), value);
            if let Some(kind) = kind {
                object.insert("kind".into(), kind);
            }
            return Ok(());
        }
        node = object
            .entry(part.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    Err(format!("{}: empty pointer", setting.name))
}

/// The most changes one `set-settings` may carry.
pub const MAX_CHANGES: usize = 64;

/// Checks a whole change set against the schema: known ids, valid values, not too many.
/// Returns the values to store, in the schema's order.
pub fn check_changes(
    changes: &std::collections::BTreeMap<String, Value>,
) -> Result<Vec<(&'static Setting, Value)>, String> {
    if changes.is_empty() {
        return Err("Nothing to change".into());
    }
    if changes.len() > MAX_CHANGES {
        return Err(format!("At most {MAX_CHANGES} changes at once"));
    }
    let mut out = Vec::with_capacity(changes.len());
    for (id, value) in changes {
        let setting = find(id).ok_or_else(|| format!("Unknown setting {id}"))?;
        out.push((setting, setting.check(value)?));
    }
    let implied: Vec<(&'static Setting, Value)> = out
        .iter()
        .filter_map(|(s, v)| implied(s.id, v))
        .filter(|(id, _)| !changes.contains_key(*id))
        .filter_map(|(id, v)| Some((find(id)?, v)))
        .collect();
    out.extend(implied);
    out.sort_by_key(|(s, _)| SETTINGS.iter().position(|x| x.id == s.id));
    Ok(out)
}

/// A setting that changes only while another is on: LG's service menu opens, and its lock
/// changes, only while "Allow opening" is on.
pub fn needs(id: &str) -> Option<&'static str> {
    match id {
        "service.locked" | "service.in_start" | "service.ez_adjust" => Some("service.allowed"),
        _ => None,
    }
}

/// Why a change waits for another setting ([`needs`]), given how to read that one's value.
pub fn held_back(
    setting: &Setting,
    value_of: impl FnOnce(&'static Setting) -> Value,
) -> Option<String> {
    let needed = find(needs(setting.id)?)?;
    (value_of(needed) != true).then(|| format!("{}: turn on {} first", setting.name, needed.name))
}

/// A change another one brings with it: screen time limits are counted with Record watch time,
/// so turning them on turns it on too.
pub fn implied(id: &str, value: &Value) -> Option<(&'static str, Value)> {
    match id {
        "screen_time.on" if value == true => Some(("home.watch_time", Value::Bool(true))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn ids_are_unique_and_every_page_is_listed() {
        let mut seen = HashSet::new();
        for s in SETTINGS {
            assert!(seen.insert(s.id), "duplicate id {}", s.id);
            assert!(s.id.contains('.'), "{} needs an area", s.id);
            page_info(s.page);
            if let Store::Pref { default, .. } = s.store
                && !matches!(s.kind, Kind::Text { .. })
            {
                assert!(
                    s.check(&default.to_value()).is_ok(),
                    "{}: default is not a valid value",
                    s.id
                );
            }
            if let Kind::Choice { options } = s.kind {
                assert!(!options.is_empty());
            }
            if matches!(s.store, Store::Action { .. }) {
                assert!(s.is_action(), "{}", s.id);
            }
        }
        for page in PAGES {
            assert!(
                on_page(page.page).next().is_some(),
                "{:?} is empty",
                page.page
            );
        }
    }

    #[test]
    fn pages_are_listed_by_section_in_the_tvs_order() {
        // Settings' first list on the TV, top to bottom, for the sections that hold a page.
        let order = [
            "Home screen",
            "Wallpaper",
            "Appearance",
            "Media",
            "TV",
            "System",
        ];
        let mut sections: Vec<&str> = PAGES.iter().map(|p| p.section).collect();
        // A section's pages follow one another, so the server page shows each name once.
        sections.dedup();
        assert_eq!(sections, order);
        for page in PAGES {
            let top = format!("Settings › {}", page.section);
            assert!(
                page.path == top || page.path.starts_with(&format!("{top} › ")),
                "{:?} is not under {}",
                page.page,
                page.section
            );
        }
    }

    #[test]
    fn values_are_checked_and_normalised() {
        let sleep = find("tv.sleep_timer").unwrap();
        assert_eq!(sleep.check(&json!("30")).unwrap(), json!(30));
        assert_eq!(sleep.check(&json!(30)).unwrap(), json!(30));
        assert!(sleep.check(&json!(31)).is_err());
        // Read out only: LG's own picture settings choose the mode.
        let mode = find("tv.picture_mode").unwrap();
        assert!(mode.check(&json!("filmMaker")).is_err());
        assert_eq!(mode.next(&json!("Cinema")), None);
        let light = find("tv.backlight").unwrap();
        assert_eq!(light.check(&json!(85.4)).unwrap(), json!(85));
        assert!(light.check(&json!(101)).is_err());
        let size = find("appearance.heading_size").unwrap();
        assert_eq!(size.check(&json!(133)).unwrap(), json!(135));
        let name = find("general.greeting_name").unwrap();
        assert_eq!(name.check(&json!("  Ana ")).unwrap(), json!("Ana"));
        assert!(name.check(&json!("a\nb")).is_err());
        assert!(name.check(&json!("x".repeat(41))).is_err());
        assert!(find("tv.panel_hours").unwrap().check(&json!(1)).is_err());
        assert_eq!(
            find("tv.screen_off").unwrap().check(&json!(null)).unwrap(),
            json!(null)
        );
        assert!(find("tv.restart").unwrap().destructive());
        assert!(!find("tv.screen_off").unwrap().destructive());
    }

    #[test]
    fn ok_moves_to_the_next_value_and_wraps() {
        let light = find("tv.backlight").unwrap();
        assert_eq!(light.next(&json!("85")), Some(json!(90)));
        assert_eq!(light.next(&json!("100")), Some(json!(20)));
        assert_eq!(
            find("tv.screen_shift").unwrap().next(&json!(true)),
            Some(json!(false))
        );
        assert_eq!(find("tv.restart").unwrap().next(&Value::Null), None);
    }

    #[test]
    fn picture_modes_read_by_name_whatever_the_tv_calls_them() {
        for (id, name) in [
            ("filmMaker", "Filmmaker"),
            ("expert1", "Expert (bright room)"),
            ("expert2", "Expert (dark room)"),
            ("game", "Game Optimizer"),
            ("hdrCinema", "HDR Cinema"),
            ("dolbyHdrCinemaBright", "Dolby Vision Cinema Home"),
            ("dolbyHdrGame", "Dolby Vision Game Optimizer"),
            // Unknown ids are spelled out, never shown as code nor guessed at.
            ("hdrCinemaUser", "HDR Cinema user"),
            ("aiPicture", "Ai picture"),
            ("hdr", "hdr"),
        ] {
            assert_eq!(picture_mode_name(id), name, "{id}");
        }
        // Never a choice: no fixed list is offered anywhere.
        let mode = find("tv.picture_mode").unwrap();
        assert!(matches!(mode.kind, Kind::Info));
        assert!(mode.description.is_some());
    }

    #[test]
    fn labels_read_like_the_tv() {
        assert_eq!(
            find("tv.sleep_timer").unwrap().label(&json!("30")),
            "30 min"
        );
        assert_eq!(
            find("tv.picture_mode")
                .unwrap()
                .label(&json!("Expert (dark room)")),
            "Expert (dark room)"
        );
        assert_eq!(
            find("home.ready_limit").unwrap().label(&json!(80)),
            "Up to 80 %"
        );
        assert_eq!(
            find("appearance.text_size").unwrap().label(&json!(90)),
            "90 %"
        );
        assert_eq!(find("tv.quick_start").unwrap().label(&Value::Null), "—");
    }

    #[test]
    fn preferences_are_read_with_defaults_and_set_by_pointer() {
        let accent = find("appearance.accent").unwrap();
        let mut prefs = json!({"hour_24": true});
        assert_eq!(pref_value(&prefs, accent), json!("Citrus"));
        set_pref(&mut prefs, accent, json!("Ruby")).unwrap();
        assert_eq!(prefs["accent"]["id"], "Ruby");
        assert_eq!(prefs["accent"]["kind"], "gradient");
        set_pref(&mut prefs, accent, json!("Teal")).unwrap();
        assert_eq!(prefs["accent"]["kind"], "solid");
        assert_eq!(
            pref_value(&prefs, find("general.hour_24").unwrap()),
            json!(true)
        );
        assert!(set_pref(&mut prefs, find("tv.backlight").unwrap(), json!(1)).is_err());
    }

    #[test]
    fn the_old_1440p_choice_is_1080p() {
        let resolution = find("appearance.ui_resolution").unwrap();
        let Kind::Choice { options } = resolution.kind else {
            panic!("not a list of choices");
        };
        let offered: Vec<Value> = options.iter().map(|o| o.value.to_value()).collect();
        assert_eq!(offered, [json!("auto"), json!("4k"), json!("1080p")]);
        // Read from a file an older build saved, or one without it.
        assert_eq!(
            pref_value(&json!({"ui_resolution": "1440p"}), resolution),
            json!("1080p")
        );
        assert_eq!(pref_value(&json!({}), resolution), json!("1080p"));
        // Sent by a page that still shows the older list.
        assert_eq!(resolution.check(&json!("1440p")), Ok(json!("1080p")));
        let changes = [("appearance.ui_resolution".into(), json!("1440p"))].into();
        assert_eq!(check_changes(&changes).unwrap()[0].1, json!("1080p"));
        // The choices on offer are read and taken as they are, anything else is still refused.
        for value in offered {
            let file = json!({"ui_resolution": value.clone()});
            assert_eq!(pref_value(&file, resolution), value);
            assert_eq!(resolution.check(&value), Ok(value));
        }
        assert!(resolution.check(&json!("720p")).is_err());
        // Only this setting's: elsewhere the text is just text.
        let name = find("general.greeting_name").unwrap();
        assert_eq!(name.check(&json!("1440p")), Ok(json!("1440p")));
        assert_eq!(
            pref_value(&json!({"greeting_name": "1440p"}), name),
            json!("1440p")
        );
    }

    #[test]
    fn change_sets_are_bounded_and_known() {
        let mut changes = std::collections::BTreeMap::new();
        changes.insert("tv.backlight".into(), json!("70"));
        changes.insert("general.hour_24".into(), json!(true));
        let checked = check_changes(&changes).unwrap();
        assert_eq!(checked[0].0.id, "general.hour_24");
        assert_eq!(checked[1].1, json!(70));
        changes.insert("nope.x".into(), json!(1));
        assert!(check_changes(&changes).is_err());
        assert!(check_changes(&Default::default()).is_err());
    }

    #[test]
    fn the_service_menu_waits_for_allow_opening() {
        let open = find("service.in_start").unwrap();
        assert!(open.destructive() && open.root);
        let file = |prefs: Value| move |s: &'static Setting| pref_value(&prefs, s);
        assert_eq!(
            held_back(open, file(json!({}))).as_deref(),
            Some("Open In Start: turn on Allow opening first")
        );
        let locked = find("service.locked").unwrap();
        assert!(held_back(locked, file(json!({"service_menu": false}))).is_some());
        assert_eq!(held_back(open, file(json!({"service_menu": true}))), None);
        // Allowing it waits for nothing.
        let allowed = find("service.allowed").unwrap();
        assert_eq!(held_back(allowed, file(json!({}))), None);
        for s in on_page(Page::ServiceMenu) {
            assert!(
                s.id == "service.allowed" || needs(s.id).is_some(),
                "{}",
                s.id
            );
        }
    }

    #[test]
    fn screen_time_limits_bring_watch_time_with_them() {
        let mut changes = std::collections::BTreeMap::new();
        changes.insert("screen_time.on".into(), json!(true));
        let checked = check_changes(&changes).unwrap();
        let ids: Vec<&str> = checked.iter().map(|(s, _)| s.id).collect();
        assert_eq!(ids, ["screen_time.on", "home.watch_time"]);
        // Asked for together, the person's own choice stands.
        changes.insert("home.watch_time".into(), json!(false));
        let checked = check_changes(&changes).unwrap();
        assert_eq!(checked[1].0.id, "home.watch_time");
        assert_eq!(checked[1].1, json!(false));
        changes.clear();
        changes.insert("screen_time.on".into(), json!(false));
        assert_eq!(check_changes(&changes).unwrap().len(), 1);
        // An app limit takes an input or an installed app, never Splendid's own words.
        let app = find("screen_time.app_1").unwrap();
        assert_eq!(
            app.check(&json!("com.webos.app.hdmi2")).unwrap(),
            json!("com.webos.app.hdmi2")
        );
        assert_eq!(app.check(&json!("NOTHING")).unwrap(), json!("nothing"));
        assert!(app.check(&json!("splendid")).is_err());
        assert_eq!(
            on_page(Page::ScreenTime)
                .filter(|s| matches!(s.kind, Kind::App { .. }))
                .count(),
            APP_LIMIT_SLOTS
        );
    }

    #[test]
    fn the_schema_serialises_for_the_page() {
        let schema = schema();
        assert_eq!(schema["schema"], SCHEMA);
        let first = schema["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "general.language")
            .unwrap();
        assert_eq!(first["type"], "choice");
        assert_eq!(first["store"]["kind"], "pref");
        assert_eq!(first["options"][0]["value"], "en");
        let light = schema["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "tv.backlight")
            .unwrap();
        assert_eq!(light["type"], "number");
        assert_eq!(light["store"]["category"], "picture");
    }

    #[test]
    fn a_button_opens_a_choice_or_an_installed_app() {
        let netflix = find("remote.netflix").unwrap();
        assert_eq!(
            netflix.check(&json!("splendid")).unwrap(),
            json!("splendid")
        );
        assert_eq!(netflix.check(&json!("LG")).unwrap(), json!("lg"));
        assert_eq!(
            netflix.check(&json!(" org.jellyfin.webos ")).unwrap(),
            json!("org.jellyfin.webos")
        );
        for bad in [
            json!("rm -rf /"),
            json!("../x"),
            json!(""),
            json!(3),
            json!("a..b"),
        ] {
            assert!(netflix.check(&bad).is_err(), "{bad}");
        }
        assert_eq!(netflix.next(&json!("lg")), None, "chosen from a list");
        assert_eq!(netflix.label(&json!("nothing")), "Nothing");
        assert_eq!(
            netflix.label(&json!("org.jellyfin.webos")),
            "org.jellyfin.webos"
        );
        // LG has no "nothing" for the ? button.
        assert!(
            find("remote.help")
                .unwrap()
                .check(&json!("nothing"))
                .is_err()
        );
        let schema = schema();
        let row = schema["settings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == "remote.guide")
            .unwrap();
        assert_eq!(row["type"], "app");
        assert_eq!(row["options"][0]["value"], "lg");
        assert!(on_page(Page::RemoteButtons).all(|s| s.root));
    }
}
