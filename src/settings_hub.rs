//! How Settings is laid out: the sections it opens on, and the menus of the sections that are a
//! list of pages and switches (Home screen, Media, TV, System): which rows a section has, in
//! order, and what each one says. A row is a `Target::Setting` id, and keeps that id wherever it is
//! shown.
use crate::addons::Addon;
use crate::state::{
    AMBIENT_ROW, APPEARANCE_SECTION, APPS_ROW, GAME_ROW, HOME_SCREEN_SECTION, INPUTS_SECTION,
    MEDIA_SECTION, PICTURE_ROW, POWER_ROW, PRIVACY_ROW, REMOTE_BATTERY_ROW, REMOTE_BUTTONS_ROW,
    RUN_SETUP_ROW, SCREEN_CARE_ROW, SCREEN_TIME_ROW, SERVICE_MENU_ROW, SMARTHOME_SECTION,
    STACKS_ROW, STACKS_SECTION, SYSTEM_SECTION, State, TV_SECTION, TV_STATUS_ROW, WEATHER_SECTION,
    WIDGETS_ROW,
};

/// A section's name and what is inside it, as Settings' first list and its preview say them.
pub fn title(section: usize) -> (&'static str, &'static str) {
    match section {
        HOME_SCREEN_SECTION => ("Home screen", "Clock, greeting, widgets and app names"),
        1 => ("Wallpaper", "Photo or video behind Home"),
        WEATHER_SECTION => ("Widgets", "Weather, crypto, HDMI and Smart Home on Home"),
        INPUTS_SECTION => ("Inputs", "Connected HDMI devices"),
        SMARTHOME_SECTION => ("Smart Home", "Home Assistant devices"),
        APPEARANCE_SECTION => ("Appearance", "Accent, fonts, motion and screensaver"),
        STACKS_SECTION => ("Stacks", "Rows of films, shows and music on Home"),
        MEDIA_SECTION => ("Media", "Rows on Home, continue watching and playback"),
        TV_SECTION => ("TV", "Picture, sound, power, game and privacy"),
        _ => ("System", "Language, add-ons and Splendid as Home"),
    }
}

/// The menu row a section opens from, as (section, row), when it is not in Settings' first
/// list: Back from it returns there.
pub fn parent(section: usize) -> Option<(usize, usize)> {
    match section {
        WEATHER_SECTION => Some((HOME_SCREEN_SECTION, WIDGETS_ROW)),
        STACKS_SECTION => Some((MEDIA_SECTION, STACKS_ROW)),
        _ => None,
    }
}

/// The row of Settings' first list a section is under: itself, or the section its menu row
/// is in.
pub fn top(section: usize) -> usize {
    parent(section).map_or(section, |(section, _)| section)
}

/// One row of a section's menu.
pub struct Row {
    /// Its `Target::Setting` id.
    pub id: usize,
    /// A group heading above it.
    pub heading: Option<&'static str>,
    pub name: String,
    pub value: Option<String>,
    /// A line under the name, on a taller row.
    pub desc: Option<&'static str>,
    /// What is inside or what it does, shown beside the list while the row has focus.
    pub hint: &'static str,
    /// OK opens a page: the row ends in a chevron, and Right opens it too.
    pub opens: bool,
}

/// The sections drawn as such a menu.
pub fn is_hub(section: usize) -> bool {
    matches!(
        section,
        HOME_SCREEN_SECTION | MEDIA_SECTION | TV_SECTION | SYSTEM_SECTION
    )
}

/// A section's rows, in order. Empty for a section that is not a menu.
pub fn ids(section: usize) -> Vec<usize> {
    match section {
        // What Home shows, top to bottom.
        HOME_SCREEN_SECTION => vec![1, 6, WIDGETS_ROW, 0, REMOTE_BATTERY_ROW],
        // What you watch: the rows on Home, picking up where you stopped, how it plays.
        MEDIA_SECTION => vec![STACKS_ROW, 15, 14],
        // The TV's own settings first, then what Splendid adds for the TV; set-once care last.
        TV_SECTION => vec![
            PICTURE_ROW,
            POWER_ROW,
            GAME_ROW,
            REMOTE_BUTTONS_ROW,
            AMBIENT_ROW,
            SCREEN_TIME_ROW,
            PRIVACY_ROW,
            SCREEN_CARE_ROW,
        ],
        // Splendid itself; what is rarely needed is last, under ADVANCED.
        SYSTEM_SECTION => vec![
            4,
            11,
            12,
            APPS_ROW,
            TV_STATUS_ROW,
            3,
            SERVICE_MENU_ROW,
            RUN_SETUP_ROW,
            5,
        ],
        _ => vec![],
    }
}

/// Where a row is in its section's menu.
pub fn position(state: &State, id: usize) -> Option<usize> {
    ids(state.section).iter().position(|&row| row == id)
}

/// The open section's rows as shown.
pub fn rows(state: &State) -> Vec<Row> {
    ids(state.section)
        .into_iter()
        .map(|id| row(state, id))
        .collect()
}

/// OK on the row opens a page.
pub fn opens(state: &State, id: usize) -> bool {
    row(state, id).opens
}

