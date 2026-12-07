//! Built-in add-ons: features Splendid can switch off entirely so a TV only pays for what its
//! owner uses. A disabled add-on starts no worker, polls nothing, opens no connection and draws
//! nothing; its settings stay saved for when it is switched back on.
//!
//! The safety net's "safe start" (after repeated crashes) treats every add-on as off for that run
//! without changing the saved choices.
//!
//! External add-ons (separate apps that contribute to Home, such as the planned Moonlight add-on)
//! are described in docs/ADDONS.md.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Addon {
    Weather,
    SmartHome,
    Jellyfin,
    Plex,
    VideoWallpaper,
    Crypto,
    Hdmi,
    Telemetry,
    ContinueWatching,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Home,
    Media,
    Widgets,
}

impl Group {
    pub fn heading(self) -> &'static str {
        match self {
            Group::Home => "HOME SCREEN",
            Group::Media => "MEDIA",
            Group::Widgets => "WIDGETS",
        }
    }
}

pub struct Info {
    pub id: &'static str,
    pub name: &'static str,
    /// What it does, one line.
    pub summary: &'static str,
    /// What it costs while on, one line (network, decoder, CPU).
    pub cost: &'static str,
    pub group: Group,
    pub default_on: bool,
}

impl Addon {
    /// Settings order.
    pub const ALL: [Addon; 9] = [
        Addon::VideoWallpaper,
        Addon::SmartHome,
        Addon::ContinueWatching,
        Addon::Jellyfin,
        Addon::Plex,
        Addon::Weather,
        Addon::Telemetry,
        Addon::Crypto,
        Addon::Hdmi,
    ];

    pub fn info(self) -> Info {
        match self {
            Addon::Weather => Info {
                id: "weather",
                name: "Weather",
                summary: "Forecast widget and headline",
                cost: "Network · every 15 min",
                group: Group::Widgets,
                default_on: true,
            },
            Addon::SmartHome => Info {
                id: "smart-home",
                name: "Home Assistant",
                summary: "Smart Home tab, tiles, cameras",
                cost: "Live connection",
                group: Group::Home,
                default_on: true,
            },
            Addon::Jellyfin => Info {
                id: "jellyfin",
                name: "Jellyfin",
                summary: "Rows, libraries and playback",
                cost: "Network on refresh",
                group: Group::Media,
                default_on: true,
            },
            Addon::Plex => Info {
                id: "plex",
                name: "Plex",
                summary: "Rows, libraries and playback",
                cost: "Network on refresh",
                group: Group::Media,
                default_on: true,
            },
            Addon::VideoWallpaper => Info {
                id: "video-wallpaper",
                name: "Video wallpapers",
                summary: "Aerial videos behind Home",
                cost: "Video decoder and network",
                group: Group::Home,
                default_on: true,
            },
            Addon::Crypto => Info {
                id: "crypto",
                name: "Crypto prices",
                summary: "Price widget with charts",
                cost: "Network · every 30 s",
                group: Group::Widgets,
                default_on: false,
            },
            Addon::Hdmi => Info {
                id: "hdmi",
                name: "HDMI input",
                summary: "Live preview tile of an HDMI input",
                cost: "Checks HDMI signals",
                group: Group::Widgets,
                default_on: true,
            },
            Addon::ContinueWatching => Info {
                id: "continue-watching",
                name: "Continue watching",
                summary: "Unfinished titles of the Favorites app you are on",
                cost: "Notes the app in front · every 5 s",
                group: Group::Media,
                default_on: true,
            },
            Addon::Telemetry => Info {
                id: "telemetry",
                name: "TV status",
                summary: "CPU, memory, temperature, panel hours",
                cost: "Counters · every 5 s",
                group: Group::Widgets,
                default_on: true,
            },
        }
    }

    pub fn id(self) -> &'static str {
        self.info().id
    }

    #[allow(dead_code)] // External tools and tests address add-ons by id.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    /// The saved choice, or the add-on's default.
    pub fn enabled_in(self, saved: &BTreeMap<String, bool>) -> bool {
        saved
            .get(self.id())
            .copied()
            .unwrap_or(self.info().default_on)
    }
}

/// "6 of 8 on".
pub fn summary(saved: &BTreeMap<String, bool>) -> String {
    let on = Addon::ALL.iter().filter(|a| a.enabled_in(saved)).count();
    format!("{on} of {} on", Addon::ALL.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_round_trip() {
        for a in Addon::ALL {
            assert_eq!(Addon::from_id(a.id()), Some(a));
        }
        let mut ids: Vec<_> = Addon::ALL.iter().map(|a| a.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), Addon::ALL.len());
    }

    #[test]
    fn saved_choices_override_defaults() {
        let mut saved = BTreeMap::new();
        assert!(Addon::Weather.enabled_in(&saved));
        assert!(!Addon::Crypto.enabled_in(&saved));
        saved.insert("weather".into(), false);
        saved.insert("crypto".into(), true);
        assert!(!Addon::Weather.enabled_in(&saved));
        assert!(Addon::Crypto.enabled_in(&saved));
        assert_eq!(summary(&saved), "8 of 9 on");
    }
}
