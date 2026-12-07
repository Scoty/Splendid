//! Keep apps ready: Splendid's warm-up, in place of LG's preload list.
//!
//! LG's preload manager (`com.webos.service.preloadmanager`) starts the apps of a list that comes
//! with the firmware, hidden, at each switch-on, whether anyone uses them or not, and starts them
//! again a few minutes after they are closed (a C4 on webOS 10: Netflix, Prime Video and the
//! browser `partial`, YouTube `semi-full`, besides Live TV and the inputs; on a CX five such apps
//! held about 660 MB, and a C4 has 2 GB for everything). Its
//! `getPreloadPolicy` lists each app with `isEnabled`, `isAllowed`, `preloadMode`, `preloadType`,
//! `requiredMemory` and, for Home, `extPolicy`; `setPreloadPolicy` switches one app until the
//! preload manager restarts or the TV is switched on again, and an `isEnabled` left out counts as
//! false (CleanYourTV's and GlassHouse's research on webOS 5 to 11).
//!
//! With "Keep apps ready" on (the launcher's `inbox/warmup`), the supervisor instead:
//! - switches LG's preloading off for every app on its list but Home, Live TV and the inputs
//!   (each minute and after a wake, since LG forgets it), and closes what LG started that has not
//!   been in front since the supervisor started;
//! - remembers the apps used (in front for 10 s), newest first. The last few (3 unless chosen
//!   otherwise) are the ready apps; while there are fewer, Home's first favourites fill the places;
//! - while Home is in front, starts one ready app at a time hidden, as the preload manager does
//!   (SAM's `launch` with `preload`), only if used memory with the app added (its size measured
//!   the last time, else LG's `requiredMemory`) stays under the limit (80 % of the RAM unless
//!   chosen otherwise). An app that went over is closed again and left alone for half an hour;
//! - as soon as used memory goes over the limit, closes ready apps that are not in front, least
//!   wanted first, one every few seconds: the app in front always comes first. Nothing starts
//!   again until Home is back in front with memory under the limit.
//!
//! Only apps that can start hidden are started: the ones LG allows on its own list, in LG's own
//! mode, and web apps (WebAppMgr keeps any of them hidden). On a C4, Netflix started this way
//! (`partial`) stayed behind Home and took 41 MB of available memory (93 MB resident). An app
//! that comes to the front as it starts is left there (it may be you opening it); twice in a row,
//! and it is not started again. Home, Live TV and the inputs are never touched: LG keeps them
//! loaded, which keeps the Home key and input changes fast, and an input closed from outside has
//! broken HDMI on a B8.
use crate::{
    APP,
    home::HOME,
    safety,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The launcher's choice: `{"apps": 3, "limit": 80, "favourites": [...]}`.
pub const PLAN: &str = "/var/run/splendid/inbox/warmup";
/// The choice, the apps used and their measured sizes, kept over reboots.
pub const SAVED: &str = "/var/lib/splendid/warmup.json";
/// What is ready now, for the launcher's Apps in memory panel (`{"on", "limit", "ready"}`).
pub const STATUS: &str = "/var/run/splendid/warmup.json";

/// An app counts as used once it has been in front this long.
const DWELL_MS: u64 = 10_000;
/// Apps used that are remembered, newest first.
const KEEP: usize = 12;
/// LG's list is read (and switched off again) this often.
const POLICY_EVERY_MS: u64 = 60_000;
/// When the TV gives no list (older webOS has no preload manager), asked again this much later.
const POLICY_RETRY_MS: u64 = 10 * 60_000;
/// Home in front this long before anything starts.
const HOME_SETTLE_MS: u64 = 3_000;
/// An app started in the background is measured this long after its start.
const SETTLE_MS: u64 = 20_000;
/// Within this long of its start in the background, an app in front came there by itself, or
/// was opened just then: it takes twice in a row to count.
const SHOWED_MS: u64 = 6_000;
/// On Home, the running apps are looked at this often while something may still start.
const CHECK_EVERY_MS: u64 = 15_000;
/// On Home with nothing to start, this often (a change of app in front looks again at once).
const IDLE_CHECK_MS: u64 = 60_000;
/// Elsewhere, this often, to know which ready apps are loaded.
const AWAY_CHECK_MS: u64 = 30_000;
/// Between two closes for memory: the kernel needs a moment to count the memory freed.
const EVICT_GAP_MS: u64 = 3_000;
/// Over the limit with nothing of ours to close: look again this much later.
const IDLE_EVICT_MS: u64 = 10_000;
/// After closing for memory, Home in front this long before anything starts again.
const AFTER_EVICT_MS: u64 = 10_000;
/// An app that did not fit, or did not start, is left alone this long.
const MISFIT_MS: u64 = 30 * 60_000;
/// Starting needs this many points of room under the limit, so a start does not lead to a close.
const MARGIN_PCT: f64 = 2.0;
/// An app's size before it was ever measured, when LG gives none.
const DEFAULT_MB: u64 = 200;

/// The launcher's choice.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Plan {
    /// Ready apps wanted (0: off, LG's own preloading as it ships).
    pub apps: usize,
    /// Used memory, in % of the RAM, that a start may not pass and that closes ready apps.
    pub limit: u8,
    /// Home's favourite apps in order: they fill the places while too few apps were used.
    pub favourites: Vec<String>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            apps: 0,
            limit: 80,
            favourites: vec![],
        }
    }
}