/// What a menu row says, wherever it is shown.
pub fn row(state: &State, id: usize) -> Row {
    let language = state.preferences.language;
    let page = |name: &str, value: Option<String>, hint: &'static str| Row {
        id,
        heading: None,
        name: name.to_owned(),
        value,
        desc: None,
        hint,
        opens: true,
    };
    let plain = |name: &str, value: Option<String>, hint: &'static str| Row {
        opens: false,
        ..page(name, value, hint)
    };
    match id {
        0 => page(
            language.t("appNames"),
            None,
            "Under the icons on Home and in Apps",
        ),
        1 => page(
            language.t("clock"),
            None,
            "12 or 24 hours, with or without seconds",
        ),
        3 => Row {
            heading: Some("ADVANCED"),
            ..plain(
                language.t(if state.loading {
                    "refreshNotice"
                } else {
                    "refreshApps"
                }),
                None,
                "Reads the TV's apps and inputs again",
            )
        },
        4 => page(
            language.t("language"),
            Some(language.name().to_owned()),
            "The language Splendid speaks",
        ),
        5 => plain(language.t("quitApp"), None, "Closes Splendid"),
        6 => page(
            language.t("greeting"),
            Some(if state.preferences.greeting_name.trim().is_empty() {
                language.t("stateOff").to_owned()
            } else {
                state.preferences.greeting_name.clone()
            }),
            "The line under the clock, and your name",
        ),
        11 => page(
            "Add-ons",
            Some(crate::addons::summary(&state.preferences.addons)),
            "Features you can switch off entirely",
        ),
        12 => page(
            "Splendid as Home",
            Some(
                match &state.safety {
                    Some(status) => status.summary(),
                    None => "Needs root",
                }
                .to_owned(),
            ),
            "The Home button opens Splendid, with a safety net",
        ),
        PICTURE_ROW => page(
            "Picture and sound",
            None,
            "OLED light, energy saving and where the sound plays",
        ),
        POWER_ROW => page(
            "Power",
            None,
            "Sleep timer, idle power-off, screen off and restart",
        ),
        SCREEN_CARE_ROW => page(
            "Screen care",
            None,
            "Screen shift, logo dimming and the panel's hours",
        ),
        APPS_ROW => page(
            "Apps",
            None,
            "Apps in memory, and the ones kept ready to open at once",
        ),
        SERVICE_MENU_ROW => page(
            "Service menu",
            Some(crate::service_menu::row_value(state).to_owned()),
            "LG's In Start and EZ Adjust, behind two confirmations",
        ),
        14 => page(
            "Playback",
            Some(crate::playback::summary(&state.preferences.playback)),
            "Player, skipping intros and credits, ratings",
        ),
        15 => page(
            "Continue watching",
            Some(
                if !state.addon_on(Addon::ContinueWatching) {
                    "Off"
                } else if state.preferences.youtube.linked() {
                    "On · YouTube signed in"
                } else {
                    "On"
                }
                .to_owned(),
            ),
            "Pick up on Home where you stopped",
        ),
        RUN_SETUP_ROW => page(
            language.t("runSetup"),
            None,
            "The first-run setup, step by step",
        ),
        WIDGETS_ROW => page(
            "Widgets",
            Some(widgets_on_home(state)),
            title(WEATHER_SECTION).1,
        ),
        STACKS_ROW => page(
            "Stacks",
            Some(match state.preferences.stacks.len() {
                0 => "Off".to_owned(),
                1 => "1 row".to_owned(),
                n => format!("{n} rows"),
            }),
            title(STACKS_SECTION).1,
        ),
        REMOTE_BATTERY_ROW => plain(
            "Remote battery",
            splendid_protocol::settings::find("home.remote_battery")
                .map(|setting| crate::shared_settings::label(state, setting)),
            "Shown after the date on Home",
        ),
        TV_STATUS_ROW => page(
            "TV status",
            Some(crate::tv_status::summary(
                state.addon_on(Addon::Telemetry),
                state.telemetry.as_ref(),
            )),
            "Processor, memory, temperature, storage, network",
        ),
        REMOTE_BUTTONS_ROW => page(
            "Remote buttons",
            Some(crate::remote_buttons::row_value(state)),
            "What the app buttons, Guide and ? open",
        ),
        PRIVACY_ROW => page(
            "Privacy",
            Some(crate::privacy::row_value(state)),
            "What LG collects, the ad blocker, unwanted apps",
        ),
        GAME_ROW => page(
            "Game",
            Some(crate::game::row_value(state)),
            "Frame rate and VRR, LG's Game Optimizer",
        ),
        AMBIENT_ROW => page(
            "Ambient light",
            Some(crate::ambient::row_value(state)),
            "Lights that follow the picture",
        ),
        SCREEN_TIME_ROW => page(
            "Screen time",
            Some(crate::screen_time::row_value(state)),
            "A daily limit, a bedtime and limits for apps",
        ),
        _ => plain("", None, ""),
    }
}

/// How many widgets Home shows, as the Widgets row says it.
fn widgets_on_home(state: &State) -> String {
    let widgets = &state.preferences.widgets;
    let shown = widgets
        .blocks
        .iter()
        .map(|b| b.kind)
        .chain(widgets.text.iter().copied())
        .filter(|k| crate::view::widget_available(state, *k))
        .count();
    match shown {
        0 => "Off".to_owned(),
        n => format!("{n} on Home"),
    }
}
