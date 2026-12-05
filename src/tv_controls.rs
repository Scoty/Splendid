//! Settings › System › TV controls: the TV's own settings and power actions, in Splendid's
//! style, so LG's menus are rarely needed. Ported from GlassHouse's feature catalogue (MIT,
//! Rory Gallagher): only ordinary user settings are changed, the same ones LG's menus change,
//! so nothing here needs undoing when Splendid is removed.
//!
//! Luna calls run as root through the Homebrew Channel when it has root, else as the app.
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    PictureMode,
    Backlight,
    EnergySaving,
    SoundOutput,
    SleepTimer,
    ScreenOff,
    ScreenSaver,
    ScreenShift,
    LogoLuminance,
    PanelHours,
    Promotions,
    QuickStart,
    BlockUpdates,
    Restart,
    PowerOff,
}

impl Row {
    pub const ALL: [Row; 15] = [
        Row::PictureMode,
        Row::Backlight,
        Row::EnergySaving,
        Row::SoundOutput,
        Row::SleepTimer,
        Row::ScreenOff,
        Row::ScreenSaver,
        Row::ScreenShift,
        Row::LogoLuminance,
        Row::PanelHours,
        Row::Promotions,
        Row::QuickStart,
        Row::BlockUpdates,
        Row::Restart,
        Row::PowerOff,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Row::PictureMode => "Picture mode",
            Row::Backlight => "OLED light",
            Row::EnergySaving => "Energy saving",
            Row::SoundOutput => "Sound output",
            Row::SleepTimer => "Sleep timer",
            Row::ScreenOff => "Turn screen off",
            Row::ScreenSaver => "Start screen saver",
            Row::ScreenShift => "Screen shift",
            Row::LogoLuminance => "Logo luminance",
            Row::PanelHours => "Panel hours",
            Row::Promotions => "LG ads and promotions",
            Row::QuickStart => "Quick Start+",
            Row::BlockUpdates => "Block TV updates",
            Row::Restart => "Restart TV",
            Row::PowerOff => "Turn TV off",
        }
    }

    pub fn description(self) -> Option<&'static str> {
        Some(match self {
            Row::ScreenOff => "Picture off, sound keeps playing · any key turns it on",
            Row::ScreenShift => "Moves the picture slightly to protect the OLED panel",
            Row::LogoLuminance => "Dims static logos to protect the OLED panel",
            Row::PanelHours => "Power-on time of the panel",
            Row::Promotions => "Home promotions, screen saver ads and recommendations",
            Row::QuickStart => "Faster power-on; Splendid's Home stays ready",
            Row::BlockUpdates => "Keeps root (and Splendid) working · Homebrew Channel",
            Row::Restart => "Press OK twice",
            Row::PowerOff => "Press OK twice",
            _ => return None,
        })
    }

    /// Group heading shown above this row, if it starts a group.
    pub fn heading(self) -> Option<&'static str> {
        match self {
            Row::PictureMode => Some("PICTURE AND SOUND"),
            Row::SleepTimer => Some("POWER"),
            Row::ScreenShift => Some("OLED CARE"),
            Row::Promotions => Some("SYSTEM"),
            _ => None,
        }
    }

    pub fn destructive(self) -> bool {
        matches!(self, Row::Restart | Row::PowerOff)
    }
}

pub const PICTURE_MODES: [(&str, &str); 7] = [
    ("standard", "Standard"),
    ("vivid", "Vivid"),
    ("eco", "Eco"),
    ("cinema", "Cinema"),
    ("filmMaker", "Filmmaker"),
    ("game", "Game"),
    ("sports", "Sports"),
];
pub const ENERGY: [(&str, &str); 5] = [
    ("auto", "Auto"),
    ("off", "Off"),
    ("min", "Minimum"),
    ("med", "Medium"),
    ("max", "Maximum"),
];
pub const SOUND_OUTPUTS: [(&str, &str); 5] = [
    ("tv_speaker", "TV speaker"),
    ("external_arc", "HDMI ARC"),
    ("external_optical", "Optical"),
    ("bt_soundbar", "Bluetooth"),
    ("headphone", "Headphones"),
];
pub const SLEEP: [u32; 6] = [0, 10, 30, 60, 90, 120];
pub const BACKLIGHT_STEPS: [u32; 6] = [20, 40, 60, 80, 90, 100];
pub const LOGO: [(&str, &str); 3] = [("off", "Off"), ("low", "Low"), ("high", "High")];

