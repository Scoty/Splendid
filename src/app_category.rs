//! Which Apps tab an installed app goes under: Streaming, Music, Gaming or Utilities.
//!
//! webOS keeps no genre for an app (`appCategory` in `appinfo.json` only names roles such as
//! `home`), so the tab comes from what is known about the app, strongest first:
//!
//! 1. A curated brand (`branding.rs`) keeps its own category.
//! 2. App ids seen on LG TVs and in the Homebrew Channel's repository ([`KNOWN`]).
//! 3. `cloudgame_active` in the app's `appinfo.json`: the app reads the game controller itself.
//! 4. Words in the app's title and id, then in its vendor, then in its description.
//!
//! Anything else stays under Utilities.
use serde_json::Value;

pub const STREAMING: &str = "Streaming";
pub const MUSIC: &str = "Music";
pub const GAMING: &str = "Gaming";
pub const UTILITIES: &str = "Utilities";

/// What an app's `appinfo.json` says about it besides its id and title.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hints<'a> {
    pub vendor: &'a str,
    pub description: &'a str,
    /// `cloudgame_active`: the TV hands the game controller to the app instead of using it to
    /// move around (webOS 8.3 and later).
    pub game_controller: bool,
}

impl<'a> Hints<'a> {
    /// From an entry of `applicationManager/listApps`.
    pub fn from_appinfo(entry: &'a Value) -> Self {
        let text = |key: &str| -> &'a str { entry.get(key).and_then(Value::as_str).unwrap_or("") };
        let flag = entry.get("cloudgame_active");
        Self {
            vendor: text("vendor"),
            description: text("appDescription"),
            game_controller: flag == Some(&Value::Bool(true))
                || flag.and_then(Value::as_str) == Some("true"),
        }
    }
}

