//! Watch time, when the person turns it on (Settings › System › TV controls › Record watch time,
//! or the server page): how long each app or input was on screen, per hour, for the server's
//! Metrics › Watch time. Off by default; turning it off deletes what was recorded.
//!
//! The supervisor looks at the app in front every 5 s and adds the time since its last look to
//! that app's hour. A gap longer than [`MAX_STEP_MS`] is the TV asleep, and counts for nothing.
//! The screen off (picture off) and LG's screen saver are their own entries; standby counts for
//! nothing. Hours are UTC hours since 1970, so the page can show them in its own time zone.
//!
//! Flash wear: the record is written to [`STORE`] every ten minutes and when recording stops; the
//! agent reads [`LIVE`] (memory), refreshed every minute.
use crate::system::{self, System};
use splendid_protocol::metrics::WatchTime;
use std::collections::BTreeMap;

pub const STORE: &str = "/var/lib/splendid/watch-time.json";
pub const LIVE: &str = "/var/run/splendid/watch-time.json";
/// The preference (`watch_time` in the launcher's preferences.json) that turns it on.
pub const PREFERENCE: &str = "watch_time";
/// Hours kept: 35 days.
const KEEP_HOURS: u64 = 35 * 24;
/// Entries per hour; the rest go to `other`.
const PER_HOUR: usize = 24;
/// Longer between two looks means the TV slept.
pub const MAX_STEP_MS: u64 = 15_000;
const CHECK_MS: u64 = 60_000;
const PUBLISH_MS: u64 = 60_000;
const SAVE_MS: u64 = 600_000;
const POWER_MS: u64 = 30_000;
/// Before this the TV's clock has not been set yet (2023-11).
const VALID_CLOCK_S: u64 = 1_700_000_000;

/// Whether the person turned recording on.
pub fn enabled(system: &impl System) -> bool {
    crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .is_some_and(|p| p[PREFERENCE] == true)
}

