//! Home's Continue watching row: the unfinished titles of the Favorites app in focus, at most
//! three, in the order that app keeps them (the one watched last first). Apps that do not say
//! what is unfinished (Netflix, Prime Video, GeForce NOW…) get no row.
//!
//! - Jellyfin and Plex give their unfinished titles (their servers' resume lists, newest first).
//!   Litefin (a Jellyfin app) shows the Jellyfin server's titles and opens them in Litefin at that
//!   title (its launch parameters take a TMDB id).
//! - YouTube's come from the TV's own YouTube app, recorded by the root helper as a linked
//!   remote would see them (`/var/lib/splendid/youtube.json`), and from the user's YouTube
//!   history when they signed in (Settings › Media › Continue watching).
//!
//! The row shows only while that app's tile has focus, or focus is in the rows under Favorites
//! (so Down reaches its titles); elsewhere on Home it goes. It follows the remote at once. Under
//! the pointer a tile counts once the pointer rests on it, so passing over other tiles on the way
//! down to the row does not change it.
use crate::stacks::{CardShape, StackConfig, StackItem};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The row's index where other rows have their `preferences.stacks` index.
pub const STACK: usize = usize::MAX;
/// Titles per app.
pub const PER_APP: usize = 3;
/// Videos only this TV's record knows drop out when not played for this long.
pub const DAYS: u64 = 30;
/// How often, while Splendid is on screen, it looks whether the helper's YouTube record changed.
pub const RECHECK: std::time::Duration = std::time::Duration::from_secs(3);
/// How long the pointer rests on a Favorites tile before the row shows that app's titles.
pub const POINTER_REST: std::time::Duration = std::time::Duration::from_millis(300);
/// New titles fade in over this long (seconds).
pub const FADE: f32 = 0.18;
pub const SOURCE: &str = "continue";
/// Rows on Settings › Media › Continue watching, top to bottom.
pub mod row {
    pub const ON: usize = 0;
    /// Sign in to the Jellyfin server Litefin and Jellyfin use.
    pub const JELLYFIN: usize = 1;
    pub const TV_YOUTUBE: usize = 2;
    pub const YOUTUBE_ACCOUNT: usize = 3;
    pub const FORGET: usize = 4;
}
pub const SETTINGS_ROWS: usize = 5;

pub static CONFIG: LazyLock<StackConfig> = LazyLock::new(|| StackConfig {
    name: "Continue watching".into(),
    source: SOURCE.into(),
    collection: SOURCE.into(),
    list_title: String::new(),
    shape: CardShape::Wide,
    show: true,
});

pub const JELLYFIN_APP: &str = "org.jellyfin.webos";
/// Litefin, a Jellyfin client: its history is the Jellyfin server's.
pub const LITEFIN_APP: &str = "org.litefin.app";
/// Plex's ids (LG's store, and the older one in `branding.rs`).
pub const PLEX_APPS: [&str; 2] = ["cdp-30", "plex"];
pub const YOUTUBE_APP: &str = "youtube.leanback.v4";

/// What a card does when chosen (Jellyfin and Plex cards open their title page instead).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A YouTube video in the TV's YouTube app, from this many seconds in.
    YouTube { video: String, start: u64 },
    /// A Jellyfin title in Litefin, which opens it on its details page; one that takes an item id
    /// plays that episode or film from where it stopped instead.
    Litefin {
        tmdb: u64,
        /// "movie" or "tv".
        kind: &'static str,
        title: String,
        /// The server's id of the episode or film.
        item: Option<String>,
    },
}

/// What a card shows besides its picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// The app it is in, as people call it ("YouTube").
    pub app: String,
    /// Watched share, 0–1.
    pub progress: Option<f32>,
    /// Set for cards that open in another app (YouTube videos, Litefin titles).
    pub action: Option<Action>,
    /// Second line ("S1 · E3", a channel name).
    pub detail: String,
    /// When it was last played, where the source knows (seconds since 1970).
    pub at: u64,
    /// Jellyfin titles: the TMDB id and kind ("movie", "tv") Litefin opens them by.
    pub tmdb: Option<(u64, &'static str)>,
    /// Jellyfin titles: the server's id of the episode or film itself.
    pub item: Option<String>,
}