impl Plan {
    /// A choice from the inbox, bounded (anything on the TV can write there).
    pub fn parse(text: &str) -> Option<Plan> {
        let mut plan: Plan = serde_json::from_str(text).ok()?;
        plan.apps = plan.apps.min(5);
        plan.limit = plan.limit.clamp(50, 95);
        plan.favourites.truncate(16);
        plan.favourites.retain(|id| counts(id));
        Some(plan)
    }
}

#[derive(Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
struct Saved {
    plan: Plan,
    /// Apps used, newest first.
    recent: Vec<String>,
    /// What starting each app took, MB (the drop in available memory once it had settled).
    sizes: BTreeMap<String, u64>,
    /// Apps that came to the front once when started in the background (or were opened then).
    suspects: Vec<String>,
    /// Apps that came to the front twice in a row when started in the background: never again.
    shows: Vec<String>,
}

/// Memory as the kernel counts it (`/proc/meminfo`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Memory {
    pub total_kb: u64,
    pub available_kb: u64,
}

impl Memory {
    pub fn read(system: &impl System) -> Option<Self> {
        let bytes = system::read(system, "/proc/meminfo", 16 * 1024).ok()?;
        Self::parse(&String::from_utf8_lossy(&bytes))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let field = |name: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
                .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
        };
        let total_kb = field("MemTotal").filter(|t| *t > 0)?;
        let available_kb = field("MemAvailable")?.min(total_kb);
        Some(Self {
            total_kb,
            available_kb,
        })
    }

    /// Used memory, with `extra_kb` more in use, in % of the RAM.
    pub fn used_pct(&self, extra_kb: u64) -> f64 {
        let used = self.total_kb - self.available_kb + extra_kb;
        used as f64 * 100. / self.total_kb as f64
    }
}

/// Home, Live TV, the inputs and the system's own overlays: LG's to keep loaded, never ours.
pub fn essential(id: &str) -> bool {
    const IDS: [&str; 7] = [
        "airplay",
        "container",
        "inputcommon",
        "firstuse",
        "eula",
        "webapphost",
        "org.webosbrew.hbchannel",
    ];
    const WEBOS: [&str; 22] = [
        "home",
        "fullhome",
        "livetv",
        "livemenu",
        "miracast",
        "miracast-overlay",
        "voice",
        "container",
        "inputcommon",
        "screensaver",
        "firstuse",
        "eula",
        "webapphost",
        "notificationcenter",
        "starfish_flutter_systemui",
        "factorywin",
        "quicksettings",
        "quickinputpicker",
        "volume",
        "systemmusic",
        "tvhotkey",
        "channeledit",
    ];
    if IDS.contains(&id) || id.starts_with("com.palm.") {
        return true;
    }
    let Some(rest) = id.strip_prefix("com.webos.app.") else {
        return false;
    };
    WEBOS.contains(&rest)
        || rest.starts_with("externalinput")
        || ["hdmi", "usbc", "photovideo"].iter().any(|p| {
            rest.strip_prefix(p)
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        })
}

