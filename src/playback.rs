//! Settings › System › Playback: which player opens Jellyfin titles, what happens at intros,
//! credits, recaps and previews (the way Litefin and jellyfin-web do it), and MDBList ratings on
//! title pages. Both players read the same choices from their launch parameters.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What to do when playback enters a segment of one kind.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SkipAction {
    /// Ignore it.
    Off,
    /// Show a "Skip …" button.
    #[default]
    Ask,
    /// Skip it without asking.
    Auto,
}

impl SkipAction {
    pub fn label(self) -> &'static str {
        match self {
            SkipAction::Off => "Off",
            SkipAction::Ask => "Ask",
            SkipAction::Auto => "Automatic",
        }
    }
    fn next(self) -> Self {
        match self {
            SkipAction::Off => SkipAction::Ask,
            SkipAction::Ask => SkipAction::Auto,
            SkipAction::Auto => SkipAction::Off,
        }
    }
    /// The names jellyfin-web and Litefin use.
    fn wire(self) -> &'static str {
        match self {
            SkipAction::Off => "None",
            SkipAction::Ask => "AskToSkip",
            SkipAction::Auto => "Skip",
        }
    }
}

/// Where segments come from.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SkipSource {
    /// The server (Media Segments, then Intro Skipper's older endpoints), plus chapter names
    /// where the server has nothing.
    #[default]
    Both,
    Server,
    Chapters,
}

impl SkipSource {
    pub fn label(self) -> &'static str {
        match self {
            SkipSource::Both => "Server and chapters",
            SkipSource::Server => "Server only",
            SkipSource::Chapters => "Chapters only",
        }
    }
    fn next(self) -> Self {
        match self {
            SkipSource::Both => SkipSource::Server,
            SkipSource::Server => SkipSource::Chapters,
            SkipSource::Chapters => SkipSource::Both,
        }
    }
    fn wire(self) -> &'static str {
        match self {
            SkipSource::Both => "both",
            SkipSource::Server => "server",
            SkipSource::Chapters => "chapters",
        }
    }
}

/// Which app plays Jellyfin titles.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerChoice {
    /// Splendid Player when it is installed, else the web player.
    #[default]
    Auto,
    /// Splendid Player (native; Dolby Vision, HDR10, Atmos passthrough).
    Native,
    /// The web player (any webOS; plays what the TV's browser can).
    Web,
}

