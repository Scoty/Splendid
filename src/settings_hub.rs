//! The menus of the Settings sections that are a list of pages and switches (General, System):
//! which rows a section has, in order, and what each one says. A row is a `Target::Setting`
//! id, and keeps that id wherever it is shown.
use crate::addons::Addon;
use crate::state::{
    AMBIENT_ROW, GAME_ROW, PRIVACY_ROW, REMOTE_BUTTONS_ROW, RUN_SETUP_ROW, SCREEN_TIME_ROW,
    SYSTEM_SECTION, State, TV_STATUS_ROW,
};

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
    matches!(section, 0 | SYSTEM_SECTION)
}

/// A section's rows, in order. Empty for a section that is not a menu.
pub fn ids(state: &State, section: usize) -> Vec<usize> {
    match section {
        0 => vec![0, 1, 2, 4, 6, RUN_SETUP_ROW],
        SYSTEM_SECTION => {
            let mut ids = vec![
                11,
                12,
                13,
                TV_STATUS_ROW,
                REMOTE_BUTTONS_ROW,
                PRIVACY_ROW,
                GAME_ROW,
                AMBIENT_ROW,
                SCREEN_TIME_ROW,
                14,
                15,
                3,
                7,
                8,
                5,
            ];
            // Shown only when the Homebrew Channel has root.
            if state.root.is_some() {
                ids.extend([9, 10]);
            }
            ids
        }
        _ => vec![],
    }
}

/// Where a row is in its section's menu.
pub fn position(state: &State, id: usize) -> Option<usize> {
    ids(state, state.section).iter().position(|&row| row == id)
}

/// The open section's rows as shown.
pub fn rows(state: &State) -> Vec<Row> {
    ids(state, state.section)
        .into_iter()
        .map(|id| row(state, id))
        .collect()
}

/// OK on the row opens a page.
pub fn opens(state: &State, id: usize) -> bool {
    row(state, id).opens
}

fn row(state: &State, id: usize) -> Row {
    let language = state.preferences.language;
    let on_off = |on: bool| {
        language
            .t(if on { "stateOn" } else { "stateOff" })
            .to_owned()
    };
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
        2 => plain(
            language.t("reducedMotion"),
            Some(on_off(state.preferences.reduced_motion)),
            "Fades in place of slides and zooms",
        ),
        3 => plain(
            language.t(if state.loading {
                "refreshNotice"
            } else {
                "refreshApps"
            }),
            None,
            "Reads the TV's apps and inputs again",
        ),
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
        7 => plain("Original LG Home", None, "Opens LG's own Home"),
        8 => plain(
            "Video library · full screen",
            None,
            "Plays the wallpaper videos full screen",
        ),
        9 => Row {
            heading: Some("ROOT FEATURES"),
            desc: Some("Instead of the last input or LG Home"),
            ..plain(
                "Open Splendid at power on",
                state.root.map(|root| on_off(root.wake)),
                "What the TV shows when it turns on",
            )
        },
        10 => Row {
            desc: Some("Keep Off · LG: General › System › Additional Settings › Home Settings"),
            ..plain(
                "LG Home Auto Launch",
                state.root.map(|root| match root.home_auto_launch {
                    Some(on) => on_off(on),
                    None => "?".to_owned(),
                }),
                "LG's own switch for its Home at power on",
            )
        },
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
        13 => page("TV controls", None, "Picture, sound, power and OLED care"),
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
