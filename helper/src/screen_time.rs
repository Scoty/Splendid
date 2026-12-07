//! Screen time (Settings › System › Screen time): a daily limit, a bedtime and limits for up to
//! three apps or inputs, kept by the supervisor. Ported from GlassHouse's
//! server/lib/screentime.js (MIT, Rory Gallagher), and counted the same way, from watch time
//! (`watch.rs`): the limits apply only while Record watch time is on, which turns on with them.
//!
//! Checked every 30 s and when the app in front changes. Five minutes before a limit the TV shows
//! a notice; at the limit another, and a minute later it acts: the TV off, the screen off, Home
//! (for an app), or nothing more ("Only warn"). Switched back on while a daily limit or bedtime
//! that switched it off still holds, the TV says so, turns the screen off 10 s later and switches
//! off after 5 minutes, which leaves time to change the limit. Changing any limit ends that.
//! Never in safe mode: holding Home, pressing it five times or `splendidctl emergency` stop it.
use crate::system::{self, System};
use crate::watch::Recorder;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The limits that switched the TV off and still hold (a TV switched fully off restarts the
/// supervisor when it comes back).
pub const STATE: &str = "/var/lib/splendid/screen-time.json";
/// Today's time and what is due, for the launcher's page and the server page.
pub const STATUS: &str = "/var/run/splendid/screen-time.json";

const CHECK_MS: u64 = 30_000;
/// The notice before a limit.
const WARN_S: i64 = 300;
/// From the notice at a limit to what is done.
const GRACE_MS: u64 = 60_000;
/// Switched back on after a limit switched it off: the screen off once the notice is read, and
/// the TV off later.
const BLANK_MS: u64 = 10_000;
const AGAIN_MS: u64 = 300_000;
/// A notice sent as the screen comes on is not shown: the panel is still waking (C4).
const SETTLE_MS: u64 = 5_000;
/// After the screen goes off, when it is checked to have stayed off: over LG's screen saver it
/// comes back 0.2 s later (GlassHouse, C4).
const VERIFY_MS: u64 = 3_000;
/// The TV's UTC offset is read again hourly, as daylight saving changes it.
const OFFSET_MS: u64 = 3_600_000;
/// Before this the TV's clock has not been set yet (2023-11).
const VALID_CLOCK_S: u64 = 1_700_000_000;
const DAY_S: i64 = 86_400;

/// The launcher's choices (`screen_time` in preferences.json; see the settings schema).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(default)]
pub struct Limits {
    pub on: bool,
    pub daily: u32,
    pub bedtime: String,
    pub wake: String,
    pub action: String,
    pub app_1: String,
    pub app_1_minutes: u32,
    pub app_2: String,
    pub app_2_minutes: u32,
    pub app_3: String,
    pub app_3_minutes: u32,
    pub app_action: String,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            on: false,
            daily: 0,
            bedtime: String::new(),
            wake: "07:00".into(),
            action: "off".into(),
            app_1: "nothing".into(),
            app_1_minutes: 60,
            app_2: "nothing".into(),
            app_2_minutes: 60,
            app_3: "nothing".into(),
            app_3_minutes: 60,
            app_action: "home".into(),
        }
    }
}

impl Limits {
    /// The apps with a limit, and their minutes.
    pub fn apps(&self) -> Vec<(&str, u32)> {
        [
            (self.app_1.as_str(), self.app_1_minutes),
            (self.app_2.as_str(), self.app_2_minutes),
            (self.app_3.as_str(), self.app_3_minutes),
        ]
        .into_iter()
        .filter(|(id, minutes)| *minutes > 0 && *id != "nothing" && crate::valid_app_id(id))
        .collect()
    }
}

/// The person's limits, when on; never in safe mode.
pub fn wanted(system: &impl System) -> Option<Limits> {
    let prefs =
        crate::agent::preferences_path(system).and_then(|p| system::json(system, p).ok())?;
    let limits: Limits = serde_json::from_value(prefs.get("screen_time")?.clone()).ok()?;
    (limits.on && crate::safety::safe_mode(system).is_none()).then_some(limits)
}

/// A limit reached: which (`daily`, `bedtime`, `app:<id>`), what then, and what the TV says.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub id: String,
    pub action: String,
    pub text: String,
}