/// App ids whose title does not say what they are, or says it misleadingly. Seen on LG TVs
/// (LG's own lists, other launchers' catalogues, the person's TVs) and in the Homebrew
/// Channel's repository (repo.webosbrew.org, by its own categories). Curated brands are left
/// out: `branding.rs` decides theirs.
pub const KNOWN: &[(&str, &str)] = &[
    // Game streaming, cloud gaming and game launchers.
    ("com.geforcenow.play", GAMING),
    ("com.microsoft.xbox", GAMING),
    ("com.boosteroidtv.streaming", GAMING),
    ("com.twin.app.gamingportal", GAMING),
    ("com.limelight.webos", GAMING),
    ("org.mariotaku.ihsplay", GAMING),
    ("com.renjfk.hotaru", GAMING),
    ("io.unom.punktfunk.client-webos", GAMING),
    ("com.retroarch.webos", GAMING),
    ("org.scummvm.scummvm", GAMING),
    // Homebrew games.
    ("com.gabrielecirulli.app2048.webos", GAMING),
    ("com.github.k4zmu2a.space-cadet-pinball", GAMING),
    ("com.halfbrick.fruitninja", GAMING),
    ("com.leondrolio.x.openttd", GAMING),
    ("org.chocolate-doom.demo", GAMING),
    ("com.cristian.turboriviera", GAMING),
    // Music.
    ("com.tidal.tv", MUSIC),
    ("com.apple.applemusic", MUSIC),
    ("karaokesmart", MUSIC),
    ("com.webos.app.music", MUSIC),
    ("com.ice.tunedeck", MUSIC),
    ("com.cheerchen.navidromestage", MUSIC),
    ("com.subsonic.player", MUSIC),
    ("com.sendspin.cinema", MUSIC),
    // Jellyfin, Plex and other home-media players.
    ("org.litefin.app", STREAMING),
    ("org.moonfin.webos", STREAMING),
    ("com.breezyfin.app", STREAMING),
    ("com.ocenfin.app", STREAMING),
    ("com.sostk.nativejelly", STREAMING),
    ("nl.timsas.jellyfin.multiuser", STREAMING),
    ("com.beb.plxnative", STREAMING),
    ("com.cheerchen.decotv", STREAMING),
    ("com.willinux.tvh.app", STREAMING),
    ("com.dialplayer.app", STREAMING),
    ("com.nobunagasepuku.lolcast", STREAMING),
    // Streaming services and video apps.
    ("io.strem.tv", STREAMING),
    ("tv.stremioorigin.app", STREAMING),
    ("youtube.leanback.ytv.v1", STREAMING),
    ("com.cobalt.youtube.adfree", STREAMING),
    ("com.peacock.tv", STREAMING),
    ("com.crunchyroll.webapp", STREAMING),
    ("com.crunchyroll.stream.app", STREAMING),
    ("com.tbsniller.smarttwitchwebostv", STREAMING),
    ("twitch.adamffdev.v1", STREAMING),
    ("com.barisahmet.kicktv", STREAMING),
    ("com.biliwebos.app", STREAMING),
    ("com.tikwok.tv.ezq", STREAMING),
    ("com.tiktok.app.tv", STREAMING),
    ("com.dailymotion.dailymotion", STREAMING),
    ("com.facebook.app.fbwatch", STREAMING),
    ("com.hbolg.app", STREAMING),
    ("com.disney.alch.prod.lrd.app", STREAMING),
    ("googleplaymovieswebos", STREAMING),
    ("com.atlas.tv", STREAMING),
    ("it.rainet.raiplay", STREAMING),
    ("be.vtmgo.app", STREAMING),
    ("be.vrt.vrtmax", STREAMING),
    ("com.mxplayer.lg", STREAMING),
    ("com.hoichoi.tv", STREAMING),
    ("com.wavesott.app", STREAMING),
    ("clarovideo.dla.1", STREAMING),
    ("com.directvgo.webostv-rt", STREAMING),
    ("globoplaywebos", STREAMING),
    ("globosatplay", STREAMING),
    ("looke", STREAMING),
    ("lgchannels.br", STREAMING),
    ("com.webos.app.lgchannels", STREAMING),
    ("ru.rt.video.app.tv", STREAMING),
    ("yota.play", STREAMING),
    ("com.685631.3411", STREAMING),
    ("com.huawei.app.webos.mts.tv.production", STREAMING),
    ("vkvideo", STREAMING),
    ("kinoflex.ru", STREAMING),
    ("lampa.tv", STREAMING),
    // IPTV players.
    ("com.ssiptv.app", STREAMING),
    ("siptv", STREAMING),
    ("com.duplexiptv.app", STREAMING),
    ("com.ottplay.app", STREAMING),
    ("icva", STREAMING),
    ("com.lennylxx.iptv", STREAMING),
    ("com.mdluex.iptv", STREAMING),
    ("com.qoder.iptv", STREAMING),
    // Titles that would read as something else.
    ("org.webosbrew.hbchannel", UTILITIES),
    ("com.webos.app.sportsteamsettings", UTILITIES),
];

/// Words that make an app a game, a game streamer or a game launcher. Lowercase.
const GAME_WORDS: &[&str] = &[
    "game",
    "games",
    "gaming",
    "gamer",
    "gamers",
    "gamepad",
    "cloud gaming",
    "arcade",
    "puzzle",
    "puzzles",
    "jigsaw",
    "solitaire",
    "sudoku",
    "mahjong",
    "chess",
    "checkers",
    "backgammon",
    "dominoes",
    "minesweeper",
    "crossword",
    "word search",
    "tetris",
    "pinball",
    "bingo",
    "poker",
    "casino",
    "slots",
    "blackjack",
    "roulette",
    "rummy",
    "trivia",
    "quiz",
    "racer",
    "kart",
    "shooter",
    "platformer",
    "tower defense",
    "tower defence",
    "tycoon",
    "simulator",
    "billiards",
    "bowling",
    "darts",
    "jump",
    "2048",
    "emulator",
    "retroarch",
    "scummvm",
    "doom",
    "minecraft",
    "roblox",
    "fortnite",
    "xbox",
    "playstation",
    "remote play",
    "geforce",
    "nvidia",
    "boosteroid",
    "blacknut",
    "utomik",
    "antstream",
    "amazon luna",
    "steam",
    "steam link",
    "moonlight",
    "limelight",
    "playworks",
    "gameloft",
    "spiel",
    "spiele",
    "juego",
    "juegos",
    "jogo",
    "jogos",
    "jeu",
    "jeux",
    "gioco",
    "giochi",
    "игра",
    "игри",
    "игры",
    "游戏",
    "遊戲",
    "게임",
    "ゲーム",
];