const TAG: i64 = 1 << 50;

/// Stable ids for YouTube cards (Jellyfin and Plex cards keep theirs).
pub fn card_id(key: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash as i64 & (TAG - 1)) | TAG
}

pub fn owns(id: i64) -> bool {
    id > 0 && id & TAG != 0 && id & (1 << 51 | 1 << 52) == 0
}

/// A YouTube video with how far it got.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct Video {
    pub id: String,
    #[serde(default)]
    pub position: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub at: u64,
    /// Watched share when the source gives only that (YouTube history).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<f32>,
}

impl Video {
    pub fn share(&self) -> Option<f32> {
        self.percent.or_else(|| {
            (self.duration > 0.).then(|| (self.position / self.duration).clamp(0., 1.) as f32)
        })
    }
    /// Unfinished: started, and not into the last tenth (end cards, credits).
    pub fn unfinished(&self) -> bool {
        self.share().is_some_and(|s| s > 0.02 && s < 0.9)
            || (self.share().is_none() && self.position > 30.)
    }
}

/// YouTube title, channel and cached thumbnail.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct VideoInfo {
    pub title: String,
    #[serde(default)]
    pub channel: String,
    #[serde(skip)]
    pub thumb: Option<String>,
}

/// Inputs as they arrive, kept until the next refresh.
#[derive(Default)]
pub struct Sources {
    /// The Jellyfin server's unfinished titles, as it orders them (watched last first).
    pub jellyfin: Vec<(StackItem, Meta)>,
    /// Plex's On Deck, as it orders it.
    pub plex: Vec<(StackItem, Meta)>,
    /// Videos the TV's YouTube app played (root helper).
    pub youtube_local: Vec<Video>,
    /// The signed-in account's history.
    pub youtube_account: Vec<Video>,
    pub youtube_info: HashMap<String, VideoInfo>,
    /// When the helper's record that `youtube_local` holds was written, and its size.
    pub youtube_stamp: Option<(std::time::SystemTime, u64)>,
}

/// The add-on an app's titles come through, if any.
fn addon(app: &str) -> Option<crate::addons::Addon> {
    if app == JELLYFIN_APP || app == LITEFIN_APP {
        Some(crate::addons::Addon::Jellyfin)
    } else if PLEX_APPS.contains(&app) {
        Some(crate::addons::Addon::Plex)
    } else {
        None
    }
}

/// Fills the row with the titles of the app it follows (none: the row goes).
pub fn rebuild(state: &mut crate::state::State) {
    let row = match &state.continue_app {
        Some(app) if addon(app).is_none_or(|a| state.addon_on(a)) => {
            titles(&state.continue_sources, app, now())
        }
        _ => vec![],
    };
    let changed = row.len() != state.continue_items.len()
        || row
            .iter()
            .zip(&state.continue_items)
            .any(|((new, _), old)| new.id != old.id);
    if changed && !row.is_empty() && !state.preferences.reduced_motion {
        state.continue_changed = Some(std::time::Instant::now());
    }
    state.continue_meta = row
        .iter()
        .map(|(item, meta)| (item.id, meta.clone()))
        .collect();
    state.continue_items = row.into_iter().map(|(item, _)| item).collect();
    state.dirty = true;
}

/// Shows the row only for the Favorites tile in focus on Home. In the rows under Favorites (the
/// row itself first) it stays, so Down reaches its titles and Home does not move under the
/// remote; anywhere else on Home (the top bar, the widgets) it goes. While something is open over
/// Home (a title, a library, a dialog, the setup) it stays as it is.
pub fn follow_focus(state: &mut crate::state::State) {
    if !state.home_quiet() || state.setup.is_some() {
        return;
    }
    let app = match &state.focus {
        crate::state::Target::App(id) => Some(id),
        crate::state::Target::StackCard(..) => return,
        _ => None,
    };
    if state.continue_app.as_ref() == app
        || (state.pointer && state.continue_focus_at.elapsed() < POINTER_REST)
    {
        return;
    }
    state.continue_app = app.cloned();
    rebuild(state);
}