/// An app that counts as used and may be kept ready: not Splendid's own, not LG's essentials.
pub fn counts(id: &str) -> bool {
    crate::valid_app_id(id) && !id.starts_with(APP) && !essential(id)
}

/// One app of LG's preload list.
#[derive(Clone, Debug, PartialEq)]
struct Lg {
    id: String,
    /// The entry as LG answered it (only the fields `setPreloadPolicy` takes).
    entry: Value,
    enabled: bool,
    allowed: bool,
    /// LG manages it with rules of its own (Home's `extPolicy`).
    managed: bool,
    mode: String,
    mb: Option<u64>,
}

/// Whether an app can start hidden, and how.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// With this `preload` mode.
    Ready(String),
    No,
    /// Not installed (any more).
    Missing,
}

/// An app started in the background, waiting to settle.
#[derive(Debug)]
struct Loading {
    id: String,
    at: u64,
    before_kb: u64,
}

/// An app SAM lists as running.
struct Running {
    id: String,
    web: bool,
}

#[derive(Default)]
pub struct Warmup {
    saved: Option<Saved>,
    /// The plan file as last read, so it is parsed only when it changes.
    plan_text: Option<String>,
    /// LG's list as last read.
    lg: Vec<Lg>,
    /// LG's entries switched off (as LG had them), to give back.
    switched: BTreeMap<String, Value>,
    policy_next: u64,
    /// Apps in front at some time since the supervisor started: never closed as LG's.
    seen: BTreeSet<String>,
    /// The app in front and since when (uptime ms).
    front: Option<(String, u64)>,
    loading: Option<Loading>,
    /// Ready apps believed running (id → web app), from the last list and our own starts.
    loaded: BTreeMap<String, bool>,
    check_next: u64,
    evict_next: u64,
    /// Closed for memory: nothing starts until Home is back in front, under the limit.
    evicted: bool,
    /// Apps left alone until (uptime ms): they did not fit or did not start.
    misfit: BTreeMap<String, u64>,
    kinds: BTreeMap<String, Kind>,
    /// SAM refused a start (logged once).
    refused: bool,
    published: Option<Value>,
}

impl Warmup {
    fn saved(&mut self, system: &impl System) -> &mut Saved {
        self.saved.get_or_insert_with(|| {
            system::json(system, SAVED)
                .ok()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default()
        })
    }

    fn save(&mut self, system: &impl System) {
        if let Some(saved) = &self.saved {
            let _ = system::mkdir(system, crate::STATE);
            let _ = system::write_json(system, SAVED, saved);
        }
    }

    fn plan(&mut self, system: &impl System) -> Plan {
        self.saved(system).plan.clone()
    }

    /// Reads the launcher's choice (only root's file or a running launcher's counts) and says
    /// whether warm-up is on. Off, or in safe mode, LG gets its preloading back.
    pub fn active(&mut self, system: &impl System, users: &[u32]) -> bool {
        if let Some(text) = safety::inbox_text(system, PLAN, users)
            && self.plan_text.as_deref() != Some(text.as_str())
        {
            self.plan_text = Some(text.clone());
            if let Some(plan) = Plan::parse(&text)
                && self.saved(system).plan != plan
            {
                let on = plan.apps > 0;
                self.saved(system).plan = plan;
                self.save(system);
                self.check_next = 0;
                self.policy_next = 0;
                safety::log(
                    system,
                    if on {
                        "ready apps: on"
                    } else {
                        "ready apps: off, LG preloads its own list again"
                    },
                );
            }
        }
        let on = self.saved(system).plan.apps > 0 && safety::safe_mode(system).is_none();
        if !on {
            self.give_back(system);
            self.loading = None;
            self.loaded.clear();
            self.publish(system, false);
        }
        on
    }

    /// The TV woke up: LG has switched its list on again.
    pub fn woke(&mut self) {
        self.policy_next = 0;
        self.check_next = 0;
    }