/// Where the limits stand.
#[derive(Debug, Default, PartialEq)]
pub struct Assessment {
    /// The whole TV's: bedtime, or the day's time used up.
    pub tv: Option<Due>,
    /// The app in front's own.
    pub app: Option<Due>,
    /// Notices of a limit coming (id, text), each shown once a day.
    pub warnings: Vec<(String, String)>,
    /// Seconds left before the daily limit or bedtime, whichever comes first.
    pub left: Option<i64>,
}

fn minute_of(clock: &str) -> Option<i64> {
    let (h, m) = clock.split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m) && clock.len() == 5).then_some(h * 60 + m)
}

/// Whether `local_s` (the TV's local time) is in bedtime, and the seconds until it starts. A
/// bedtime that ends earlier than it starts runs past midnight.
pub fn bedtime(limits: &Limits, local_s: i64) -> Option<(bool, i64)> {
    let (from, to) = (minute_of(&limits.bedtime)?, minute_of(&limits.wake)?);
    if from == to {
        return None;
    }
    let second = local_s.rem_euclid(DAY_S);
    let minute = second / 60;
    let inside = if from < to {
        minute >= from && minute < to
    } else {
        minute >= from || minute < to
    };
    Some((inside, (from * 60 - second).rem_euclid(DAY_S)))
}

/// Seconds on screen: every app and input, not the screen off or LG's screen saver.
pub fn watched(today: &BTreeMap<String, u64>) -> u64 {
    today
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "screen-off" | "screen-saver"))
        .map(|(_, s)| *s)
        .sum()
}

fn minutes_text(seconds: i64) -> String {
    match (seconds as f64 / 60.).round().max(1.) as i64 {
        1 => "1 minute".into(),
        m => format!("{m} minutes"),
    }
}

/// What is due, from the limits, the local time, today's seconds per app and the app in front.
pub fn assess(
    limits: &Limits,
    local_s: i64,
    today: &BTreeMap<String, u64>,
    front: Option<&str>,
    screen_on: bool,
) -> Assessment {
    let mut out = Assessment::default();
    let bed = bedtime(limits, local_s);
    if bed.is_some_and(|(inside, _)| inside) {
        out.tv = Some(Due {
            id: "bedtime".into(),
            action: limits.action.clone(),
            text: "It's bedtime.".into(),
        });
        out.left = Some(0);
    } else {
        let mut left = None;
        if limits.daily > 0 {
            left = Some((
                i64::from(limits.daily) * 60 - watched(today) as i64,
                "daily",
            ));
        }
        if let Some((_, until)) = bed
            && left.is_none_or(|(l, _)| until < l)
        {
            left = Some((until, "bedtime"));
        }
        out.left = left.map(|(l, _)| l.max(0));
        match left {
            Some((l, "daily")) if l <= 0 => {
                out.tv = Some(Due {
                    id: "daily".into(),
                    action: limits.action.clone(),
                    text: "Today's screen time is used up.".into(),
                })
            }
            Some((l, why)) if screen_on && l <= WARN_S => out.warnings.push((
                format!("soon:{why}"),
                if why == "bedtime" {
                    format!("Bedtime in {}.", minutes_text(l))
                } else {
                    format!("{} of screen time left today.", minutes_text(l))
                },
            )),
            _ => {}
        }
    }
    if let Some(front) = front.filter(|_| screen_on)
        && let Some((_, minutes)) = limits.apps().into_iter().find(|(id, _)| *id == front)
    {
        let left = i64::from(minutes) * 60 - today.get(front).copied().unwrap_or(0) as i64;
        if left <= 0 {
            out.app = Some(Due {
                id: format!("app:{front}"),
                action: limits.app_action.clone(),
                text: "Today's time for this app is used up.".into(),
            });
        } else if left <= WARN_S {
            out.warnings.push((
                format!("soon:app:{front}"),
                format!("{} left for this app today.", minutes_text(left)),
            ));
        }
    }
    out
}

/// What the TV says it does next.
fn then(action: &str) -> &'static str {
    match action {
        "off" => "The TV switches off in a minute.",
        "screen_off" => "The screen goes off in a minute.",
        "home" => "Going to Home in a minute.",
        _ => "",
    }
}