/// Videos whose title and thumbnail are still unknown.
pub fn missing_info(state: &crate::state::State) -> Vec<(String, Option<VideoInfo>)> {
    let sources = &state.continue_sources;
    youtube_candidates(sources, now())
        .filter(|v| !sources.youtube_info.contains_key(&v.id))
        .map(|v| (v.id, None))
        .take(PER_APP * 2)
        .collect()
}

/// An app's unfinished titles, at most [`PER_APP`], in the app's own order; none for apps that
/// do not say.
pub fn titles(sources: &Sources, app: &str, now: u64) -> Vec<(StackItem, Meta)> {
    let first = |items: &[(StackItem, Meta)]| items.iter().take(PER_APP).cloned().collect();
    match app {
        YOUTUBE_APP => youtube_titles(sources, now),
        LITEFIN_APP => sources
            .jellyfin
            .iter()
            .take(PER_APP)
            .cloned()
            .map(in_litefin_card)
            .collect(),
        JELLYFIN_APP => first(&sources.jellyfin),
        _ if PLEX_APPS.contains(&app) => first(&sources.plex),
        _ => vec![],
    }
}

/// Unfinished videos, in YouTube's order (see [`merge_videos`]); ones only this TV saw drop out
/// after [`DAYS`].
fn youtube_candidates(sources: &Sources, now: u64) -> impl Iterator<Item = Video> {
    merge_videos(&sources.youtube_local, &sources.youtube_account)
        .into_iter()
        .filter(move |v| v.unfinished() && (v.at == 0 || now.saturating_sub(v.at) <= DAYS * 86_400))
}

/// Videos with a known title; one still being looked up waits for it.
fn youtube_titles(sources: &Sources, now: u64) -> Vec<(StackItem, Meta)> {
    youtube_candidates(sources, now)
        .filter_map(|v| {
            let info = sources.youtube_info.get(&v.id)?;
            Some((
                StackItem {
                    title: info.title.clone(),
                    poster: info.thumb.clone(),
                    id: card_id(&format!("youtube:{}", v.id)),
                },
                Meta {
                    app: "YouTube".into(),
                    progress: v.share(),
                    action: Some(Action::YouTube {
                        start: v.position.max(0.) as u64,
                        video: v.id,
                    }),
                    detail: info.channel.clone(),
                    at: v.at,
                    tmdb: None,
                    item: None,
                },
            ))
        })
        .take(PER_APP)
        .collect()
}

/// A Jellyfin card that opens in Litefin (one without a TMDB id keeps Splendid's title page).
fn in_litefin_card((item, mut meta): (StackItem, Meta)) -> (StackItem, Meta) {
    if let Some((tmdb, kind)) = meta.tmdb {
        meta.app = "Litefin".into();
        meta.action = Some(Action::Litefin {
            tmdb,
            kind,
            title: item.title.clone(),
            item: meta.item.clone(),
        });
    }
    (item, meta)
}

/// Litefin's launch parameters for a title (`LaunchTargetManager.js` in Litefin). With the
/// episode's or film's own id it also asks Litefin to play it from where it stopped; Litefin
/// versions that don't know `itemId` open the title's page by its TMDB id, as before.
pub fn litefin_params(tmdb: u64, kind: &str, title: &str, item: Option<&str>) -> serde_json::Value {
    let mut params = serde_json::json!({ "tmdbId": tmdb, "mediaType": kind, "title": title });
    if let Some(item) = item {
        params["itemId"] = item.into();
        params["play"] = true.into();
    }
    params
}

/// Where the root helper keeps what it recorded.
pub fn state_dir(webos: bool) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SPLENDID_STATE_DIR") {
        return Some(dir.into());
    }
    webos.then(|| PathBuf::from("/var/lib/splendid"))
}