    /// Forgets the apps used (with Continue watching's history).
    pub fn forget(&mut self, system: &impl System) {
        let saved = self.saved(system);
        if !saved.recent.is_empty() {
            saved.recent.clear();
            self.save(system);
        }
        self.front = None;
    }

    /// Gives LG back the preloading it had for the apps switched off.
    pub fn give_back(&mut self, system: &impl System) {
        for (_, entry) in std::mem::take(&mut self.switched) {
            let _ = set_policy(system, &entry);
        }
    }

    /// Every few seconds while on: the app in front (`""` when unknown).
    pub fn step(&mut self, system: &impl System, now: u64, front: &str) {
        let plan = self.plan(system);
        self.note_front(system, now, front);
        if now >= self.policy_next {
            self.policy(system, now, &plan, front);
        }
        self.settle(system, now, front, &plan);
        let home = front == HOME || front == APP;
        if !home {
            if now >= self.check_next && (!self.loaded.is_empty() || self.loading.is_some()) {
                self.check_next = now + AWAY_CHECK_MS;
                if let Ok(running) = running(system) {
                    self.note_running(system, &running, &plan);
                }
            }
            self.publish(system, true);
            return;
        }
        let since = self.front.as_ref().map_or(now, |(_, at)| *at);
        let settled = now.saturating_sub(since);
        if settled < HOME_SETTLE_MS {
            return;
        }
        if self.evicted {
            let under =
                Memory::read(system).is_some_and(|m| m.used_pct(0) <= f64::from(plan.limit));
            if settled < AFTER_EVICT_MS || !under {
                return;
            }
            self.evicted = false;
        }
        if self.loading.is_none() && now >= self.check_next {
            self.check_next = now + CHECK_EVERY_MS;
            self.start_next(system, now, &plan);
        }
        self.publish(system, true);
    }

    /// Every second while on: over the limit, one ready app in the background is closed.
    pub fn guard(&mut self, system: &impl System, now: u64) {
        if now < self.evict_next || (self.loaded.is_empty() && self.loading.is_none()) {
            return;
        }
        let plan = self.plan(system);
        let Some(memory) = Memory::read(system) else {
            return;
        };
        let used = memory.used_pct(0);
        if used <= f64::from(plan.limit) {
            return;
        }
        let front = crate::home::Home::new(system)
            .foreground()
            .unwrap_or_default();
        let Ok(running) = running(system) else {
            self.evict_next = now + IDLE_EVICT_MS;
            return;
        };
        let wanted = self.wanted(system, &plan);
        self.note_running(system, &running, &plan);
        // The least wanted first: what is no longer wanted, then the ready apps from the last.
        let mut order: Vec<&String> = self
            .loaded
            .keys()
            .filter(|id| !wanted.iter().any(|(w, _)| w == *id))
            .collect();
        order.extend(wanted.iter().rev().map(|(id, _)| id));
        let victim = order
            .into_iter()
            .find(|id| **id != front && self.loaded.contains_key(*id))
            .cloned();
        let Some(id) = victim else {
            self.evict_next = now + IDLE_EVICT_MS;
            return;
        };
        let web = self.loaded.remove(&id).unwrap_or(false);
        let _ = close(system, &id, web);
        if let Some(loading) = self.loading.take_if(|l| l.id == id) {
            // It was still starting: what it took so far is its size next time.
            self.measure(system, &id, loading.before_kb, &memory);
            self.misfit.insert(id.clone(), now + MISFIT_MS);
        }
        self.evicted = true;
        self.evict_next = now + EVICT_GAP_MS;
        safety::log(
            system,
            &format!(
                "ready apps: closed {id}, memory {used:.0} % over {} % with {front} in front",
                plan.limit
            ),
        );
        self.publish(system, true);
    }

    /// Notes the app in front, and records it as used once it stayed long enough.
    fn note_front(&mut self, system: &impl System, now: u64, front: &str) {
        if front.is_empty() {
            return;
        }
        self.seen.insert(front.to_owned());
        let since = match &self.front {
            Some((app, since)) if app == front => *since,
            _ => {
                self.front = Some((front.to_owned(), now));
                self.check_next = 0;
                now
            }
        };
        if !counts(front) || now.saturating_sub(since) < DWELL_MS {
            return;
        }
        let saved = self.saved(system);
        if saved.recent.first().map(String::as_str) == Some(front) {
            return;
        }
        saved.recent.retain(|id| id != front);
        saved.recent.insert(0, front.to_owned());
        saved.recent.truncate(KEEP);
        self.save(system);
        self.check_next = 0;
    }

