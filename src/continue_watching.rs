//! Home's Continue watching row across apps: what is unfinished, app by app, the app used most
//! recently first and at most three titles each.
//!
//! - Jellyfin and Plex give their unfinished titles (their servers' resume lists). When Litefin
//!   (a Jellyfin app) was used more recently than Jellyfin through Splendid, Jellyfin's titles open
//!   in Litefin at that title (its launch parameters take a TMDB id).
//! - YouTube's come from the TV's own YouTube app, recorded by the root helper as a linked
//!   remote would see them (`/var/lib/splendid/youtube.json`), and from the user's YouTube
//!   history when they signed in (Settings › System › Continue watching).
//! - Other streaming apps (Netflix, Prime Video, Disney+, Max, SkyShowtime, Apple TV…) share
//!   nothing about what was watched, so each shows as one card that opens the app, where its own
//!   continue-watching row is on the first screen.
//!
//! "Used most recently" comes from the root helper, which notes the app in front once it has
//! been there a minute (`/var/lib/splendid/played.json`), and from Splendid itself: what it
//! launched and what it played. Without root only the latter is known.
use crate::stacks::{CardShape, StackConfig, StackItem};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// The row's index where other rows have their `preferences.stacks` index.
pub const STACK: usize = usize::MAX;
/// Titles per app.
pub const PER_APP: usize = 3;
/// Apps not used for this long drop out of the row.
pub const DAYS: u64 = 30;
pub const SOURCE: &str = "continue";
/// Rows on Settings › System › Continue watching, top to bottom.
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
pub const PLEX_APP: &str = "cdp-30";
pub const YOUTUBE_APP: &str = "youtube.leanback.v4";

/// What a card does when chosen (Jellyfin and Plex cards open their title page instead).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    App(String),
    /// A YouTube video in the TV's YouTube app, from this many seconds in.
    YouTube {
        video: String,
        start: u64,
    },
    /// A Jellyfin title in Litefin, which opens it on its details page.
    Litefin {
        tmdb: u64,
        /// "movie" or "tv".
        kind: &'static str,
        title: String,
    },
}

/// What a card shows besides its picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    /// The app it is in, as people call it ("YouTube").
    pub app: String,
    /// Watched share, 0–1.
    pub progress: Option<f32>,
    /// Set for cards that launch an app (YouTube videos, app cards).
    pub action: Option<Action>,
    /// App cards: the installed app's id, drawn as its tile.
    pub app_id: Option<String>,
    /// Second line ("S1 · E3", a channel name).
    pub detail: String,
    /// When it was last played, where the source knows (seconds since 1970).
    pub at: u64,
    /// Jellyfin titles: the TMDB id and kind ("movie", "tv") Litefin opens them by.
    pub tmdb: Option<(u64, &'static str)>,
}

const TAG: i64 = 1 << 50;

/// Stable ids for YouTube and app cards (Jellyfin and Plex cards keep theirs).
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
    pub jellyfin: Vec<(StackItem, Meta)>,
    pub plex: Vec<(StackItem, Meta)>,
    /// The root helper's record of apps in front.
    pub played: BTreeMap<String, u64>,
    /// Videos the TV's YouTube app played (root helper).
    pub youtube_local: Vec<Video>,
    /// The signed-in account's history.
    pub youtube_account: Vec<Video>,
    pub youtube_info: HashMap<String, VideoInfo>,
}

/// Rebuilds the row from what has arrived so far.
pub fn rebuild(state: &mut crate::state::State) {
    let sources = &state.continue_sources;
    let mut used = sources.played.clone();
    for (key, at) in &state.preferences.played {
        let slot = used.entry(key.clone()).or_default();
        *slot = (*slot).max(*at);
    }
    let apps = state
        .inventory
        .apps
        .iter()
        .filter(|a| a.category == "Streaming")
        .map(|a| App {
            id: &a.id,
            title: &a.title,
        })
        .collect();
    let inputs = Inputs {
        apps,
        used,
        jellyfin: if state.addon_on(crate::addons::Addon::Jellyfin) {
            sources.jellyfin.clone()
        } else {
            vec![]
        },
        plex: if state.addon_on(crate::addons::Addon::Plex) {
            sources.plex.clone()
        } else {
            vec![]
        },
        youtube: merge_videos(&sources.youtube_local, &sources.youtube_account),
        youtube_info: sources.youtube_info.clone(),
        now: now(),
    };
    let row = build(&inputs);
    state.continue_meta = row
        .iter()
        .map(|(item, meta)| (item.id, meta.clone()))
        .collect();
    state.continue_items = row.into_iter().map(|(item, _)| item).collect();
    state.dirty = true;
}

