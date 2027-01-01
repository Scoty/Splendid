//! The safety-net supervisor: a small root daemon started by the boot hook.
//!
//! Once a second it:
//! - notices launcher starts (new processes of the installed executable) and applies the crash
//!   policy: roll back an unconfirmed build, else restart degraded, else give Home back to LG;
//! - kills a launcher whose heartbeat stalled while it was in front;
//! - after SAM relaunched Home (the Home key, switching the TV on), asks the launcher again to
//!   show its window while it stays hidden, and starts it again if it never shows;
//! - confirms a build after 90 s of healthy heartbeats and keeps it as last-known-good;
//! - clears the boot hook's count of unconfirmed boots once Splendid ran healthily, and leaves a
//!   boot that kept the TV off out of it (the TV restarts itself in standby);
//! - honours the launcher's "open LG Home" request and the Home-key gestures;
//! - takes Home back after a temporary escape, once another app is opened;
//! - ends a copy of Splendid opened as an app before it became Home, once it is not in front;
//! - has the preload manager leave Home alone while Splendid holds its place (see
//!   [`crate::webos`]);
//! - keeps the last apps used ready in the background in place of LG's preload list, under a
//!   memory limit, and closes them when the app in front needs the memory (see [`crate::warmup`]);
//! - runs each new launcher at nice -10, when it could not do so itself;
//! - purges everything if the package was uninstalled (the reaper);
//! - after an update, ends the old build's launcher while another app is in front and hands
//!   over to the new helper once the update is confirmed, so nothing of the old build keeps
//!   running until the next reboot;
//! - publishes status and telemetry for Settings and the remote agent, and keeps the agent up.
use crate::{
    APP, EXE, HELPER, Result,
    home::{self, HOME, Home},
    keys::Gesture,
    safety::{self, Escalation},
    system::{self, System},
    telemetry::Sampler,
    webos::{self, Preload},
};
use std::{
    cell::OnceCell,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

/// A relaunch passed on to the launcher whose window has not shown since (see
/// `Supervisor::watch_relaunch`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RelaunchWatch {
    pid: u32,
    /// When SAM relaunched Home (uptime ms).
    since: u64,
    /// When the launcher was last asked to show its window.
    asked: u64,
    /// How many times it was asked again.
    again: u32,
}

/// A restart asked for (`splendidctl restart`, the server's page) with Home in front: Home is
/// opened again once the old launcher is gone (see `Supervisor::finish_restart`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Restart {
    /// The launchers told to close.
    old: Vec<u32>,
    /// When they were told (uptime ms).
    since: u64,
    /// When Home was last opened for it, and how many times.
    opened: Option<u64>,
    opens: u32,
}

/// The last relaunch the Home registration passed on: (launcher pid, uptime ms). Written by the
/// registration's reader thread, taken by the supervisor's tick.
type Relaunched = Arc<Mutex<Option<(u32, u64)>>>;

/// Where LG's jailer roots the apps SAM starts: each app's files show under `<JAILS>/<app id>`.
const JAILS: &str = "/var/palm/jail";

/// After a relaunch, the launcher's window has this long to show before the launcher is asked
/// again, once a second: webOS drops a request made while the TV is still switching on.
pub const RELAUNCH_ASK_AGAIN_MS: u64 = 2_000;
/// Still hidden this long after the relaunch, the launcher is started again: a new window
/// always shows.
pub const RELAUNCH_RESTART_MS: u64 = 6_000;

/// A launcher told to close for a restart has this long to do so before it is killed.
const RESTART_CLOSE_MS: u64 = 8_000;
/// After Home was opened for a restart, its launcher has this long to appear before Home is
/// opened again …
const RESTART_OPEN_MS: u64 = 3_000;
/// … this many times in all.
const RESTART_OPENS: u32 = 3;

/// The launcher's nice value: frames came out steadier at -10 on a busy TV (native-tv on a B3:
/// 14-19 ms apart at normal priority, 15-18 ms at -10, with LG's driver threads keeping the load
/// average near 30). The launcher sets it itself as Home (`src/lifecycle.rs`); keep them equal.
pub const LAUNCHER_NICE: i32 = -10;
/// The first try after the boot's takeover failed waits this long; each next one twice as long.
const BOOT_RETRY_MS: u64 = 30_000;
/// Tries after the boot's three, before LG's Home is left for the rest of the boot.
const BOOT_RETRIES: u32 = 4;
/// A boot has to last this long before the boot hook's count of it is cleared or set aside.
const BOOT_SURVIVED_MS: u64 = 120_000;
/// Until a boot is settled (`weigh_boot`), whether the TV is off is asked this often …
const BOOT_LOOK_MS: u64 = 30_000;
/// … and this often once a launcher runs.
const BOOT_LOOK_LAUNCHER_MS: u64 = 5_000;

/// The program this process runs, read through `/proc/self/exe`: a link the kernel keeps to it
/// even once its file was replaced. `system::read` never follows a link, so it can't read it.
fn running_program(system: &impl System, limit: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(system.path(Path::new("/proc/self/exe"))).ok()?;
    let mut bytes = vec![];
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

/// The recovery helper the boot hook starts the supervisor from (see `safety::install_tools`).
fn installed_helper() -> String {
    format!("{}/{HELPER}", safety::BIN)
}

/// What the main loop should do after a tick.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Continue,
    Exit,
    /// A new helper was installed in `bin/`: run it in this process (see `Supervisor::replaced`).
    Replace,
}

pub struct Supervisor<'a, S: System> {
    system: &'a S,
    app_dir: String,
    started_at: u64,
    last_tick: Option<u64>,
    boot_reset: bool,
    /// The count of unconfirmed boots as the boot hook left it, this boot included, until this
    /// boot is settled (see `weigh_boot`).
    boot_counted: Option<u32>,
    /// This boot is out of that count for now: the TV is off and Home was not needed yet.
    boot_set_aside: bool,
    /// When `weigh_boot` last asked whether the TV is off (uptime ms).
    boot_looked: Option<u64>,
    /// This tick's look at what every process runs (`system::executables`), taken by the first
    /// look-up and shared by the rest: the launchers are looked for up to five times a tick, and
    /// each look reads all of `/proc`. Taken again after the tick acted on launchers.
    seen: OnceCell<Vec<(u32, PathBuf)>>,
    known: Vec<u32>,
    /// The user each known launcher runs as, kept until it is gone: its `bye` counts only when
    /// root or that user wrote it.
    users: Vec<(u32, u32)>,
    /// Taking Home back failed this many times in a row; the next try waits until
    /// `retake_next` (uptime ms). Each failure restores LG's Home, which stops it.
    retake_failures: u32,
    retake_next: u64,
    /// The boot's takeover failed: the uptime (ms) of the next try, and the tries so far (see
    /// `retry_boot`).
    boot_retry: Option<(u64, u32)>,
    /// Launchers whose end has been accounted for (seen and gone, or missed by the scans and
    /// counted from their beat), newest last, so an old beat is never counted again.
    ended: Vec<u32>,
    /// The last launcher that went away ended normally (it left its pid in `inbox/bye`).
    clean_exit: bool,
    /// Launchers the supervisor itself stopped (giving Home to LG, a requested rollback): their
    /// end is not a crash, though SIGKILL leaves no `bye`.
    dismissed: Vec<u32>,
    /// A snapshot that failed (a full disk) is tried again only after this (uptime ms), with a
    /// back-off: each try copies and hashes the whole app.
    confirm_retry_at: u64,
    confirm_failures: u32,
    starts: Vec<u64>,
    healthy_since: Option<u64>,
    healthy_beat: Option<(u32, String)>,
    stale_checks: u32,
    /// After a suspend the launcher needs a moment to beat again.
    grace_until: u64,
    missing_since: Option<u64>,
    away_polls: u32,
    last_publish: u64,
    sampler: Sampler,
    agent: Option<Child>,
    agent_started: u64,
    agent_backoff: u64,
    agent_next: u64,
    played: crate::played::Tracker,
    /// Watch time, when the person turned it on.
    watch: crate::watch::Recorder,
    /// `splendid-helper youtube` while the YouTube app is in front.
    youtube: Option<Child>,
    youtube_next: u64,
    youtube_follow: crate::youtube::Follow,
    /// `splendid-helper package sync` after an update.
    packages: Option<Child>,
    /// SAM's registration of the launcher running as Home, made on its behalf: (launcher pid,
    /// `luna-send -i -a com.webos.app.home …/registerNativeApp`).
    registration: Option<(u32, Child)>,
    registration_next: u64,
    registration_failures: u32,
    /// Relaunches the registration passed on, for `watch_relaunch`.
    relaunched: Relaunched,
    relaunch_watch: Option<RelaunchWatch>,
    /// A restart asked for whose new launcher has not been seen yet.
    restart: Option<Restart>,
    /// Next time Home's preload switch is sent.
    preload_next: u64,
    /// The preload manager accepted "don't preload Home" and has not been told otherwise yet.
    preload_off: bool,
    /// It refused (logged once).
    preload_refused: bool,
    /// Ready apps: the last apps used, kept loaded in the background (`inbox/warmup`).
    warmup: crate::warmup::Warmup,
    /// Remote buttons the person changed, kept in place when LG writes its own back.
    remote_keys: crate::remote_keys::Keeper,
    /// What LG collects, kept off where the person asked.
    privacy: crate::privacy::Keeper,
    /// LG's ad servers blocked through the hosts file, where the person asked.
    adblock: crate::adblock::Keeper,
    game: crate::game::Keeper,
    /// Screen time limits, where the person set them.
    screen_time: crate::screen_time::Keeper,
    /// Apps that sell the TV's connection or mine crypto: found, removed when asked, blocked.
    unwanted: crate::unwanted::Keeper,
    /// The recovery helper this supervisor runs (`bin/splendid-helper`, by file identity), when
    /// it was started from there, as the boot hook and `enable` do.
    helper: Option<(u64, u64)>,
    /// Running the new helper failed once: not tried again by this process.
    replace_failed: bool,
    /// When a launcher of the build before an update was first seen with the new package in place.
    update_seen: Option<u64>,
}