    /// Reads LG's list, switches its preloading off but for Home, Live TV and the inputs, and
    /// closes what it started that nobody used.
    fn policy(&mut self, system: &impl System, now: u64, plan: &Plan, front: &str) {
        self.policy_next = now + POLICY_RETRY_MS;
        let Ok(reply) = system::luna(
            system,
            "com.webos.service.preloadmanager",
            "getPreloadPolicy",
            &json!({}),
        ) else {
            return;
        };
        let Some(list) = reply["applications"].as_array() else {
            return;
        };
        self.policy_next = now + POLICY_EVERY_MS;
        self.lg = list.iter().take(128).filter_map(lg_entry).collect();
        let mut off = vec![];
        for app in self.lg.clone() {
            if !app.enabled || !app.allowed || app.managed || essential(&app.id) {
                continue;
            }
            let mut entry = app.entry.clone();
            entry["isEnabled"] = json!(false);
            if set_policy(system, &entry) {
                self.switched.entry(app.id.clone()).or_insert(app.entry);
                off.push(app.id);
            }
        }
        if off.is_empty() {
            return;
        }
        safety::log(
            system,
            &format!("ready apps: LG's preloading off for {}", off.join(", ")),
        );
        // What LG started and nobody has had in front since is closed, unless it is wanted.
        let wanted = self.wanted(system, plan);
        let Ok(running) = running(system) else {
            return;
        };
        for app in &running {
            if off.contains(&app.id)
                && app.id != front
                && !self.seen.contains(&app.id)
                && !wanted.iter().any(|(id, _)| *id == app.id)
                && close(system, &app.id, app.web)
            {
                safety::log(system, &format!("ready apps: closed {} (LG's)", app.id));
            }
        }
        self.note_running(system, &running, plan);
    }

    /// The ready apps, most wanted first, with their preload mode: the last apps used that can
    /// start hidden, then the favourites while places are left.
    fn wanted(&mut self, system: &impl System, plan: &Plan) -> Vec<(String, String)> {
        let saved = self.saved(system);
        let mut candidates = saved.recent.clone();
        candidates.extend(plan.favourites.iter().cloned());
        let shows = saved.shows.clone();
        let mut out: Vec<(String, String)> = vec![];
        let mut missing = vec![];
        for id in candidates {
            if out.len() >= plan.apps {
                break;
            }
            if out.iter().any(|(w, _)| *w == id) || shows.contains(&id) || !counts(&id) {
                continue;
            }
            match self.kind(system, &id) {
                Kind::Ready(mode) => out.push((id, mode)),
                Kind::Missing => missing.push(id),
                Kind::No => {}
            }
        }
        if !missing.is_empty() {
            let saved = self.saved(system);
            let before = saved.recent.len();
            saved.recent.retain(|id| !missing.contains(id));
            if saved.recent.len() != before {
                self.save(system);
            }
        }
        out
    }

    /// Whether an app can start hidden: LG allows it on its list, or it is a web app. LG's own
    /// screens never are: an app built into the TV (its store, Memory Care, Universal Control
    /// Settings) is kept ready only when LG's own list preloads it, and a hidden app never.
    fn kind(&mut self, system: &impl System, id: &str) -> Kind {
        if let Some(app) = self.lg.iter().find(|a| a.id == id) {
            return if app.allowed && !app.managed {
                Kind::Ready(app.mode.clone())
            } else {
                Kind::No
            };
        }
        if let Some(kind) = self.kinds.get(id) {
            return kind.clone();
        }
        let kind = match system::luna(
            system,
            "com.webos.applicationManager",
            "getAppInfo",
            &json!({"id": id}),
        ) {
            Ok(reply) if reply["returnValue"] == false => Kind::Missing,
            Ok(reply) if reply["appInfo"]["systemApp"] == true => Kind::No,
            Ok(reply) if reply["appInfo"]["visible"] == false => Kind::No,
            Ok(reply) if reply["appInfo"]["type"] == "web" => Kind::Ready("full".into()),
            Ok(_) => Kind::No,
            // No answer: asked again next time.
            Err(_) => return Kind::No,
        };
        self.kinds.insert(id.to_owned(), kind.clone());
        kind
    }