/// The helper's record of the TV's YouTube videos, with when it was written.
pub fn load_youtube(sources: &mut Sources, dir: Option<&Path>) {
    // The stamp first: a record written meanwhile is read again at the next look.
    sources.youtube_stamp = youtube_stamp(dir);
    sources.youtube_local = read_youtube(dir);
}

fn youtube_stamp(dir: Option<&Path>) -> Option<(std::time::SystemTime, u64)> {
    let meta = std::fs::metadata(dir?.join("youtube.json")).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// Reads the helper's YouTube record again if it was written since it was read, and rebuilds
/// the row. Home reads it as it comes back from YouTube, which is before the helper has saved
/// where the video stopped (a moment after YouTube leaves the front): the first video played on
/// a new TV never showed. Returns whether it changed (titles still unknown are to be looked up).
pub fn recheck(state: &mut crate::state::State, dir: Option<&Path>) -> bool {
    if youtube_stamp(dir) == state.continue_sources.youtube_stamp {
        return false;
    }
    load_youtube(&mut state.continue_sources, dir);
    rebuild(state);
    true
}

/// The helper's record of videos the TV's YouTube app played.
fn read_youtube(dir: Option<&Path>) -> Vec<Video> {
    let mut videos: Vec<Video> = read_json(dir, "youtube.json")
        .and_then(|v| serde_json::from_value(v["videos"].clone()).ok())
        .unwrap_or_default();
    videos.retain(|v| valid_video(&v.id));
    videos
}

fn read_json(dir: Option<&Path>, name: &str) -> Option<serde_json::Value> {
    use std::io::Read;
    let mut bytes = vec![];
    std::fs::File::open(dir?.join(name))
        .ok()?
        .take(512 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn valid_video(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// One entry per video, newest first. With an account, its history sets the order (it holds
/// every device's plays, newest first, but no times) and this TV's record gives the exact
/// position where it has one; videos only this TV saw follow, newest first.
pub fn merge_videos(local: &[Video], account: &[Video]) -> Vec<Video> {
    let mut out: Vec<Video> = account
        .iter()
        .map(|video| match local.iter().find(|v| v.id == video.id) {
            Some(known) => Video {
                at: known.at.max(video.at),
                ..known.clone()
            },
            None => video.clone(),
        })
        .collect();
    let mut rest: Vec<Video> = local
        .iter()
        .filter(|v| !account.iter().any(|a| a.id == v.id))
        .cloned()
        .collect();
    rest.sort_by_key(|v| std::cmp::Reverse(v.at));
    out.extend(rest);
    out
}

/// The TV YouTube app's launch parameters for a video from `start` seconds. The app reads
/// `contentTarget` as youtube.com/tv's query, so it needs `v=`: a bare id opened YouTube's home
/// screen on the C4 (webOS 11.2, 2026-12). webosbrew/youtube-webos launches videos the same way.
pub fn youtube_params(video: &str, start: u64) -> serde_json::Value {
    let target = if start > 0 {
        format!("v={video}&t={start}")
    } else {
        format!("v={video}")
    };
    serde_json::json!({ "contentTarget": target })
}

/// Seconds since 1970 of an ISO 8601 time in UTC ("2026-12-04T20:31:12.0000000Z").
pub fn iso_seconds(text: &str) -> Option<u64> {
    let (date, time) = text.get(..19)?.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, min, sec) = (t.next()??, t.next()??, t.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&day) || h > 23 || min > 59 || sec > 60 {
        return None;
    }
    // Days from civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + sec).ok()
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// YouTube's public pages (no key): oEmbed for titles, i.ytimg.com for thumbnails. Debug builds
/// can point both at a local mock (`SPLENDID_YOUTUBE_BASE`).
fn youtube_bases() -> (String, String) {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("SPLENDID_YOUTUBE_BASE") {
        return (base.clone(), base);
    }
    (
        "https://www.youtube.com".into(),
        "https://i.ytimg.com".into(),
    )
}

/// Video ids to look up, with the title when it is already known.
type Lookups = Vec<(String, Option<VideoInfo>)>;

/// Looks up titles and thumbnails of YouTube videos in the background, remembering them.
pub struct InfoService {
    sender: std::sync::Mutex<std::sync::mpsc::Sender<Lookups>>,
    pub receiver: std::sync::Mutex<std::sync::mpsc::Receiver<(String, VideoInfo)>>,
}

impl InfoService {
    pub fn new(cache: PathBuf) -> Self {
        let (sender, requests) = std::sync::mpsc::channel::<Lookups>();
        let (reply, receiver) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("youtube-info".into())
            .spawn(move || {
                let _ = std::fs::create_dir_all(&cache);
                let file = cache.join("youtube-info.json");
                let mut known: HashMap<String, VideoInfo> = std::fs::read(&file)
                    .ok()
                    .and_then(|b| serde_json::from_slice(&b).ok())
                    .unwrap_or_default();
                let agent: ureq::Agent = ureq::Agent::config_builder()
                    .timeout_global(Some(std::time::Duration::from_secs(15)))
                    .http_status_as_error(false)
                    .build()
                    .into();
                let (pages, images) = youtube_bases();
                for ids in requests {
                    let mut changed = false;
                    for (id, given) in ids.into_iter().filter(|(id, _)| valid_video(id)) {
                        if let Some(info) = given {
                            changed |= known.get(&id) != Some(&info);
                            known.insert(id.clone(), info);
                        }
                        let mut info = match known.get(&id) {
                            Some(info) => info.clone(),
                            None => {
                                let Some(info) = oembed(&agent, &pages, &id) else {
                                    continue;
                                };
                                known.insert(id.clone(), info.clone());
                                changed = true;
                                info
                            }
                        };
                        info.thumb = crate::media::download_as(
                            &agent,
                            &cache,
                            &format!("yt-{id}"),
                            &format!("{images}/vi/{id}/mqdefault.jpg"),
                        );
                        if reply.send((id, info)).is_err() {
                            return;
                        }
                    }
                    if changed {
                        if known.len() > 300 {
                            known.clear();
                        }
                        if let Ok(bytes) = serde_json::to_vec(&known) {
                            // All at once: a launcher ended mid-write leaves the old file whole.
                            let _ = crate::storage::replace_file(&file, &bytes, 0o644);
                        }
                    }
                }
            })
            .expect("youtube info thread");
        Self {
            sender: std::sync::Mutex::new(sender),
            receiver: std::sync::Mutex::new(receiver),
        }
    }

    /// Videos to look up; a title already known (from the account's history) is kept as given.
    pub fn send(&self, ids: Lookups) {
        if !ids.is_empty() {
            let _ = self.sender.lock().unwrap().send(ids);
        }
    }
}

fn oembed(agent: &ureq::Agent, base: &str, id: &str) -> Option<VideoInfo> {
    let mut response = agent
        .get(&format!("{base}/oembed"))
        .query("url", format!("https://www.youtube.com/watch?v={id}"))
        .query("format", "json")
        .call()
        .ok()?;
    if response.status().as_u16() != 200 {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_vec()
        .ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let title = value["title"].as_str()?.trim();
    (!title.is_empty()).then(|| VideoInfo {
        title: title.chars().take(200).collect(),
        channel: value["author_name"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(100)
            .collect(),
        thumb: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn video(id: &str, position: f64, at: u64) -> Video {
        Video {
            id: id.into(),
            position,
            duration: 600.,
            at,
            percent: None,
        }
    }

    fn jellyfin(n: usize, at: u64) -> Vec<(StackItem, Meta)> {
        (0..n)
            .map(|i| {
                (
                    StackItem {
                        title: format!("Episode {i}"),
                        poster: None,
                        id: 1 << 52 | i as i64,
                    },
                    Meta {
                        app: "Jellyfin".into(),
                        progress: Some(0.4),
                        at,
                        ..Default::default()
                    },
                )
            })
            .collect()
    }

    fn named(row: &[(StackItem, Meta)]) -> Vec<&str> {
        row.iter().map(|(item, _)| item.title.as_str()).collect()
    }

    fn sources() -> Sources {
        let mut info = HashMap::new();
        for id in ["aaaaaaaaaaa", "bbbbbbbbbbb", "ccccccccccc", "ddddddddddd"] {
            info.insert(
                id.to_owned(),
                VideoInfo {
                    title: format!("Video {id}"),
                    ..Default::default()
                },
            );
        }
        Sources {
            jellyfin: jellyfin(5, NOW - 7_200),
            plex: vec![(
                StackItem {
                    title: "On deck".into(),
                    poster: None,
                    id: 1 << 51 | 7,
                },
                Meta::default(),
            )],
            youtube_local: vec![
                video("ddddddddddd", 200., NOW - 900),
                video("aaaaaaaaaaa", 120., NOW - 600),
                video("bbbbbbbbbbb", 30., NOW - 700),
                // Finished: left out.
                video("eeeeeeeeeee", 590., NOW - 650),
                video("ccccccccccc", 300., NOW - 800),
            ],
            youtube_info: info,
            ..Default::default()
        }
    }

    #[test]
    fn each_app_gets_its_own_three_titles_in_its_own_order() {
        let sources = sources();
        // The servers' order, first three.
        assert_eq!(
            named(&titles(&sources, JELLYFIN_APP, NOW)),
            ["Episode 0", "Episode 1", "Episode 2"]
        );
        assert_eq!(named(&titles(&sources, "cdp-30", NOW)), ["On deck"]);
        assert_eq!(named(&titles(&sources, "plex", NOW)), ["On deck"]);
        // YouTube: unfinished videos, the one played last first.
        let row = titles(&sources, YOUTUBE_APP, NOW);
        assert_eq!(
            named(&row),
            [
                "Video aaaaaaaaaaa",
                "Video bbbbbbbbbbb",
                "Video ccccccccccc"
            ]
        );
        assert_eq!(
            row[0].1.action,
            Some(Action::YouTube {
                video: "aaaaaaaaaaa".into(),
                start: 120
            })
        );
        assert!(row.iter().all(|(item, _)| item.id > 0));
    }

    #[test]
    fn apps_that_keep_no_titles_get_no_row() {
        let sources = sources();
        for app in [
            "netflix",
            "amazon",
            "com.nvidia.geforcenow",
            "com.webos.app.livetv",
        ] {
            assert!(titles(&sources, app, NOW).is_empty(), "{app}");
        }
        // Nothing unfinished: no row either.
        assert!(titles(&Sources::default(), JELLYFIN_APP, NOW).is_empty());
        assert!(titles(&Sources::default(), YOUTUBE_APP, NOW).is_empty());
    }

    #[test]
    fn youtube_videos_wait_for_their_titles_and_old_ones_drop_out() {
        let mut sources = Sources {
            youtube_local: vec![
                video("aaaaaaaaaaa", 120., NOW - 60),
                video("bbbbbbbbbbb", 120., NOW - (DAYS + 1) * 86_400),
            ],
            ..Default::default()
        };
        assert!(titles(&sources, YOUTUBE_APP, NOW).is_empty());
        for id in ["aaaaaaaaaaa", "bbbbbbbbbbb"] {
            sources.youtube_info.insert(
                id.into(),
                VideoInfo {
                    title: id.into(),
                    ..Default::default()
                },
            );
        }
        assert_eq!(named(&titles(&sources, YOUTUBE_APP, NOW)), ["aaaaaaaaaaa"]);
        // The account's history has no times: YouTube's own order keeps them.
        sources.youtube_account = vec![Video {
            percent: Some(0.5),
            ..video("ccccccccccc", 0., 0)
        }];
        sources.youtube_info.insert(
            "ccccccccccc".into(),
            VideoInfo {
                title: "ccccccccccc".into(),
                ..Default::default()
            },
        );
        assert_eq!(
            named(&titles(&sources, YOUTUBE_APP, NOW)),
            ["ccccccccccc", "aaaaaaaaaaa"]
        );
    }

    #[test]
    fn video_links_start_where_it_stopped() {
        assert_eq!(
            youtube_params("aaaaaaaaaaa", 95),
            serde_json::json!({"contentTarget": "v=aaaaaaaaaaa&t=95"})
        );
        assert_eq!(
            youtube_params("aaaaaaaaaaa", 0),
            serde_json::json!({"contentTarget": "v=aaaaaaaaaaa"})
        );
    }

    #[test]
    fn this_tvs_record_and_the_account_merge_by_video() {
        let local = [video("aaaaaaaaaaa", 120., NOW - 100)];
        let account = [
            Video {
                percent: Some(0.5),
                ..video("aaaaaaaaaaa", 0., NOW - 50)
            },
            video("bbbbbbbbbbb", 0., NOW - 10),
        ];
        let merged = merge_videos(&local, &account);
        // The account's order, this TV's exact position.
        assert_eq!(merged[0].id, "aaaaaaaaaaa");
        assert_eq!((merged[0].position, merged[0].at), (120., NOW - 50));
        assert_eq!(merged[1].id, "bbbbbbbbbbb");
        // Without an account, this TV's record, newest first.
        let local = [
            video("bbbbbbbbbbb", 1., NOW - 200),
            video("aaaaaaaaaaa", 1., NOW - 100),
        ];
        assert_eq!(merge_videos(&local, &[])[0].id, "aaaaaaaaaaa");
    }

    #[test]
    fn iso_times_from_servers() {
        assert_eq!(iso_seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            iso_seconds("2026-12-04T20:31:12.0000000Z"),
            Some(1_796_416_272)
        );
        assert_eq!(iso_seconds("not a date"), None);
    }

    #[test]
    fn litefin_shows_the_jellyfin_servers_titles_and_opens_them_itself() {
        let mut sources = Sources {
            jellyfin: jellyfin(3, NOW - 7_200),
            ..Default::default()
        };
        sources.jellyfin[0].1.tmdb = Some((603, "movie"));
        sources.jellyfin[1].1.tmdb = Some((1399, "tv"));
        sources.jellyfin[1].1.item = Some("ep-s1e3".into());
        let row = titles(&sources, LITEFIN_APP, NOW);
        let actions: Vec<Option<Action>> = row.iter().map(|(_, m)| m.action.clone()).collect();
        assert_eq!(
            actions,
            [
                Some(Action::Litefin {
                    tmdb: 603,
                    kind: "movie",
                    title: "Episode 0".into(),
                    item: None,
                }),
                // The episode itself goes along, for a Litefin that plays it.
                Some(Action::Litefin {
                    tmdb: 1399,
                    kind: "tv",
                    title: "Episode 1".into(),
                    item: Some("ep-s1e3".into()),
                }),
                // No TMDB id: Splendid's own title page.
                None,
            ]
        );
        assert_eq!(row[0].1.app, "Litefin");
        assert_eq!(row[2].1.app, "Jellyfin");
        // In Jellyfin's own row they open Splendid's title pages.
        assert!(
            titles(&sources, JELLYFIN_APP, NOW)
                .iter()
                .all(|(_, m)| m.action.is_none())
        );
    }

    #[test]
    fn litefin_launch_parameters() {
        assert_eq!(
            litefin_params(603, "movie", "The Matrix", None),
            serde_json::json!({"tmdbId": 603, "mediaType": "movie", "title": "The Matrix"})
        );
        // The episode to play from where it stopped; a Litefin without itemId still has the TMDB id.
        assert_eq!(
            litefin_params(1399, "tv", "Game of Thrones", Some("0123abcd")),
            serde_json::json!({
                "tmdbId": 1399,
                "mediaType": "tv",
                "title": "Game of Thrones",
                "itemId": "0123abcd",
                "play": true
            })
        );
    }

    #[test]
    fn card_ids_do_not_collide_with_jellyfin_or_plex() {
        let id = card_id("youtube:aaaaaaaaaaa");
        assert!(owns(id));
        assert!(!owns(crate::jellyfin::card_id("x")));
        assert!(!owns(crate::plex::card_id("x")));
    }
}
