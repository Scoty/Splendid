//! Optional YouTube sign-in for Continue watching: the account's watch history, with how far each
//! video got, from every device the person watches on.
//!
//! YouTube has no public API for this. Splendid signs in the way the TV's own YouTube app does
//! (a device code entered at google.com/device) and asks for the history the same way. The app's
//! OAuth client is read from youtube.com/tv when signing in, as open-source YouTube clients do;
//! it is never part of Splendid. This is unofficial: YouTube can change or block it at any time,
//! and the setting says so. Tokens stay on the TV and are never logged.
use crate::continue_watching::{Video, valid_video};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

const SCOPE: &str = "http://gdata.youtube.com https://www.googleapis.com/auth/youtube-paid-content";
const USER_AGENT: &str = "Mozilla/5.0 (ChromiumStylePlatform) Cobalt/Version";
const CLIENT_VERSION: &str = "7.20260311.12.00";

/// A signed-in account. Kept in preferences on the TV only.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Account {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    #[serde(skip)]
    pub access_token: String,
    #[serde(skip)]
    pub expires: Option<Instant>,
}

impl Account {
    pub fn linked(&self) -> bool {
        !self.refresh_token.is_empty() && !self.client_id.is_empty()
    }
}

pub enum Command {
    /// Start a sign-in: shows a code to enter at the address given.
    Link,
    Cancel,
    History(Account),
}

pub enum Response {
    Code {
        code: String,
        url: String,
    },
    Linked(Account),
    Failed(String),
    /// Watch history (newest first) with titles, and the account with a fresh access token.
    History(Vec<(Video, crate::continue_watching::VideoInfo)>, Account),
}

pub struct Service {
    sender: Mutex<mpsc::Sender<Command>>,
    pub receiver: Mutex<mpsc::Receiver<Response>>,
}

static ATTEMPT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Service {
    pub fn new() -> Self {
        let (sender, commands) = mpsc::channel::<Command>();
        let (reply, receiver) = mpsc::channel();
        std::thread::Builder::new()
            .name("youtube-account".into())
            .spawn(move || {
                for command in commands {
                    match command {
                        Command::Link => {
                            let attempt =
                                ATTEMPT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                            let reply = reply.clone();
                            std::thread::spawn(move || link(&reply, attempt));
                        }
                        Command::Cancel => {
                            ATTEMPT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        }
                        Command::History(account) => {
                            let _ = reply.send(match history(account) {
                                Ok((videos, account)) => Response::History(videos, account),
                                Err(e) => Response::Failed(e),
                            });
                        }
                    }
                }
            })
            .expect("youtube account thread");
        Self {
            sender: Mutex::new(sender),
            receiver: Mutex::new(receiver),
        }
    }

    pub fn send(&self, command: Command) {
        let _ = self.sender.lock().unwrap().send(command);
    }
}

fn base() -> String {
    #[cfg(debug_assertions)]
    if let Ok(base) = std::env::var("SPLENDID_YOUTUBE_BASE") {
        return base;
    }
    "https://www.youtube.com".into()
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .build()
        .into()
}

fn read(mut response: ureq::http::Response<ureq::Body>, limit: u64) -> Result<Vec<u8>, String> {
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

fn post_json(agent: &ureq::Agent, url: &str, body: &Value) -> Result<Value, String> {
    let response = agent
        .post(url)
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&read(response, 256 * 1024)?).map_err(|e| e.to_string())
}