/// Words that make an app a music, radio or podcast app. Lowercase.
const MUSIC_WORDS: &[&str] = &[
    "music",
    "musik",
    "musica",
    "música",
    "musique",
    "muziek",
    "музика",
    "музыка",
    "音乐",
    "音樂",
    "음악",
    "音楽",
    "radio",
    "radios",
    "rádio",
    "радио",
    "podcast",
    "podcasts",
    "karaoke",
    "sing",
    "lyrics",
    "song",
    "songs",
    "fm",
    "spotify",
    "deezer",
    "tidal",
    "qobuz",
    "soundcloud",
    "napster",
    "pandora",
    "iheartradio",
    "tunein",
    "audiomack",
    "anghami",
    "stingray",
    "subsonic",
    "navidrome",
    "plexamp",
];

/// Words that make an app a video, TV or streaming app. Lowercase.
const VIDEO_WORDS: &[&str] = &[
    "tv",
    "television",
    "televisión",
    "televisão",
    "fernsehen",
    "video",
    "videos",
    "vídeo",
    "vídeos",
    "movie",
    "movies",
    "film",
    "films",
    "filme",
    "filmes",
    "película",
    "películas",
    "peliculas",
    "cinema",
    "kino",
    "series",
    "serien",
    "séries",
    "anime",
    "cartoons",
    "channels",
    "news",
    "sport",
    "sports",
    "nfl",
    "nba",
    "nhl",
    "mlb",
    "ufc",
    "wwe",
    "f1",
    "stream",
    "streaming",
    "watch",
    "play",
    "player",
    "replay",
    "on demand",
    "vod",
    "ott",
    "iptv",
    "mediathek",
    "netflix",
    "youtube",
    "hulu",
    "disney",
    "hbo",
    "peacock",
    "paramount",
    "crunchyroll",
    "twitch",
    "tiktok",
    "dailymotion",
    "vimeo",
    "rumble",
    "pluto",
    "tubi",
    "mubi",
    "viki",
    "britbox",
    "plex",
    "emby",
    "jellyfin",
    "litefin",
    "kodi",
    "stremio",
    "infuse",
    "vlc",
    "dazn",
    "zattoo",
    "waipu",
    "joyn",
    "magenta",
    "sky",
    "skyshowtime",
    "voyo",
    "canal",
    "filmin",
    "rakuten",
    "tvheadend",
    "тв",
    "телевизия",
    "кино",
    "филми",
    "фильмы",
    "видео",
    "电视",
    "電視",
    "视频",
    "影视",
    "电影",
    "電影",
    "티비",
    "영화",
    "動画",
    "映画",
    "テレビ",
];

/// Words every TV app's description uses ("on your TV", "play your photos"): they only count
/// beside a stronger word of the same kind.
const WEAK_WORDS: &[&str] = &[
    "tv",
    "television",
    "fernsehen",
    "тв",
    "电视",
    "電視",
    "티비",
    "テレビ",
    "watch",
    "play",
    "player",
    "channels",
    "news",
    "sport",
    "sports",
    "stream",
    "streaming",
    "sing",
    "song",
    "songs",
    "fm",
    "jump",
    "steam",
    "quiz",
];