/// Videos whose title and thumbnail are still unknown.
pub fn missing_info(state: &crate::state::State) -> Vec<(String, Option<VideoInfo>)> {
    let sources = &state.continue_sources;
    merge_videos(&sources.youtube_local, &sources.youtube_account)
        .into_iter()
        .filter(|v| v.unfinished() && !sources.youtube_info.contains_key(&v.id))
        .map(|v| (v.id, None))
        .take(PER_APP * 2)
        .collect()
}

/// An installed streaming app.
pub struct App<'a> {
    pub id: &'a str,
    pub title: &'a str,
}

/// Everything the row is made from.
#[derive(Default)]
pub struct Inputs<'a> {
    /// Installed streaming apps (Apps › Streaming), in any order.
    pub apps: Vec<App<'a>>,
    /// appId or source ("jellyfin", "plex") → when last used (seconds since 1970).
    pub used: BTreeMap<String, u64>,
    pub jellyfin: Vec<(StackItem, Meta)>,
    pub plex: Vec<(StackItem, Meta)>,
    pub youtube: Vec<Video>,
    pub youtube_info: HashMap<String, VideoInfo>,
    pub now: u64,
}

/// Apps that never get a card: Live TV, inputs and Splendid's own.
fn excluded(id: &str) -> bool {
    id.starts_with("com.webos.")
        || id.starts_with("com.lge.")
        || id.starts_with("uk.scoty.splendid")
}

/// The row, most recently used app first.
pub fn build(inputs: &Inputs) -> Vec<(StackItem, Meta)> {
    let recent = |t: u64| t > 0 && inputs.now.saturating_sub(t) <= DAYS * 86_400;
    let used = |keys: &[&str]| {
        keys.iter()
            .filter_map(|k| inputs.used.get(*k))
            .copied()
            .max()
    };
    let installed = |id: &str| inputs.apps.iter().find(|a| a.id == id);
    let app_card = |id: &str| -> Option<(StackItem, Meta)> {
        let app = installed(id)?;
        Some((
            StackItem {
                title: app.title.to_owned(),
                poster: None,
                id: card_id(&format!("app:{id}")),
            },
            Meta {
                app: app.title.to_owned(),
                action: Some(Action::App(id.to_owned())),
                app_id: Some(id.to_owned()),
                ..Default::default()
            },
        ))
    };
    let mut groups: Vec<(u64, Vec<(StackItem, Meta)>)> = vec![];

    // Jellyfin titles go to Litefin when that is the Jellyfin app used last.
    let litefin_at = used(&[LITEFIN_APP]).unwrap_or(0);
    let in_litefin = installed(LITEFIN_APP).is_some()
        && litefin_at > 0
        && litefin_at >= used(&["jellyfin", JELLYFIN_APP]).unwrap_or(0);
    for (keys, app, items) in [
        (
            &["jellyfin", JELLYFIN_APP, LITEFIN_APP][..],
            if in_litefin {
                LITEFIN_APP
            } else {
                JELLYFIN_APP
            },
            &inputs.jellyfin,
        ),
        (&["plex", PLEX_APP][..], PLEX_APP, &inputs.plex),
    ] {
        let at = used(keys)
            .unwrap_or(0)
            .max(items.iter().map(|(_, m)| m.at).max().unwrap_or(0));
        if !items.is_empty() {
            // Unfinished titles show even when the app was used through another device.
            let cards = items.iter().take(PER_APP).cloned();
            groups.push((
                at,
                if app == LITEFIN_APP {
                    cards.map(in_litefin_card).collect()
                } else {
                    cards.collect()
                },
            ));
        } else if recent(at)
            && let Some(card) = app_card(app)
        {
            groups.push((at, vec![card]));
        }
    }

    let videos: Vec<&Video> = inputs.youtube.iter().filter(|v| v.unfinished()).collect();
    let youtube_at = used(&[YOUTUBE_APP])
        .unwrap_or(0)
        .max(videos.iter().map(|v| v.at).max().unwrap_or(0));
    if recent(youtube_at) {
        let cards: Vec<(StackItem, Meta)> = videos
            .iter()
            .filter_map(|v| {
                let info = inputs.youtube_info.get(&v.id)?;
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
                            video: v.id.clone(),
                            start: v.position.max(0.) as u64,
                        }),
                        app_id: None,
                        detail: info.channel.clone(),
                        at: v.at,
                        tmdb: None,
                    },
                ))
            })
            .take(PER_APP)
            .collect();
        if !cards.is_empty() {
            groups.push((youtube_at, cards));
        } else if let Some(card) = app_card(YOUTUBE_APP) {
            groups.push((youtube_at, vec![card]));
        }
    }

    for app in &inputs.apps {
        if excluded(app.id) || [JELLYFIN_APP, LITEFIN_APP, PLEX_APP, YOUTUBE_APP].contains(&app.id)
        {
            continue;
        }
        let at = used(&[app.id]).unwrap_or(0);
        if recent(at)
            && let Some(card) = app_card(app.id)
        {
            groups.push((at, vec![card]));
        }
    }

    groups.sort_by_key(|g| std::cmp::Reverse(g.0));
    groups.into_iter().flat_map(|(_, cards)| cards).collect()
}