/// The YouTube TV app's OAuth client, as its page script carries it:
/// `clientId:"…",<name>:"<secret>"`.
pub fn client_identity(script: &str) -> Option<(String, String)> {
    let start = script.find("clientId:\"")? + "clientId:\"".len();
    let id_end = start + script[start..].find('"')?;
    let id = &script[start..id_end];
    let rest = &script[id_end + 1..];
    let colon = rest.find(":\"")?;
    if rest[..colon].contains('"') {
        return None;
    }
    let secret_start = colon + 2;
    let secret = &rest[secret_start..secret_start + rest[secret_start..].find('"')?];
    let fine = |s: &str| {
        !s.is_empty()
            && s.len() < 200
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    (fine(id) && fine(secret)).then(|| (id.to_owned(), secret.to_owned()))
}

/// The page's `<script id="base-js" src="…">`.
pub fn base_script(page: &str) -> Option<String> {
    let tag = page.find("id=\"base-js\"")?;
    let open = page[..tag].rfind("<script")?;
    let close = tag + page[tag..].find('>')?;
    let src = &page[open..close];
    let start = src.find("src=\"")? + 5;
    let end = start + src[start..].find('"')?;
    Some(src[start..end].to_owned())
}

fn client(agent: &ureq::Agent) -> Result<(String, String), String> {
    let base = base();
    let page = agent
        .get(&format!("{base}/tv"))
        .header("Referer", "https://www.youtube.com/tv")
        .header("Accept-Language", "en-US")
        .call()
        .map_err(|e| e.to_string())?;
    let page = String::from_utf8_lossy(&read(page, 4 * 1024 * 1024)?).into_owned();
    let script = base_script(&page).ok_or("YouTube's TV page has changed")?;
    let script = if script.starts_with("http") {
        script
    } else {
        format!("{base}{script}")
    };
    let script = agent.get(&script).call().map_err(|e| e.to_string())?;
    let script = String::from_utf8_lossy(&read(script, 16 * 1024 * 1024)?).into_owned();
    client_identity(&script).ok_or_else(|| "YouTube's TV app has changed".to_owned())
}

fn link(reply: &mpsc::Sender<Response>, attempt: u64) {
    let current = || ATTEMPT.load(std::sync::atomic::Ordering::SeqCst) == attempt;
    let fail = |why: String| {
        if current() {
            let _ = reply.send(Response::Failed(why));
        }
    };
    let agent = agent();
    let (client_id, client_secret) = match client(&agent) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let code = match post_json(
        &agent,
        &format!("{}/o/oauth2/device/code", base()),
        &json!({
            "client_id": client_id,
            "scope": SCOPE,
            "device_id": crate::phone_link::random_hex(),
            "device_model": "ytlr::",
        }),
    ) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let (Some(device_code), Some(user_code)) =
        (code["device_code"].as_str(), code["user_code"].as_str())
    else {
        return fail("YouTube did not give a sign-in code".into());
    };
    let url = code["verification_url"]
        .as_str()
        .unwrap_or("https://www.google.com/device")
        .to_owned();
    let interval = Duration::from_secs(code["interval"].as_u64().unwrap_or(5).clamp(2, 30));
    let until = Instant::now() + Duration::from_secs(code["expires_in"].as_u64().unwrap_or(1800));
    if !current() {
        return;
    }
    let _ = reply.send(Response::Code {
        code: user_code.to_owned(),
        url,
    });
    while current() && Instant::now() < until {
        std::thread::sleep(interval);
        if !current() {
            return;
        }
        let Ok(token) = post_json(
            &agent,
            &format!("{}/o/oauth2/token", base()),
            &json!({
                "client_id": client_id,
                "client_secret": client_secret,
                "code": device_code,
                "grant_type": "http://oauth.net/grant_type/device/1.0",
            }),
        ) else {
            continue;
        };
        match token["error"].as_str() {
            Some("authorization_pending" | "slow_down") => continue,
            Some("access_denied") => return fail("Sign-in was declined".into()),
            Some("expired_token") => return fail("The code expired. Get a new one".into()),
            Some(_) => return fail("YouTube refused the sign-in".into()),
            None => {}
        }
        let Some(refresh) = token["refresh_token"].as_str().filter(|t| !t.is_empty()) else {
            return fail("YouTube refused the sign-in".into());
        };
        if current() {
            let _ = reply.send(Response::Linked(Account {
                client_id: client_id.clone(),
                client_secret: client_secret.clone(),
                refresh_token: refresh.to_owned(),
                access_token: token["access_token"].as_str().unwrap_or("").to_owned(),
                expires: token["expires_in"]
                    .as_u64()
                    .map(|s| Instant::now() + Duration::from_secs(s.saturating_sub(60))),
            }));
        }
        return;
    }
    fail("The code expired. Get a new one".into());
}

fn fresh(agent: &ureq::Agent, mut account: Account) -> Result<Account, String> {
    if !account.access_token.is_empty() && account.expires.is_some_and(|e| Instant::now() < e) {
        return Ok(account);
    }
    let token = post_json(
        agent,
        &format!("{}/o/oauth2/token", base()),
        &json!({
            "client_id": account.client_id,
            "client_secret": account.client_secret,
            "refresh_token": account.refresh_token,
            "grant_type": "refresh_token",
        }),
    )?;
    let access = token["access_token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or("YouTube sign-in has expired. Sign in again")?;
    account.access_token = access.to_owned();
    account.expires = token["expires_in"]
        .as_u64()
        .map(|s| Instant::now() + Duration::from_secs(s.saturating_sub(60)));
    Ok(account)
}

fn history(
    account: Account,
) -> Result<(Vec<(Video, crate::continue_watching::VideoInfo)>, Account), String> {
    let agent = agent();
    let account = fresh(&agent, account)?;
    let response = agent
        .post(&format!("{}/youtubei/v1/browse?prettyPrint=false", base()))
        .header("Content-Type", "application/json")
        .header("Authorization", &format!("Bearer {}", account.access_token))
        .send(
            json!({
                "context": {"client": {"clientName": "TVHTML5", "clientVersion": CLIENT_VERSION,
                                        "hl": "en", "gl": "US"}},
                "browseId": "FEhistory",
            })
            .to_string(),
        )
        .map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("YouTube history: HTTP {}", response.status()));
    }
    let value: Value =
        serde_json::from_slice(&read(response, 8 * 1024 * 1024)?).map_err(|e| e.to_string())?;
    Ok((parse_history(&value), account))
}