/// The kinds in the order a tie goes: the more specific first, so "YouTube Music" is music and
/// "Boosteroid Cloud Gaming" (id `…streaming`) a game.
const KINDS: [(&str, &[&str]); 3] = [
    (GAMING, GAME_WORDS),
    (MUSIC, MUSIC_WORDS),
    (STREAMING, VIDEO_WORDS),
];

/// The Apps tab for an app: one of `model::CATEGORIES`.
pub fn category(id: &str, title: &str, hints: Hints) -> &'static str {
    if let Some(brand) = crate::branding::for_app(id) {
        return brand.category;
    }
    if let Some((_, category)) = KNOWN.iter().find(|(known, _)| *known == id) {
        return category;
    }
    if hints.game_controller {
        return GAMING;
    }
    let name = lowercase(&format!("{title} {id}"));
    first_kind(&name)
        .or_else(|| ends_in_tv(title).then_some(STREAMING))
        .or_else(|| first_kind(&lowercase(hints.vendor)))
        .or_else(|| likeliest_kind(&lowercase(hints.description)))
        .unwrap_or(UTILITIES)
}

/// Lowercase, and no longer than any title or description needs to be.
fn lowercase(text: &str) -> String {
    text.chars().take(600).collect::<String>().to_lowercase()
}

/// The first kind, in tie order, with any of its words in `text`.
fn first_kind(text: &str) -> Option<&'static str> {
    KINDS
        .iter()
        .find(|(_, words)| words.iter().any(|word| has_word(text, word)))
        .map(|(kind, _)| *kind)
}

/// The kind a description speaks of most: each word it uses counts two, a weak word one, and
/// a kind needs one word that is not weak. A tie goes to the earlier kind.
fn likeliest_kind(text: &str) -> Option<&'static str> {
    let mut best = None;
    let mut best_score = 0;
    for (kind, words) in KINDS {
        let (mut strong, mut weak) = (0, 0);
        for word in words.iter().filter(|word| has_word(text, word)) {
            if WEAK_WORDS.contains(word) {
                weak += 1;
            } else {
                strong += 1;
            }
        }
        let score = 2 * strong + weak;
        if strong > 0 && score > best_score {
            best = Some(kind);
            best_score = score;
        }
    }
    best
}

/// A name that runs into "TV": "MagentaTV", "ServusTV".
fn ends_in_tv(title: &str) -> bool {
    title.match_indices("TV").any(|(start, _)| {
        title[..start]
            .chars()
            .next_back()
            .is_some_and(char::is_lowercase)
            && title[start + 2..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric())
    })
}

/// `word` as a whole word of `text`, so "game" is not in "endgame". Words of scripts written
/// without spaces (Chinese, Japanese, Korean) match anywhere, and other words may touch them:
/// "游戏中心", "Netflix게임".
fn has_word(text: &str, word: &str) -> bool {
    if word.chars().any(unspaced) {
        return text.contains(word);
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric() || unspaced(c));
    text.match_indices(word).any(|(start, found)| {
        edge(text[..start].chars().next_back()) && edge(text[start + found.len()..].chars().next())
    })
}