/// What the TV reported. `None`: not read yet or not supported on this TV.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TvState {
    pub picture_mode: Option<String>,
    pub backlight: Option<u32>,
    pub energy_saving: Option<String>,
    pub sound_output: Option<String>,
    pub sleep_timer: Option<u32>,
    pub screen_shift: Option<bool>,
    pub logo_luminance: Option<String>,
    pub panel_hours: Option<f32>,
    pub promotions_off: Option<bool>,
    pub quick_start: Option<bool>,
    pub block_updates: Option<bool>,
    pub root: bool,
}

fn label(options: &[(&str, &'static str)], value: Option<&str>) -> String {
    match value {
        Some(v) => options
            .iter()
            .find(|(id, _)| id.eq_ignore_ascii_case(v))
            .map_or_else(|| v.to_owned(), |(_, l)| (*l).to_owned()),
        None => "—".into(),
    }
}

fn on_off(value: Option<bool>) -> String {
    match value {
        Some(true) => "On".into(),
        Some(false) => "Off".into(),
        None => "—".into(),
    }
}

impl TvState {
    pub fn value(&self, row: Row) -> Option<String> {
        Some(match row {
            Row::PictureMode => label(&PICTURE_MODES, self.picture_mode.as_deref()),
            Row::Backlight => self.backlight.map_or("—".into(), |v| v.to_string()),
            Row::EnergySaving => label(&ENERGY, self.energy_saving.as_deref()),
            Row::SoundOutput => label(&SOUND_OUTPUTS, self.sound_output.as_deref()),
            Row::SleepTimer => match self.sleep_timer {
                Some(0) => "Off".into(),
                Some(m) => format!("{m} min"),
                None => "—".into(),
            },
            Row::ScreenShift => on_off(self.screen_shift),
            Row::LogoLuminance => label(&LOGO, self.logo_luminance.as_deref()),
            Row::PanelHours => self
                .panel_hours
                .map_or("Needs root".into(), |h| format!("{:.0} h", h)),
            Row::Promotions => match self.promotions_off {
                Some(true) => "Off".into(),
                Some(false) => "On".into(),
                None => "—".into(),
            },
            Row::QuickStart => on_off(self.quick_start),
            Row::BlockUpdates => match self.block_updates {
                Some(b) => on_off(Some(b)),
                None => "Needs root".into(),
            },
            Row::ScreenOff | Row::ScreenSaver | Row::Restart | Row::PowerOff => return None,
        })
    }

    /// The change OK on a row makes: the next value of a choice, or the action.
    pub fn next_change(&self, row: Row) -> Option<Change> {
        fn next<'a>(options: &[(&'a str, &str)], current: Option<&str>) -> &'a str {
            let i = current
                .and_then(|c| {
                    options
                        .iter()
                        .position(|(id, _)| id.eq_ignore_ascii_case(c))
                })
                .map_or(0, |i| (i + 1) % options.len());
            options[i].0
        }
        Some(match row {
            Row::PictureMode => Change::Setting {
                category: "picture",
                key: "pictureMode",
                value: json!(next(&PICTURE_MODES, self.picture_mode.as_deref())),
            },
            Row::Backlight => {
                let current = self.backlight.unwrap_or(100);
                let i = BACKLIGHT_STEPS
                    .iter()
                    .position(|v| *v > current)
                    .unwrap_or(0);
                Change::Setting {
                    category: "picture",
                    key: "backlight",
                    value: json!(BACKLIGHT_STEPS[i].to_string()),
                }
            }
            Row::EnergySaving => Change::Setting {
                category: "picture",
                key: "energySaving",
                value: json!(next(&ENERGY, self.energy_saving.as_deref())),
            },
            Row::SoundOutput => Change::Setting {
                category: "sound",
                key: "soundOutput",
                value: json!(next(&SOUND_OUTPUTS, self.sound_output.as_deref())),
            },
            Row::SleepTimer => {
                let current = self.sleep_timer.unwrap_or(0);
                let i = SLEEP.iter().position(|v| *v > current).unwrap_or(0);
                Change::Setting {
                    category: "time",
                    key: "sleepTimer",
                    value: json!(SLEEP[i].to_string()),
                }
            }
            Row::ScreenShift => Change::Setting {
                category: "picture",
                key: "screenShift",
                value: json!(if self.screen_shift == Some(true) {
                    "off"
                } else {
                    "on"
                }),
            },
            Row::LogoLuminance => Change::Setting {
                category: "picture",
                key: "logoLuminanceAdjust",
                value: json!(next(&LOGO, self.logo_luminance.as_deref())),
            },
            Row::Promotions => Change::Promotions(self.promotions_off != Some(true)),
            Row::QuickStart => Change::Setting {
                category: "option",
                key: "quickStartMode",
                value: json!(if self.quick_start == Some(true) {
                    "off"
                } else {
                    "on"
                }),
            },
            Row::BlockUpdates => Change::BlockUpdates(self.block_updates != Some(true)),
            Row::ScreenOff => Change::ScreenOff,
            Row::ScreenSaver => Change::ScreenSaver,
            Row::Restart => Change::Restart,
            Row::PowerOff => Change::PowerOff,
            Row::PanelHours => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Setting {
        category: &'static str,
        key: &'static str,
        value: Value,
    },
    /// true: switch LG's promotions off.
    Promotions(bool),
    BlockUpdates(bool),
    ScreenOff,
    ScreenSaver,
    Restart,
    PowerOff,
}

/// The settings LG uses for on-screen promotions (GlassHouse D.7; harmless switches).
const PROMOTION_KEYS: [(&str, &str); 3] = [
    ("general", "homePromotion"),
    ("general", "screenSaverAd"),
    ("other", "contentRecommendation"),
];

/// Runs one luna call; `root` uses Homebrew Channel's elevated exec.
pub trait Luna {
    fn call(&self, uri: &str, payload: Value) -> Result<Value, String>;
    fn root_shell(&self, command: &str) -> Result<String, String>;
}

pub(crate) fn settings_get(luna: &impl Luna, category: &str, keys: &[&str]) -> Option<Value> {
    for service in ["com.webos.settingsservice", "com.webos.service.settings"] {
        if let Ok(reply) = luna.call(
            &format!("luna://{service}/getSystemSettings"),
            json!({"category": category, "keys": keys}),
        ) && reply["returnValue"] == true
        {
            return Some(reply["settings"].clone());
        }
    }
    None
}

fn settings_set(luna: &impl Luna, category: &str, settings: Value) -> Result<(), String> {
    let mut last = String::from("The TV did not answer");
    for service in ["com.webos.settingsservice", "com.webos.service.settings"] {
        match luna.call(
            &format!("luna://{service}/setSystemSettings"),
            json!({"category": category, "settings": settings}),
        ) {
            Ok(reply) if reply["returnValue"] == true => return Ok(()),
            Ok(reply) => {
                last = reply["errorText"]
                    .as_str()
                    .unwrap_or("The TV refused the change")
                    .to_owned()
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn text_of(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::to_owned)
        .or_else(|| v.as_i64().map(|n| n.to_string()))
}

pub fn read(luna: &impl Luna) -> TvState {
    let mut tv = TvState::default();
    if let Some(p) = settings_get(
        luna,
        "picture",
        &[
            "pictureMode",
            "backlight",
            "energySaving",
            "screenShift",
            "logoLuminanceAdjust",
        ],
    ) {
        tv.picture_mode = text_of(&p["pictureMode"]);
        tv.backlight = text_of(&p["backlight"]).and_then(|s| s.parse().ok());
        tv.energy_saving = text_of(&p["energySaving"]);
        tv.screen_shift = text_of(&p["screenShift"]).map(|s| s == "on");
        tv.logo_luminance = text_of(&p["logoLuminanceAdjust"]);
    }
    tv.sound_output =
        settings_get(luna, "sound", &["soundOutput"]).and_then(|s| text_of(&s["soundOutput"]));
    tv.sleep_timer = settings_get(luna, "time", &["sleepTimer"])
        .and_then(|s| text_of(&s["sleepTimer"]))
        .and_then(|s| s.parse().ok());
    tv.quick_start = settings_get(luna, "option", &["quickStartMode"])
        .and_then(|s| text_of(&s["quickStartMode"]))
        .map(|s| s == "on");
    let promotions: Vec<Option<String>> = PROMOTION_KEYS
        .iter()
        .map(|(category, key)| settings_get(luna, category, &[key]).and_then(|s| text_of(&s[*key])))
        .collect();
    if promotions.iter().any(Option::is_some) {
        tv.promotions_off = Some(promotions.iter().flatten().all(|v| v == "off"));
    }
    if let Ok(out) = luna.root_shell(
        "[ \"$(id -u)\" = 0 ] || exit 1; echo root; [ -e /var/luna/preferences/webosbrew_block_updates ] && echo block; \
         /usr/bin/luna-send -n 1 -w 3000 luna://com.webos.service.panelcontroller/getPanelUsageTime '{\"subscribe\":false}' 2>/dev/null; echo; \
         /usr/bin/luna-send -n 1 -w 3000 luna://com.webos.service.tv.systemproperty/getSystemProperties '{\"keys\":[\"panelUsageTime\"]}' 2>/dev/null",
    ) && out.lines().any(|l| l.trim() == "root")
    {
        tv.root = true;
        tv.block_updates = Some(out.lines().any(|l| l.trim() == "block"));
        tv.panel_hours = out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
            .find_map(|v| splendid_protocol::telemetry::panel_hours(&v));
    }
    tv
}

pub fn apply(luna: &impl Luna, change: &Change) -> Result<(), String> {
    let power = |method: &str, payload: Value| {
        luna.call(
            &format!("luna://com.webos.service.tvpower/power/{method}"),
            payload,
        )
        .and_then(|r| {
            if r["returnValue"] == true {
                Ok(())
            } else {
                Err(r["errorText"]
                    .as_str()
                    .unwrap_or("The TV refused")
                    .to_owned())
            }
        })
    };
    match change {
        Change::Setting {
            category,
            key,
            value,
        } => settings_set(luna, category, json!({ *key: value })),
        Change::Promotions(off) => {
            let value = if *off { "off" } else { "on" };
            let mut errors = vec![];
            for (category, key) in PROMOTION_KEYS {
                if let Err(e) = settings_set(luna, category, json!({ key: value })) {
                    errors.push(e);
                }
            }
            if errors.len() == PROMOTION_KEYS.len() {
                Err(errors.remove(0))
            } else {
                Ok(())
            }
        }
        Change::BlockUpdates(on) => luna
            .root_shell(if *on {
                "[ \"$(id -u)\" = 0 ] && touch /var/luna/preferences/webosbrew_block_updates"
            } else {
                "[ \"$(id -u)\" = 0 ] && rm -f /var/luna/preferences/webosbrew_block_updates"
            })
            .map(|_| ()),
        Change::ScreenOff => power("turnOffScreen", json!({})),
        Change::ScreenSaver => power("turnOnScreenSaver", json!({})),
        Change::PowerOff => power("powerOff", json!({"reason": "remoteKey"})),
        // tvpower's reboot does not reboot on every set (GlassHouse): use the shell.
        Change::Restart => luna
            .root_shell("[ \"$(id -u)\" = 0 ] && sync && /sbin/reboot")
            .map(|_| ()),
    }
}

/// Desktop preview values (no TV).
pub fn demo() -> TvState {
    TvState {
        picture_mode: Some("filmMaker".into()),
        backlight: Some(80),
        energy_saving: Some("off".into()),
        sound_output: Some("external_arc".into()),
        sleep_timer: Some(0),
        screen_shift: Some(true),
        logo_luminance: Some("low".into()),
        panel_hours: Some(4769.),
        promotions_off: Some(true),
        quick_start: Some(true),
        block_updates: Some(true),
        root: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        calls: RefCell<Vec<(String, Value)>>,
        shell: RefCell<Vec<String>>,
    }
    impl Luna for Fake {
        fn call(&self, uri: &str, payload: Value) -> Result<Value, String> {
            self.calls.borrow_mut().push((uri.into(), payload.clone()));
            if uri.ends_with("getSystemSettings") {
                let settings = match payload["category"].as_str().unwrap() {
                    "picture" => {
                        json!({"pictureMode":"cinema","backlight":"85","energySaving":"off","screenShift":"on","logoLuminanceAdjust":"low"})
                    }
                    "sound" => json!({"soundOutput":"tv_speaker"}),
                    "time" => json!({"sleepTimer":"30"}),
                    "option" => json!({"quickStartMode":"on"}),
                    "general" => json!({"homePromotion":"off","screenSaverAd":"off"}),
                    _ => json!({"contentRecommendation":"on"}),
                };
                return Ok(json!({"returnValue": true, "settings": settings}));
            }
            Ok(json!({"returnValue": true}))
        }
        fn root_shell(&self, command: &str) -> Result<String, String> {
            self.shell.borrow_mut().push(command.into());
            Ok("root\nblock\n{\"returnValue\":true,\"panelUsageTime\":28614}\n".into())
        }
    }

    #[test]
    fn reads_values_and_labels_them() {
        let tv = read(&Fake::default());
        assert_eq!(tv.value(Row::PictureMode).unwrap(), "Cinema");
        assert_eq!(tv.value(Row::Backlight).unwrap(), "85");
        assert_eq!(tv.value(Row::SleepTimer).unwrap(), "30 min");
        assert_eq!(tv.value(Row::PanelHours).unwrap(), "4769 h");
        // One promotion switch still on: shown as on.
        assert_eq!(tv.value(Row::Promotions).unwrap(), "On");
        assert_eq!(tv.value(Row::BlockUpdates).unwrap(), "On");
        assert!(tv.root);
    }

    #[test]
    fn ok_cycles_choices_and_wraps() {
        let mut tv = TvState {
            picture_mode: Some("sports".into()),
            ..Default::default()
        };
        assert_eq!(
            tv.next_change(Row::PictureMode),
            Some(Change::Setting {
                category: "picture",
                key: "pictureMode",
                value: json!("standard")
            })
        );
        tv.backlight = Some(85);
        assert_eq!(
            tv.next_change(Row::Backlight),
            Some(Change::Setting {
                category: "picture",
                key: "backlight",
                value: json!("90")
            })
        );
        tv.backlight = Some(100);
        assert_eq!(
            tv.next_change(Row::Backlight),
            Some(Change::Setting {
                category: "picture",
                key: "backlight",
                value: json!("20")
            })
        );
        assert_eq!(tv.next_change(Row::PanelHours), None);
        assert!(Row::Restart.destructive() && !Row::ScreenOff.destructive());
    }

    #[test]
    fn promotions_switch_every_key_and_power_uses_tvpower() {
        let fake = Fake::default();
        apply(&fake, &Change::Promotions(true)).unwrap();
        let sets: Vec<_> = fake
            .calls
            .borrow()
            .iter()
            .filter(|(u, _)| u.ends_with("setSystemSettings"))
            .map(|(_, p)| p.clone())
            .collect();
        assert_eq!(sets.len(), 3);
        assert!(sets.iter().all(|p| {
            p["settings"]
                .as_object()
                .unwrap()
                .values()
                .all(|v| v == "off")
        }));
        apply(&fake, &Change::ScreenOff).unwrap();
        assert!(
            fake.calls
                .borrow()
                .last()
                .unwrap()
                .0
                .ends_with("tvpower/power/turnOffScreen")
        );
        apply(&fake, &Change::Restart).unwrap();
        assert!(fake.shell.borrow().last().unwrap().contains("/sbin/reboot"));
    }
}