/// Videos of a TV history answer, newest first: every `tileRenderer` that opens a video, with
/// its title, channel, length and the watched share YouTube draws on its thumbnail. Times are
/// unknown (0): the app's own record orders the row.
pub fn parse_history(value: &Value) -> Vec<(Video, crate::continue_watching::VideoInfo)> {
    let mut tiles = vec![];
    collect_tiles(value, &mut tiles, 0);
    let mut out: Vec<(Video, crate::continue_watching::VideoInfo)> = vec![];
    for tile in tiles {
        let endpoint = &tile["onSelectCommand"]["watchEndpoint"];
        let Some(id) = endpoint["videoId"].as_str().filter(|id| valid_video(id)) else {
            continue;
        };
        if out.iter().any(|(v, _)| v.id == id) {
            continue;
        }
        let header = &tile["header"]["tileHeaderRenderer"];
        let overlays = header["thumbnailOverlays"].as_array();
        let percent = overlays.and_then(|o| {
            o.iter().find_map(|x| {
                x["thumbnailOverlayResumePlaybackRenderer"]["percentDurationWatched"].as_f64()
            })
        });
        let duration = overlays
            .and_then(|o| {
                o.iter().find_map(|x| {
                    x["thumbnailOverlayTimeStatusRenderer"]["text"]["simpleText"].as_str()
                })
            })
            .and_then(clock_seconds)
            .unwrap_or(0.);
        let share = percent.map(|p| (p / 100.).clamp(0., 1.));
        let meta = &tile["metadata"]["tileMetadataRenderer"];
        let title = text(&meta["title"]);
        if title.is_empty() {
            continue;
        }
        let channel = meta["lines"]
            .as_array()
            .and_then(|lines| lines.first())
            .map(|line| {
                line["lineRenderer"]["items"]
                    .as_array()
                    .and_then(|items| items.first())
                    .map(|item| text(&item["lineItemRenderer"]["text"]))
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        out.push((
            Video {
                id: id.to_owned(),
                position: endpoint["startTimeSeconds"]
                    .as_f64()
                    .or_else(|| share.map(|s| s * duration))
                    .unwrap_or(0.),
                duration,
                at: 0,
                percent: share.map(|s| s as f32),
            },
            crate::continue_watching::VideoInfo {
                title: title.chars().take(200).collect(),
                channel: channel.chars().take(100).collect(),
                thumb: None,
            },
        ));
    }
    out
}

fn collect_tiles<'a>(value: &'a Value, out: &mut Vec<&'a Value>, depth: usize) {
    if depth > 40 || out.len() >= 200 {
        return;
    }
    match value {
        Value::Object(map) => {
            if let Some(tile) = map.get("tileRenderer") {
                out.push(tile);
            }
            for v in map.values() {
                collect_tiles(v, out, depth + 1);
            }
        }
        Value::Array(list) => {
            for v in list {
                collect_tiles(v, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn text(value: &Value) -> String {
    value["simpleText"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| {
            value["runs"]
                .as_array()
                .map(|runs| runs.iter().filter_map(|r| r["text"].as_str()).collect())
                .unwrap_or_default()
        })
}

/// "1:02:03" or "3:25" → seconds.
fn clock_seconds(text: &str) -> Option<f64> {
    let mut total = 0.;
    for part in text.trim().split(':') {
        total = total * 60. + part.trim().parse::<u32>().ok()? as f64;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tv_apps_client_is_read_from_its_page_and_script() {
        let page = r#"<html><script nonce="x" id="base-js" src="/s/_/ytlr/_/js/k=ytlr.en.abc/base.js"></script>"#;
        assert_eq!(
            base_script(page).as_deref(),
            Some("/s/_/ytlr/_/js/k=ytlr.en.abc/base.js")
        );
        let script =
            r#"a={x:1};b={clientId:"12345-abc.apps.googleusercontent.com",Zx:"SeCrEt-123"};"#;
        assert_eq!(
            client_identity(script),
            Some((
                "12345-abc.apps.googleusercontent.com".into(),
                "SeCrEt-123".into()
            ))
        );
        assert_eq!(client_identity(r#"clientId:"id","x":"y""#), None);
        assert_eq!(client_identity("nothing here"), None);
    }

    #[test]
    fn history_tiles_become_videos_with_their_share_watched() {
        let tile = |id: &str, title: &str, percent: Option<u32>| {
            let mut overlays = vec![json!({"thumbnailOverlayTimeStatusRenderer":
                {"text": {"simpleText": "10:00"}}})];
            if let Some(p) = percent {
                overlays.insert(
                    0,
                    json!({"thumbnailOverlayResumePlaybackRenderer":
                    {"percentDurationWatched": p}}),
                );
            }
            json!({"tileRenderer": {
                "header": {"tileHeaderRenderer": {"thumbnailOverlays": overlays}},
                "metadata": {"tileMetadataRenderer": {
                    "title": {"simpleText": title},
                    "lines": [{"lineRenderer": {"items": [{"lineItemRenderer":
                        {"text": {"runs": [{"text": "A channel"}]}}}]}}]}},
                "onSelectCommand": {"watchEndpoint": {"videoId": id}}}})
        };
        let answer = json!({"contents": {"tvBrowseRenderer": {"content": {"sectionListRenderer":
        {"contents": [{"shelfRenderer": {"content": {"horizontalListRenderer": {"items": [
            tile("aaaaaaaaaaa", "First", Some(40)),
            tile("bbbbbbbbbbb", "Second", None),
            tile("aaaaaaaaaaa", "First again", Some(10)),
            tile("../bad", "Bad", Some(5)),
        ]}}}}]}}}}});
        let videos = parse_history(&answer);
        assert_eq!(videos.len(), 2);
        let (first, info) = &videos[0];
        assert_eq!(first.id, "aaaaaaaaaaa");
        assert_eq!(first.percent, Some(0.4));
        assert_eq!((first.position, first.duration), (240., 600.));
        assert_eq!(info.title, "First");
        assert_eq!(info.channel, "A channel");
        assert!(first.unfinished() && !videos[1].0.unfinished());
        assert_eq!(clock_seconds("1:02:03"), Some(3723.));
    }
}