impl<'a, S: System> Supervisor<'a, S> {
    pub fn new(system: &'a S, app_dir: String) -> Self {
        let now = system.uptime_ms();
        Self {
            system,
            app_dir,
            started_at: now,
            last_tick: None,
            boot_reset: false,
            boot_counted: None,
            boot_set_aside: false,
            boot_looked: None,
            seen: OnceCell::new(),
            known: vec![],
            users: vec![],
            ended: vec![],
            retake_failures: 0,
            retake_next: 0,
            boot_retry: None,
            clean_exit: false,
            dismissed: vec![],
            confirm_retry_at: 0,
            confirm_failures: 0,
            starts: vec![],
            healthy_since: None,
            healthy_beat: None,
            stale_checks: 0,
            grace_until: 0,
            missing_since: None,
            away_polls: 0,
            last_publish: 0,
            sampler: Sampler::default(),
            agent: None,
            agent_started: 0,
            agent_backoff: 5_000,
            agent_next: 0,
            played: crate::played::Tracker::default(),
            watch: crate::watch::Recorder::default(),
            youtube: None,
            registration: None,
            registration_next: 0,
            registration_failures: 0,
            relaunched: Arc::default(),
            relaunch_watch: None,
            restart: None,
            youtube_next: 0,
            youtube_follow: Default::default(),
            packages: None,
            preload_next: 0,
            preload_off: false,
            preload_refused: false,
            warmup: crate::warmup::Warmup::default(),
            remote_keys: {
                let mut keeper = crate::remote_keys::Keeper::default();
                keeper.woke(now);
                keeper
            },
            privacy: {
                let mut keeper = crate::privacy::Keeper::default();
                keeper.woke(now);
                keeper
            },
            adblock: crate::adblock::Keeper::default(),
            game: crate::game::Keeper::default(),
            screen_time: crate::screen_time::Keeper::default(),
            unwanted: crate::unwanted::Keeper::default(),
            helper: system::file_id(system, installed_helper())
                .filter(|id| system::file_id(system, "/proc/self/exe") == Some(*id)),
            replace_failed: false,
            update_seen: None,
        }
    }

