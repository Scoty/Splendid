//! What was played on this TV, for Home's Continue watching row: when each app was last in front
//! for at least a minute. The launcher reads the result (it is not secret: which apps were used,
//! not what was watched) and orders the row's apps by it.
//!
//! The launcher turns this off by leaving `inbox/played-off` (only its presence is read): with
//! the Continue watching add-on off, nothing is recorded.
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// appId → last time (seconds since 1970) it had been in front for a minute.
pub const PLAYED: &str = "/var/lib/splendid/played.json";
/// Left by the launcher while Continue watching is off.
pub const OFF: &str = "/var/run/splendid/inbox/played-off";
/// An app counts as played once it has been in front this long.
pub const DWELL_S: u64 = 60;
/// While one app stays in front, its time is saved at most this often (flash wear).
const SAVE_EVERY_S: u64 = 300;
/// Apps remembered; the oldest go first.
const KEEP: usize = 40;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Played {
    #[serde(default)]
    pub apps: BTreeMap<String, u64>,
}

/// Apps that are never "played": the launcher itself, LG's system apps and inputs.
pub fn counts(app: &str) -> bool {
    !app.is_empty()
        && app != crate::APP
        && !app.starts_with("com.webos.")
        && !app.starts_with("com.lge.")
        && app.len() <= 128
        && app
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[derive(Default)]
pub struct Tracker {
    played: Option<Played>,
    /// The app in front and since when (seconds since 1970).
    front: Option<(String, u64)>,
    /// This stretch in front is already saved once.
    saved: bool,
    saved_at: u64,
}

impl Tracker {
    /// One look at the app in front (`""` when unknown), every few seconds.
    pub fn update(&mut self, system: &impl System, front: &str, now: u64) {
        let played = self
            .played
            .get_or_insert_with(|| load(system).unwrap_or_default());
        if !counts(front) {
            self.front = None;
            return;
        }
        match &self.front {
            Some((app, since)) if app == front => {
                if now.saturating_sub(*since) < DWELL_S {
                    return;
                }
                played.apps.insert(front.to_owned(), now);
                while played.apps.len() > KEEP {
                    let oldest = played
                        .apps
                        .iter()
                        .min_by_key(|(_, at)| **at)
                        .map(|(app, _)| app.clone());
                    if let Some(app) = oldest {
                        played.apps.remove(&app);
                    }
                }
                if !self.saved || now.saturating_sub(self.saved_at) >= SAVE_EVERY_S {
                    let _ = system::mkdir(system, crate::STATE);
                    if system::write_json(system, PLAYED, &*played).is_ok() {
                        self.saved = true;
                        self.saved_at = now;
                    }
                }
            }
            _ => {
                self.front = Some((front.to_owned(), now));
                self.saved = false;
            }
        }
    }
}

pub fn load(system: &impl System) -> Option<Played> {
    serde_json::from_value(system::json(system, PLAYED).ok()?).ok()
}