    /// Keeps the belief of which ready apps are loaded in line with SAM's list.
    fn note_running(&mut self, system: &impl System, running: &[Running], plan: &Plan) {
        let wanted = self.wanted(system, plan);
        self.loaded = running
            .iter()
            .filter(|r| {
                wanted.iter().any(|(id, _)| *id == r.id)
                    || self.loading.as_ref().is_some_and(|l| l.id == r.id)
            })
            .map(|r| (r.id.clone(), r.web))
            .collect();
    }

    /// Starts the most wanted ready app that is not loaded and fits under the limit.
    fn start_next(&mut self, system: &impl System, now: u64, plan: &Plan) {
        let Some(memory) = Memory::read(system) else {
            return;
        };
        let Ok(running) = running(system) else {
            return;
        };
        self.note_running(system, &running, plan);
        self.misfit.retain(|_, until| *until > now);
        for (id, mode) in self.wanted(system, plan) {
            if running.iter().any(|r| r.id == id) || self.misfit.contains_key(&id) {
                continue;
            }
            let mb = self.size(&id);
            let after = memory.used_pct(mb * 1024);
            if after > f64::from(plan.limit) - MARGIN_PCT {
                continue;
            }
            match start(system, &id, &mode) {
                Ok(()) => {
                    if std::mem::take(&mut self.refused) {
                        safety::log(system, "ready apps: the TV starts them again");
                    }
                    safety::log(
                        system,
                        &format!(
                            "ready apps: started {id} ({mode}), memory {:.0} % → about {after:.0} % of {} %",
                            memory.used_pct(0),
                            plan.limit
                        ),
                    );
                    self.loading = Some(Loading {
                        id,
                        at: now,
                        before_kb: memory.available_kb,
                    });
                    return;
                }
                Err(error) => {
                    if !std::mem::replace(&mut self.refused, true) {
                        safety::log(system, &format!("ready apps: the TV refused {id}: {error}"));
                    }
                    self.misfit.insert(id, now + MISFIT_MS);
                }
            }
        }
        self.check_next = now + IDLE_CHECK_MS;
    }

    /// An app started in the background: noted if it came to the front, measured once it settled,
    /// and closed again if it took memory over the limit.
    fn settle(&mut self, system: &impl System, now: u64, front: &str, plan: &Plan) {
        let Some(loading) = &self.loading else {
            return;
        };
        let id = loading.id.clone();
        let age = now.saturating_sub(loading.at);
        if front == id && age <= SHOWED_MS {
            // Left in front: it may be you opening it just then. Twice in a row is not chance.
            self.loading = None;
            let saved = self.saved(system);
            let again = saved.suspects.contains(&id);
            saved.suspects.retain(|s| *s != id);
            if again {
                if !saved.shows.contains(&id) {
                    saved.shows.insert(0, id.clone());
                    saved.shows.truncate(32);
                }
            } else {
                saved.suspects.insert(0, id.clone());
                saved.suspects.truncate(32);
            }
            self.save(system);
            safety::log(
                system,
                &if again {
                    format!(
                        "ready apps: {id} came to the front again when started hidden: not started again"
                    )
                } else {
                    format!(
                        "ready apps: {id} came to the front as it started hidden (or was opened)"
                    )
                },
            );
            return;
        }
        if age < SETTLE_MS {
            return;
        }
        let before_kb = loading.before_kb;
        self.loading = None;
        let Some(memory) = Memory::read(system) else {
            return;
        };
        let Ok(running) = running(system) else {
            return;
        };
        let Some(app) = running.iter().find(|r| r.id == id) else {
            // It did not stay: not tried again for a while.
            self.misfit.insert(id, now + MISFIT_MS);
            return;
        };
        let web = app.web;
        let mb = self.measure(system, &id, before_kb, &memory);
        let used = memory.used_pct(0);
        if used > f64::from(plan.limit) && front != id {
            let _ = close(system, &id, web);
            self.misfit.insert(id.clone(), now + MISFIT_MS);
            safety::log(
                system,
                &format!(
                    "ready apps: {id} took {mb} MB, memory {used:.0} % over {} %: closed",
                    plan.limit
                ),
            );
        } else {
            let saved = self.saved(system);
            if saved.suspects.contains(&id) {
                // It stayed hidden this time: coming to the front was you opening it.
                saved.suspects.retain(|s| *s != id);
                self.save(system);
            }
            self.loaded.insert(id, web);
        }
        self.note_running(system, &running, plan);
    }