const AGAIN: &str = "The screen goes off now, and the TV switches off in 5 minutes unless the limit is changed in Splendid's Settings or on the server page.";

/// Today's time and what is due, for the pages (`STATUS`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Status {
    /// Seconds on screen today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub watched: Option<u64>,
    /// Seconds left before the daily limit or bedtime.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<u64>,
    /// Each limited app's seconds today.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub apps: BTreeMap<String, u64>,
    /// A limit reached now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// Why the limits don't apply now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
}

pub fn read_status(system: &impl System) -> Option<Status> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// What the server page says above the Screen time page.
pub fn page_note(system: &impl System) -> Option<String> {
    let status = read_status(system)?;
    if let Some(paused) = status.paused {
        return Some(paused);
    }
    let mut parts = vec![];
    if let Some(watched) = status.watched {
        parts.push(format!("Today: {}", duration(watched)));
    }
    if let Some(left) = status.left {
        parts.push(format!("{} left", duration(left)));
    }
    if let Some(due) = status.due {
        parts.push(due);
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// "1 h 05 min", "40 min".
pub fn duration(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes >= 60 {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// An action waiting for its time.
#[derive(Debug, Clone)]
struct Pending {
    id: String,
    act_at: u64,
    /// Switched back on after a limit switched the TV off.
    again: bool,
    told: bool,
    blank_at: Option<u64>,
}

#[derive(Default)]
pub struct Keeper {
    limits: Option<Limits>,
    next_check: u64,
    front: Option<String>,
    /// The TV's UTC offset in minutes, and when it was read.
    offset: Option<(u64, i64)>,
    warned: BTreeSet<String>,
    warned_day: i64,
    pending: Option<Pending>,
    switched_off: Option<BTreeSet<String>>,
    screen_was_on: bool,
    /// Turned the screen off: checked again at this time.
    verify_at: Option<u64>,
    status: Option<Status>,
}

impl Keeper {
    /// Something to keep or to clear away: limits on now or before, or their files.
    pub fn active(&self, system: &impl System) -> bool {
        self.limits.is_some()
            || self.status.is_some()
            || system::exists(system, STATUS)
            || system::exists(system, STATE)
    }

    /// Called every few seconds by the supervisor with [`wanted`]'s limits, after the watch time
    /// is counted.
    pub fn step(
        &mut self,
        system: &impl System,
        now: u64,
        limits: Option<Limits>,
        front: Option<&str>,
        watch: &mut Recorder,
    ) {
        let Some(limits) = limits else {
            return self.stop(system);
        };
        if self.limits.as_ref() != Some(&limits) {
            if self.limits.is_some() {
                // A limit changed: what was pending, warned or switched off starts again.
                self.pending = None;
                self.warned.clear();
                self.set_switched_off(system, BTreeSet::new());
            }
            self.limits = Some(limits.clone());
            self.next_check = 0;
        }
        if !watch.on(system) {
            self.pending = None;
            return self.publish(
                system,
                Status {
                    paused: Some("Paused: Record watch time is off".into()),
                    ..Status::default()
                },
            );
        }
        if let Some(at) = self.verify_at
            && now >= at
        {
            self.verify_at = None;
            if matches!(
                power_state(system).as_deref(),
                Some("Active" | "Screen Saver")
            ) {
                crate::safety::log(system, "screen time: the screen came back on, off again");
                let _ = turn_off_screen(system);
            }
        }
        let front = front.map(str::to_owned);
        let moved = front != self.front;
        self.front = front;
        let timer = self
            .pending
            .as_ref()
            .is_some_and(|p| now >= p.act_at || p.blank_at.is_some_and(|b| now >= b));
        if !moved && !timer && now < self.next_check {
            return;
        }
        self.next_check = now + CHECK_MS;
        self.check(system, now, &limits, watch);
    }

    /// The TV woke from standby: looked at again now (the screen came on, so after a moment).
    pub fn woke(&mut self) {
        self.next_check = 0;
        self.screen_was_on = false;
    }

    /// Off, or safe mode: nothing pending, and no files left.
    fn stop(&mut self, system: &impl System) {
        self.limits = None;
        self.pending = None;
        self.verify_at = None;
        self.switched_off = None;
        self.status = None;
        for path in [STATE, STATUS] {
            if system::exists(system, path) {
                let _ = system::remove(system, path);
            }
        }
    }

    fn check(&mut self, system: &impl System, now: u64, limits: &Limits, watch: &mut Recorder) {
        let state = power_state(system);
        let (tv_on, screen_on) = match state.as_deref() {
            None | Some("Active" | "Screen Saver") => (true, true),
            Some("Screen Off") => (true, false),
            // Standby, or switching off.
            Some(_) => (false, false),
        };
        if !tv_on {
            self.screen_was_on = false;
            if !self.pending.as_ref().is_some_and(|p| p.again) {
                self.pending = None;
            }
            return;
        }
        let came_on = screen_on && !self.screen_was_on;
        self.screen_was_on = screen_on;
        if came_on {
            self.next_check = now + SETTLE_MS;
            return;
        }
        let Some(offset) = self.offset(system, now) else {
            return self.publish(
                system,
                Status {
                    paused: Some("Waiting for the TV's clock".into()),
                    ..Status::default()
                },
            );
        };
        let local = system.now_s() as i64 + offset * 60;
        let day = local.div_euclid(DAY_S);
        if day != self.warned_day {
            self.warned_day = day;
            self.warned.clear();
        }
        let start = (day * DAY_S - offset * 60).max(0) as u64;
        let today = watch.since(system, start);
        let front = self.front.clone();
        let a = assess(limits, local, &today, front.as_deref(), screen_on);
        self.publish(
            system,
            Status {
                watched: Some(watched(&today)),
                left: a.left.map(|l| l.max(0) as u64),
                apps: limits
                    .apps()
                    .into_iter()
                    .map(|(id, _)| (id.to_owned(), today.get(id).copied().unwrap_or(0)))
                    .collect(),
                due: a.tv.as_ref().or(a.app.as_ref()).map(|d| d.text.clone()),
                paused: None,
            },
        );
        for (id, text) in &a.warnings {
            if self.warned.insert(id.clone()) {
                system::toast(system, text);
            }
        }
        // A limit that switched the TV off and no longer holds is forgotten.
        let mut off = self.switched_off(system).clone();
        off.retain(|id| a.tv.as_ref().is_some_and(|d| d.id == *id));
        self.set_switched_off(system, off);
        if let Some(tv) = &a.tv
            && tv.action == "off"
            && self.switched_off(system).contains(&tv.id)
        {
            return self.again(system, now, tv, screen_on);
        }
        if !screen_on {
            self.pending = None;
            return;
        }
        let Some(due) = a.tv.or(a.app) else {
            self.pending = None;
            return;
        };
        if due.action == "warn" {
            self.pending = None;
            if self.warned.insert(due.id.clone()) {
                system::toast(system, &due.text);
            }
            return;
        }
        if let Some(pending) = &self.pending
            && pending.id == due.id
            && !pending.again
        {
            if now >= pending.act_at {
                self.pending = None;
                self.act(system, now, &due.action, &due.id);
            }
            return;
        }
        // Said each time it comes due, as the TV may just have been switched back on.
        system::toast(system, &format!("{} {}", due.text, then(&due.action)));
        self.pending = Some(Pending {
            id: due.id,
            act_at: now + GRACE_MS,
            again: false,
            told: false,
            blank_at: None,
        });
    }

    /// Switched back on after this limit switched the TV off: the notice, the screen off soon
    /// after (and again whenever it comes back on), and the TV off in 5 minutes.
    fn again(&mut self, system: &impl System, now: u64, due: &Due, screen_on: bool) {
        let id = format!("again:{}", due.id);
        if self.pending.as_ref().is_none_or(|p| p.id != id) {
            self.pending = Some(Pending {
                id,
                act_at: now + AGAIN_MS,
                again: true,
                told: false,
                blank_at: None,
            });
        }
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        if now >= pending.act_at {
            self.pending = None;
            return self.act(system, now, "off", &due.id);
        }
        if !screen_on {
            return;
        }
        if !pending.told {
            pending.told = true;
            pending.blank_at = Some(now + BLANK_MS);
            system::toast(system, &format!("{} {AGAIN}", due.text));
            return;
        }
        if pending.blank_at.is_none_or(|b| now >= b) {
            pending.blank_at = None;
            self.act(system, now, "screen_off", &due.id);
        }
    }

    fn act(&mut self, system: &impl System, now: u64, action: &str, id: &str) {
        crate::safety::log(system, &format!("screen time: {id}: {action}"));
        let result = match action {
            "off" => {
                if matches!(id, "daily" | "bedtime") {
                    let mut off = self.switched_off(system).clone();
                    off.insert(id.to_owned());
                    self.set_switched_off(system, off);
                }
                system::luna(
                    system,
                    "com.webos.service.tvpower",
                    "power/powerOff",
                    &json!({"reason": "remoteKey"}),
                )
                .and_then(crate::accepted)
                .map(|_| ())
            }
            "screen_off" => {
                self.verify_at = Some(now + VERIFY_MS);
                turn_off_screen(system)
            }
            "home" => system::luna(
                system,
                "com.webos.applicationManager",
                "launch",
                &json!({"id": crate::home::HOME}),
            )
            .and_then(crate::accepted)
            .map(|_| ()),
            _ => Ok(()),
        };
        if let Err(e) = result {
            crate::safety::log(system, &format!("screen time: {action} refused: {e}"));
        }
    }

    fn switched_off(&mut self, system: &impl System) -> &BTreeSet<String> {
        self.switched_off.get_or_insert_with(|| {
            system::json(system, STATE)
                .ok()
                .and_then(|v| serde_json::from_value::<Vec<String>>(v["switched_off"].clone()).ok())
                .unwrap_or_default()
                .into_iter()
                .filter(|id| matches!(id.as_str(), "daily" | "bedtime"))
                .collect()
        })
    }

    fn set_switched_off(&mut self, system: &impl System, off: BTreeSet<String>) {
        if self.switched_off.as_ref() == Some(&off) {
            return;
        }
        if off.is_empty() {
            let _ = system::remove(system, STATE);
        } else {
            let _ = system::mkdir(system, crate::STATE);
            let _ = system::write_json(system, STATE, &json!({"switched_off": off}));
        }
        self.switched_off = Some(off);
    }

    fn publish(&mut self, system: &impl System, status: Status) {
        if self.status.as_ref() == Some(&status) {
            return;
        }
        let _ = system::write_json(system, STATUS, &status);
        self.status = Some(status);
    }

    /// The TV's UTC offset in minutes, from the local time and UTC it reports together.
    fn offset(&mut self, system: &impl System, now: u64) -> Option<i64> {
        if system.now_s() < VALID_CLOCK_S {
            return None;
        }
        if let Some((at, offset)) = self.offset
            && now.saturating_sub(at) < OFFSET_MS
        {
            return Some(offset);
        }
        let reply = system::luna(
            system,
            "com.webos.service.systemservice",
            "time/getSystemTime",
            &json!({}),
        )
        .ok()?;
        let offset = utc_offset(&reply)?;
        self.offset = Some((now, offset));
        Some(offset)
    }
}

/// Minutes east of UTC from `getSystemTime`'s `localtime` and `utc`, to the quarter hour (the
/// finest any time zone uses).
pub fn utc_offset(reply: &Value) -> Option<i64> {
    let lt = &reply["localtime"];
    let field = |k: &str| lt[k].as_i64();
    let days = days_from_civil(field("year")?, field("month")?, field("day")?);
    let local = days * DAY_S + field("hour")? * 3600 + field("minute")? * 60 + field("second")?;
    let utc = reply["utc"].as_i64()?;
    let minutes = (local - utc) as f64 / 60.;
    Some(((minutes / 15.).round() * 15.) as i64)
}

/// Days since 1970-01-01 of a date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn power_state(system: &impl System) -> Option<String> {
    system::luna(
        system,
        "com.webos.service.tvpower",
        "power/getPowerState",
        &json!({}),
    )
    .ok()
    .and_then(|r| r["state"].as_str().map(str::to_owned))
}

fn turn_off_screen(system: &impl System) -> crate::Result<()> {
    system::luna(
        system,
        "com.webos.service.tvpower",
        "power/turnOffScreen",
        &json!({}),
    )
    .and_then(crate::accepted)
    .map(|_| ())
}