    fn home(&self) -> Home<'a, S> {
        Home::new(self.system)
    }

    fn exe(&self) -> String {
        format!("{}/{EXE}", self.app_dir)
    }

    /// Takes Home at boot if wanted and allowed. Retries while SAM is still starting.
    pub fn boot(&mut self, allow_takeover: bool) {
        let system = self.system;
        let _ = system::mkdir(system, crate::RUN);
        let _ = system::chmod(system, crate::RUN, 0o755);
        let _ = system::mkdir(system, crate::INBOX);
        let _ = system::chmod(system, crate::INBOX, 0o1777);
        // After a restart asked for in Splendid, its Home comes to the front whatever the TV
        // opened (LG's Home, the last input); otherwise only in place of LG's Home.
        let restarted = system::exists(system, safety::RESTART_BOOT);
        let _ = system::remove(system, safety::RESTART_BOOT);
        if !allow_takeover || !system::exists(system, safety::ENABLED) {
            safety::log(system, "boot: takeover not requested");
            return;
        }
        if let Some(mode) = safety::safe_mode(system) {
            safety::log(
                system,
                &format!("boot: safe mode ({}), LG Home kept", mode.reason),
            );
            return;
        }
        // The boot hook has just counted this boot.
        self.boot_counted =
            Some(safety::read_u32(system, safety::BOOT_ATTEMPTS)).filter(|counted| *counted > 0);
        let Ok(Some(config)) = home::load(system) else {
            safety::log(system, "boot: no takeover configuration");
            return;
        };
        let front = self.home().foreground().unwrap_or_default();
        safety::log(
            system,
            &format!(
                "boot: {} in front{}",
                if front.is_empty() { "nothing" } else { &front },
                if restarted {
                    ", after a restart asked for in Splendid"
                } else {
                    ""
                }
            ),
        );
        for attempt in 1..=3 {
            match self.home().apply(&config, restarted) {
                Ok(()) => {
                    safety::log(system, "boot: Splendid is Home");
                    return;
                }
                Err(e) => {
                    safety::log(
                        system,
                        &format!("boot: takeover attempt {attempt} failed: {e}"),
                    );
                    if attempt < 3 {
                        for _ in 0..10 {
                            system.pause();
                        }
                    }
                }
            }
        }
        // A cold boot can keep LG's services busy past these tries: later ones follow, rather
        // than LG's Home for the whole boot.
        self.boot_retry = Some((system.uptime_ms() + BOOT_RETRY_MS, 0));
        safety::log(
            system,
            &format!("boot: next try in {} s", BOOT_RETRY_MS / 1000),
        );
    }

    /// The boot's takeover failed its three tries: it is tried again 30 s later, then 1, 2 and
    /// 4 minutes after each failure, while Splendid is still to be Home and nobody asked for
    /// LG's (holding Home, safe mode). Splendid comes to the front only in place of LG's Home
    /// (`Home::apply`); someone watching something else stays on it.
    fn retry_boot(&mut self, now: u64) {
        let Some((at, tries)) = self.boot_retry else {
            return;
        };
        if now < at {
            return;
        }
        let system = self.system;
        let wanted = system::exists(system, safety::ENABLED)
            && safety::safe_mode(system).is_none()
            && !system::exists(system, safety::RELEASED)
            && !self.home().mounted();
        let config = home::load(system).ok().flatten();
        let (true, Some(config)) = (wanted, config) else {
            self.boot_retry = None;
            return;
        };
        match self.home().apply(&config, false) {
            Ok(()) => {
                self.boot_retry = None;
                safety::log(system, "boot: Splendid is Home (on a later try)");
            }
            Err(e) => {
                let tries = tries + 1;
                if tries >= BOOT_RETRIES {
                    self.boot_retry = None;
                    safety::log(
                        system,
                        &format!("boot: takeover failed again: {e}; LG Home for this boot"),
                    );
                } else {
                    let wait = BOOT_RETRY_MS << tries;
                    self.boot_retry = Some((now + wait, tries));
                    safety::log(
                        system,
                        &format!(
                            "boot: takeover failed again: {e}; next try in {} s",
                            wait / 1000
                        ),
                    );
                }
            }
        }
    }

    /// Whether this boot belongs in the boot hook's count of boots without a healthy start. An LG
    /// TV that is off restarts itself and stays off: with Always Ready on, LG's `alwaysready`
    /// service does it every 6 hours (`ARRebootTimer`, seen on a C4 on webOS 11.2; a G5 keeps the
    /// same rhythm). Nothing starts Home then, so no launcher can beat, and half a day off put a
    /// healthy Splendid in safe mode. Such a boot says nothing about Splendid. Once it has lasted two minutes and the TV is off, the count goes back to
    /// what it was before it: earlier failed starts stay in it.
    ///
    /// The boot counts again once the TV is on and Home is needed: a launcher runs, or nothing or
    /// Home is in front with no launcher. Once a launcher was seen with the TV on, only a healthy
    /// run clears the count. A TV that does not say whether it is off counts as on.
    fn weigh_boot(&mut self, now: u64) {
        let Some(counted) = self.boot_counted else {
            return;
        };
        let launcher = !self.known.is_empty();
        let every = if launcher {
            BOOT_LOOK_LAUNCHER_MS
        } else {
            BOOT_LOOK_MS
        };
        if self
            .boot_looked
            .is_some_and(|at| now.saturating_sub(at) < every)
        {
            return;
        }
        self.boot_looked = Some(now);
        let system = self.system;
        if webos::tv_off(system) {
            if !self.boot_set_aside && now.saturating_sub(self.started_at) >= BOOT_SURVIVED_MS {
                self.boot_set_aside = true;
                let _ = safety::write_u32(system, safety::BOOT_ATTEMPTS, counted - 1);
                safety::log(
                    system,
                    "boot: the TV is off, Home was not needed: not counted as a failed start",
                );
            }
            return;
        }
        let needed = launcher || {
            let front = self.home().foreground().unwrap_or_default();
            front.is_empty() || front == HOME
        };
        if self.boot_set_aside && needed {
            self.boot_set_aside = false;
            let _ = safety::write_u32(system, safety::BOOT_ATTEMPTS, counted);
        }
        if launcher {
            self.boot_counted = None;
        }
    }

    pub fn tick(&mut self, gestures: &[Gesture]) -> Next {
        let system = self.system;
        let now = system.uptime_ms();
        self.seen = OnceCell::new();
        // A long gap means the TV was suspended: stale beats are not stalls then.
        if let Some(last) = self
            .last_tick
            .filter(|last| now.saturating_sub(*last) > 15_000)
        {
            // A relaunch from before the TV slept is no longer waited for; one SAM sent as the
            // TV woke is.
            self.relaunch_watch = None;
            if let Ok(mut pending) = self.relaunched.lock()
                && pending.is_some_and(|(_, at)| at <= last)
            {
                *pending = None;
            }
            // A launcher that slept had no time to close.
            if let Some(restart) = &mut self.restart {
                restart.since = now;
            }
            self.stale_checks = 0;
            self.healthy_since = None;
            self.grace_until = now + 10_000;
            // The preload manager forgets Home's switch at each switch-on.
            self.preload_next = 0;
            self.warmup.woke();
            // LG writes its remote buttons back at each switch-on.
            self.remote_keys.woke(now);
            // And may switch its log uploads and consents on again.
            self.privacy.woke(now);
            // A limit that switched it off may still hold.
            self.screen_time.woke();
        }
        self.last_tick = Some(now);

        // The boot hook counts boots without a confirmed healthy start: the count is cleared
        // once the TV has been up two minutes and Splendid, if it is Home, has beaten healthily
        // for half a minute (or LG Home is in use, so nothing of ours runs at boot).
        if !self.boot_reset
            && now.saturating_sub(self.started_at) >= BOOT_SURVIVED_MS
            && (self
                .healthy_since
                .is_some_and(|since| now.saturating_sub(since) >= 30_000)
                || !self.home().mounted())
        {
            self.boot_reset = true;
            self.boot_counted = None;
            let _ = safety::write_u32(system, safety::BOOT_ATTEMPTS, 0);
        }

        if self.reap(now) {
            self.watch.flush(system);
            return Next::Exit;
        }

        for gesture in gestures {
            match gesture {
                Gesture::HomeHeld => self.release(true, "lg-home", "Opening LG Home"),
                Gesture::Panic => {
                    self.release(false, "panic", "Splendid is paused: LG Home is active");
                    let _ = safety::enter_safe_mode(system, "Home pressed 5 times");
                }
            }
            self.look_again();
        }
        if system::exists(system, safety::REQUEST) {
            let request = safety::inbox_text(system, safety::REQUEST, &self.launcher_users());
            let _ = system::remove(system, safety::REQUEST);
            match request {
                Some(request) => self.handle_request(&request),
                None => safety::log(system, "request from another user ignored"),
            }
            self.look_again();
        }

        self.track_starts(now);
        self.finish_restart(now);
        self.weigh_boot(now);
        if safety::crash_loop(&self.starts, now) {
            self.escalate();
            self.look_again();
        }
        self.keep_registration(now);
        self.watch_beat(now);
        self.watch_relaunch(now);
        self.retry_boot(now);
        self.retake(now);
        self.keep_preload(now);

        if now.saturating_sub(self.last_publish) >= 5_000 || self.last_publish == 0 {
            self.last_publish = now.max(1);
            self.publish();
            let users = self.launcher_users();
            let front = self.track_played(now, &users);
            self.retire_old_launchers(now, front.as_deref());
            self.end_app_copies(front.as_deref());
            if self.watch.on(system) {
                let seen = front.clone().or_else(|| self.home().foreground().ok());
                self.watch.update(system, seen.as_deref());
            }
            if self.game.needs_front(system) {
                let seen = front.clone().or_else(|| self.home().foreground().ok());
                self.game.step(system, seen.as_deref());
            }
            let limits = crate::screen_time::wanted(system);
            if limits.is_some() || self.screen_time.active(system) {
                let seen = front.clone().or_else(|| self.home().foreground().ok());
                self.screen_time
                    .step(system, now, limits, seen.as_deref(), &mut self.watch);
            }
            self.keep_ready(now, &users, front);
            let mounted = self.home().mounted();
            self.remote_keys.step(system, now, mounted);
            self.privacy.step(system, now);
            self.adblock.step(system, now);
            if self.replaced() {
                self.stop_children();
                return Next::Replace;
            }
        }
        self.warmup.guard(system, now);
        // The launcher's request is taken at once; the keeper paces its own looks.
        let users = if system::exists(system, splendid_protocol::unwanted::REQUEST) {
            self.launcher_users()
        } else {
            vec![]
        };
        self.unwanted.step(system, now, &users);
        self.keep_agent(now);
        Next::Continue
    }

    /// Ends Home registrations an earlier supervisor left running. Its `luna-send` outlived it
    /// when it was killed (by hand to update it, or a crash), and one Home then stayed registered
    /// several times, to processes that pass nothing on. Called before this one registers.
    pub fn end_old_registrations(&self) {
        let system = self.system;
        let own = std::process::id();
        let old: Vec<u32> = system::processes(system)
            .into_iter()
            .filter(|(pid, args, _)| *pid != own && is_home_registration(args))
            .map(|(pid, ..)| pid)
            .collect();
        if old.is_empty() {
            return;
        }
        for pid in &old {
            let _ = system.signal(*pid, false);
        }
        safety::log(
            system,
            &format!(
                "ended {} Home registration(s) left by an earlier supervisor",
                old.len()
            ),
        );
    }

    /// Launchers still running the build before an update: the package was replaced under them,
    /// so their executable shows as deleted.
    fn old_launchers(&self) -> Vec<u32> {
        let exe = self.system.path(Path::new(&self.exe()));
        self.seen()
            .iter()
            .filter(|(_, path)| {
                path.to_str()
                    .and_then(|p| p.strip_suffix(" (deleted)"))
                    .is_some_and(|p| Path::new(p) == exe)
            })
            .map(|(pid, _)| *pid)
            .collect()
    }

    /// After an update, the launcher of the build before is ended, cleanly, while an app covers
    /// the screen (never while Home or Splendid is on it, or one of LG's overlays over it): the
    /// next Home press starts the new build, which can then be confirmed. Only once the new
    /// package has been in place for half a minute, so never while it is still being written.
    fn retire_old_launchers(&mut self, now: u64, front: Option<&str>) {
        let system = self.system;
        let old = self.old_launchers();
        if old.is_empty()
            || !system::exists(system, self.exe())
            || !system::exists(system, format!("{}/appinfo.json", self.app_dir))
        {
            self.update_seen = None;
            return;
        }
        let since = *self.update_seen.get_or_insert(now);
        let Some(front) = front.filter(|f| covers_home(f)) else {
            return;
        };
        if now.saturating_sub(since) < 30_000 {
            return;
        }
        for pid in old {
            if self.dismissed.contains(&pid) {
                continue;
            }
            safety::log(
                system,
                &format!(
                    "launcher {pid} is the build before the update: ended while {front} is in front"
                ),
            );
            // Not a crash: SIGTERM lets it say goodbye, and it is dismissed besides.
            self.dismissed.push(pid);
            let _ = system.signal(pid, false);
        }
    }

    /// Splendid opened as an ordinary app before it became Home (to run the setup, say) went on
    /// running behind Home: two launchers holding memory, and both writing the heartbeat. Once
    /// Splendid is Home and such a copy is not in front, it is ended, cleanly (SIGTERM lets it say
    /// goodbye, and it is dismissed besides). Opened from its tile while Splendid is Home, the
    /// launcher never starts a copy: it hands over to Home and quits (`redirect_to_home`).
    fn end_app_copies(&mut self, front: Option<&str>) {
        let system = self.system;
        let copies: Vec<u32> = self
            .app_copy_pids()
            .into_iter()
            .filter(|pid| !self.dismissed.contains(pid))
            .collect();
        if copies.is_empty() || !self.home().mounted() {
            return;
        }
        let front = match front {
            Some(front) => front.to_owned(),
            None => self.home().foreground().unwrap_or_default(),
        };
        if front.is_empty() || front == APP {
            return;
        }
        for pid in copies {
            safety::log(
                system,
                &format!(
                    "launcher {pid} was opened as an app and Splendid is Home now: ended while \
                     {front} is in front"
                ),
            );
            self.dismissed.push(pid);
            let _ = system.signal(pid, false);
        }
    }

    /// A new recovery helper was installed in `bin/` (`confirm` copies a healthy update's tools
    /// there, and `enable` does): this supervisor should hand over to it rather than keep running
    /// the old one until the next reboot. Not while a player update it started is still running, or
    /// a restart still has to open Home again.
    fn replaced(&mut self) -> bool {
        let system = self.system;
        let Some(ours) = self.helper else {
            return false;
        };
        if self.replace_failed
            || self.restart.is_some()
            || self
                .packages
                .as_mut()
                .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
        {
            return false;
        }
        let Some(installed) = system::file_id(system, installed_helper()) else {
            return false;
        };
        if installed == ours {
            return false;
        }
        // The same program copied again (`enable` run twice, or the build it came with
        // confirmed) needs no hand-over.
        const LIMIT: usize = 32 * 1024 * 1024;
        let same = match (
            running_program(system, LIMIT),
            system::read(system, installed_helper(), LIMIT),
        ) {
            (Some(running), Ok(new)) => running == new,
            _ => false,
        };
        if same {
            self.helper = Some(installed);
            return false;
        }
        safety::log(
            system,
            "a new helper was installed: the supervisor restarts on it",
        );
        true
    }

    /// Before handing over to a new helper: what this supervisor started ends with it, so the
    /// new one does not find them still running beside its own.
    fn stop_children(&mut self) {
        self.watch.flush(self.system);
        self.stop_agent();
        self.stop_youtube();
        if let Some((_, mut child)) = self.registration.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Running the new helper failed (see `run`): this process carries on as it was.
    pub fn replace_failed(&mut self, error: &str) {
        self.replace_failed = true;
        safety::log(
            self.system,
            &format!("restart on the new helper failed: {error}"),
        );
    }

    fn app_copy_pids(&self) -> Vec<u32> {
        app_copies_in(self.system, &self.app_dir, self.seen())
    }

    /// What every process runs, as this tick saw it (see `seen`).
    fn seen(&self) -> &[(u32, PathBuf)] {
        self.seen.get_or_init(|| system::executables(self.system))
    }

    /// The tick started or stopped launchers: the next look-up looks at `/proc` again.
    fn look_again(&mut self) {
        self.seen.take();
    }

    /// Launcher processes: anything running the installed executable.
    fn launcher_pids(&self) -> Vec<u32> {
        system::running(self.seen(), &self.system.path(Path::new(&self.exe())))
    }

    /// The users the running launchers run as: besides root, only they may ask in the inbox.
    fn launcher_users(&self) -> Vec<u32> {
        self.launcher_pids()
            .into_iter()
            .filter_map(|pid| system::owner(self.system, format!("/proc/{pid}")))
            .collect()
    }

    /// Counts the starts that follow a bad end. A launcher that SAM, a signal or the user closed
    /// says goodbye on its way out; one that crashed, was killed or stalled does not.
    fn track_starts(&mut self, now: u64) {
        let pids = self.launcher_pids();
        if self.known.iter().any(|pid| !pids.contains(pid)) {
            let root = system::owner(self.system, crate::RUN);
            let bye = system::text_and_owner(self.system, safety::BYE).and_then(|(text, owner)| {
                let pid = text.parse::<u32>().ok()?;
                (Some(owner) == root || self.users.contains(&(pid, owner))).then_some(pid)
            });
            self.clean_exit = self
                .known
                .iter()
                .filter(|pid| !pids.contains(pid))
                .all(|pid| bye == Some(*pid) || self.dismissed.contains(pid));
            let _ = system::remove(self.system, safety::BYE);
        }
        self.dismissed.retain(|pid| pids.contains(pid));
        self.users.retain(|(pid, _)| pids.contains(pid));
        for pid in &pids {
            if !self.known.contains(pid) {
                if let Some(uid) = system::owner(self.system, format!("/proc/{pid}")) {
                    self.users.push((*pid, uid));
                }
                self.raise_priority(*pid);
                if std::mem::take(&mut self.clean_exit) {
                    continue;
                }
                self.starts.push(now);
                let _ = system::append(self.system, safety::STARTS, &now.to_string());
            }
        }
        // A launcher that dies within a second can come and go between two scans. Its first
        // beat (written before the window opens) still names it: gone, never seen and without
        // a bye, it was a start that failed.
        self.ended
            .extend(self.known.iter().filter(|pid| !pids.contains(pid)));
        if let Some(beat) = safety::read_beat(self.system)
            && !pids.contains(&beat.pid)
            && !self.known.contains(&beat.pid)
            && !self.ended.contains(&beat.pid)
            && now.saturating_sub(beat.at) <= 5_000
        {
            self.ended.push(beat.pid);
            let root = system::owner(self.system, crate::RUN);
            let said_bye = system::text_and_owner(self.system, safety::BYE)
                .is_some_and(|(text, owner)| Some(owner) == root && text == beat.pid.to_string());
            if !said_bye {
                self.starts.push(now);
                let _ = system::append(self.system, safety::STARTS, &now.to_string());
            }
        }
        let excess = self.ended.len().saturating_sub(32);
        self.ended.drain(..excess);
        self.known = pids;
        self.starts.retain(|t| now.saturating_sub(*t) <= 600_000);
    }

    /// The build that is crash-looping: the one a live launcher reports, else the installed one.
    /// The beat file outlives its launcher, so a beat from a process that is gone may name the
    /// build before an update (or the bad build before a rollback): it is never trusted then.
    fn running_version(&self) -> Option<String> {
        let live = self.launcher_pids();
        safety::read_beat(self.system)
            .filter(|b| live.contains(&b.pid))
            .map(|b| b.version)
            .or_else(|| safety::installed_version(self.system, &self.app_dir))
    }

    fn escalate(&mut self) {
        let system = self.system;
        let version = self.running_version();
        let trial = version.is_some() && version != safety::confirmed_version(system);
        let has_lkg = safety::lkg_version(system).is_some_and(|v| Some(&v) != version.as_ref());
        let degraded = system::exists(system, safety::DEGRADED);
        let step = safety::escalate(trial, has_lkg, degraded);
        safety::log(
            system,
            &format!(
                "crash loop ({} starts): version {:?} trial={trial} lkg={has_lkg} degraded={degraded} -> {step:?}",
                self.starts.len(),
                version
            ),
        );
        self.starts.clear();
        match step {
            Escalation::Rollback => {
                for pid in self.launcher_pids() {
                    let _ = system.signal(pid, true);
                }
                if let Some(v) = &version {
                    safety::mark_bad(system, v);
                }
                match safety::rollback(system, &self.app_dir) {
                    Ok(good) => {
                        system::toast(
                            system,
                            &format!(
                                "Splendid {} kept crashing. Restored {good}.",
                                version.unwrap_or_default()
                            ),
                        );
                        if self
                            .home()
                            .foreground()
                            .is_ok_and(|f| f == HOME || f.is_empty())
                        {
                            let _ = self.home().launch(HOME);
                        }
                    }
                    Err(e) => {
                        safety::log(system, &format!("rollback failed: {e}"));
                        self.release(
                            false,
                            "crash-loop",
                            "Splendid kept crashing: LG Home is active",
                        );
                    }
                }
            }
            Escalation::Degrade => {
                let _ = system::write(system, safety::DEGRADED, b"crash loop\n", 0o644);
                system::toast(
                    system,
                    "Splendid restarted in safe start: add-ons and video wallpapers are off.",
                );
            }
            Escalation::Release => {
                self.release(
                    false,
                    "crash-loop",
                    "Splendid kept crashing: LG Home is active until the next restart",
                );
                let trips = safety::read_u32(system, safety::TRIPS) + 1;
                let _ = safety::write_u32(system, safety::TRIPS, trips);
                if trips >= safety::TRIP_LIMIT {
                    let _ = safety::enter_safe_mode(system, "repeated crash loops");
                }
            }
        }
    }

    fn watch_beat(&mut self, now: u64) {
        let system = self.system;
        let Some(beat) = safety::read_beat(system) else {
            self.healthy_since = None;
            return;
        };
        if !self.known.contains(&beat.pid) {
            self.healthy_since = None;
            self.stale_checks = 0;
            return;
        }
        let age = now.saturating_sub(beat.at);
        if age > safety::STALE_MS && now < self.grace_until {
            return;
        }
        if age > safety::STALE_MS {
            self.healthy_since = None;
            self.stale_checks += 1;
            if self.stale_checks >= 2 {
                self.stale_checks = 0;
                // Only a launcher on screen can be "hung"; in the background it may sleep.
                let front = self.home().foreground().unwrap_or_default();
                if front == HOME || front == APP {
                    safety::log(
                        system,
                        &format!("launcher {} stalled for {age} ms: restarting it", beat.pid),
                    );
                    let _ = system.signal(beat.pid, true);
                }
            }
            return;
        }
        self.stale_checks = 0;
        // Health is per launcher instance: a new process or build starts the clock again.
        if self.healthy_beat.as_ref() != Some(&(beat.pid, beat.version.clone())) {
            self.healthy_beat = Some((beat.pid, beat.version.clone()));
            self.healthy_since = None;
        }
        let since = *self.healthy_since.get_or_insert(now);
        if now.saturating_sub(since) >= safety::HEALTHY_MS
            && now >= self.confirm_retry_at
            && safety::confirmed_version(system).as_deref() != Some(beat.version.as_str())
            // A build that crash-looped or was rolled back is never trusted again.
            && !safety::bad_versions(system).contains(&beat.version)
        {
            if self.confirm(&beat.version) {
                self.confirm_failures = 0;
                self.confirm_retry_at = 0;
            } else {
                // 1, 2, 4 … minutes, at most an hour.
                self.confirm_failures += 1;
                let wait = (60_000u64 << (self.confirm_failures - 1).min(6)).min(3_600_000);
                self.confirm_retry_at = now + wait;
            }
        }
        if now.saturating_sub(since) >= 600_000 && safety::read_u32(system, safety::TRIPS) > 0 {
            let _ = safety::write_u32(system, safety::TRIPS, 0);
        }
    }

    /// A build ran healthy: it becomes last-known-good and its recovery tools are installed.
    /// Returns false when the snapshot failed (it is tried again later).
    fn confirm(&mut self, version: &str) -> bool {
        let system = self.system;
        if safety::installed_version(system, &self.app_dir).as_deref() != Some(version) {
            return true;
        }
        let snap = if safety::lkg_version(system).as_deref() == Some(version) {
            Ok(())
        } else {
            safety::snapshot(system, &self.app_dir, version)
        };
        match snap {
            Ok(()) => {
                let _ = system::write_json(
                    system,
                    safety::CONFIRMED,
                    &serde_json::json!({"version": version, "at": safety::now_text(system)}),
                );
                if let Err(e) = safety::install_tools(system, &self.app_dir) {
                    safety::log(system, &format!("recovery tools not updated: {e}"));
                }
                safety::log(system, &format!("confirmed {version} as last-known-good"));
                self.sync_packages();
                true
            }
            Err(e) => {
                safety::log(system, &format!("snapshot of {version} failed: {e}"));
                false
            }
        }
    }

    /// One-word requests from the launcher, the agent and splendidctl (`/var/run/splendid/request`).
    /// All takeover changes go through here, so they never race each other.
    fn handle_request(&mut self, request: &str) {
        let system = self.system;
        // Anyone on the TV can write the inbox: only the known words are acted on or logged.
        const WORDS: [&str; 6] = [
            "lg-home",
            "stock",
            "resume",
            "restart",
            "rollback",
            "forget-played",
        ];
        if !WORDS.contains(&request) {
            safety::log(system, "unknown request ignored");
            return;
        }
        safety::log(system, &format!("request: {request}"));
        match request {
            "lg-home" => self.release(true, "lg-home", "Opening LG Home"),
            "stock" => {
                self.release(false, "stock", "Splendid is paused: LG Home is active");
                let _ = safety::enter_safe_mode(system, "requested");
            }
            "resume" => {
                let _ = system::remove(system, safety::SAFE_MODE);
                let _ = system::remove(system, safety::RELEASED);
                let _ = system::remove(system, safety::DEGRADED);
                let _ = safety::write_u32(system, safety::TRIPS, 0);
                self.starts.clear();
                if let Ok(Some(config)) = home::load(system)
                    && system::exists(system, safety::ENABLED)
                    && let Err(e) = self.home().apply(&config, true)
                {
                    safety::log(system, &format!("resume failed: {e}"));
                }
                self.preload_next = 0;
            }
            "restart" => {
                let front = self.home().foreground().unwrap_or_default();
                let old = self.launcher_pids();
                for pid in &old {
                    let _ = system.signal(*pid, false);
                }
                // Nothing in front is a Home that did not come back: this brings it back too.
                self.restart = (front == HOME || front.is_empty()).then(|| Restart {
                    old,
                    since: system.uptime_ms(),
                    opened: None,
                    opens: 0,
                });
            }
            // Continue watching: forget the apps in front and the YouTube videos recorded.
            "forget-played" => {
                self.played = crate::played::Tracker::default();
                self.warmup.forget(system);
                let _ = system::remove(system, crate::played::PLAYED);
                let _ = system::remove(system, crate::youtube::VIDEOS);
                self.stop_youtube();
                safety::log(system, "continue watching history forgotten");
            }
            "rollback" => {
                for pid in self.launcher_pids() {
                    self.dismissed.push(pid);
                    let _ = system.signal(pid, true);
                }
                let installed = safety::installed_version(system, &self.app_dir);
                match safety::rollback(system, &self.app_dir) {
                    Ok(good) => {
                        // Only a build that was really replaced is remembered as bad.
                        if let Some(v) = installed {
                            safety::mark_bad(system, &v);
                        }
                        system::toast(system, &format!("Restored Splendid {good}"));
                        let _ = self.home().launch(HOME);
                    }
                    Err(e) => safety::log(system, &format!("rollback refused: {e}")),
                }
            }
            _ => {}
        }
        self.publish();
    }

    /// Opens Home again once the launcher told to close for a restart is gone. Asked while it is
    /// still closing, SAM takes the launch for a relaunch of the process that is about to end:
    /// nothing starts, and the screen stays empty until Home is opened (a G5's launcher took
    /// 4 s to close). One that does not close in time is killed, which is no crash; and Home is
    /// opened again if no new launcher appears. Another app in front, or the TV switched off,
    /// ends it: Home then opens when it is next needed.
    fn finish_restart(&mut self, now: u64) {
        let system = self.system;
        let Some(mut restart) = self.restart.take() else {
            return;
        };
        let running = self.launcher_pids();
        if running.iter().any(|pid| !restart.old.contains(pid)) {
            return;
        }
        if !running.is_empty() {
            if now.saturating_sub(restart.since) >= RESTART_CLOSE_MS {
                for pid in running {
                    safety::log(
                        system,
                        &format!("restart: launcher {pid} did not close: killed"),
                    );
                    self.dismissed.push(pid);
                    let _ = system.signal(pid, true);
                }
                self.look_again();
            }
            self.restart = Some(restart);
            return;
        }
        if restart
            .opened
            .is_some_and(|at| now.saturating_sub(at) < RESTART_OPEN_MS)
        {
            self.restart = Some(restart);
            return;
        }
        if restart.opens >= RESTART_OPENS {
            safety::log(system, "restart: Home did not start again");
            return;
        }
        let front = self.home().foreground().unwrap_or_default();
        if covers_home(&front) || webos::tv_off(system) {
            return;
        }
        if restart.opens > 0 {
            safety::log(system, "restart: no launcher yet, opening Home again");
        }
        let _ = self.home().launch(HOME);
        // LG's Home (Splendid gave it back) has no launcher to wait for.
        if self.home().mounted() {
            restart.opened = Some(now);
            restart.opens += 1;
            self.restart = Some(restart);
        }
    }

    /// Gives Home back to LG. `temporary`: taken back when another app opens.
    pub fn release(&mut self, temporary: bool, reason: &str, notice: &str) {
        let system = self.system;
        // A hold (a crash loop, a panic, a pause) stays a hold: a temporary escape such as
        // holding Home must not turn it into one that ends when another app opens.
        let held = system::text(system, safety::RELEASED).filter(|r| r.starts_with("hold:"));
        let reason = match held {
            Some(held) if temporary => held,
            _ if temporary => reason.to_owned(),
            _ => format!("hold:{reason}"),
        };
        // Restoring LG's Home kills our Home launcher: that is not a crash.
        let running = self.launcher_pids();
        self.dismissed.extend(running);
        self.restart = None;
        if let Ok(Some(config)) = home::load(system)
            && let Err(e) = self.home().restore(&config)
        {
            safety::log(system, &format!("release failed: {e}"));
        }
        let _ = system::write(
            system,
            safety::RELEASED,
            format!("{reason}\n").as_bytes(),
            0o644,
        );
        let _ = self.home().launch(HOME);
        self.away_polls = 0;
        // LG's Home is back: give it its preloading back too.
        self.preload_next = 0;
        safety::log(system, &format!("released Home ({reason})"));
        system::toast(system, notice);
    }

    /// After a temporary escape, take the slot again once LG Home is no longer in front.
    fn retake(&mut self, now: u64) {
        let system = self.system;
        if now < self.retake_next {
            return;
        }
        let Some(reason) = system::text(system, safety::RELEASED) else {
            return;
        };
        if reason.starts_with("hold:")
            || !system::exists(system, safety::ENABLED)
            || safety::safe_mode(system).is_some()
        {
            return;
        }
        let front = self.home().foreground().unwrap_or_default();
        if front.is_empty() || front == HOME {
            self.away_polls = 0;
            return;
        }
        self.away_polls += 1;
        if self.away_polls < 2 {
            return;
        }
        if let Ok(Some(config)) = home::load(system) {
            match self.home().apply(&config, false) {
                Ok(()) => {
                    let _ = system::remove(system, safety::RELEASED);
                    safety::log(system, "took Home back");
                    self.preload_next = 0;
                    self.retake_failures = 0;
                }
                Err(e) => {
                    // A failed try puts LG's Home back (and so stops it): wait 1, 2, 4 …
                    // minutes, at most half an hour, before the next.
                    self.retake_failures += 1;
                    let wait = (60_000u64 << (self.retake_failures - 1).min(5)).min(1_800_000);
                    self.retake_next = now + wait;
                    safety::log(
                        system,
                        &format!(
                            "could not take Home back (next try in {} s): {e}",
                            wait / 1000
                        ),
                    );
                }
            }
        }
        self.away_polls = 0;
    }

    /// The package is gone (removed in the Homebrew Channel): undo everything and stop.
    fn reap(&mut self, now: u64) -> bool {
        let system = self.system;
        if system::exists(system, format!("{}/appinfo.json", self.app_dir)) {
            self.missing_since = None;
            return false;
        }
        // Updates remove and re-extract the package: wait a minute, then ask SAM.
        let since = *self.missing_since.get_or_insert(now);
        if now.saturating_sub(since) < 60_000 {
            return false;
        }
        let unknown = system::luna(
            system,
            "com.webos.applicationManager",
            "getAppInfo",
            &serde_json::json!({"id": APP}),
        )
        .map(|r| r["returnValue"] == false)
        .unwrap_or(false);
        if !unknown {
            self.missing_since = Some(now);
            return false;
        }
        safety::log(system, "package removed: purging Splendid's traces");
        self.stop_agent();
        if self.preload_off {
            let _ = webos::preload_home(system, true);
        }
        self.warmup.give_back(system);
        self.remote_keys.give_back(system);
        self.privacy.give_back(system);
        self.adblock.give_back(system);
        let front = self.home().foreground().ok();
        self.game.give_back(system, front.as_deref());
        crate::packages::remove_installed(system);
        match safety::purge(system) {
            Ok(()) => system::toast(system, "Splendid was removed. LG Home is back."),
            Err(e) => eprintln!("splendid purge: {e}"),
        }
        true
    }

    fn publish(&mut self) {
        let system = self.system;
        if let Some(child) = &mut self.packages
            && let Ok(Some(_)) = child.try_wait()
        {
            self.packages = None;
        }
        let _ = system::write_json(system, safety::STATUS, &safety::status(system));
        let telemetry = self.sampler.sample(system);
        let _ = system::write_json(system, safety::TELEMETRY, &telemetry);
    }

    fn keep_agent(&mut self, now: u64) {
        let wanted = system::json(self.system, safety::AGENT_CONFIG)
            .is_ok_and(|c| c["enabled"] != false && c["url"].is_string());
        if let Some(child) = &mut self.agent
            && let Ok(Some(status)) = child.try_wait()
        {
            safety::log(self.system, &format!("agent exited: {status}"));
            self.agent = None;
            // An agent that ran for five minutes was healthy: restart it promptly.
            if now.saturating_sub(self.agent_started) > 300_000 {
                self.agent_backoff = 5_000;
            }
            self.agent_next = now + self.agent_backoff;
            self.agent_backoff = (self.agent_backoff * 2).min(60_000);
        }
        if !wanted {
            self.stop_agent();
            return;
        }
        if self.agent.is_some() || now < self.agent_next || !crate::ON_TV {
            return;
        }
        let program = format!("{}/{HELPER}", safety::BIN);
        match Command::new(&program)
            .arg("agent")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => {
                self.agent = Some(child);
                self.agent_started = now;
            }
            Err(e) => {
                safety::log(self.system, &format!("agent not started: {e}"));
                self.agent_next = now + 60_000;
            }
        }
    }

    /// Ready apps (see [`crate::warmup`]): `front` is the app in front when it was just read.
    fn keep_ready(&mut self, now: u64, users: &[u32], front: Option<String>) {
        let system = self.system;
        if !self.warmup.active(system, users) {
            return;
        }
        let front = front
            .or_else(|| self.home().foreground().ok())
            .unwrap_or_default();
        self.warmup.step(system, now, &front);
    }

    /// Continue watching: which app is in front (and, for YouTube, what it plays). Returns the
    /// app in front when it was read.
    fn track_played(&mut self, now: u64, users: &[u32]) -> Option<String> {
        let system = self.system;
        if safety::inbox_text(system, crate::played::OFF, users).is_some() {
            self.stop_youtube();
            return None;
        }
        let front = self.home().foreground().unwrap_or_default();
        self.played.update(system, &front, system.now_s());
        if let Some(child) = &mut self.youtube
            && let Ok(Some(status)) = child.try_wait()
        {
            self.youtube = None;
            if status.code() == Some(crate::youtube::DISCONNECTED) {
                self.youtube_follow.disconnected();
                safety::log(
                    system,
                    "youtube: disconnected on the TV, not followed until it is opened again",
                );
            } else {
                // It gave up (no network, no screen): try again in a minute.
                self.youtube_next = now + 60_000;
                safety::log(system, &format!("youtube: the follower stopped ({status})"));
            }
        }
        use crate::youtube::Act;
        match self.youtube_follow.step(front == crate::youtube::APP, now) {
            Act::Run if self.youtube.is_none() && now >= self.youtube_next && crate::ON_TV => {
                let program = format!("{}/{HELPER}", safety::BIN);
                match Command::new(&program)
                    .arg("youtube")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    // One line each time it starts: the log shows whether YouTube was followed.
                    Ok(child) => {
                        self.youtube = Some(child);
                        safety::log(system, "youtube: in front, following it");
                    }
                    Err(error) => {
                        self.youtube_next = now + 60_000;
                        safety::log(system, &format!("youtube: follower not started: {error}"));
                    }
                }
            }
            Act::Stop => self.stop_youtube(),
            Act::Run | Act::Leave => {}
        }
        Some(front)
    }

    /// A healthy update: bring the installed players to this build's versions, in the background.
    fn sync_packages(&mut self) {
        if let Some(child) = &mut self.packages {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            self.packages = None;
        }
        let outdated = crate::packages::outdated(self.system, &self.app_dir);
        if outdated.is_empty() || !crate::ON_TV {
            return;
        }
        let names: Vec<_> = outdated.iter().map(|p| p.title.as_str()).collect();
        safety::log(
            self.system,
            &format!("updating {} to this build", names.join(" and ")),
        );
        let program = format!("{}/{HELPER}", safety::BIN);
        self.packages = Command::new(&program)
            .args(["package", "sync"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
    }

    /// The launcher's window must come back after SAM relaunched Home (the Home key, switching
    /// the TV on). webOS minimizes it when the TV goes to standby, and a relaunch sent while the
    /// TV was still switching on (a G5 on webOS 11.2, with Always Ready) left it minimized: SAM
    /// waited for it, and the screen stayed black until Home was held. So while the launcher says
    /// its window is hidden, it is asked again once a second from `RELAUNCH_ASK_AGAIN_MS`, and
    /// still hidden at `RELAUNCH_RESTART_MS` it is started again. Another app in front ends the
    /// watch (the person moved on), and so does a launcher too old to say whether it shows.
    fn watch_relaunch(&mut self, now: u64) {
        let system = self.system;
        let pending = self.relaunched.lock().ok().and_then(|mut p| p.take());
        if let Some((pid, at)) = pending
            && self.relaunch_watch.is_none_or(|w| w.pid != pid)
        {
            // Home pressed again while waiting: the first relaunch still sets the time.
            self.relaunch_watch = Some(RelaunchWatch {
                pid,
                since: at,
                asked: at,
                again: 0,
            });
        }
        let Some(mut watch) = self.relaunch_watch else {
            return;
        };
        let pid = watch.pid;
        // Gone (or no longer our Home launcher, which SIGUSR1 would end): nothing to ask.
        if !runs_as_home(system, pid) || !takes_relaunch_signal(system, pid) {
            self.relaunch_watch = None;
            return;
        }
        let waited = now.saturating_sub(watch.since);
        match safety::read_beat(system).filter(|b| b.pid == pid) {
            Some(beat) if beat.shown == Some(true) => {
                if watch.again > 0 {
                    safety::log(
                        system,
                        &format!(
                            "launcher {pid}'s window showed {waited} ms after Home was relaunched"
                        ),
                    );
                }
                self.relaunch_watch = None;
                return;
            }
            Some(beat) if beat.shown.is_none() => {
                self.relaunch_watch = None;
                return;
            }
            Some(_) => {}
            // Another launcher beat last (Splendid also open as an app): asked again next second.
            None => {
                if waited > 3 * RELAUNCH_RESTART_MS {
                    self.relaunch_watch = None;
                }
                return;
            }
        }
        if waited < RELAUNCH_ASK_AGAIN_MS
            || (waited < RELAUNCH_RESTART_MS && now.saturating_sub(watch.asked) < 1_000)
        {
            return;
        }
        let front = self.home().foreground().unwrap_or_default();
        if covers_home(&front) {
            self.relaunch_watch = None;
            return;
        }
        if waited >= RELAUNCH_RESTART_MS {
            safety::log(
                system,
                &format!(
                    "launcher {pid}'s window stayed hidden {waited} ms after Home was relaunched: \
                     starting it again"
                ),
            );
            self.relaunch_watch = None;
            let _ = system.signal(pid, true);
            system.nap(500);
            let _ = self.home().launch(HOME);
            return;
        }
        if watch.again == 0 {
            safety::log(
                system,
                &format!(
                    "launcher {pid}'s window is still hidden {waited} ms after Home was relaunched: \
                     asking it again"
                ),
            );
        }
        watch.again += 1;
        watch.asked = now;
        self.relaunch_watch = Some(watch);
        let _ = system.relaunch(pid);
    }

    /// For tests: SAM relaunched Home and the registration passed it on to `pid` at `at`.
    #[cfg(test)]
    pub(crate) fn relaunched(&self, pid: u32, at: u64) {
        *self.relaunched.lock().unwrap() = Some((pid, at));
    }

    /// SAM accepts a native app's registration only from the app it launched, by bus caller id:
    /// `com.webos.app.home`. The launcher's own calls carry its package's id (SAM answers
    /// `invalid_status`), so root registers on its behalf with `luna-send -a`, and passes each
    /// relaunch on as SIGUSR1, which raises the launcher's window. Registered, Home is relaunched in
    /// place instead of being killed and started again; if the registration ends, SAM keeps Home.
    fn keep_registration(&mut self, now: u64) {
        if !crate::ON_TV {
            return;
        }
        let system = self.system;
        let home = self
            .launcher_pids()
            .into_iter()
            .find(|pid| runs_as_home(system, *pid) && takes_relaunch_signal(system, *pid));
        if let Some((pid, child)) = &mut self.registration {
            let ended = matches!(child.try_wait(), Ok(Some(_)));
            if ended || home != Some(*pid) {
                let _ = child.kill();
                let _ = child.wait();
                if ended && home == Some(*pid) {
                    // Refused or dropped: try again, less often each time.
                    self.registration_failures += 1;
                    if self.registration_failures == 1 {
                        safety::log(system, "Home registration with SAM ended; retrying");
                    }
                    let wait = 5_000u64 << self.registration_failures.min(6);
                    self.registration_next = now + wait.min(300_000);
                }
                self.registration = None;
            }
        }
        let Some(pid) = home else {
            self.registration_failures = 0;
            return;
        };
        if self.registration.is_some() || now < self.registration_next {
            return;
        }
        match register_home(pid, Arc::clone(&self.relaunched)) {
            Ok(child) => self.registration = Some((pid, child)),
            Err(e) => {
                safety::log(system, &format!("Home registration failed: {e}"));
                self.registration_next = now + 60_000;
            }
        }
    }

    /// While Splendid holds Home's place, the preload manager is told not to launch Home in the
    /// background: under memory pressure it did so over a playing film, and the player was
    /// closed. Sent again every minute (the preload manager forgets it when it restarts, and at
    /// each switch-on) and given back once LG's Home has the place again. A TV that refuses
    /// (some webOS 11 sets) is logged once and asked again every 10 minutes.
    fn keep_preload(&mut self, now: u64) {
        if now < self.preload_next {
            return;
        }
        self.preload_next = now + webos::PRELOAD_EVERY_MS;
        let system = self.system;
        let held = self.home().mounted();
        if !held && !self.preload_off {
            return;
        }
        match webos::preload_home(system, !held) {
            Preload::Accepted => {
                if held && self.preload_refused {
                    safety::log(system, "the preload manager now leaves Home alone");
                }
                self.preload_refused = false;
                self.preload_off = held;
            }
            Preload::Refused(error) if held => {
                if !std::mem::replace(&mut self.preload_refused, true) {
                    safety::log(
                        system,
                        &format!(
                            "the TV keeps preloading Home ({error}): it may still open Home over \
                             playback when memory runs low"
                        ),
                    );
                }
                self.preload_next = now + webos::PRELOAD_RETRY_MS;
            }
            // Giving it back: any answer settles it; no answer, try again next minute.
            Preload::Refused(_) => self.preload_off = false,
            Preload::Silent(error) => {
                if held && !std::mem::replace(&mut self.preload_refused, true) {
                    safety::log(
                        system,
                        &format!("the preload manager did not answer: {error}"),
                    );
                }
                if held {
                    self.preload_next = now + webos::PRELOAD_RETRY_MS;
                }
            }
        }
    }

    /// Runs every thread of a new launcher at [`LAUNCHER_NICE`]. A launcher started as Home runs
    /// as root and does it itself, first thing; one started as an ordinary app cannot, nor can an
    /// older build after a rollback.
    fn raise_priority(&self, pid: u32) {
        let system = self.system;
        let mut raised = 0;
        let mut failed = None;
        for tid in system::threads(system, pid) {
            if system::nice(system, pid, tid).is_none_or(|nice| nice <= LAUNCHER_NICE) {
                continue;
            }
            match system.renice(tid, LAUNCHER_NICE) {
                Ok(()) => raised += 1,
                Err(error) => failed = Some(error),
            }
        }
        if raised > 0 {
            safety::log(
                system,
                &format!("launcher {pid}: {raised} threads now at nice {LAUNCHER_NICE}"),
            );
        }
        if let Some(error) = failed {
            safety::log(
                system,
                &format!("launcher {pid}: priority not raised: {error}"),
            );
        }
    }

    fn stop_youtube(&mut self) {
        self.youtube_follow = Default::default();
        if let Some(mut child) = self.youtube.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn stop_agent(&mut self) {
        if let Some(mut child) = self.agent.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Splendid opened as an ordinary app, not as Home. SAM starts such a copy in LG's jail for the
/// app, so from here its executable shows under the jail's root (seen on a G5, webOS 11:
/// `/var/palm/jail/uk.scoty.splendid/media/developer/apps/…/splendid`); without a jail it is the
/// installed one.
pub(crate) fn app_copies(system: &impl System, app_dir: &str) -> Vec<u32> {
    app_copies_in(system, app_dir, &system::executables(system))
}

/// [`app_copies`] among the processes in `seen` (see `system::executables`).
fn app_copies_in(system: &impl System, app_dir: &str, seen: &[(u32, PathBuf)]) -> Vec<u32> {
    let exe = format!("{app_dir}/{EXE}");
    let mut copies: Vec<u32> = [
        system.path(Path::new(&exe)),
        system.path(Path::new(&format!("{JAILS}/{APP}{exe}"))),
    ]
    .iter()
    .flat_map(|path| system::running(seen, path))
    .filter(|pid| !runs_as_home(system, *pid))
    .collect();
    copies.sort_unstable();
    copies
}

/// Whether a launcher process was started by SAM as Home (its launch data names the Home id).
pub(crate) fn runs_as_home(system: &impl System, pid: u32) -> bool {
    system::read(system, format!("/proc/{pid}/cmdline"), 64 * 1024).is_ok_and(|cmdline| {
        String::from_utf8_lossy(&cmdline).contains(&format!("\"nid\":\"{HOME}\""))
    })
}

/// Whether launcher `pid` announced that it takes SIGUSR1 as "relaunched". Older builds (after a
/// rollback, say) do not: they are left unregistered, as before, rather than ended by the signal.
pub(crate) fn takes_relaunch_signal(system: &impl System, pid: u32) -> bool {
    safety::read_pid(system, safety::RELAUNCH_SIGNAL) == Some(pid)
}

/// A relaunch event in SAM's registration stream (lifecycle v1 `message`, v2 `event`).
pub(crate) fn is_relaunch(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .is_ok_and(|v| v["message"] == "relaunch" || v["event"] == "relaunch")
}

/// Whether the app in front covers the whole screen, with Home hidden behind it: any app but Home
/// and Splendid, Live TV and the inputs, and none of LG's overlays (the screen saver, volume,
/// quick settings, notifications), setup screens or the Homebrew Channel.
pub(crate) fn covers_home(front: &str) -> bool {
    if front.is_empty() || front == HOME || front == APP {
        return false;
    }
    let input = front.strip_prefix("com.webos.app.").is_some_and(|rest| {
        rest == "livetv" || rest.starts_with("hdmi") || rest.starts_with("externalinput")
    });
    input || !crate::warmup::essential(front)
}

/// `luna-send -i -a com.webos.app.home …/registerNativeApp`: a registration of Home made on a
/// launcher's behalf (see `register_home`). Nothing else registers Home through `luna-send`.
pub(crate) fn is_home_registration(args: &[String]) -> bool {
    args.first().is_some_and(|a| a.ends_with("luna-send"))
        && args.windows(2).any(|w| w[0] == "-a" && w[1] == HOME)
        && args.iter().any(|a| a.ends_with("/registerNativeApp"))
}

/// Registers the launcher `pid` with SAM as Home and forwards relaunches to it as SIGUSR1, but
/// only while that pid is still the launcher running as Home and beating (its handler is set by
/// then: SIGUSR1's default action would end it). Each relaunch passed on is noted in
/// `relaunched`, so the tick can see that its window shows.
fn register_home(pid: u32, relaunched: Relaunched) -> std::io::Result<Child> {
    let mut command = Command::new("/usr/bin/luna-send");
    command
        .args([
            "-i",
            "-a",
            HOME,
            "luna://com.webos.applicationManager/registerNativeApp",
            "{}",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // The registration ends with the supervisor however the supervisor ends (killed to update
    // it, a crash): left running, it kept Home registered to a process that passes nothing on.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        let supervisor = std::process::id() as libc::pid_t;
        let end_with_supervisor = move || {
            // SAFETY: prctl and getppid are async-signal-safe and touch no memory of ours.
            if unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The supervisor may have ended before the call above: no orphan then either.
            if unsafe { libc::getppid() } != supervisor {
                return Err(std::io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        };
        // SAFETY: the closure only makes the async-signal-safe calls above, and allocates nothing.
        unsafe {
            command.pre_exec(end_with_supervisor);
        }
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take();
    std::thread::spawn(move || {
        use std::io::BufRead;
        let Some(stdout) = stdout else { return };
        let system = crate::system::Tv;
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(|l| l.ok())
        {
            let beating = safety::read_beat(&system).is_some_and(|b| b.pid == pid);
            if is_relaunch(&line)
                && beating
                && runs_as_home(&system, pid)
                && takes_relaunch_signal(&system, pid)
                && system.relaunch(pid).is_ok()
                && let Ok(mut pending) = relaunched.lock()
            {
                *pending = Some((pid, system.uptime_ms()));
            }
        }
    });
    Ok(child)
}

/// `splendid-helper supervise [--boot] [--no-takeover]`: the daemon's main loop.
pub fn run(system: &impl System, boot: bool, allow_takeover: bool) -> Result<()> {
    system::root(system)?;
    if let Some(pid) = safety::supervisor_pid(system)
        && pid != std::process::id()
    {
        return Err(format!("A supervisor is already running (pid {pid})"));
    }
    let app_dir = home::load(system)
        .ok()
        .flatten()
        .map(|c| c.app_dir)
        .or_else(|| crate::app_dir(system))
        .ok_or("Splendid is not installed")?;
    system::mkdir(system, crate::RUN)?;
    system::write(
        system,
        safety::PID,
        format!("{}\n", std::process::id()).as_bytes(),
        0o644,
    )?;
    let mut supervisor = Supervisor::new(system, app_dir);
    safety::log(
        system,
        &format!("supervisor {} started", env!("CARGO_PKG_VERSION")),
    );
    supervisor.end_old_registrations();
    if boot {
        supervisor.boot(allow_takeover);
    }
    let gestures = crate::keys::watch(system.path(Path::new("/dev/input")));
    loop {
        let pending: Vec<Gesture> = gestures.try_iter().collect();
        match supervisor.tick(&pending) {
            Next::Exit => return Ok(()),
            Next::Replace => {
                // The same process (so `supervisor.pid` stays true) runs the new helper; exec only
                // returns when that failed.
                #[cfg(unix)]
                {
                    use std::os::unix::process::CommandExt;
                    let error = Command::new(installed_helper()).arg("supervise").exec();
                    supervisor.replace_failed(&error.to_string());
                }
                #[cfg(not(unix))]
                supervisor.replace_failed("needs Unix");
            }
            Next::Continue => {}
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