    /// Records what starting an app took (the drop in available memory since its start, averaged
    /// with the last time) and returns this time's figure in MB.
    fn measure(&mut self, system: &impl System, id: &str, before_kb: u64, now: &Memory) -> u64 {
        let mb = (before_kb.saturating_sub(now.available_kb) / 1024).max(10);
        let saved = self.saved(system);
        let size = saved.sizes.get(id).map_or(mb, |old| (old + mb) / 2);
        saved.sizes.insert(id.to_owned(), size);
        if saved.sizes.len() > 64 {
            let stale: Vec<String> = saved
                .sizes
                .keys()
                .filter(|k| !saved.recent.contains(k) && *k != id)
                .cloned()
                .collect();
            for k in stale {
                saved.sizes.remove(&k);
            }
        }
        self.save(system);
        mb
    }

    /// What starting an app takes: as measured, else LG's figure, else a cautious guess.
    fn size(&self, id: &str) -> u64 {
        self.saved
            .as_ref()
            .and_then(|s| s.sizes.get(id).copied())
            .or_else(|| self.lg.iter().find(|a| a.id == id).and_then(|a| a.mb))
            .unwrap_or(DEFAULT_MB)
    }

    /// Publishes what is ready for the launcher's panel, when it changed.
    fn publish(&mut self, system: &impl System, on: bool) {
        let limit = self.saved.as_ref().map_or(80, |s| s.plan.limit);
        let status = json!({
            "on": on,
            "limit": limit,
            "ready": self.loaded.keys().collect::<Vec<_>>(),
        });
        if self.published.as_ref() != Some(&status)
            && system::write_json(system, STATUS, &status).is_ok()
        {
            self.published = Some(status);
        }
    }
}

fn lg_entry(value: &Value) -> Option<Lg> {
    let id = value["id"].as_str().filter(|id| crate::valid_app_id(id))?;
    let mode = value["preloadMode"]
        .as_str()
        .filter(|m| ["full", "semi-full", "partial", "criu"].contains(m))
        .unwrap_or("full");
    // As LG has it, so switching it off (or back on) changes nothing else.
    let mut entry = json!({"id": id, "isEnabled": value["isEnabled"] == true});
    for key in ["isAllowed", "preloadMode", "preloadType"] {
        if let Some(v) = value.get(key).filter(|v| v.is_boolean() || v.is_string()) {
            entry[key] = v.clone();
        }
    }
    for key in ["requiredMemory", "staticPriority"] {
        if let Some(v) = value.get(key).filter(|v| v.is_u64()) {
            entry[key] = v.clone();
        }
    }
    Some(Lg {
        id: id.to_owned(),
        entry,
        enabled: value["isEnabled"] == true,
        allowed: value["isAllowed"] != false,
        managed: value["extPolicy"].as_array().is_some_and(|a| !a.is_empty()),
        mode: mode.to_owned(),
        mb: value["requiredMemory"]
            .as_u64()
            .filter(|mb| (1..=4096).contains(mb)),
    })
}

fn set_policy(system: &impl System, entry: &Value) -> bool {
    system::luna(
        system,
        "com.webos.service.preloadmanager",
        "setPreloadPolicy",
        &json!({"application": entry}),
    )
    .is_ok_and(|r| r["returnValue"] == true)
}