/// A Jellyfin card that opens in Litefin (one without a TMDB id keeps Splendid's title page).
fn in_litefin_card((item, mut meta): (StackItem, Meta)) -> (StackItem, Meta) {
    if let Some((tmdb, kind)) = meta.tmdb {
        meta.app = "Litefin".into();
        meta.action = Some(Action::Litefin {
            tmdb,
            kind,
            title: item.title.clone(),
        });
    }
    (item, meta)
}

/// Litefin's launch parameters for a title (`LaunchTargetManager.js` in Litefin).
pub fn litefin_params(tmdb: u64, kind: &str, title: &str) -> serde_json::Value {
    serde_json::json!({ "tmdbId": tmdb, "mediaType": kind, "title": title })
}

/// Where the root helper keeps what it recorded.
pub fn state_dir(webos: bool) -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SPLENDID_STATE_DIR") {
        return Some(dir.into());
    }
    webos.then(|| PathBuf::from("/var/lib/splendid"))
}

/// The helper's record of apps in front (appId → seconds since 1970).
pub fn read_played(dir: Option<&Path>) -> BTreeMap<String, u64> {
    read_json(dir, "played.json")
        .and_then(|v| serde_json::from_value(v["apps"].clone()).ok())
        .unwrap_or_default()
}

/// The helper's record of videos the TV's YouTube app played.
pub fn read_youtube(dir: Option<&Path>) -> Vec<Video> {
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

/// The TV YouTube app's launch parameters for a video from `start` seconds. Without the `v=`
/// prefix: newer YouTube app versions refuse it (Home Assistant users, 2025).
pub fn youtube_params(video: &str, start: u64) -> serde_json::Value {
    let target = if start > 0 {
        format!("{video}&t={start}")
    } else {
        video.to_owned()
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

    #[test]
    fn apps_come_in_the_order_they_were_last_used_with_three_titles_each() {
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
        let inputs = Inputs {
            apps: vec![
                App {
                    id: "netflix",
                    title: "Netflix",
                },
                App {
                    id: "amazon",
                    title: "Prime Video",
                },
                App {
                    id: YOUTUBE_APP,
                    title: "YouTube",
                },
                App {
                    id: "com.webos.app.livetv",
                    title: "Live TV",
                },
                App {
                    id: "com.disney.disneyplus-prod",
                    title: "Disney+",
                },
            ],
            used: BTreeMap::from([
                ("netflix".into(), NOW - 3_600),
                ("amazon".into(), NOW - 60),
                ("com.webos.app.livetv".into(), NOW),
                // Used long ago: not in the row.
                ("com.disney.disneyplus-prod".into(), NOW - 40 * 86_400),
            ]),
            jellyfin: jellyfin(5, NOW - 7_200),
            youtube: vec![
                video("aaaaaaaaaaa", 120., NOW - 600),
                video("bbbbbbbbbbb", 30., NOW - 700),
                // Finished: left out.
                video("eeeeeeeeeee", 590., NOW - 650),
                video("ccccccccccc", 300., NOW - 800),
                video("ddddddddddd", 200., NOW - 900),
            ],
            youtube_info: info,
            now: NOW,
            ..Default::default()
        };
        let row = build(&inputs);
        let names: Vec<(&str, &str)> = row
            .iter()
            .map(|(item, meta)| (meta.app.as_str(), item.title.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Prime Video", "Prime Video"),
                ("YouTube", "Video aaaaaaaaaaa"),
                ("YouTube", "Video bbbbbbbbbbb"),
                ("YouTube", "Video ccccccccccc"),
                ("Netflix", "Netflix"),
                ("Jellyfin", "Episode 0"),
                ("Jellyfin", "Episode 1"),
                ("Jellyfin", "Episode 2"),
            ]
        );
        // Videos open in YouTube at their position; apps open as they are.
        assert_eq!(
            row[1].1.action,
            Some(Action::YouTube {
                video: "aaaaaaaaaaa".into(),
                start: 120
            })
        );
        assert_eq!(row[0].1.action, Some(Action::App("amazon".into())));
        assert!(row.iter().all(|(item, _)| item.id > 0));
    }

    #[test]
    fn youtube_without_titles_yet_is_an_app_card() {
        let inputs = Inputs {
            apps: vec![App {
                id: YOUTUBE_APP,
                title: "YouTube",
            }],
            youtube: vec![video("aaaaaaaaaaa", 120., NOW - 60)],
            now: NOW,
            ..Default::default()
        };
        let row = build(&inputs);
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].1.app_id.as_deref(), Some(YOUTUBE_APP));
    }

    #[test]
    fn video_links_start_where_it_stopped() {
        assert_eq!(
            youtube_params("aaaaaaaaaaa", 95),
            serde_json::json!({"contentTarget": "aaaaaaaaaaa&t=95"})
        );
        assert_eq!(
            youtube_params("aaaaaaaaaaa", 0),
            serde_json::json!({"contentTarget": "aaaaaaaaaaa"})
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
    fn jellyfin_titles_open_in_litefin_when_it_is_the_jellyfin_app_used_last() {
        let mut titles = jellyfin(3, NOW - 7_200);
        titles[0].1.tmdb = Some((603, "movie"));
        titles[1].1.tmdb = Some((1399, "tv"));
        let litefin = || App {
            id: LITEFIN_APP,
            title: "Litefin",
        };
        let inputs = |apps: Vec<App<'static>>, used: &[(&str, u64)]| Inputs {
            apps,
            used: used.iter().map(|(k, t)| ((*k).to_owned(), *t)).collect(),
            jellyfin: titles.clone(),
            now: NOW,
            ..Default::default()
        };
        let actions = |row: &[(StackItem, Meta)]| -> Vec<Option<Action>> {
            row.iter().map(|(_, meta)| meta.action.clone()).collect()
        };

        let row = build(&inputs(
            vec![litefin()],
            &[(LITEFIN_APP, NOW - 60), ("jellyfin", NOW - 3_600)],
        ));
        assert_eq!(
            actions(&row),
            [
                Some(Action::Litefin {
                    tmdb: 603,
                    kind: "movie",
                    title: "Episode 0".into(),
                }),
                Some(Action::Litefin {
                    tmdb: 1399,
                    kind: "tv",
                    title: "Episode 1".into(),
                }),
                // No TMDB id: Splendid's own title page.
                None,
            ]
        );
        assert_eq!(row[0].1.app, "Litefin");
        assert_eq!(row[2].1.app, "Jellyfin");

        // Jellyfin used since, or Litefin not installed: Splendid's title pages.
        let row = build(&inputs(
            vec![litefin()],
            &[(LITEFIN_APP, NOW - 3_600), (JELLYFIN_APP, NOW - 60)],
        ));
        assert_eq!(actions(&row), [None, None, None]);
        let row = build(&inputs(vec![], &[(LITEFIN_APP, NOW - 60)]));
        assert_eq!(actions(&row), [None, None, None]);
    }

    #[test]
    fn litefin_without_unfinished_titles_is_one_app_card() {
        let inputs = Inputs {
            apps: vec![
                App {
                    id: LITEFIN_APP,
                    title: "Litefin",
                },
                App {
                    id: JELLYFIN_APP,
                    title: "Jellyfin",
                },
            ],
            used: BTreeMap::from([(LITEFIN_APP.into(), NOW - 60)]),
            now: NOW,
            ..Default::default()
        };
        let row = build(&inputs);
        assert_eq!(row.len(), 1);
        assert_eq!(row[0].1.action, Some(Action::App(LITEFIN_APP.into())));
    }

    #[test]
    fn litefin_launch_parameters() {
        assert_eq!(
            litefin_params(603, "movie", "The Matrix"),
            serde_json::json!({"tmdbId": 603, "mediaType": "movie", "title": "The Matrix"})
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