/// What was recorded, for the agent's `watch-time` command.
pub fn read(system: &impl System) -> WatchTime {
    let on = enabled(system);
    let hours = if on {
        [LIVE, STORE]
            .iter()
            .find_map(|p| system::json(system, p).ok())
            .and_then(|v| serde_json::from_value::<WatchTime>(v).ok())
            .map(|w| w.hours)
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let titles = hours
        .values()
        .flat_map(|apps| apps.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .take(MAX_TITLES)
        .filter_map(|id| Some((id.clone(), title(system, id)?)))
        .collect();
    WatchTime { on, hours, titles }
}

/// Names looked up for one answer.
const MAX_TITLES: usize = 96;

/// An installed app's name, from its appinfo.json.
fn title(system: &impl System, id: &str) -> Option<String> {
    if !crate::valid_app_id(id) {
        return None;
    }
    crate::ROOTS.iter().find_map(|root| {
        let info = system::json(system, format!("{root}/{id}/appinfo.json")).ok()?;
        splendid_protocol::metrics::clean(info["title"].as_str()?, 60)
    })
}

#[derive(Default)]
pub struct Recorder {
    on: bool,
    checked_at: Option<u64>,
    hours: Option<BTreeMap<u64, BTreeMap<String, u32>>>,
    /// The last look (uptime ms) and the milliseconds not yet counted as whole seconds.
    last: Option<u64>,
    carry_ms: u64,
    changed: bool,
    published_at: u64,
    saved_at: u64,
    power: Option<(u64, Option<String>)>,
}

impl Recorder {
    /// Whether recording is on, looked up once a minute. Turning it off deletes the record.
    pub fn on(&mut self, system: &impl System) -> bool {
        let now = system.uptime_ms();
        if self
            .checked_at
            .is_none_or(|at| now.saturating_sub(at) >= CHECK_MS)
        {
            self.checked_at = Some(now);
            let on = enabled(system);
            if self.on && !on {
                self.hours = None;
                self.last = None;
                self.changed = false;
                let _ = system::remove(system, LIVE);
                let _ = system::remove(system, STORE);
            } else if !on && system::exists(system, STORE) {
                // Turned off while the supervisor was not running.
                let _ = system::remove(system, STORE);
                let _ = system::remove(system, LIVE);
            }
            self.on = on;
        }
        self.on
    }

    /// One look at the app in front (`None`: unknown), every few seconds while [`Recorder::on`].
    pub fn update(&mut self, system: &impl System, front: Option<&str>) {
        let now = system.uptime_ms();
        let step = self
            .last
            .map(|last| now.saturating_sub(last))
            .filter(|step| *step <= MAX_STEP_MS);
        self.last = Some(now);
        let wall = system.now_s();
        let (Some(step), Some(front)) = (step, front) else {
            self.carry_ms = 0;
            return self.keep(system, now);
        };
        if wall < VALID_CLOCK_S || !crate::valid_app_id(front) {
            return self.keep(system, now);
        }
        let bucket = match self.power_state(system, now).as_deref() {
            None | Some("Active") => front.to_owned(),
            Some("Screen Off") => "screen-off".into(),
            Some("Screen Saver") => "screen-saver".into(),
            // Standby, or switching off.
            Some(_) => return self.keep(system, now),
        };
        let total = step + self.carry_ms;
        let (seconds, carry) = (total / 1000, total % 1000);
        self.carry_ms = carry;
        let hours = self.hours.get_or_insert_with(|| load(system));
        let hour = wall / 3600;
        let entries = hours.entry(hour).or_default();
        let key = if entries.contains_key(&bucket) || entries.len() < PER_HOUR {
            bucket
        } else {
            "other".into()
        };
        let entry = entries.entry(key).or_default();
        *entry = entry.saturating_add(seconds as u32).min(3600);
        let oldest = hour.saturating_sub(KEEP_HOURS);
        hours.retain(|h, _| *h > oldest && *h <= hour + 1);
        self.changed = true;
        self.keep(system, now);
    }

    /// Seconds per app in the hours from `from_s` (UTC seconds) on, for screen time. Hours are
    /// whole UTC hours, so in a time zone with a half-hour offset a day starts 30 minutes off.
    pub fn since(&mut self, system: &impl System, from_s: u64) -> BTreeMap<String, u64> {
        let first = from_s / 3600;
        let hours = self.hours.get_or_insert_with(|| load(system));
        let mut out = BTreeMap::new();
        for (_, apps) in hours.range(first..) {
            for (app, seconds) in apps {
                *out.entry(app.clone()).or_default() += u64::from(*seconds);
            }
        }
        out
    }

    /// Writes the record out: to memory every minute, to flash every ten.
    fn keep(&mut self, system: &impl System, now: u64) {
        if !self.changed {
            return;
        }
        if now.saturating_sub(self.published_at) >= PUBLISH_MS || self.published_at == 0 {
            self.published_at = now.max(1);
            self.write(system, LIVE);
        }
        if self.saved_at == 0 {
            // The first write after starting waits a full period too.
            self.saved_at = now.max(1);
        } else if now.saturating_sub(self.saved_at) >= SAVE_MS {
            self.flush(system);
        }
    }

    /// Saves the record to flash now (every ten minutes, and when the supervisor stops).
    pub fn flush(&mut self, system: &impl System) {
        if !self.changed || !self.on {
            return;
        }
        self.saved_at = system.uptime_ms().max(1);
        self.write(system, STORE);
        self.write(system, LIVE);
        self.changed = false;
    }

    fn write(&self, system: &impl System, path: &str) {
        if let Some(hours) = &self.hours {
            let record = WatchTime {
                on: true,
                hours: hours.clone(),
                titles: BTreeMap::new(),
            };
            // What was watched is personal: root's alone (the agent reads it as root).
            if let Ok(mut bytes) = serde_json::to_vec(&record) {
                bytes.push(b'\n');
                let _ = system::write(system, path, &bytes, 0o600);
            }
        }
    }

    /// tvpower's state (`Active`, `Screen Off`, `Screen Saver`, `Active Standby` ...), asked
    /// every 30 s.
    fn power_state(&mut self, system: &impl System, now: u64) -> Option<String> {
        if let Some((at, state)) = &self.power
            && now.saturating_sub(*at) < POWER_MS
        {
            return state.clone();
        }
        let state = system::luna(
            system,
            "com.webos.service.tvpower",
            "power/getPowerState",
            &serde_json::json!({}),
        )
        .ok()
        .and_then(|r| r["state"].as_str().map(str::to_owned));
        self.power = Some((now, state.clone()));
        state
    }
}

fn load(system: &impl System) -> BTreeMap<u64, BTreeMap<String, u32>> {
    [LIVE, STORE]
        .iter()
        .find_map(|p| system::json(system, p).ok())
        .and_then(|v| serde_json::from_value::<WatchTime>(v).ok())
        .map(|w| w.hours)
        .unwrap_or_default()
}