fn running(system: &impl System) -> crate::Result<Vec<Running>> {
    let reply = crate::accepted(system::luna(
        system,
        "com.webos.applicationManager",
        "running",
        &json!({}),
    )?)?;
    Ok(reply["running"]
        .as_array()
        .map(|list| {
            list.iter()
                .take(64)
                .filter_map(|e| {
                    let id = e["id"].as_str().filter(|id| crate::valid_app_id(id))?;
                    Some(Running {
                        id: id.to_owned(),
                        web: e["appType"] == "web",
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Starts an app hidden, as LG's preload manager does.
fn start(system: &impl System, id: &str, mode: &str) -> crate::Result<()> {
    crate::accepted(system::luna(
        system,
        "com.webos.applicationManager",
        "launch",
        &json!({"id": id, "preload": mode}),
    )?)
    .map(|_| ())
}

/// Closes an app: web apps through WebAppMgr (SAM's close only sends them to the background).
fn close(system: &impl System, id: &str, web: bool) -> bool {
    let reply = if web {
        system::luna(
            system,
            "com.palm.webappmanager",
            "killApp",
            &json!({"appId": id}),
        )
    } else {
        system::luna(
            system,
            "com.webos.applicationManager",
            "closeByAppId",
            &json!({"id": id}),
        )
    };
    reply.is_ok_and(|r| r["returnValue"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_read_from_meminfo() {
        let m = Memory::parse(
            "MemTotal:        2900000 kB\nMemFree:          300000 kB\nMemAvailable:     870000 kB\n",
        )
        .unwrap();
        assert_eq!(m.total_kb, 2_900_000);
        assert_eq!(m.available_kb, 870_000);
        assert!((m.used_pct(0) - 70.0).abs() < 0.01);
        assert!((m.used_pct(290_000) - 80.0).abs() < 0.01);
        assert_eq!(Memory::parse("MemTotal: 0 kB\nMemAvailable: 1 kB\n"), None);
        assert_eq!(Memory::parse("MemTotal: 100 kB\n"), None);
    }

    #[test]
    fn plans_are_bounded() {
        let plan = Plan::parse(
            r#"{"apps": 9, "limit": 99, "favourites": ["netflix", "com.webos.app.hdmi1", "uk.scoty.splendid.player", "../x"]}"#,
        )
        .unwrap();
        assert_eq!(plan.apps, 5);
        assert_eq!(plan.limit, 95);
        assert_eq!(plan.favourites, vec!["netflix".to_owned()]);
        assert_eq!(Plan::parse("{}").unwrap(), Plan::default());
        assert_eq!(Plan::default().limit, 80);
        assert!(Plan::parse("not json").is_none());
    }

    #[test]
    fn lg_essentials_are_never_ours() {
        for id in [
            "com.webos.app.home",
            "com.webos.app.livetv",
            "com.webos.app.hdmi3",
            "com.webos.app.usbc1",
            "com.webos.app.externalinput.av1",
            "com.palm.app.settings",
            "airplay",
            "uk.scoty.splendid",
            "uk.scoty.splendid.player",
        ] {
            assert!(!counts(id), "{id}");
        }
        for id in [
            "netflix",
            "youtube.leanback.v4",
            "amazon",
            "com.webos.app.browser",
            "org.jellyfin.webos",
        ] {
            assert!(counts(id), "{id}");
        }
    }

    #[test]
    fn lg_entries_keep_only_what_set_policy_takes() {
        let app = lg_entry(&json!({
            "id": "netflix", "isEnabled": true, "isAllowed": true, "preloadMode": "criu",
            "preloadType": "periodic", "requiredMemory": 180, "extra": {"x": 1}
        }))
        .unwrap();
        assert_eq!(
            app.entry,
            json!({"id": "netflix", "isEnabled": true, "isAllowed": true, "preloadMode": "criu",
                   "preloadType": "periodic", "requiredMemory": 180})
        );
        assert_eq!(app.mode, "criu");
        assert_eq!(app.mb, Some(180));
        assert!(!app.managed);
        let home = lg_entry(&json!({"id": "com.webos.app.home", "isEnabled": true, "extPolicy": ["x"], "preloadMode": "bogus"})).unwrap();
        assert!(home.managed);
        assert_eq!(home.mode, "full");
        assert!(lg_entry(&json!({"id": "../etc"})).is_none());
    }
}