impl PlayerChoice {
    pub fn label(self) -> &'static str {
        match self {
            PlayerChoice::Auto => "Automatic",
            PlayerChoice::Native => "Splendid Player",
            PlayerChoice::Web => "Web player",
        }
    }
    fn next(self) -> Self {
        match self {
            PlayerChoice::Auto => PlayerChoice::Native,
            PlayerChoice::Native => PlayerChoice::Web,
            PlayerChoice::Web => PlayerChoice::Auto,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Playback {
    pub player: PlayerChoice,
    pub intro: SkipAction,
    pub credits: SkipAction,
    pub recap: SkipAction,
    pub preview: SkipAction,
    pub source: SkipSource,
    /// MDBList ratings on title pages (needs the MDBList Ratings plugin on the server).
    pub ratings: bool,
}

impl Default for Playback {
    fn default() -> Self {
        // Litefin's defaults: ask at intros and credits, leave recaps and previews alone.
        Self {
            player: PlayerChoice::Auto,
            intro: SkipAction::Ask,
            credits: SkipAction::Ask,
            recap: SkipAction::Off,
            preview: SkipAction::Off,
            source: SkipSource::Both,
            ratings: true,
        }
    }
}

impl Playback {
    /// The `skip` launch parameter both players read.
    pub fn skip_params(&self) -> Value {
        json!({
            "source": self.source.wire(),
            "Intro": self.intro.wire(),
            "Outro": self.credits.wire(),
            "Recap": self.recap.wire(),
            "Preview": self.preview.wire(),
        })
    }
}

/// Rows of Settings › System › Playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Player,
    Intro,
    Credits,
    Recap,
    Preview,
    Source,
    Ratings,
}

impl Row {
    pub const ALL: [Row; 7] = [
        Row::Player,
        Row::Intro,
        Row::Credits,
        Row::Recap,
        Row::Preview,
        Row::Source,
        Row::Ratings,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Row::Player => "Player",
            Row::Intro => "Intros",
            Row::Credits => "Credits",
            Row::Recap => "Recaps",
            Row::Preview => "Previews",
            Row::Source => "Find segments in",
            Row::Ratings => "Ratings on title pages",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Row::Player => {
                "Splendid Player for Dolby Vision, HDR10 and Atmos; the web player on any TV"
            }
            Row::Intro => {
                "Opening titles: ask with a Skip Intro button, skip on its own, or do nothing"
            }
            Row::Credits => "End credits: Skip Credits goes to the next episode when there is one",
            Row::Recap => "\"Previously on\" recaps at the start of an episode",
            Row::Preview => "Scenes from the next episode after the credits",
            Row::Source => {
                "Media Segments and Intro Skipper on the server, chapters named \"Intro\""
            }
            Row::Ratings => {
                "IMDb, Rotten Tomatoes, Metacritic and more from the MDBList Ratings plugin on your server"
            }
        }
    }

    pub fn heading(self) -> Option<&'static str> {
        match self {
            Row::Player => Some("Player"),
            Row::Intro => Some("Skip"),
            Row::Ratings => Some("Title pages"),
            _ => None,
        }
    }

    pub fn value(self, playback: &Playback) -> &'static str {
        match self {
            Row::Player => playback.player.label(),
            Row::Intro => playback.intro.label(),
            Row::Credits => playback.credits.label(),
            Row::Recap => playback.recap.label(),
            Row::Preview => playback.preview.label(),
            Row::Source => playback.source.label(),
            Row::Ratings => {
                if playback.ratings {
                    "On"
                } else {
                    "Off"
                }
            }
        }
    }

    /// OK on a row: the next choice.
    pub fn advance(self, playback: &mut Playback) {
        match self {
            Row::Player => playback.player = playback.player.next(),
            Row::Intro => playback.intro = playback.intro.next(),
            Row::Credits => playback.credits = playback.credits.next(),
            Row::Recap => playback.recap = playback.recap.next(),
            Row::Preview => playback.preview = playback.preview.next(),
            Row::Source => playback.source = playback.source.next(),
            Row::Ratings => playback.ratings = !playback.ratings,
        }
    }
}

/// Summary for the System row.
pub fn summary(playback: &Playback) -> String {
    let skips = [
        playback.intro,
        playback.credits,
        playback.recap,
        playback.preview,
    ]
    .iter()
    .filter(|a| **a != SkipAction::Off)
    .count();
    format!(
        "{} · {}",
        playback.player.label(),
        match skips {
            0 => "no skipping".to_owned(),
            n => format!("skips {n} of 4"),
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_litefin_and_survive_old_preferences() {
        let p: Playback = serde_json::from_str("{}").unwrap();
        assert_eq!(p, Playback::default());
        assert_eq!(
            p.skip_params(),
            json!({"source": "both", "Intro": "AskToSkip", "Outro": "AskToSkip", "Recap": "None", "Preview": "None"})
        );
        let p: Playback = serde_json::from_str(r#"{"intro":"auto","player":"web"}"#).unwrap();
        assert_eq!(p.intro, SkipAction::Auto);
        assert_eq!(p.player, PlayerChoice::Web);
        assert_eq!(summary(&p), "Web player · skips 2 of 4");
    }

    #[test]
    fn rows_cycle_through_every_choice() {
        let mut p = Playback::default();
        for row in Row::ALL {
            let first = row.value(&p);
            let mut seen = vec![first];
            for _ in 0..3 {
                row.advance(&mut p);
                seen.push(row.value(&p));
            }
            assert!(seen.len() >= 2 && seen[1] != first, "{row:?} changes");
            // Back to the start after a full cycle (2 or 3 choices).
            let cycle = if row == Row::Ratings { 2 } else { 3 };
            assert_eq!(seen[cycle], first, "{row:?} cycles");
            assert!(!row.name().is_empty() && !row.description().is_empty());
        }
    }
}
