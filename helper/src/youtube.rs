//! `splendid-helper youtube`: while the TV's YouTube app is in front, listen to it the way a
//! phone does when it is linked as a remote (YouTube's "lounge"), and remember the videos it
//! plays with how far they got, for Home's Continue watching row. Nothing is sent to YouTube but
//! the link itself; no Google account is used.
//!
//! The TV's YouTube screen is found through DIAL on this TV (as casting apps do) or, failing
//! that, from a "Link with TV code" the user types in Splendid's settings. YouTube plays no Short
//! while a remote is linked and offers to disconnect it; Disconnect there keeps this away until
//! YouTube is opened again ([`Follow`]). Written from the
//! lounge protocol as documented by open-source remotes (pyytlounge, iSponsorBlockTV); no code
//! from them is used.
use crate::Result;
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;
use std::net::{IpAddr, UdpSocket};
use std::time::{Duration, Instant};

/// Videos played on this TV, newest first (read by the launcher; ids and positions only).
pub const VIDEOS: &str = "/var/lib/splendid/youtube.json";
/// The YouTube screen of this TV, once found.
const SCREEN: &str = "/var/lib/splendid/youtube-screen";
/// A "Link with TV code" typed in Splendid's settings (12 digits), picked up and removed.
pub const CODE: &str = "/var/run/splendid/inbox/youtube-code";
pub const APP: &str = "youtube.leanback.v4";
const LOUNGE: &str = "https://www.youtube.com/api/lounge";
/// The Origin sent to the TV's DIAL server, as YouTube's own web sender sends it.
const DIAL_ORIGIN: &str = "https://www.youtube.com";
const NAME: &str = "Splendid";
/// Videos remembered.
const KEEP: usize = 50;
/// While a video plays, its position is saved at most this often.
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// What the lounge gives as the reason when Disconnect was pressed on the TV.
const BY_USER: &str = "disconnectedByUserScreenInitiated";
/// The follower's exit status after that.
pub const DISCONNECTED: i32 = 10;
/// YouTube counts as closed once it has been out of the front this long (ms): a look at Home and
/// back is the same visit.
const AWAY: u64 = 60_000;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Video {
    pub id: String,
    /// Seconds watched.
    pub position: f64,
    /// Seconds long (0 when unknown).
    pub duration: f64,
    /// When it last played (seconds since 1970).
    pub at: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Videos {
    #[serde(default)]
    pub videos: Vec<Video>,
}

/// YouTube video ids: 11 characters of the URL-safe base64 alphabet.
pub fn valid_video(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_screen(id: &str) -> bool {
    (8..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_code(code: &str) -> bool {
    (8..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit())
}

/// The lounge's stream: `<length>\n<JSON array of length bytes>` chunks, one after another.
/// Feeds bytes in; returns each complete chunk's events.
#[derive(Default)]
pub struct Chunks {
    buffer: Vec<u8>,
}

impl Chunks {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Value> {
        self.buffer.extend_from_slice(bytes);
        let mut out = vec![];
        loop {
            // Skip blank lines between chunks.
            while self.buffer.first().is_some_and(u8::is_ascii_whitespace) {
                self.buffer.remove(0);
            }
            let Some(newline) = self.buffer.iter().position(|b| *b == b'\n') else {
                break;
            };
            let Some(length) = std::str::from_utf8(&self.buffer[..newline])
                .ok()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .filter(|n| *n <= 1024 * 1024)
            else {
                // Not a length line: the stream is not what we expect; drop it.
                self.buffer.clear();
                break;
            };
            let start = newline + 1;
            if self.buffer.len() < start + length {
                break;
            }
            let chunk: Vec<u8> = self.buffer.drain(..start + length).skip(start).collect();
            if let Ok(Value::Array(events)) = serde_json::from_slice::<Value>(&chunk) {
                out.extend(events);
            }
        }
        out
    }
}

/// Session ids the lounge hands out on connect.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub sid: Option<String>,
    pub gsession: Option<String>,
    /// Last event id seen (the next poll asks for what follows).
    pub aid: i64,
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|n: &f64| n.is_finite() && *n >= 0.)
}

/// Turns lounge events into the list of videos played.
#[derive(Default)]
pub struct Recorder {
    pub videos: Videos,
    current: Option<String>,
    dirty: bool,
    /// Where a video stopped, or another video started: saved at once, not with the minute's
    /// save. Home reads the record as YouTube leaves the front, which is when it pauses.
    urgent: bool,
    saved: Option<Instant>,
}

impl Recorder {
    pub fn new(videos: Videos) -> Self {
        Self {
            videos,
            ..Default::default()
        }
    }

    /// One event: `[id, [type, args…]]`. Session events update `session`.
    pub fn event(&mut self, session: &mut Session, event: &Value, now: u64) {
        if let Some(id) = event[0].as_i64() {
            session.aid = session.aid.max(id);
        }
        let kind = event[1][0].as_str().unwrap_or("");
        let data = &event[1][1];
        match kind {
            "c" => session.sid = data.as_str().map(str::to_owned),
            "S" => session.gsession = data.as_str().map(str::to_owned),
            "nowPlaying" => {
                let id = data["videoId"].as_str().unwrap_or("");
                if !valid_video(id) {
                    return;
                }
                self.urgent |= self.current.as_deref() != Some(id);
                self.current = Some(id.to_owned());
                self.update(data, now);
            }
            "onStateChange" => self.update(data, now),
            _ => {}
        }
    }

    fn update(&mut self, data: &Value, now: u64) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let position = number(&data["currentTime"]);
        let duration = number(&data["duration"]);
        // The player's states: 1 playing, 3 buffering; anything else (2 paused, 0 ended, -1 not
        // started) means it stopped where it is.
        let state = data["state"]
            .as_str()
            .map(str::trim)
            .map(str::to_owned)
            .or_else(|| data["state"].as_i64().map(|n| n.to_string()));
        self.urgent |= state.is_some_and(|s| s != "1" && s != "3");
        let list = &mut self.videos.videos;
        let index = list.iter().position(|v| v.id == id);
        let mut video = index.map(|i| list.remove(i)).unwrap_or(Video {
            id,
            ..Default::default()
        });
        // A video that starts over keeps its old place only until it has really played.
        if let Some(p) = position.filter(|p| *p > 0.) {
            video.position = p;
        }
        if let Some(d) = duration.filter(|d| *d > 0.) {
            video.duration = d;
        }
        video.at = now;
        list.insert(0, video);
        list.truncate(KEEP);
        self.dirty = true;
    }

    /// Saves when something changed and a minute has passed, at once when a video stopped or
    /// another one started, or when `force` is set.
    pub fn save(&mut self, system: &impl System, force: bool) {
        if !self.dirty
            || (!force && !self.urgent && self.saved.is_some_and(|at| at.elapsed() < SAVE_EVERY))
        {
            return;
        }
        let _ = system::mkdir(system, crate::STATE);
        if system::write_json(system, VIDEOS, &self.videos).is_ok() {
            self.dirty = false;
            self.urgent = false;
            self.saved = Some(Instant::now());
        }
    }
}

pub fn load(system: &impl System) -> Videos {
    system::json(system, VIDEOS)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

fn agent(read: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_per_read(Some(read))
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("Splendid")
        .build()
        .into()
}

fn post_json(agent: &ureq::Agent, url: &str, form: &[(&str, &str)]) -> Result<Value> {
    let mut response = agent
        .post(url)
        .send_form(form.iter().copied())
        .map_err(|e| e.to_string())?;
    if response.status().as_u16() != 200 {
        return Err(format!("HTTP {}", response.status()));
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// A "Link with TV code" → the screen it belongs to.
fn pair(agent: &ureq::Agent, code: &str) -> Result<String> {
    let reply = post_json(
        agent,
        &format!("{LOUNGE}/pairing/get_screen"),
        &[("pairing_code", code)],
    )?;
    let screen = reply["screen"]["screenId"].as_str().unwrap_or("");
    if valid_screen(screen) {
        Ok(screen.to_owned())
    } else {
        Err("YouTube did not accept the code".into())
    }
}

fn lounge_token(agent: &ureq::Agent, screen: &str) -> Result<String> {
    let reply = post_json(
        agent,
        &format!("{LOUNGE}/pairing/get_lounge_token_batch"),
        &[("screen_ids", screen)],
    )?;
    reply["screens"][0]["loungeToken"]
        .as_str()
        .filter(|t| !t.is_empty() && t.len() < 4096)
        .map(str::to_owned)
        .ok_or_else(|| "No lounge token".into())
}

/// This TV's own address on the network (no packet is sent).
fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

/// The YouTube screen id this TV's DIAL server reports while the app runs. Only answers from
/// this TV itself are used, so another TV on the network is never followed. Otherwise, why not,
/// for the log (never an id).
fn screen_from_dial() -> Result<String> {
    let own = own_address();
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("DIAL search: {e}"))?;
    socket
        .set_read_timeout(Some(Duration::from_millis(400)))
        .map_err(|e| format!("DIAL search: {e}"))?;
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\n\
                  MX: 1\r\nST: urn:dial-multiscreen-org:service:dial:1\r\n\r\n";
    socket
        .send_to(search.as_bytes(), "239.255.255.250:1900")
        .map_err(|e| format!("DIAL search: {e}"))?;
    let local = agent(Duration::from_secs(5));
    let until = Instant::now() + Duration::from_secs(3);
    let mut buffer = [0u8; 2048];
    let mut others = 0u32;
    let mut why: Option<String> = None;
    while Instant::now() < until {
        let Ok((n, from)) = socket.recv_from(&mut buffer) else {
            continue;
        };
        if !(from.ip().is_loopback() || Some(from.ip()) == own) {
            others += 1;
            continue;
        }
        let reply = String::from_utf8_lossy(&buffer[..n]);
        let location = reply.lines().find_map(|l| {
            let (key, value) = l.split_once(':')?;
            key.trim()
                .eq_ignore_ascii_case("location")
                .then(|| value.trim().to_owned())
        });
        match location
            .filter(|l| l.starts_with("http://"))
            .ok_or_else(|| "DIAL answer without a location".to_owned())
            .and_then(|location| app_url(&local, &location))
            .and_then(|app_url| screen_from_app_url(&local, &app_url))
        {
            Ok(screen) => return Ok(screen),
            Err(e) => why = Some(e),
        }
    }
    // Said the same way each time, so the log has it once while it lasts.
    Err(why.unwrap_or_else(|| {
        format!(
            "no DIAL answer from this TV ({}{})",
            if others > 0 {
                "other devices answered"
            } else {
                "no device answered"
            },
            if own.is_some() {
                ""
            } else {
                ", its own address is unknown"
            }
        )
    }))
}

/// The DIAL server's Application-URL, from its description at `location`.
fn app_url(agent: &ureq::Agent, location: &str) -> Result<String> {
    let description = agent
        .get(location)
        .call()
        .map_err(|e| format!("DIAL description: {e}"))?;
    description
        .headers()
        .get("application-url")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .filter(|u| u.starts_with("http://"))
        .ok_or_else(|| {
            format!(
                "DIAL description (HTTP {}) has no Application-URL",
                description.status().as_u16()
            )
        })
}

/// The YouTube screen id in the DIAL server's state of the YouTube app (`<app_url>/YouTube`).
pub fn screen_from_app_url(agent: &ureq::Agent, app_url: &str) -> Result<String> {
    // LG's DIAL server answers 403, with nothing, to a request without an Origin header
    // (C4, webOS 11.2); any YouTube origin gets the app's state with its screen id.
    let mut app = agent
        .get(&format!("{}/YouTube", app_url.trim_end_matches('/')))
        .header("Origin", DIAL_ORIGIN)
        .call()
        .map_err(|e| format!("DIAL YouTube state: {e}"))?;
    let status = app.status().as_u16();
    if status != 200 {
        return Err(format!("DIAL YouTube state: HTTP {status}"));
    }
    let text = app
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_to_string()
        .unwrap_or_default();
    between(&text, "<screenId>", "</screenId>")
        .filter(|s| valid_screen(s))
        .map(str::to_owned)
        .ok_or_else(|| {
            let running = between(&text, "<state>", "</state>").unwrap_or("unknown");
            // The state is a word of LG's ("running", "stopped"), never an id.
            let running: String = running
                .chars()
                .filter(char::is_ascii_alphabetic)
                .take(16)
                .collect();
            format!("DIAL YouTube state ({running}) has no screen id yet")
        })
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].trim())
}

/// What the supervisor does about the follower.
#[derive(Debug, PartialEq)]
pub enum Act {
    /// Have it running.
    Run,
    /// Leave it as it is.
    Leave,
    /// End it.
    Stop,
}

/// When YouTube is followed: while it is in front and until it has been away for a minute, but
/// not again after Disconnect was pressed in it, until it has been away that long too.
#[derive(Debug, Default)]
pub struct Follow {
    away: Option<u64>,
    disconnected: bool,
}

impl Follow {
    /// Disconnect was pressed in YouTube.
    pub fn disconnected(&mut self) {
        self.disconnected = true;
    }

    /// `front`: YouTube is in front at `now` (ms).
    pub fn step(&mut self, front: bool, now: u64) -> Act {
        if front {
            self.away = None;
            return if self.disconnected {
                Act::Leave
            } else {
                Act::Run
            };
        }
        if now.saturating_sub(*self.away.get_or_insert(now)) < AWAY {
            return Act::Leave;
        }
        self.disconnected = false;
        Act::Stop
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum End {
    /// The session ended; connect again.
    Session,
    /// The lounge token expired; get a new one.
    Token,
    /// The screen went away, for this reason; start over.
    Dropped(String),
    /// Disconnect was pressed on the TV; stay away.
    Disconnected,
}

/// How a `loungeScreenDisconnected` event ends the session. Its reason is sometimes missing; only
/// the one for Disconnect keeps the follower away.
fn disconnect(event: &Value) -> End {
    let reason = event[1][1]["reason"].as_str().unwrap_or("none");
    if reason == BY_USER {
        return End::Disconnected;
    }
    // A word of YouTube's, for the log.
    let word = reason.chars().filter(char::is_ascii_alphabetic).take(64);
    End::Dropped(word.collect())
}

/// Connect as a remote, then poll for events until the session ends.
pub(crate) fn listen(
    system: &impl System,
    recorder: &mut Recorder,
    lounge: &str,
    token: &str,
    device: &str,
) -> Result<End> {
    let short = agent(Duration::from_secs(30));
    let mut response = short
        .post(&format!(
            "{lounge}/bc/bind?RID=1&VER=8&CVER=1&auth_failure_option=send_error"
        ))
        .send_form([
            ("app", "web"),
            ("mdx-version", "3"),
            ("name", NAME),
            ("id", device),
            ("device", "REMOTE_CONTROL"),
            ("capabilities", "que,dsdtr,atp"),
            ("magnaKey", "cloudPairedDevice"),
            ("ui", "false"),
            ("theme", "cl"),
            ("loungeIdToken", token),
        ])
        .map_err(|e| e.to_string())?;
    match response.status().as_u16() {
        200 => {}
        401 => return Ok(End::Token),
        code => return Err(format!("connect: HTTP {code}")),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(256 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    let mut session = Session::default();
    let mut chunks = Chunks::default();
    for event in chunks.feed(&body) {
        recorder.event(&mut session, &event, system.now_s());
    }
    let (Some(sid), Some(gsession)) = (session.sid.clone(), session.gsession.clone()) else {
        return Err("connect: no session".into());
    };
    // The lounge keeps a poll open and sends a no-op now and then; a silent minute and a half
    // means the link is gone.
    let long = agent(Duration::from_secs(90));
    loop {
        let response = long
            .get(&format!("{lounge}/bc/bind"))
            .query("name", NAME)
            .query("loungeIdToken", token)
            .query("SID", &sid)
            .query("AID", session.aid.to_string())
            .query("gsessionid", &gsession)
            .query("device", "REMOTE_CONTROL")
            .query("app", "youtube-desktop")
            .query("VER", "8")
            .query("v", "2")
            .query("RID", "rpc")
            .query("CI", "0")
            .query("TYPE", "xmlhttp")
            .call()
            .map_err(|e| e.to_string())?;
        match response.status().as_u16() {
            200 => {}
            400 | 410 => return Ok(End::Session),
            401 => return Ok(End::Token),
            code => return Err(format!("poll: HTTP {code}")),
        }
        let mut reader = response.into_body().into_reader();
        let mut buffer = [0u8; 8192];
        let mut chunks = Chunks::default();
        loop {
            let n = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    recorder.save(system, true);
                    return Ok(End::Session);
                }
            };
            for event in chunks.feed(&buffer[..n]) {
                let kind = event[1][0].as_str().unwrap_or("").to_owned();
                recorder.event(&mut session, &event, system.now_s());
                if kind == "loungeScreenDisconnected" {
                    recorder.save(system, true);
                    return Ok(disconnect(&event));
                }
            }
            recorder.save(system, false);
        }
    }
}

/// A message with every URL query cut off: lounge addresses carry the lounge token, which is
/// never logged.
pub fn without_queries(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut skipping = false;
    for c in text.chars() {
        if c == '?' {
            skipping = true;
            out.push('?');
            out.push('…');
        } else if skipping && (c.is_whitespace() || c == ')' || c == '"') {
            skipping = false;
        }
        if !skipping {
            out.push(c);
        }
    }
    out
}

/// The child process the supervisor starts while YouTube is in front; it stops it again. Returns
/// by itself when Disconnect was pressed in YouTube (`true`) or the supervisor is gone.
pub fn run(system: &impl System) -> Result<bool> {
    system::root(system)?;
    let mut recorder = Recorder::new(load(system));
    let device = crate::agent::random_hex(16);
    let http = agent(Duration::from_secs(20));
    let mut backoff = Duration::from_secs(5);
    let mut dropped = false;
    // Problems go to the supervisor's log, each once while it lasts (this runs again and again
    // while YouTube is open).
    let mut last: Option<String> = None;
    let mut note = |line: String| {
        let line = without_queries(&line);
        if last.as_deref() != Some(line.as_str()) {
            crate::safety::log(system, &line);
            last = Some(line);
        }
    };
    loop {
        // An orphan (the supervisor is gone) stops.
        #[cfg(unix)]
        if unsafe { libc::getppid() } == 1 {
            recorder.save(system, true);
            return Ok(false);
        }
        if system::exists(system, CODE) {
            let code =
                crate::safety::inbox_text(system, CODE, &crate::safety::launcher_users(system));
            let _ = system::remove(system, CODE);
            let code = code.unwrap_or_default();
            let code: String = code.chars().filter(char::is_ascii_digit).collect();
            if valid_code(&code) {
                match pair(&http, &code) {
                    Ok(screen) => {
                        let _ = system::write(system, SCREEN, screen.as_bytes(), 0o600);
                        note("youtube: linked with the TV code".into());
                    }
                    Err(e) => note(format!("youtube: TV code: {e}")),
                }
            }
        }
        let saved = system::text(system, SCREEN)
            .map(|s| s.trim().to_owned())
            .filter(|s| valid_screen(s));
        let screen = saved.map(Ok).unwrap_or_else(|| {
            let found =
                screen_from_dial().map_err(|why| format!("YouTube screen not found: {why}"))?;
            let _ = system::write(system, SCREEN, found.as_bytes(), 0o600);
            Ok(found)
        });
        let local = screen.is_err();
        let outcome = screen
            .and_then(|screen| lounge_token(&http, &screen))
            .and_then(|token| {
                note("youtube: following this TV's YouTube app".into());
                let mut end = listen(system, &mut recorder, LOUNGE, &token, &device)?;
                while end == End::Session {
                    std::thread::sleep(Duration::from_secs(2));
                    end = listen(system, &mut recorder, LOUNGE, &token, &device)?;
                }
                Ok(end)
            });
        recorder.save(system, true);
        match outcome {
            Ok(End::Disconnected) => return Ok(true),
            // Token expired or the screen went away: start over at once.
            Ok(end) => {
                // Said once: if Disconnect ever gives another reason, the log shows which.
                if let End::Dropped(reason) = end
                    && !dropped
                {
                    dropped = true;
                    note(format!("youtube: the TV ended the link (reason: {reason})"));
                }
                backoff = Duration::from_secs(5);
            }
            Err(e) => {
                note(format!("youtube: {e}"));
                // Looking for the screen asks only this TV: soon again, so a first video is not
                // missed while YouTube starts. YouTube's own servers get more time.
                let most = Duration::from_secs(if local { 20 } else { 120 });
                backoff = backoff.min(most);
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(most);
            }
        }
    }
}