/// Han, Hangul and Kana: scripts that put no space between words.
fn unspaced(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}'
        | '\u{3040}'..='\u{30ff}'
        | '\u{3130}'..='\u{318f}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{ac00}'..='\u{d7af}'
        | '\u{f900}'..='\u{faff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn of(id: &str, title: &str) -> &'static str {
        category(id, title, Hints::default())
    }

    #[test]
    fn game_streaming_cloud_gaming_and_game_launchers_are_games() {
        for (id, title) in [
            ("com.geforcenow.play", "NVIDIA GeForce® NOW™"),
            ("com.microsoft.xbox", "Xbox"),
            ("com.boosteroidtv.streaming", "Boosteroid Cloud Gaming"),
            ("com.twin.app.gamingportal", "LG Gaming Portal"),
            ("com.limelight.webos", "Moonlight"),
            ("org.mariotaku.ihsplay", "IHSplay"),
            ("com.renjfk.hotaru", "Hotaru"),
            ("com.retroarch.webos", "RetroArch"),
            // Unknown ids: the title says it.
            ("portal", "Free Games by PlayWorks"),
            ("com.example.cloud", "GeForce NOW"),
            ("com.example.store", "Arrow Tap Puzzle"),
            ("com.example.store", "Gold Tower Defence"),
            ("com.example.store", "Doodle Jump"),
            ("com.example.store", "Chess Online"),
            ("com.example.store", "Amazon Luna"),
            ("com.example.store", "Steam Link"),
            ("com.example.store", "Game Optimizer"),
            ("com.example.store", "Spiele-Paradies"),
            ("com.example.store", "Игри"),
            ("com.example.store", "游戏中心"),
            ("com.example.store", "게임천국"),
        ] {
            assert_eq!(of(id, title), GAMING, "{id} / {title}");
        }
    }

    #[test]
    fn streaming_services_video_and_home_media_apps_are_streaming() {
        for (id, title) in [
            ("org.litefin.app", "Litefin"),
            ("org.moonfin.webos", "Moonfin"),
            ("io.strem.tv", "Stremio"),
            ("com.peacock.tv", "Peacock"),
            ("youtube.leanback.ytv.v1", "YouTube TV"),
            ("be.vtmgo.app", "VTM GO"),
            ("com.ssiptv.app", "SS IPTV"),
            // Unknown ids: the title or id says it.
            ("com.example.a", "Pluto TV"),
            ("com.example.a", "Rakuten Viki"),
            ("com.example.a", "MagentaTV"),
            ("com.example.a", "ServusTV On"),
            ("com.example.a", "Apple TV+"),
            ("com.example.a", "Nova Play"),
            ("com.example.a", "Media Player"),
            ("com.example.a", "Photos & Videos"),
            ("com.example.a", "Plex"),
            ("com.example.a", "Live TV"),
            ("com.example.a", "BBC News"),
            ("com.example.a", "NBA"),
            ("com.example.a", "Нова ТВ"),
            ("com.example.a", "爱奇艺视频"),
            ("tv.example.app", "Neterra"),
        ] {
            assert_eq!(of(id, title), STREAMING, "{id} / {title}");
        }
    }

    #[test]
    fn music_radio_and_podcast_apps_are_music_even_with_tv_in_their_id() {
        for (id, title) in [
            ("com.tidal.tv", "TIDAL"),
            ("com.apple.applemusic", "Apple Music"),
            ("karaokesmart", "Kanto"),
            ("com.subsonic.player", "Subsonic Player"),
            ("com.example.a", "YouTube Music"),
            ("com.example.a", "Spotify tools"),
            ("com.example.a", "Radio Garden"),
            ("com.example.a", "Deezer"),
            ("com.example.a", "Music TV"),
            ("com.example.a", "Stingray Karaoke"),
        ] {
            assert_eq!(of(id, title), MUSIC, "{id} / {title}");
        }
    }

    #[test]
    fn tools_and_unknown_apps_stay_utilities() {
        for (id, title) in [
            ("org.webosbrew.hbchannel", "Homebrew Channel"),
            ("com.webos.app.sportsteamsettings", "Sports Alerts"),
            ("amazon.alexa.view", "Amazon Alexa"),
            ("com.webos.app.igallery", "올레드 갤러리"),
            ("com.webos.app.roomconnect", "룸투룸 셰어"),
            ("com.example.regional", "Regional App"),
            ("com.example.media", "Notes"),
            ("com.example.media", "Standard dashboard"),
            ("com.example.media", "netflixer"),
            ("com.example.ardent", "Endgame Planner"),
            ("com.example.a", "Битва Notes"),
            ("com.example.a", "HDTV Test"),
            ("com.example.a", "Displays"),
            ("wikipedia.app", "Wikipedia"),
            ("com.example.a", "Web Browser"),
        ] {
            assert_eq!(of(id, title), UTILITIES, "{id} / {title}");
        }
    }

    #[test]
    fn a_game_controller_app_is_a_game() {
        let appinfo = json!({"cloudgame_active": true});
        assert_eq!(
            category(
                "com.example.lander",
                "Lander",
                Hints::from_appinfo(&appinfo)
            ),
            GAMING
        );
        let off = json!({"cloudgame_active": false});
        assert_eq!(
            category("com.example.lander", "Lander", Hints::from_appinfo(&off)),
            UTILITIES
        );
        // A curated brand keeps its own category.
        assert_eq!(
            category("netflix", "Netflix", Hints::from_appinfo(&appinfo)),
            STREAMING
        );
    }

    #[test]
    fn the_vendor_then_the_description_decide_when_the_title_does_not() {
        let hints = |vendor, description| Hints {
            vendor,
            description,
            game_controller: false,
        };
        assert_eq!(
            category(
                "com.example.spin",
                "Neon Spin",
                hints("Sunny Games Ltd", "")
            ),
            GAMING
        );
        assert_eq!(
            category(
                "com.example.town",
                "Coin Town",
                hints("Example Ltd", "Match coins in a relaxing puzzle on your TV")
            ),
            GAMING
        );
        assert_eq!(
            category(
                "com.example.gridiron",
                "Gridiron",
                hints("", "Watch live NFL games and highlights")
            ),
            STREAMING
        );
        assert_eq!(
            category(
                "com.example.deck",
                "Tune Deck",
                hints("", "A music player for the TV remote, with lyrics")
            ),
            MUSIC
        );
        // Every TV app's description says TV: that alone is not enough.
        assert_eq!(
            category(
                "com.example.art",
                "Art Frame",
                hints("", "Enjoy art on your OLED TV and play your photos")
            ),
            UTILITIES
        );
        // The title wins over the description.
        assert_eq!(
            category(
                "com.example.a",
                "Pluto TV",
                hints("", "Free game shows, puzzles and quizzes")
            ),
            STREAMING
        );
    }

    #[test]
    fn hints_read_listapps_fields_and_ignore_odd_values() {
        let entry = json!({"vendor": "Sunny Games", "appDescription": "A puzzle",
            "cloudgame_active": "true"});
        let hints = Hints::from_appinfo(&entry);
        assert_eq!(
            (hints.vendor, hints.description, hints.game_controller),
            ("Sunny Games", "A puzzle", true)
        );
        let odd = json!({"vendor": 3, "appDescription": null, "cloudgame_active": 1});
        let hints = Hints::from_appinfo(&odd);
        assert_eq!(
            (hints.vendor, hints.description, hints.game_controller),
            ("", "", false)
        );
    }

    #[test]
    fn known_ids_are_unique_valid_categories_and_never_curated_brands() {
        let mut seen = std::collections::HashSet::new();
        for (id, category) in KNOWN {
            assert!(seen.insert(id), "Duplicate known app id: {id}");
            assert!(
                crate::model::CATEGORIES.contains(category),
                "{id} has no Apps tab: {category}"
            );
            assert!(
                crate::branding::for_app(id).is_none(),
                "{id} is a curated brand: branding.rs decides its category"
            );
        }
        for (kind, words) in KINDS {
            assert!(crate::model::CATEGORIES.contains(&kind));
            for word in words {
                assert_eq!(*word, word.to_lowercase(), "Words are lowercase: {word}");
            }
        }
        for word in WEAK_WORDS {
            assert!(
                KINDS.iter().any(|(_, words)| words.contains(word)),
                "Weak word {word} belongs to no kind"
            );
        }
    }
}
