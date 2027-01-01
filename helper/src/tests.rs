//! Tests run the real helper logic against a temporary root that looks like a TV: files under the
//! root, a scripted luna bus, simulated bind mounts and processes, and a controllable clock.
//! (Fixture design ported from ecklf/lg-luma `tv-helper/src/tests.rs`, MIT.)
use crate::{
    APP, EXE, HOOK,
    home::{self, HOME, Home},
    keys::Gesture,
    safety::{self, Escalation},
    supervise::{Next, Supervisor},
    system::{self, Output, System},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

const DIR: &str = "/media/developer/apps/usr/palm/applications/uk.scoty.splendid";
const LG_EXE: &str = "/usr/bin/com.webos.app.home";

struct Fixture {
    root: PathBuf,
    calls: RefCell<Vec<String>>,
    replies: RefCell<HashMap<String, VecDeque<crate::Result<Value>>>>,
    mounts: RefCell<BTreeMap<String, String>>,
    front: RefCell<String>,
    uptime: Cell<u64>,
    app_known: Cell<bool>,
    next_pid: Cell<u32>,
    /// SAM's running list (`running`), changed by preload starts and closes.
    running: RefCell<Vec<Value>>,
    /// The preload manager's list (`getPreloadPolicy`).
    policy: RefCell<Vec<Value>>,
    /// Apps that come to the front even when started hidden.
    shows: RefCell<Vec<String>>,
    /// A launcher that answers settings requests (`settings::REQUEST`) at the next nap.
    answers: Cell<bool>,
    /// SIGTERM is only noted: the launcher takes its time to close (`exits`).
    slow_to_close: Cell<bool>,
    /// `mount --bind` fails, as on a TV whose kernel refuses it.
    refuses_bind: Cell<bool>,
    /// The wall clock at uptime 0, when a test sets it (else the real one).
    wall: Cell<Option<u64>>,
    /// The TV's UTC offset in minutes (`getSystemTime`).
    utc_offset: Cell<i64>,
    /// tvpower's state (`getPowerState`); `turnOffScreen` and `powerOff` change it.
    power: RefCell<String>,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "splendid-helper-fixture-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let root = fs::canonicalize(root).unwrap();
        let f = Self {
            root,
            calls: RefCell::new(vec![]),
            replies: RefCell::new(HashMap::new()),
            mounts: RefCell::new(BTreeMap::new()),
            front: RefCell::new("com.webos.app.livetv".into()),
            uptime: Cell::new(30_000),
            app_known: Cell::new(true),
            next_pid: Cell::new(1000),
            running: RefCell::new(vec![]),
            policy: RefCell::new(vec![]),
            shows: RefCell::new(vec![]),
            answers: Cell::new(false),
            slow_to_close: Cell::new(false),
            refuses_bind: Cell::new(false),
            wall: Cell::new(None),
            utc_offset: Cell::new(0),
            power: RefCell::new("Active".into()),
        };
        for dir in [
            "/var/lib/webosbrew/init.d",
            "/var/run",
            "/proc/self",
            "/dev/input",
        ] {
            fs::create_dir_all(f.p(dir)).unwrap();
        }
        f.put("/proc/self/mountinfo", b"");
        f.put(
            "/etc/starfish-release",
            b"Rockhopper release 10.3.1-1234 (kisscurl)",
        );
        f.put(LG_EXE, b"stock-home");
        f.put_json(
            "/usr/palm/applications/com.webos.app.home/appinfo.json",
            json!({"id": HOME, "type": "native", "main": format!("file://{LG_EXE}"), "nativeLifeCycleInterfaceVersion": 2}),
        );
        f.install("0.1.0", b"launcher-0.1.0");
        f
    }

    fn install(&self, version: &str, binary: &[u8]) {
        self.put_json(
            &format!("{DIR}/appinfo.json"),
            json!({"id": APP, "version": version, "type": "native", "main": EXE,
                   "icon": "app-icon.png", "splashBackground": "splash.png",
                   "nativeLifeCycleInterfaceVersion": 2}),
        );
        self.put(&format!("{DIR}/{EXE}"), binary);
        self.put(&format!("{DIR}/splendid-helper"), b"helper");
        self.put(&format!("{DIR}/tv/boot.sh"), b"#!/bin/sh\n");
        self.put(&format!("{DIR}/tv/splendidctl"), b"#!/bin/sh\n");
        self.put(&format!("{DIR}/lib/libSDL2-2.0.so.0"), b"sdl");
        self.put(&format!("{DIR}/assets/font.ttf"), b"font");
        self.put(&format!("{DIR}/app-icon.png"), b"png");
        self.put(&format!("{DIR}/splash.png"), b"png");
    }

    fn p(&self, path: &str) -> PathBuf {
        self.path(Path::new(path))
    }
    fn put(&self, path: &str, bytes: &[u8]) {
        let p = self.p(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn put_json(&self, path: &str, value: Value) {
        self.put(path, value.to_string().as_bytes());
    }
    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.p(path)).unwrap()
    }
    fn reply(&self, method: &str, value: crate::Result<Value>) {
        self.replies
            .borrow_mut()
            .entry(method.into())
            .or_default()
            .push_back(value);
    }
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
    fn advance(&self, ms: u64) {
        self.uptime.set(self.uptime.get() + ms);
    }

    /// A running process with argv and an executable path (as /proc shows them).
    fn spawn(&self, exe: &str, args: &[&str]) -> u32 {
        let pid = self.next_pid.get();
        self.next_pid.set(pid + 1);
        let dir = self.p(&format!("/proc/{pid}"));
        fs::create_dir_all(&dir).unwrap();
        let mut cmdline = vec![];
        for a in args {
            cmdline.extend(a.as_bytes());
            cmdline.push(0);
        }
        fs::write(dir.join("cmdline"), cmdline).unwrap();
        std::os::unix::fs::symlink(self.p(exe), dir.join("exe")).unwrap();
        pid
    }
    fn launcher(&self) -> u32 {
        self.spawn(
            &format!("{DIR}/{EXE}"),
            &[
                &format!("{}/com.webos.app.home/splendid", "/usr/palm/applications"),
                r#"{"nid":"com.webos.app.home"}"#,
            ],
        )
    }
    /// A restart: no process of the boot before is left.
    fn unspawn_all(&self) {
        for pid in 1000..self.next_pid.get() {
            let _ = fs::remove_dir_all(self.p(&format!("/proc/{pid}")));
        }
    }
    /// The launcher closes by itself: it says goodbye and nothing is in front any more.
    fn exits(&self, pid: u32) {
        self.put(safety::BYE, format!("{pid}\n").as_bytes());
        fs::remove_dir_all(self.p(&format!("/proc/{pid}"))).unwrap();
        self.front.borrow_mut().clear();
    }
    fn alive(&self, pid: u32) -> bool {
        self.p(&format!("/proc/{pid}")).exists()
    }
    fn beat(&self, pid: u32, version: &str) {
        self.put(
            safety::BEAT,
            format!("{} {pid} {version} 100\n", self.uptime.get()).as_bytes(),
        );
    }

    fn sync_mounts(&self) {
        let data = self
            .mounts
            .borrow()
            .iter()
            .map(|(target, source)| format!("1 0 0:1 {source} {target} rw - ext4 /dev/test rw\n"))
            .collect::<String>();
        self.put("/proc/self/mountinfo", data.as_bytes());
    }
    fn mount(&self, source: &str, target: &str) {
        let p = self.p(target);
        let backup = p.with_file_name(format!(
            "{}.stock",
            p.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(&p, &backup).unwrap();
        std::os::unix::fs::symlink(self.p(source), &p).unwrap();
        self.mounts
            .borrow_mut()
            .insert(target.into(), source.into());
        self.sync_mounts();
    }
    fn unmount(&self, target: &str) {
        let p = self.p(target);
        fs::remove_file(&p).unwrap();
        let backup = p.with_file_name(format!(
            "{}.stock",
            p.file_name().unwrap().to_string_lossy()
        ));
        fs::rename(backup, p).unwrap();
        self.mounts.borrow_mut().remove(target);
        self.sync_mounts();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn ok(reply: Value) -> Output {
    Output {
        stdout: reply.to_string().into_bytes(),
        stderr: vec![],
        success: true,
    }
}

impl System for Fixture {
    fn path(&self, p: &Path) -> PathBuf {
        self.root.join(p.strip_prefix("/").unwrap_or(p))
    }
    fn uid(&self) -> u32 {
        0
    }
    fn pause(&self) {}
    fn nap(&self, _ms: u64) {
        if !self.answers.get() {
            return;
        }
        let Ok(request) = system::json(self, crate::settings::REQUEST) else {
            return;
        };
        let results: serde_json::Map<String, Value> = request["changes"]
            .as_object()
            .unwrap()
            .keys()
            .map(|id| (id.clone(), json!("ok")))
            .collect();
        self.put_json(
            crate::settings::DONE,
            json!({"seq": request["seq"], "results": results}),
        );
    }
    fn uptime_ms(&self) -> u64 {
        self.uptime.get()
    }
    fn now_s(&self) -> u64 {
        match self.wall.get() {
            Some(wall) => wall + self.uptime.get() / 1000,
            None => std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
        }
    }
    fn signal(&self, pid: u32, hard: bool) -> crate::Result<()> {
        self.calls
            .borrow_mut()
            .push(format!("kill -{} {pid}", if hard { 9 } else { 15 }));
        if hard || !self.slow_to_close.get() {
            let _ = fs::remove_dir_all(self.p(&format!("/proc/{pid}")));
        }
        Ok(())
    }
    fn relaunch(&self, pid: u32) -> crate::Result<()> {
        self.calls.borrow_mut().push(format!("kill -USR1 {pid}"));
        Ok(())
    }
    fn renice(&self, tid: u32, nice: i32) -> crate::Result<()> {
        self.calls.borrow_mut().push(format!("renice {nice} {tid}"));
        Ok(())
    }
    fn run(&self, program: &str, args: &[String], _: Duration, _: usize) -> crate::Result<Output> {
        self.calls
            .borrow_mut()
            .push(format!("{program} {}", args.join(" ")));
        match program {
            "/bin/mount" if args[0].starts_with("--make-") => return Ok(ok(json!({}))),
            "/bin/mount" if self.refuses_bind.get() => {
                return Ok(Output {
                    stdout: vec![],
                    stderr: b"mount: permission denied\n".to_vec(),
                    success: false,
                });
            }
            "/bin/mount" => {
                self.mount(&args[1], &args[2]);
                return Ok(ok(json!({})));
            }
            "/bin/umount" => {
                self.unmount(args.last().unwrap());
                return Ok(ok(json!({})));
            }
            "/usr/bin/luna-send" => {}
            "/bin/sync" | "/sbin/reboot" => return Ok(ok(json!({}))),
            "/bin/sh" => {
                return Ok(Output {
                    stdout: b"root\n{\"returnValue\":true,\"panelUsageTime\":28614}\n".to_vec(),
                    stderr: vec![],
                    success: true,
                });
            }
            other => panic!("Unexpected command {other}"),
        }
        let uri = &args[args.len() - 2];
        let method = uri.rsplit('/').next().unwrap();
        let payload: Value = serde_json::from_str(args.last().unwrap()).unwrap();
        if let Some(reply) = self
            .replies
            .borrow_mut()
            .get_mut(method)
            .and_then(VecDeque::pop_front)
        {
            return reply.map(ok);
        }
        let reply = match method {
            "getForegroundAppInfo" => json!({"returnValue": true, "appId": *self.front.borrow()}),
            "launch" if payload.get("preload").is_some() => {
                let id = payload["id"].as_str().unwrap().to_owned();
                if self.shows.borrow().contains(&id) {
                    *self.front.borrow_mut() = id.clone();
                }
                let web = system::json(self, format!("/usr/palm/applications/{id}/appinfo.json"))
                    .is_ok_and(|a| a["type"] == "web");
                self.running
                    .borrow_mut()
                    .push(json!({"id": id, "appType": if web { "web" } else { "native_builtin" }}));
                json!({"returnValue": true})
            }
            "launch" => {
                *self.front.borrow_mut() = payload["id"].as_str().unwrap().into();
                json!({"returnValue": true})
            }
            "running" => json!({"returnValue": true, "running": *self.running.borrow()}),
            "closeByAppId" | "killApp" => {
                let id = payload["id"]
                    .as_str()
                    .or(payload["appId"].as_str())
                    .unwrap();
                self.running.borrow_mut().retain(|e| e["id"] != id);
                json!({"returnValue": true})
            }
            "getPreloadPolicy" => {
                json!({"returnValue": true, "applications": *self.policy.borrow()})
            }
            "getAppInfo" if payload["id"] == APP => {
                json!({"returnValue": self.app_known.get(), "errorText": "Invalid appId"})
            }
            "getAppInfo" => {
                let app = system::json(
                    self,
                    format!(
                        "/usr/palm/applications/{}/appinfo.json",
                        payload["id"].as_str().unwrap()
                    ),
                )?;
                json!({"returnValue": true, "appInfo": app})
            }
            "blockSystemApp"
            | "releaseBlockSystemApp"
            | "createToast"
            | "setPreloadPolicy"
            | "setSystemSettings" => {
                json!({"returnValue": true})
            }
            "turnOffScreen" => {
                *self.power.borrow_mut() = "Screen Off".into();
                json!({"returnValue": true})
            }
            "powerOff" => {
                *self.power.borrow_mut() = "Active Standby".into();
                json!({"returnValue": true})
            }
            "getPowerState" => json!({"returnValue": true, "state": *self.power.borrow()}),
            "getSystemTime" => {
                let utc = self.now_s() as i64;
                let local = utc + self.utc_offset.get() * 60;
                let (days, second) = (local.div_euclid(86_400), local.rem_euclid(86_400));
                let (year, month, day) = civil_from_days(days);
                json!({"returnValue": true, "utc": utc, "localtime": {
                    "year": year, "month": month, "day": day,
                    "hour": second / 3600, "minute": second / 60 % 60, "second": second % 60}})
            }
            "getSystemSettings" => {
                json!({"returnValue": true, "settings": {}})
            }
            "getPanelUsageTime" => json!({"returnValue": true, "panelUsageTime": 28614}),
            "getConfigs" => json!({"returnValue": true, "configs": {}}),
            "setConfigs" => json!({"returnValue": true}),
            "listApps" => json!({"returnValue": true, "apps": []}),
            other => panic!("Unexpected luna method {other}"),
        };
        Ok(ok(reply))
    }
}

/// A date from days since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn enabled(f: &Fixture) -> home::Config {
    let config = Home::new(f).configure(DIR).unwrap();
    safety::install_tools(f, DIR).unwrap();
    safety::install_hook(f).unwrap();
    system::write(f, safety::ENABLED, b"1\n", 0o644).unwrap();
    config
}

// ---------------------------------------------------------------- takeover

#[test]
fn takeover_stages_our_manifest_under_home_and_restore_brings_lg_back() {
    let f = Fixture::new();
    let lg = f.spawn(LG_EXE, &[LG_EXE]);
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();

    let staged =
        system::json(&f, "/usr/palm/applications/com.webos.app.home/appinfo.json").unwrap();
    assert_eq!(staged["id"], HOME);
    assert_eq!(staged["main"], EXE);
    assert_eq!(staged["appCategory"], json!(["home"]));
    assert!(staged.get("nativeLifeCycleInterfaceVersion").is_none());
    assert!(system::exists(&f, format!("{}/splash.png", home::STAGE)));
    assert!(
        !f.alive(lg),
        "LG's Home must be stopped after SAM accepted ours"
    );
    assert_eq!(f.front.borrow().as_str(), HOME);
    let calls = f.calls();
    let block = calls
        .iter()
        .position(|c| c.contains("/blockSystemApp"))
        .unwrap();
    let release = calls
        .iter()
        .position(|c| c.contains("/releaseBlockSystemApp"))
        .unwrap();
    let kill = calls.iter().position(|c| c.starts_with("kill")).unwrap();
    assert!(
        block < release && release < kill,
        "block, release, verify, then kill: {calls:?}"
    );

    Home::new(&f).restore(&config).unwrap();
    let stock = system::json(&f, "/usr/palm/applications/com.webos.app.home/appinfo.json").unwrap();
    assert_eq!(stock["main"], format!("file://{LG_EXE}"));
    assert!(!system::exists(&f, home::MARKER));
}

#[test]
fn takeover_is_refused_on_firmware_without_a_proven_reread() {
    let f = Fixture::new();
    for release in [
        "Rockhopper release 9.2.4-48",
        "Rockhopper release 6.5.3",
        "garbage",
    ] {
        f.put("/etc/starfish-release", release.as_bytes());
        assert!(Home::new(&f).configure(DIR).is_err(), "{release}");
    }
    f.put("/etc/starfish-release", b"Rockhopper release 11.2.0-1");
    assert!(Home::new(&f).configure(DIR).is_ok());
}

#[test]
fn another_launchers_mount_is_never_touched() {
    let f = Fixture::new();
    let config = enabled(&f);
    f.put(
        "/var/lib/other/appinfo.json",
        br#"{"id":"com.webos.app.home"}"#,
    );
    f.mount("/var/lib/other", home::TARGET);
    let error = Home::new(&f).apply(&config, true).unwrap_err();
    assert!(error.contains("Another integration"), "{error}");
    assert!(!f.calls().iter().any(|c| c.contains("umount")));
}

#[test]
fn a_failed_reread_restores_stock_in_the_same_run() {
    let f = Fixture::new();
    let config = enabled(&f);
    f.reply("blockSystemApp", Err("bus timeout".into()));
    assert!(Home::new(&f).apply(&config, true).is_err());
    assert!(!Home::new(&f).mounted());
    // The release is still attempted after a lost block reply.
    assert!(
        f.calls()
            .iter()
            .any(|c| c.contains("/releaseBlockSystemApp"))
    );
}

#[test]
fn the_block_force_flag_is_sent_only_when_the_schema_names_it() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, false).unwrap();
    assert!(!f.calls().iter().any(|c| c.contains("forceBlockSystemApp")));
    Home::new(&f).restore(&config).unwrap();
    f.put(
        "/etc/palm/schemas/sam/applicationManager.blockSystemApp.schema",
        br#"{"properties":{"forceBlockSystemApp":{"type":"boolean"}}}"#,
    );
    Home::new(&f).apply(&config, false).unwrap();
    assert!(
        f.calls()
            .iter()
            .any(|c| c.contains("\"forceBlockSystemApp\":false"))
    );
}

// ---------------------------------------------------------------- policy

#[test]
fn crash_loop_thresholds() {
    assert!(!safety::crash_loop(&[0, 10_000], 20_000));
    assert!(safety::crash_loop(&[0, 10_000, 50_000], 55_000));
    assert!(!safety::crash_loop(
        &[0, 100_000, 200_000, 300_000],
        300_000
    ));
    assert!(safety::crash_loop(
        &[0, 100_000, 200_000, 300_000, 400_000],
        400_000
    ));
    assert!(!safety::crash_loop(&[0, 10_000, 20_000], 100_000));
}

#[test]
fn escalation_ladder() {
    assert_eq!(safety::escalate(true, true, false), Escalation::Rollback);
    assert_eq!(safety::escalate(true, false, false), Escalation::Degrade);
    assert_eq!(safety::escalate(false, true, false), Escalation::Degrade);
    assert_eq!(safety::escalate(false, true, true), Escalation::Release);
}

#[test]
fn beats_parse_and_reject_hostile_versions() {
    let b = safety::Beat::parse("12345 678 0.1.0 90\n").unwrap();
    assert_eq!(
        (b.at, b.pid, b.version.as_str(), b.frames),
        (12345, 678, "0.1.0", 90)
    );
    assert!(safety::Beat::parse("1 2 ../../etc 3").is_none());
    assert!(safety::Beat::parse("garbage").is_none());
}

// ---------------------------------------------------------------- supervisor

fn supervisor(f: &Fixture) -> Supervisor<'_, Fixture> {
    let _ = system::mkdir(f, crate::RUN);
    Supervisor::new(f, DIR.into())
}

/// Runs a launcher healthy for long enough to be confirmed.
fn run_healthy(f: &Fixture, s: &mut Supervisor<'_, Fixture>, version: &str) -> u32 {
    let pid = f.launcher();
    for _ in 0..100 {
        f.beat(pid, version);
        assert_eq!(s.tick(&[]), Next::Continue);
        f.advance(1_000);
    }
    pid
}

#[test]
fn a_healthy_build_becomes_last_known_good() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    assert_eq!(safety::confirmed_version(&f).as_deref(), Some("0.1.0"));
    assert_eq!(safety::verify_lkg(&f).unwrap(), "0.1.0");
    // Recovery tools were refreshed from the confirmed package.
    assert_eq!(
        f.read(&format!("{}/splendid-helper", safety::BIN)),
        b"helper"
    );
}

#[test]
fn a_failing_snapshot_is_not_retried_every_second() {
    let f = Fixture::new();
    enabled(&f);
    // A file where the snapshot's folder should be: every snapshot fails, like a full disk.
    f.put("/media/developer/splendid", b"not a folder");
    let mut s = supervisor(&f);
    let pid = f.launcher();
    for _ in 0..300 {
        f.beat(pid, "0.1.0");
        s.tick(&[]);
        f.advance(1_000);
    }
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    let tries = log.matches("snapshot of 0.1.0 failed").count();
    // Healthy from 90 s; tried then, a minute later, two minutes after that.
    assert_eq!(tries, 3, "{log}");
    assert!(safety::confirmed_version(&f).is_none());
}

#[test]
fn a_crash_looping_update_is_rolled_back_to_the_last_known_good_build() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");

    // An update lands and crashes three times within a minute.
    f.install("0.2.0", b"launcher-0.2.0-broken");
    for _ in 0..3 {
        let pid = f.launcher();
        f.beat(pid, "0.2.0");
        s.tick(&[]);
        f.signal(pid, true).unwrap();
        f.advance(5_000);
    }
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.1.0");
    assert_eq!(safety::installed_version(&f, DIR).as_deref(), Some("0.1.0"));
    assert!(safety::bad_versions(&f).contains(&"0.2.0".to_string()));
    assert!(!system::exists(&f, safety::DEGRADED));
}

#[test]
fn an_update_that_dies_before_its_first_beat_is_rolled_back_once() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let old = run_healthy(&f, &mut s, "0.1.0");
    // The installer closes the old launcher; its last beat (0.1.0) stays behind.
    f.put(safety::BYE, format!("{old}\n").as_bytes());
    f.signal(old, true).unwrap();
    s.tick(&[]);
    f.install("0.2.0", b"launcher-0.2.0-broken");
    // The update dies at start, before it ever writes a beat.
    for _ in 0..4 {
        let pid = f.launcher();
        s.tick(&[]);
        f.signal(pid, true).unwrap();
        f.advance(5_000);
    }
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.1.0");
    assert_eq!(safety::bad_versions(&f), vec!["0.2.0".to_string()]);
    assert!(!system::exists(&f, safety::DEGRADED));

    // If the restored build crashes too, it is not "rolled back" again: the ladder goes on.
    f.beat(999_999, "0.2.0");
    for _ in 0..3 {
        let pid = f.launcher();
        s.tick(&[]);
        f.signal(pid, true).unwrap();
        f.advance(5_000);
    }
    assert!(system::exists(&f, safety::DEGRADED));
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.1.0");
    assert!(!safety::bad_versions(&f).contains(&"0.1.0".to_string()));
}

#[test]
fn a_tampered_snapshot_is_never_restored() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    f.put(
        &format!("{}/{EXE}", safety::LKG_DIR),
        b"evil-0.1.0-same-len",
    );
    assert!(safety::verify_lkg(&f).is_err());
    f.install("0.2.0", b"launcher-0.2.0");
    assert!(safety::rollback(&f, DIR).is_err());
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.2.0");
}

#[test]
fn a_snapshot_with_links_or_unlisted_files_is_never_restored() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    f.install("0.2.0", b"launcher-0.2.0");
    let lkg_exe = format!("{}/{EXE}", safety::LKG_DIR);

    // A listed file swapped for a link to a same-content file someone else can rewrite later.
    f.put("/tmp/planted", b"launcher-0.1.0");
    fs::remove_file(f.p(&lkg_exe)).unwrap();
    std::os::unix::fs::symlink(f.p("/tmp/planted"), f.p(&lkg_exe)).unwrap();
    assert!(safety::verify_lkg(&f).is_err());
    assert!(safety::rollback(&f, DIR).is_err());
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.2.0");
    fs::remove_file(f.p(&lkg_exe)).unwrap();
    f.put(&lkg_exe, b"launcher-0.1.0");
    assert_eq!(safety::verify_lkg(&f).unwrap(), "0.1.0");

    // A file the manifest doesn't list.
    let extra = format!("{}/lib/libextra.so", safety::LKG_DIR);
    f.put(&extra, b"preloaded");
    assert!(safety::verify_lkg(&f).unwrap_err().contains("libextra.so"));
    assert!(safety::rollback(&f, DIR).is_err());
    assert!(!system::exists(&f, format!("{DIR}/lib/libextra.so")));
    fs::remove_file(f.p(&extra)).unwrap();

    // A snapshot file others could write is restored without group or other write.
    fs::set_permissions(f.p(&lkg_exe), fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(safety::rollback(&f, DIR).unwrap(), "0.1.0");
    let restored = fs::metadata(f.p(&format!("{DIR}/{EXE}"))).unwrap();
    assert_eq!(restored.permissions().mode() & 0o777, 0o755);
    assert_eq!(f.read(&format!("{DIR}/{EXE}")), b"launcher-0.1.0");
    assert!(!system::exists(&f, format!("{DIR}/.splendid-lkg.json")));
}

#[test]
fn home_launchers_and_relaunches_are_recognised() {
    let f = Fixture::new();
    enabled(&f);
    let home = f.launcher();
    assert!(crate::supervise::runs_as_home(&f, home));
    let app = f.spawn(
        &format!("{DIR}/{EXE}"),
        &[&format!("{DIR}/{EXE}"), r#"{"nid":"uk.scoty.splendid"}"#],
    );
    assert!(!crate::supervise::runs_as_home(&f, app));
    assert!(!crate::supervise::runs_as_home(&f, 999_999));
    // Only a launcher that said it takes SIGUSR1 is registered and signalled.
    assert!(!crate::supervise::takes_relaunch_signal(&f, home));
    f.put(safety::RELAUNCH_SIGNAL, format!("{home}\n").as_bytes());
    assert!(crate::supervise::takes_relaunch_signal(&f, home));
    assert!(!crate::supervise::takes_relaunch_signal(&f, app));
    assert!(crate::supervise::is_relaunch(
        r#"{"parameters":{},"returnValue":true,"message":"relaunch"}"#
    ));
    assert!(crate::supervise::is_relaunch(
        r#"{"returnValue":true,"event":"relaunch"}"#
    ));
    assert!(!crate::supervise::is_relaunch(
        r#"{"returnValue":true,"message":"registered"}"#
    ));
    assert!(!crate::supervise::is_relaunch("relaunch"));
}

#[test]
fn launchers_that_end_normally_are_not_crashes() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    // SAM closes Home and starts it again, many times within a minute: each one says goodbye.
    for _ in 0..6 {
        let pid = f.launcher();
        f.beat(pid, "0.1.0");
        s.tick(&[]);
        f.put(safety::BYE, format!("{pid}\n").as_bytes());
        f.signal(pid, true).unwrap();
        s.tick(&[]);
        f.advance(3_000);
    }
    assert!(!system::exists(&f, safety::DEGRADED));
    // A goodbye from another process does not excuse a crash.
    for _ in 0..3 {
        let pid = f.launcher();
        f.beat(pid, "0.1.0");
        s.tick(&[]);
        f.put(safety::BYE, b"1\n");
        f.signal(pid, true).unwrap();
        s.tick(&[]);
        f.advance(3_000);
    }
    let pid = f.launcher();
    f.beat(pid, "0.1.0");
    s.tick(&[]);
    assert!(system::exists(&f, safety::DEGRADED));
}

#[test]
fn dev_builds_of_one_version_are_told_apart() {
    let f = Fixture::new();
    enabled(&f);
    f.put(
        &format!("{DIR}/build.json"),
        br#"{"version":"0.1.0","tag":"dev-b17-ff15980","channel":"dev","build":17,"commit":"ff15980"}"#,
    );
    assert_eq!(
        safety::installed_version(&f, DIR).as_deref(),
        Some("0.1.0+b17")
    );
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0+b17");
    assert_eq!(safety::confirmed_version(&f).as_deref(), Some("0.1.0+b17"));
    // The next dev build has the same version: it is confirmed, kept and its tools installed.
    f.install("0.1.0", b"launcher-0.1.0-b18");
    f.put(
        &format!("{DIR}/build.json"),
        br#"{"version":"0.1.0","tag":"dev-b18-abc1234","channel":"dev","build":18,"commit":"abc1234"}"#,
    );
    f.put(&format!("{DIR}/splendid-helper"), b"helper-b18");
    run_healthy(&f, &mut s, "0.1.0+b18");
    assert_eq!(safety::confirmed_version(&f).as_deref(), Some("0.1.0+b18"));
    assert_eq!(safety::verify_lkg(&f).unwrap(), "0.1.0+b18");
    assert_eq!(
        f.read(&format!("{}/splendid-helper", safety::BIN)),
        b"helper-b18"
    );
    // A release (or a build without build.json) is its plain version.
    f.put(
        &format!("{DIR}/build.json"),
        br#"{"version":"0.1.0","tag":"v0.1.0","channel":"release"}"#,
    );
    assert_eq!(safety::installed_version(&f, DIR).as_deref(), Some("0.1.0"));
}

/// Seen on the C4: every pull request's CI build is "0.1.0", so a second one was taken for the
/// confirmed build and its helper was never copied to `bin/`.
#[test]
fn pull_request_builds_of_one_version_are_told_apart() {
    let f = Fixture::new();
    enabled(&f);
    f.put(
        &format!("{DIR}/build.json"),
        br#"{"version":"0.1.0","tag":"v0.1.0","channel":"local","commit":"e99c3c9"}"#,
    );
    assert_eq!(
        safety::installed_version(&f, DIR).as_deref(),
        Some("0.1.0+ge99c3c9")
    );
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0+ge99c3c9");
    assert_eq!(
        safety::confirmed_version(&f).as_deref(),
        Some("0.1.0+ge99c3c9")
    );
    // The next pull request's build: confirmed, kept and its helper installed.
    f.install("0.1.0", b"launcher-pr-36");
    f.put(
        &format!("{DIR}/build.json"),
        br#"{"version":"0.1.0","tag":"v0.1.0","channel":"local","commit":"6c4d10e"}"#,
    );
    f.put(&format!("{DIR}/splendid-helper"), b"helper-pr-36");
    run_healthy(&f, &mut s, "0.1.0+g6c4d10e");
    assert_eq!(
        safety::confirmed_version(&f).as_deref(),
        Some("0.1.0+g6c4d10e")
    );
    assert_eq!(safety::verify_lkg(&f).unwrap(), "0.1.0+g6c4d10e");
    assert_eq!(
        f.read(&format!("{}/splendid-helper", safety::BIN)),
        b"helper-pr-36"
    );
}

#[test]
fn a_confirmed_build_that_crash_loops_degrades_then_releases_home() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");

    let crash_three = |s: &mut Supervisor<'_, Fixture>| {
        for _ in 0..3 {
            let pid = f.launcher();
            f.beat(pid, "0.1.0");
            s.tick(&[]);
            f.signal(pid, true).unwrap();
            f.advance(3_000);
        }
    };
    crash_three(&mut s);
    assert!(system::exists(&f, safety::DEGRADED));
    assert!(Home::new(&f).mounted());

    crash_three(&mut s);
    assert!(!Home::new(&f).mounted(), "Home must go back to LG");
    assert!(
        system::text(&f, safety::RELEASED)
            .unwrap()
            .starts_with("hold:")
    );
    assert_eq!(safety::read_u32(&f, safety::TRIPS), 1);
}

#[test]
fn a_stalled_launcher_in_front_is_killed_but_one_in_the_background_is_left_alone() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = f.launcher();
    f.beat(pid, "0.1.0");
    s.tick(&[]);
    *f.front.borrow_mut() = "com.netflix.app".into();
    for _ in 0..4 {
        f.advance(9_000);
        s.tick(&[]);
    }
    assert!(f.alive(pid), "background launcher must not be killed");
    *f.front.borrow_mut() = HOME.into();
    for _ in 0..2 {
        f.advance(9_000);
        s.tick(&[]);
    }
    assert!(!f.alive(pid));
}

/// A Home launcher that takes SIGUSR1, in front, beating `shown` or `hidden`.
fn relaunched_home(f: &Fixture) -> u32 {
    *f.front.borrow_mut() = HOME.into();
    let pid = f.launcher();
    f.put(safety::RELAUNCH_SIGNAL, format!("{pid}\n").as_bytes());
    pid
}

fn window_beat(f: &Fixture, pid: u32, shown: Option<bool>) {
    let state = match shown {
        Some(true) => " shown",
        Some(false) => " hidden",
        None => "",
    };
    f.put(
        safety::BEAT,
        format!("{} {pid} 0.1.0 100{state}\n", f.uptime.get()).as_bytes(),
    );
}

fn asked_again(f: &Fixture, pid: u32) -> usize {
    let call = format!("kill -USR1 {pid}");
    f.calls().iter().filter(|c| **c == call).count()
}

#[test]
fn the_beat_says_whether_the_window_shows() {
    let beat = |line: &str| safety::Beat::parse(line).unwrap().shown;
    assert_eq!(beat("1 2 0.1.0 3 shown"), Some(true));
    assert_eq!(beat("1 2 0.1.0 3 hidden"), Some(false));
    // Launchers before the field, and anything else, cannot tell.
    assert_eq!(beat("1 2 0.1.0 3"), None);
    assert_eq!(beat("1 2 0.1.0 3 maybe"), None);
}

#[test]
fn a_window_still_hidden_after_a_relaunch_is_asked_again_then_started_again() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    // As at switch-on: the relaunch came while the window was minimized, and it stays so.
    s.relaunched(pid, f.uptime.get());
    f.advance(1_000);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    assert_eq!(asked_again(&f, pid), 0, "it has a moment to show first");
    for second in 2..6 {
        f.advance(1_000);
        window_beat(&f, pid, Some(false));
        s.tick(&[]);
        assert_eq!(asked_again(&f, pid), second - 1, "asked again each second");
        assert!(f.alive(pid));
    }
    *f.front.borrow_mut() = String::new();
    f.advance(1_000);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    assert!(!f.alive(pid), "a window that never shows: started again");
    let calls = f.calls();
    let killed = calls
        .iter()
        .position(|c| *c == format!("kill -9 {pid}"))
        .unwrap();
    assert!(
        calls[killed..]
            .iter()
            .any(|c| c.contains("/launch") && c.contains(HOME)),
        "Home is launched again: {calls:?}"
    );
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert!(log.contains("is still hidden 2000 ms after Home was relaunched: asking it again"));
    assert!(log.contains("stayed hidden 6000 ms after Home was relaunched: starting it again"));
    // Asked once at the start of the trouble only, not each second.
    assert_eq!(log.matches("asking it again").count(), 1);
}

#[test]
fn a_window_that_shows_ends_the_watch() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    f.advance(2_000);
    s.tick(&[]);
    assert_eq!(asked_again(&f, pid), 1);
    f.advance(1_000);
    window_beat(&f, pid, Some(true));
    s.tick(&[]);
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, Some(true));
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 1);
    assert!(f.alive(pid));
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert!(log.contains("window showed 3000 ms after Home was relaunched"));
}

#[test]
fn a_window_shown_at_once_is_never_asked_again() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(true));
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, Some(true));
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 0);
    assert!(f.alive(pid));
    let log = fs::read_to_string(f.p(safety::LOG)).unwrap_or_default();
    assert!(!log.contains("relaunched"), "{log}");
}

#[test]
fn another_app_in_front_or_an_older_launcher_ends_the_watch() {
    // The person opened an app while Home's window was still on its way: it keeps the screen.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    *f.front.borrow_mut() = "com.netflix.app".into();
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, Some(false));
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 0);
    assert!(f.alive(pid));
    assert_eq!(f.front.borrow().as_str(), "com.netflix.app");

    // A launcher too old to say whether its window shows is left as before.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, None);
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, None);
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 0);
    assert!(f.alive(pid));

    // Nor is a process that never said it takes SIGUSR1, which would end it.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    system::remove(&f, safety::RELAUNCH_SIGNAL).unwrap();
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, Some(false));
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 0);
    assert!(f.alive(pid));
}

#[test]
fn home_pressed_again_while_waiting_does_not_put_the_restart_off() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    s.relaunched(pid, f.uptime.get());
    s.tick(&[]);
    for _ in 0..8 {
        f.advance(1_000);
        // Each press is another relaunch passed on.
        s.relaunched(pid, f.uptime.get());
        window_beat(&f, pid, Some(false));
        s.tick(&[]);
    }
    assert!(!f.alive(pid));
}

#[test]
fn a_relaunch_from_before_the_tv_slept_is_not_waited_for() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let pid = relaunched_home(&f);
    window_beat(&f, pid, Some(true));
    s.tick(&[]);
    // Home pressed just before standby; the window was minimized as the TV went to sleep.
    s.relaunched(pid, f.uptime.get());
    f.advance(3_600_000);
    window_beat(&f, pid, Some(false));
    s.tick(&[]);
    for _ in 0..10 {
        f.advance(1_000);
        window_beat(&f, pid, Some(false));
        s.tick(&[]);
    }
    assert_eq!(asked_again(&f, pid), 0);
    assert!(f.alive(pid));
}

#[test]
fn suspend_gaps_are_not_stalls() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    *f.front.borrow_mut() = HOME.into();
    let pid = f.launcher();
    f.beat(pid, "0.1.0");
    s.tick(&[]);
    f.advance(3_600_000);
    s.tick(&[]);
    f.advance(1_000);
    s.tick(&[]);
    assert!(f.alive(pid));
}

#[test]
fn hold_home_opens_lg_home_and_the_slot_is_taken_back_when_another_app_opens() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[Gesture::HomeHeld]);
    assert!(!Home::new(&f).mounted());
    assert_eq!(
        system::text(&f, safety::RELEASED).as_deref(),
        Some("lg-home")
    );

    // Still on LG Home: nothing happens.
    s.tick(&[]);
    s.tick(&[]);
    assert!(!Home::new(&f).mounted());
    *f.front.borrow_mut() = "com.netflix.app".into();
    s.tick(&[]);
    s.tick(&[]);
    assert!(Home::new(&f).mounted());
    assert!(!system::exists(&f, safety::RELEASED));
    assert_eq!(
        f.front.borrow().as_str(),
        "com.netflix.app",
        "never takes another app's screen"
    );
}

#[test]
fn trips_to_lg_home_are_not_counted_as_crashes() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    // Hold Home, open another app (Splendid takes Home back), press Home: ten times in minutes.
    for _ in 0..10 {
        let pid = f.launcher();
        f.beat(pid, "0.1.0");
        s.tick(&[]);
        s.tick(&[Gesture::HomeHeld]);
        assert!(!f.alive(pid), "giving Home to LG stops our launcher");
        *f.front.borrow_mut() = "com.netflix.app".into();
        s.tick(&[]);
        s.tick(&[]);
        assert!(Home::new(&f).mounted());
        *f.front.borrow_mut() = HOME.into();
        f.advance(20_000);
    }
    assert!(!system::exists(&f, safety::DEGRADED));
    assert!(system::text(&f, safety::RELEASED).is_none());
}

#[test]
fn five_home_presses_give_home_back_and_enter_safe_mode() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[Gesture::Panic]);
    assert!(!Home::new(&f).mounted());
    assert!(safety::safe_mode(&f).is_some());
    *f.front.borrow_mut() = "com.netflix.app".into();
    s.tick(&[]);
    s.tick(&[]);
    assert!(
        !Home::new(&f).mounted(),
        "safe mode is never left automatically"
    );
}

#[test]
fn requests_from_the_launcher_are_served_and_resume_leaves_safe_mode() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    f.put(safety::REQUEST, b"stock\n");
    s.tick(&[]);
    assert!(!system::exists(&f, safety::REQUEST));
    assert!(safety::safe_mode(&f).is_some());
    assert!(!Home::new(&f).mounted());
    f.put(safety::REQUEST, b"resume\n");
    s.tick(&[]);
    assert!(safety::safe_mode(&f).is_none());
    assert!(Home::new(&f).mounted());
}

fn home_opened(f: &Fixture) -> usize {
    f.calls()
        .iter()
        .filter(|c| c.contains("applicationManager/launch") && c.contains(HOME))
        .count()
}

/// Splendid runs healthy as Home and closes slowly; the calls so far are forgotten.
fn slow_home<'a>(f: &'a Fixture) -> (Supervisor<'a, Fixture>, u32) {
    let config = enabled(f);
    Home::new(f).apply(&config, true).unwrap();
    let mut s = supervisor(f);
    let pid = run_healthy(f, &mut s, "0.1.0");
    f.slow_to_close.set(true);
    f.calls.borrow_mut().clear();
    (s, pid)
}

#[test]
fn a_restart_opens_home_only_once_the_old_launcher_is_gone() {
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    let starts = system::text(&f, safety::STARTS);
    f.put(safety::REQUEST, b"restart\n");
    // SAM would take a launch now for a relaunch of the process that is about to end.
    tick_for(&f, &mut s, 4, None);
    assert!(f.calls().contains(&format!("kill -15 {old}")));
    assert_eq!(home_opened(&f), 0);
    f.exits(old);
    tick_for(&f, &mut s, 1, None);
    assert_eq!(home_opened(&f), 1);
    let new = f.launcher();
    tick_for(&f, &mut s, 20, Some(new));
    assert_eq!(home_opened(&f), 1);
    assert!(!f.calls().contains(&format!("kill -9 {old}")));
    // It was asked for: no start that followed a bad end.
    assert_eq!(system::text(&f, safety::STARTS), starts);
}

#[test]
fn a_restart_kills_a_launcher_that_does_not_close() {
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    let starts = system::text(&f, safety::STARTS);
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 8, None);
    assert!(f.alive(old));
    assert_eq!(home_opened(&f), 0);
    tick_for(&f, &mut s, 2, None);
    assert!(!f.alive(old));
    assert_eq!(home_opened(&f), 1);
    let new = f.launcher();
    tick_for(&f, &mut s, 20, Some(new));
    assert_eq!(home_opened(&f), 1);
    assert_eq!(system::text(&f, safety::STARTS), starts);
}

#[test]
fn a_restart_opens_home_again_when_no_launcher_appears_and_gives_up_after_three() {
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 1, None);
    f.exits(old);
    tick_for(&f, &mut s, 3, None);
    assert_eq!(home_opened(&f), 1);
    tick_for(&f, &mut s, 3, None);
    assert_eq!(home_opened(&f), 2);
    tick_for(&f, &mut s, 30, None);
    assert_eq!(home_opened(&f), 3);
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert!(log.contains("restart: Home did not start again"));

    // Asked for once more, with nothing in front and no launcher left: Home is opened.
    f.front.borrow_mut().clear();
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 1, None);
    assert_eq!(home_opened(&f), 4);
}

#[test]
fn a_restart_leaves_another_app_in_front_and_a_tv_that_is_off() {
    // The person opened an app while the old launcher closed.
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 2, None);
    f.exits(old);
    *f.front.borrow_mut() = "com.netflix.app".into();
    tick_for(&f, &mut s, 10, None);
    assert_eq!(home_opened(&f), 0);

    // An app was in front all along: the launcher behind it closes, Home opens when needed.
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    *f.front.borrow_mut() = "com.netflix.app".into();
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 1, None);
    assert!(f.calls().contains(&format!("kill -15 {old}")));
    f.exits(old);
    tick_for(&f, &mut s, 10, None);
    assert_eq!(home_opened(&f), 0);

    // The TV was switched off meanwhile: LG opens Home when it is switched on.
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 1, None);
    f.exits(old);
    *f.power.borrow_mut() = "Active Standby".into();
    tick_for(&f, &mut s, 10, None);
    assert_eq!(home_opened(&f), 0);
}

#[test]
fn giving_home_back_ends_a_restart_still_under_way() {
    let f = Fixture::new();
    let (mut s, old) = slow_home(&f);
    f.put(safety::REQUEST, b"restart\n");
    tick_for(&f, &mut s, 1, None);
    f.put(safety::REQUEST, b"stock\n");
    tick_for(&f, &mut s, 1, None);
    assert!(!Home::new(&f).mounted());
    let opened = home_opened(&f);
    if f.alive(old) {
        f.exits(old);
    }
    tick_for(&f, &mut s, 20, None);
    assert_eq!(home_opened(&f), opened);
}

#[test]
fn the_reaper_purges_everything_once_the_package_is_really_gone() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    fs::remove_dir_all(f.p(DIR)).unwrap();

    // Package updates briefly remove the directory: nothing happens within a minute.
    assert_eq!(s.tick(&[]), Next::Continue);
    f.advance(30_000);
    assert_eq!(s.tick(&[]), Next::Continue);
    assert!(system::exists(&f, crate::STATE));

    // SAM still knows the app (an update in progress): keep waiting.
    f.advance(40_000);
    assert_eq!(s.tick(&[]), Next::Continue);
    f.app_known.set(false);
    f.advance(61_000);
    assert_eq!(s.tick(&[]), Next::Exit);
    for path in [crate::STATE, safety::LKG_DIR, HOOK, crate::RUN] {
        assert!(!system::exists(&f, path), "{path} must be removed");
    }
    assert!(!Home::new(&f).mounted());
}

// ---------------------------------------------------------------- updates leave nothing behind

fn home_launch_args() -> [String; 2] {
    [
        "/usr/palm/applications/com.webos.app.home/splendid".into(),
        r#"{"nid":"com.webos.app.home"}"#.into(),
    ]
}

#[test]
fn home_registrations_an_earlier_supervisor_left_are_ended_at_start() {
    let f = Fixture::new();
    let registration = |app: &str| {
        f.spawn(
            "/usr/bin/luna-send",
            &[
                "/usr/bin/luna-send",
                "-i",
                "-a",
                app,
                "luna://com.webos.applicationManager/registerNativeApp",
                "{}",
            ],
        )
    };
    let old = [registration(HOME), registration(HOME)];
    let other_app = registration(APP);
    let launch = f.spawn(
        "/usr/bin/luna-send",
        &[
            "/usr/bin/luna-send",
            "-n",
            "1",
            "-a",
            HOME,
            "luna://com.webos.applicationManager/launch",
            "{}",
        ],
    );
    let s = supervisor(&f);
    s.end_old_registrations();
    for pid in old {
        assert!(f.calls().contains(&format!("kill -15 {pid}")));
        assert!(!f.alive(pid));
    }
    assert!(f.alive(other_app) && f.alive(launch));
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(log.contains("ended 2 Home registration(s) left by an earlier supervisor"));
    // None left: nothing to do, nothing logged.
    let calls = f.calls().len();
    s.end_old_registrations();
    assert_eq!(f.calls().len(), calls);
}

/// Splendid opened from its tile as an ordinary app (not as Home). SAM starts it in LG's jail,
/// so its executable shows under the jail's root (as on the Living Room G5).
fn app_copy(f: &Fixture) -> u32 {
    f.spawn(
        &format!("/var/palm/jail/{APP}{DIR}/{EXE}"),
        &[
            &format!("{DIR}/{EXE}"),
            r#"{"@system_native_app":true,"storeCaller":"home","nid":"uk.scoty.splendid"}"#,
        ],
    )
}

/// The same copy where SAM starts apps without a jail.
fn unjailed_app_copy(f: &Fixture) -> u32 {
    f.spawn(
        &format!("{DIR}/{EXE}"),
        &[&format!("{DIR}/{EXE}"), r#"{"nid":"uk.scoty.splendid"}"#],
    )
}

/// What a copy sees as `/`: `/proc/<pid>/root`, its jail's root or the TV's.
fn sees(f: &Fixture, pid: u32, root: &str) {
    std::os::unix::fs::symlink(f.p(root), f.p(&format!("/proc/{pid}/root"))).unwrap();
}

#[test]
fn the_settings_a_copy_opened_as_an_app_saved_are_handed_to_home() {
    use crate::hand_over::{self, DIR as HANDED};
    const TEMP: &str = "/media/developer/temp/uk.scoty.splendid";
    const JAIL: &str = "/var/palm/jail/uk.scoty.splendid";
    let f = Fixture::new();
    // The setup ran in a copy in LG's jail, whose settings folder is its own, not the one root
    // sees under the same name (which holds nothing yet).
    let copy = app_copy(&f);
    sees(&f, copy, JAIL);
    let saved = br#"{"language":"de","setup_pending":true,"setup_at":"home"}"#;
    f.put(&format!("{JAIL}{TEMP}/preferences.json"), saved);
    f.put(&format!("{JAIL}{TEMP}/ha-auth.json"), br#"{"token":"x"}"#);
    let reply = hand_over::run(&f, Some(copy), TEMP).unwrap();
    assert_eq!(reply["handedOver"], true);
    assert_eq!(reply["same"], false);
    assert_eq!(reply["pid"], copy);
    assert_eq!(f.read(&format!("{HANDED}/preferences.json")), saved);
    assert_eq!(
        f.read(&format!("{HANDED}/ha-auth.json")),
        br#"{"token":"x"}"#
    );
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &str| fs::metadata(f.p(path)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(HANDED), 0o700, "root's alone");
        assert_eq!(mode(&format!("{HANDED}/preferences.json")), 0o600);
    }
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(
        log.contains(&format!(
            "settings hand-over from launcher {copy} (opened as an app): \
             {TEMP}/preferences.json as it sees it is not what Home sees there; copied for \
             Home: preferences.json, ha-auth.json"
        )),
        "{log}"
    );
    // A copy that sees the TV's own folder: the same file; a sign-in it never had is not
    // carried over from the last hand-over.
    let f = Fixture::new();
    let copy = unjailed_app_copy(&f);
    sees(&f, copy, "/");
    f.put(&format!("{TEMP}/preferences.json"), saved);
    f.put(&format!("{HANDED}/ha-auth.json"), b"stale");
    let reply = hand_over::run(&f, Some(copy), TEMP).unwrap();
    assert_eq!(reply["same"], true);
    assert_eq!(reply["files"], json!(["preferences.json"]));
    assert!(!system::exists(&f, format!("{HANDED}/ha-auth.json")));
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(
        log.contains("as it sees it is the file Home sees there too"),
        "{log}"
    );
    // A process id that is not a copy of Splendid (another namespace's, say): the copy that
    // saved last is found.
    assert_eq!(hand_over::run(&f, Some(4242), TEMP).unwrap()["pid"], copy);
    // Only Splendid's settings folders, never a link for one.
    assert!(hand_over::run(&f, Some(copy), "/etc").is_err());
    let f = Fixture::new();
    let copy = app_copy(&f);
    sees(&f, copy, JAIL);
    fs::create_dir_all(f.p("/var/lib/elsewhere")).unwrap();
    fs::create_dir_all(f.p(&format!("{JAIL}/media/developer/temp"))).unwrap();
    std::os::unix::fs::symlink(f.p("/var/lib/elsewhere"), f.p(&format!("{JAIL}{TEMP}"))).unwrap();
    f.put("/var/lib/elsewhere/preferences.json", b"{}");
    assert_eq!(
        hand_over::run(&f, Some(copy), TEMP).unwrap()["handedOver"],
        false
    );
    assert!(!system::exists(&f, HANDED));
    // No copy opened as an app runs (only Home): nothing to hand over.
    let f = Fixture::new();
    let home = f.launcher();
    sees(&f, home, "/");
    f.put(&format!("{TEMP}/preferences.json"), saved);
    assert_eq!(
        hand_over::run(&f, Some(home), TEMP).unwrap()["handedOver"],
        false
    );
    assert!(!system::exists(&f, HANDED));
}

#[test]
fn a_copy_opened_as_an_app_before_the_takeover_ends_once_it_is_not_in_front() {
    let f = Fixture::new();
    let config = enabled(&f);
    // The setup ran in Splendid opened as an app, and made Splendid Home at its last step.
    let copy = app_copy(&f);
    let plain = unjailed_app_copy(&f);
    *f.front.borrow_mut() = APP.into();
    Home::new(&f).apply(&config, true).unwrap();
    *f.front.borrow_mut() = APP.into();
    let mut s = supervisor(&f);
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(
        f.alive(copy) && f.alive(plain),
        "never while it is on screen"
    );
    // Home's launcher comes to the front: the copies behind it end.
    let home = f.launcher();
    *f.front.borrow_mut() = HOME.into();
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!f.alive(copy) && !f.alive(plain));
    assert!(f.alive(home), "Home's launcher stays");
    let kills: Vec<String> = f
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("kill"))
        .collect();
    assert_eq!(
        kills,
        [format!("kill -15 {copy}"), format!("kill -15 {plain}")],
        "SIGTERM, once each"
    );
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(log.contains(&format!(
        "launcher {copy} was opened as an app and Splendid is Home now: ended while {HOME} is in front"
    )));
    // Its end is not a crash.
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!system::exists(&f, safety::DEGRADED));
}

#[test]
fn a_copy_opened_from_lg_home_ends_once_splendid_is_home_again() {
    // As on the Living Room G5: Home was given to LG for a while, Splendid was opened from LG's
    // Home as an app, the supervisor took Home back, then the Home key brought Home's launcher.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    f.put(safety::RELEASED, b"lg-home\n");
    let copy = app_copy(&f);
    *f.front.borrow_mut() = APP.into();
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!system::exists(&f, safety::RELEASED), "Home was taken back");
    assert!(f.alive(copy), "never while it is on screen");
    let home = f.launcher();
    *f.front.borrow_mut() = HOME.into();
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!f.alive(copy));
    assert!(f.alive(home));
}

#[test]
fn splendid_as_an_app_is_left_alone_while_lg_has_home() {
    let f = Fixture::new();
    enabled(&f);
    // Not mounted: Splendid is an ordinary app here (LG's Home, or held for a moment).
    let copy = app_copy(&f);
    *f.front.borrow_mut() = "netflix".into();
    let mut s = supervisor(&f);
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(f.alive(copy));
    assert!(!f.calls().iter().any(|c| c.starts_with("kill")));
}

/// The supervisor finds its launchers by what each process runs alone (one `readlink` each), never
/// by reading every process's command line: a launcher replaced by an update still counts, a
/// kernel thread (no executable) and another program don't.
#[test]
fn launchers_are_found_by_their_executable_alone() {
    let f = Fixture::new();
    let launcher = f.launcher();
    let old = f.spawn(&format!("{DIR}/{EXE} (deleted)"), &["splendid"]);
    let other = f.spawn("/usr/bin/luna-send", &["luna-send"]);
    // A kernel thread: an empty command line and no executable.
    let kernel = f.next_pid.get();
    f.next_pid.set(kernel + 1);
    fs::create_dir_all(f.p(&format!("/proc/{kernel}"))).unwrap();
    fs::write(f.p(&format!("/proc/{kernel}/cmdline")), b"").unwrap();

    let seen = system::executables(&f);
    let pids: Vec<u32> = seen.iter().map(|(pid, _)| *pid).collect();
    assert!(pids.contains(&launcher) && pids.contains(&old) && pids.contains(&other));
    assert!(!pids.contains(&kernel));
    assert!(pids.windows(2).all(|w| w[0] < w[1]), "in pid order");
    let exe = f.p(&format!("{DIR}/{EXE}"));
    assert_eq!(system::running(&seen, &exe), vec![launcher, old]);
}

#[test]
fn after_an_update_the_old_launcher_ends_while_another_app_is_in_front() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    // The package was replaced under the running launcher: its executable shows as deleted.
    let args = home_launch_args();
    let args = [args[0].as_str(), args[1].as_str()];
    let old = f.spawn(&format!("{DIR}/{EXE} (deleted)"), &args);
    let new = f.launcher();
    *f.front.borrow_mut() = HOME.into();
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(f.alive(old), "never while Home is on screen");
    // Not over one of LG's overlays, nor before the package has been there half a minute.
    *f.front.borrow_mut() = "com.webos.app.screensaver".into();
    for _ in 0..40 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(f.alive(old), "never under an overlay over Home");
    *f.front.borrow_mut() = "netflix".into();
    for _ in 0..10 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!f.alive(old));
    assert!(f.alive(new), "the new build's launcher stays");
    let kills = f
        .calls()
        .iter()
        .filter(|c| c.starts_with("kill"))
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(kills, [format!("kill -15 {old}")]);
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(log.contains(&format!(
        "launcher {old} is the build before the update: ended while netflix is in front"
    )));
}

#[test]
fn the_old_launcher_is_left_alone_while_the_package_is_still_being_written() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let args = home_launch_args();
    let args = [args[0].as_str(), args[1].as_str()];
    let old = f.spawn(&format!("{DIR}/{EXE} (deleted)"), &args);
    fs::remove_file(f.p(&format!("{DIR}/{EXE}"))).unwrap();
    *f.front.borrow_mut() = "netflix".into();
    for _ in 0..40 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(f.alive(old));
    // In place now, but only just: it waits another half minute.
    f.install("0.2.0", b"launcher-0.2.0");
    for _ in 0..20 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(f.alive(old));
    for _ in 0..15 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!f.alive(old));
}

#[test]
fn only_an_app_covering_home_counts() {
    use crate::supervise::covers_home;
    for front in [
        "netflix",
        "youtube.leanback.v4",
        "org.litefin.app",
        "com.webos.app.livetv",
        "com.webos.app.hdmi2",
        "com.webos.app.externalinput.av1",
    ] {
        assert!(covers_home(front), "{front}");
    }
    for front in [
        "",
        HOME,
        APP,
        "com.webos.app.screensaver",
        "com.webos.app.volume",
        "com.webos.app.quicksettings",
        "com.webos.app.notificationcenter",
        "org.webosbrew.hbchannel",
    ] {
        assert!(!covers_home(front), "{front}");
    }
}

#[test]
fn the_supervisor_hands_over_to_the_helper_a_confirmed_update_installs() {
    let f = Fixture::new();
    enabled(&f);
    // This supervisor runs the installed helper. As on the TV, `/proc/self/exe` is a link to a
    // file that keeps its identity (a hard link here) once a new helper is renamed over it.
    fs::hard_link(
        f.p("/var/lib/splendid/bin/splendid-helper"),
        f.p("/proc/self/running-helper"),
    )
    .unwrap();
    std::os::unix::fs::symlink(f.p("/proc/self/running-helper"), f.p("/proc/self/exe")).unwrap();
    let mut s = supervisor(&f);
    // The same helper copied again (`enable` run twice): nothing to hand over.
    safety::install_tools(&f, DIR).unwrap();
    for _ in 0..10 {
        assert_eq!(s.tick(&[]), Next::Continue);
        f.advance(1_000);
    }
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(!log.contains("a new helper was installed"));
    // An update with a new helper, whose launcher runs healthy until it is confirmed.
    f.install("0.2.0", b"launcher-0.2.0");
    f.put(&format!("{DIR}/splendid-helper"), b"helper 0.2.0");
    let pid = f.launcher();
    let mut ticks = 0;
    let next = loop {
        f.beat(pid, "0.2.0");
        let next = s.tick(&[]);
        if next != Next::Continue || ticks > 200 {
            break next;
        }
        ticks += 1;
        f.advance(1_000);
    };
    assert_eq!(next, Next::Replace);
    assert_eq!(safety::confirmed_version(&f).as_deref(), Some("0.2.0"));
    assert_eq!(
        f.read("/var/lib/splendid/bin/splendid-helper"),
        b"helper 0.2.0"
    );
    let log = system::text(&f, safety::LOG).unwrap_or_default();
    assert!(log.contains("a new helper was installed: the supervisor restarts on it"));
    // If the new helper could not be run, this one carries on and does not try again.
    s.replace_failed("test");
    for _ in 0..10 {
        f.beat(pid, "0.2.0");
        assert_eq!(s.tick(&[]), Next::Continue);
        f.advance(1_000);
    }
}

#[test]
fn a_supervisor_started_elsewhere_never_hands_over() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    f.put(&format!("{DIR}/splendid-helper"), b"helper 0.2.0");
    safety::install_tools(&f, DIR).unwrap();
    for _ in 0..10 {
        assert_eq!(s.tick(&[]), Next::Continue);
        f.advance(1_000);
    }
}

#[test]
fn boot_attempts_are_cleared_after_two_minutes_up() {
    let f = Fixture::new();
    enabled(&f);
    safety::write_u32(&f, safety::BOOT_ATTEMPTS, 1).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[]);
    assert_eq!(safety::read_u32(&f, safety::BOOT_ATTEMPTS), 1);
    f.advance(121_000);
    s.tick(&[]);
    assert_eq!(safety::read_u32(&f, safety::BOOT_ATTEMPTS), 0);
}

#[test]
fn boot_attempts_stay_counted_until_splendid_as_home_runs_healthily() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    safety::write_u32(&f, safety::BOOT_ATTEMPTS, 1).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[]);
    // Two minutes up, but Home never beat: still an unconfirmed boot.
    f.advance(121_000);
    s.tick(&[]);
    assert_eq!(safety::read_u32(&f, safety::BOOT_ATTEMPTS), 1);
    let pid = f.launcher();
    for _ in 0..40 {
        f.beat(pid, "0.1.0");
        s.tick(&[]);
        f.advance(1_000);
    }
    s.tick(&[]);
    assert_eq!(safety::read_u32(&f, safety::BOOT_ATTEMPTS), 0);
}

/// A boot as the hook hands it over: counted (`attempts` includes it), the TV off or on.
fn counted_boot<'a>(f: &'a Fixture, attempts: u32, power: &str) -> Supervisor<'a, Fixture> {
    f.unspawn_all();
    *f.power.borrow_mut() = power.into();
    *f.front.borrow_mut() = String::new();
    safety::write_u32(f, safety::BOOT_ATTEMPTS, attempts).unwrap();
    let mut s = supervisor(f);
    s.boot(true);
    assert!(Home::new(f).mounted());
    s
}

/// Ticks once a second for `seconds`, with `pid` beating when given.
fn tick_for(f: &Fixture, s: &mut Supervisor<'_, Fixture>, seconds: u32, pid: Option<u32>) {
    for _ in 0..seconds {
        if let Some(pid) = pid {
            f.beat(pid, "0.1.0");
        }
        assert_eq!(s.tick(&[]), Next::Continue);
        f.advance(1_000);
    }
}

fn attempts(f: &Fixture) -> u32 {
    safety::read_u32(f, safety::BOOT_ATTEMPTS)
}

#[test]
fn restarts_with_the_tv_off_are_no_failed_starts() {
    let f = Fixture::new();
    enabled(&f);
    // A day off, restarting every six hours: the hook counts each, none is left in the count.
    for _ in 0..4 {
        let counted = attempts(&f) + 1;
        assert!(counted <= safety::BOOT_LIMIT, "safe mode at the next boot");
        let mut s = counted_boot(&f, counted, "Active Standby");
        // A TV that restarts again at once is a boot loop, off or not.
        tick_for(&f, &mut s, 119, None);
        assert_eq!(attempts(&f), counted);
        tick_for(&f, &mut s, 300, None);
        assert_eq!(attempts(&f), counted - 1);
        f.unmount(home::TARGET);
    }
    let log = system::text(&f, safety::LOG).unwrap();
    assert_eq!(log.matches("not counted as a failed start").count(), 4);
}

#[test]
fn a_restart_with_the_tv_off_keeps_earlier_failed_starts() {
    let f = Fixture::new();
    enabled(&f);
    // One failed start before this boot: it is not forgiven by a night off.
    let mut s = counted_boot(&f, 2, "Active Standby");
    tick_for(&f, &mut s, 300, None);
    assert_eq!(attempts(&f), 1);
}

#[test]
fn a_boot_counts_again_once_the_tv_is_on_and_splendid_starts() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = counted_boot(&f, 1, "Active Standby");
    tick_for(&f, &mut s, 600, None);
    assert_eq!(attempts(&f), 0);
    // Switched on: the launcher starts but never beats (a black screen). Counted within seconds.
    *f.power.borrow_mut() = "Active".into();
    *f.front.borrow_mut() = HOME.into();
    let pid = f.launcher();
    tick_for(&f, &mut s, 6, None);
    assert_eq!(attempts(&f), 1);
    // Switched off again, it stays counted: that start did fail.
    *f.power.borrow_mut() = "Active Standby".into();
    *f.front.borrow_mut() = String::new();
    tick_for(&f, &mut s, 600, None);
    assert_eq!(attempts(&f), 1);
    // A healthy run still clears it.
    *f.power.borrow_mut() = "Active".into();
    tick_for(&f, &mut s, 40, Some(pid));
    assert_eq!(attempts(&f), 0);
}

#[test]
fn a_failed_start_right_after_the_boot_stays_counted_once_the_tv_is_off() {
    let f = Fixture::new();
    enabled(&f);
    // On for a minute with a launcher that never beats, then switched off.
    let mut s = counted_boot(&f, 1, "Active");
    f.launcher();
    tick_for(&f, &mut s, 60, None);
    *f.power.borrow_mut() = "Active Standby".into();
    tick_for(&f, &mut s, 600, None);
    assert_eq!(attempts(&f), 1);
}

#[test]
fn a_boot_counts_again_when_home_stays_empty_with_the_tv_on() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = counted_boot(&f, 1, "Active Standby");
    tick_for(&f, &mut s, 300, None);
    assert_eq!(attempts(&f), 0);
    // Switched on to an input: Home was never asked for.
    *f.power.borrow_mut() = "Active".into();
    *f.front.borrow_mut() = "com.webos.app.hdmi1".into();
    tick_for(&f, &mut s, 60, None);
    assert_eq!(attempts(&f), 0);
    // Home asked for and no launcher comes: a start that failed.
    *f.front.borrow_mut() = HOME.into();
    tick_for(&f, &mut s, 31, None);
    assert_eq!(attempts(&f), 1);
}

#[test]
fn a_launcher_that_waits_behind_a_switched_off_screen_is_not_a_failed_start() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = counted_boot(&f, 1, "Active Standby");
    // Started while the TV is off, it draws nothing and does not beat.
    let pid = f.launcher();
    tick_for(&f, &mut s, 300, None);
    assert_eq!(attempts(&f), 0);
    // The TV comes on and it still does not beat: counted within seconds.
    *f.power.borrow_mut() = "Active".into();
    tick_for(&f, &mut s, 6, None);
    assert_eq!(attempts(&f), 1);
    tick_for(&f, &mut s, 40, Some(pid));
    assert_eq!(attempts(&f), 0);
}

#[test]
fn a_boot_stays_counted_unless_the_tv_says_it_is_off() {
    // On, dimmed, or being switched on: the boot stays counted until Splendid ran healthily.
    for state in ["Active", "Screen Off", "Screen Saver"] {
        let f = Fixture::new();
        enabled(&f);
        let mut s = counted_boot(&f, 1, state);
        tick_for(&f, &mut s, 300, None);
        assert_eq!(attempts(&f), 1, "{state}");
    }
    let f = Fixture::new();
    enabled(&f);
    let mut s = counted_boot(&f, 1, "Active Standby");
    f.advance(120_000);
    for reply in [
        Ok(json!({"returnValue": true, "state": "Active Standby", "processing": "Screen On"})),
        Ok(json!({"returnValue": false})),
        Err("timed out".into()),
    ] {
        f.reply("getPowerState", reply);
        tick_for(&f, &mut s, 30, None);
        assert_eq!(attempts(&f), 1);
    }
}

#[test]
fn a_boot_takes_over_and_shows_splendid_only_in_place_of_lg_home() {
    // Live TV (or an input) in front at boot: the takeover is in place, and stays behind it.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    s.boot(true);
    assert!(Home::new(&f).mounted());
    assert_eq!(*f.front.borrow(), "com.webos.app.livetv");
    let log = system::text(&f, safety::LOG).unwrap();
    assert!(log.contains("boot: com.webos.app.livetv in front"), "{log}");
    assert!(log.contains("boot: Splendid is Home"), "{log}");
    // LG's Home in front: Splendid's takes its place.
    let f = Fixture::new();
    enabled(&f);
    let lg = f.spawn(LG_EXE, &[LG_EXE]);
    *f.front.borrow_mut() = HOME.into();
    supervisor(&f).boot(true);
    assert!(Home::new(&f).mounted());
    assert!(!f.alive(lg));
    assert!(
        f.calls()
            .iter()
            .any(|c| c.contains("/launch") && c.contains(HOME))
    );
}

#[test]
fn a_restart_asked_for_in_splendid_comes_back_on_splendid_home() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    // The boot hook moved the mark into the run directory.
    system::write(&f, safety::RESTART_BOOT, b"", 0o644).unwrap();
    s.boot(true);
    assert!(Home::new(&f).mounted());
    // Whatever the TV opened (here the last input), Splendid's Home comes to the front.
    assert_eq!(*f.front.borrow(), HOME);
    assert!(!system::exists(&f, safety::RESTART_BOOT));
    let log = system::text(&f, safety::LOG).unwrap();
    assert!(
        log.contains("after a restart asked for in Splendid"),
        "{log}"
    );
    // Taken once: the next boot is an ordinary one.
    let f = Fixture::new();
    enabled(&f);
    supervisor(&f).boot(true);
    assert_eq!(*f.front.borrow(), "com.webos.app.livetv");
    // Never in safe mode: LG's Home stays, and the mark goes all the same.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    system::write(&f, safety::RESTART_BOOT, b"", 0o644).unwrap();
    safety::enter_safe_mode(&f, "test").unwrap();
    s.boot(true);
    assert!(!Home::new(&f).mounted());
    assert_eq!(*f.front.borrow(), "com.webos.app.livetv");
    assert!(!system::exists(&f, safety::RESTART_BOOT));
}

#[test]
fn a_boot_takeover_that_fails_is_tried_again_later_in_the_boot() {
    let f = Fixture::new();
    enabled(&f);
    *f.front.borrow_mut() = HOME.into();
    // LG's services are not ready yet: the boot's three tries fail, LG's Home stays.
    f.refuses_bind.set(true);
    let mut s = supervisor(&f);
    s.boot(true);
    assert!(!Home::new(&f).mounted());
    let log = system::text(&f, safety::LOG).unwrap();
    assert!(log.contains("takeover attempt 3 failed"), "{log}");
    assert!(log.contains("boot: next try in 30 s"), "{log}");
    // Half a minute later it takes, and Splendid replaces LG's Home in front.
    f.refuses_bind.set(false);
    f.advance(20_000);
    s.tick(&[]);
    assert!(!Home::new(&f).mounted());
    f.advance(11_000);
    s.tick(&[]);
    assert!(Home::new(&f).mounted());
    assert_eq!(*f.front.borrow(), HOME);
    assert!(
        f.calls()
            .iter()
            .rev()
            .take_while(|c| !c.contains("/bin/mount"))
            .any(|c| c.contains("/launch") && c.contains(HOME))
    );
    let log = system::text(&f, safety::LOG).unwrap();
    assert!(log.contains("Splendid is Home (on a later try)"), "{log}");
}

#[test]
fn later_boot_tries_back_off_give_up_and_respect_a_wish_for_lg_home() {
    let f = Fixture::new();
    enabled(&f);
    f.refuses_bind.set(true);
    let mut s = supervisor(&f);
    s.boot(true);
    let mounts = || {
        f.calls()
            .iter()
            .filter(|c| c.starts_with("/bin/mount --bind"))
            .count()
    };
    assert_eq!(mounts(), 3);
    // 30 s, then 1, 2 and 4 minutes: four more tries, then LG's Home for this boot.
    for (wait, total) in [(30_000, 4), (60_000, 5), (120_000, 6), (240_000, 7)] {
        f.advance(wait - 1_000);
        s.tick(&[]);
        assert_eq!(mounts(), total - 1);
        f.advance(1_000);
        s.tick(&[]);
        assert_eq!(mounts(), total);
    }
    f.advance(3_600_000);
    s.tick(&[]);
    assert_eq!(mounts(), 7);
    let log = system::text(&f, safety::LOG).unwrap();
    assert!(log.contains("LG Home for this boot"), "{log}");
    // Holding Home for LG's (or safe mode) ends the tries at once.
    let f = Fixture::new();
    enabled(&f);
    f.refuses_bind.set(true);
    let mut s = supervisor(&f);
    s.boot(true);
    f.refuses_bind.set(false);
    system::write(&f, safety::RELEASED, b"lg-home\n", 0o644).unwrap();
    f.advance(31_000);
    s.tick(&[]);
    assert!(!Home::new(&f).mounted());
}

#[test]
fn the_remote_pages_reboot_leaves_the_restart_mark_first() {
    use splendid_protocol::Command;
    let f = Fixture::new();
    enabled(&f);
    crate::agent::execute(&f, &Command::Reboot, "", "").unwrap();
    assert!(system::exists(&f, safety::RESTARTED));
    let calls = f.calls();
    assert_eq!(calls[calls.len() - 2..], ["/bin/sync ", "/sbin/reboot "]);
}

#[test]
fn status_and_telemetry_are_published_for_the_launcher() {
    let f = Fixture::new();
    enabled(&f);
    f.put("/proc/stat", b"cpu0 10 0 10 80 0 0 0 0\n");
    f.put(
        "/proc/meminfo",
        b"MemTotal: 2048000 kB\nMemAvailable: 1024000 kB\n",
    );
    f.put("/proc/lg/pm/temperature", b"55\n");
    fs::create_dir_all(f.p("/mnt/lg/appstore")).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[]);
    let status = system::json(&f, safety::STATUS).unwrap();
    assert_eq!(status["enabled"], true);
    assert_eq!(status["installed"], "0.1.0");
    let telemetry = system::json(&f, safety::TELEMETRY).unwrap();
    assert_eq!(telemetry["memTotalMb"], 2000);
    assert_eq!(telemetry["temperatureC"], 55.0);
    assert_eq!(telemetry["panelHours"], 4769.0);
    // App storage comes from the filesystem the app partition is on (here the test's own).
    assert!(
        telemetry["storageTotalMb"]
            .as_u64()
            .is_some_and(|mb| mb > 0)
    );
    assert_eq!(telemetry["temperatureMaxC"], 55.0);
}

#[test]
fn purge_removes_hook_state_and_snapshot_but_only_our_hook() {
    let f = Fixture::new();
    enabled(&f);
    safety::snapshot(&f, DIR, "0.1.0").unwrap();
    safety::purge(&f).unwrap();
    assert!(!system::exists(&f, HOOK));
    assert!(!system::exists(&f, safety::LKG_DIR));
    // A foreign hook with our name is left alone.
    f.put("/var/lib/webosbrew/init.d/50-splendid", b"someone else's");
    safety::purge(&f).unwrap();
    assert!(system::exists(&f, HOOK));
}

#[test]
fn agent_urls_and_install_streams() {
    assert_eq!(
        crate::agent::socket_url("https://nas.local:8090").unwrap(),
        "wss://nas.local:8090/api/agent"
    );
    assert_eq!(
        crate::agent::socket_url("http://192.0.2.10:8090/splendid/").unwrap(),
        "ws://192.0.2.10:8090/splendid/api/agent"
    );
    assert!(crate::agent::socket_url("ftp://x").is_err());
    let stream = r#"{"returnValue":true,"details":{"state":"installing"}}
{"returnValue":true,"details":{"state":"installed"}}"#;
    assert!(crate::agent::install_outcome(stream).is_ok());
    let failed = r#"{"returnValue":true,"details":{"state":"installing"}}
{"returnValue":true,"details":{"errorCode":-5,"reason":"no space"}}"#;
    assert_eq!(
        crate::agent::install_outcome(failed).unwrap_err(),
        "no space"
    );
    assert!(crate::agent::install_outcome("").is_err());
}

#[test]
fn followed_logs_return_only_new_complete_lines_and_survive_rotation() {
    use splendid_protocol::LogSource;
    let f = Fixture::new();
    system::mkdir(&f, crate::STATE).unwrap();
    f.put(safety::LOG, b"old line\n");
    let mut follower = crate::agent::Follower::default();
    follower.start(&f, LogSource::Supervisor);
    assert!(follower.poll(&f).is_empty());
    system::append(&f, safety::LOG, "new 1").unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(f.p(safety::LOG))
        .and_then(|mut file| std::io::Write::write_all(&mut file, b"partial"))
        .unwrap();
    let got = follower.poll(&f);
    assert_eq!(
        got,
        vec![(LogSource::Supervisor, vec!["new 1".to_string()])]
    );
    f.put(safety::LOG, b"rotated\n");
    assert_eq!(
        follower.poll(&f),
        vec![(LogSource::Supervisor, vec!["rotated".to_string()])]
    );
}

#[test]
fn a_rewritten_snapshot_manifest_is_refused_too() {
    // Replacing a file AND its manifest entry together (both on the shared partition) is caught by
    // the manifest hash kept in root's own state.
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    run_healthy(&f, &mut s, "0.1.0");
    let evil = b"evil";
    f.put(&format!("{}/{EXE}", safety::LKG_DIR), evil);
    let manifest = format!("{}/.splendid-lkg.json", safety::LKG_DIR);
    let mut meta: Value = serde_json::from_slice(&f.read(&manifest)).unwrap();
    meta["files"][EXE] = json!({
        "size": evil.len(),
        "sha256": format!("{:x}", <sha2::Sha256 as sha2::Digest>::digest(evil)),
    });
    f.put(&manifest, &serde_json::to_vec_pretty(&meta).unwrap());
    assert_eq!(
        safety::verify_lkg(&f).unwrap_err(),
        "Snapshot manifest changed"
    );
}

#[test]
fn root_never_follows_or_waits_on_files_others_can_plant() {
    let f = Fixture::new();
    let _ = system::mkdir(&f, crate::INBOX);
    // A symlink where root reads: refused, not followed.
    f.put(
        "/var/lib/splendid/agent.json",
        b"{\"token\":\"secret-token-secret\"}",
    );
    std::os::unix::fs::symlink(
        f.path(Path::new("/var/lib/splendid/agent.json")),
        f.path(Path::new(safety::REQUEST)),
    )
    .unwrap();
    assert!(system::text(&f, safety::REQUEST).is_none());
    fs::remove_file(f.path(Path::new(safety::REQUEST))).unwrap();
    // A FIFO: refused at once instead of blocking the supervisor forever.
    let fifo = std::ffi::CString::new(f.path(Path::new(safety::BEAT)).to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o666) }, 0);
    let started = std::time::Instant::now();
    assert!(system::text(&f, safety::BEAT).is_none());
    assert!(started.elapsed() < Duration::from_secs(1));
    // Appending through a symlink is refused as well.
    std::os::unix::fs::symlink(
        f.path(Path::new("/var/lib/splendid/agent.json")),
        f.path(Path::new("/var/run/splendid/inbox/journal")),
    )
    .unwrap();
    assert!(system::append(&f, "/var/run/splendid/inbox/journal", "1").is_err());
    assert!(String::from_utf8_lossy(&f.read("/var/lib/splendid/agent.json")).ends_with('}'));
}

#[test]
fn unknown_request_words_are_neither_obeyed_nor_echoed() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let _ = system::mkdir(&f, crate::INBOX);
    f.put(safety::REQUEST, b"$(reboot) secret\n");
    s.tick(&[]);
    assert!(!system::exists(&f, safety::REQUEST));
    let log = String::from_utf8_lossy(&f.read(safety::LOG)).into_owned();
    assert!(log.contains("unknown request ignored"));
    assert!(!log.contains("secret"));
}

#[test]
fn only_requests_the_paired_server_signed_are_obeyed() {
    use splendid_protocol::{Command, SigningKey};
    let key = SigningKey::from_seed([9; 32]);
    let public = key.public_hex();
    let command = Command::Restart;
    let sign = |nonce: &str, id: u64| {
        key.sign_hex(&splendid_protocol::request_message(
            "tv-1", nonce, id, &command,
        ))
    };
    let ok = |last, id, signature: &str| {
        crate::agent::signed_by_server(&public, "tv-1", "nonce-1", last, id, &command, signature)
    };
    assert!(ok(0, 1, &sign("nonce-1", 1)));
    assert!(!ok(1, 1, &sign("nonce-1", 1)), "replayed id");
    assert!(
        !ok(0, 1, &sign("nonce-2", 1)),
        "signed for another connection"
    );
    assert!(
        !ok(0, 1, &SigningKey::from_seed([1; 32]).sign_hex(b"x")),
        "another key"
    );
    assert!(!ok(0, 1, ""), "unsigned");
    // Pairing needs a real key.
    assert!(
        crate::agent::configure(
            &Fixture::new(),
            "http://192.0.2.10:5299",
            "0123456789abcdef0123",
            "00"
        )
        .is_err()
    );
}

#[test]
fn an_app_counts_as_played_after_a_minute_in_front() {
    use crate::played::{PLAYED, Tracker, counts, load};
    let f = Fixture::new();
    let mut tracker = Tracker::default();
    let t = 1_800_000_000;
    tracker.update(&f, "netflix", t);
    tracker.update(&f, "netflix", t + 30);
    assert!(!f.p(PLAYED).exists(), "half a minute is not watching");
    tracker.update(&f, "netflix", t + 61);
    assert_eq!(load(&f).unwrap().apps["netflix"], t + 61);
    // Another app for a few seconds does not count; Netflix keeps its time.
    tracker.update(&f, "youtube.leanback.v4", t + 70);
    tracker.update(&f, "youtube.leanback.v4", t + 90);
    tracker.update(&f, "netflix", t + 95);
    let played = load(&f).unwrap();
    assert!(!played.apps.contains_key("youtube.leanback.v4"));
    // The launcher, LG's own apps and odd ids are never recorded.
    for app in [
        APP,
        "com.webos.app.livetv",
        "com.webos.app.hdmi1",
        "",
        "a b",
        "../x",
    ] {
        assert!(!counts(app), "{app}");
    }
    assert!(counts("youtube.leanback.v4") && counts("com.disney.disneyplus-prod"));
}

#[test]
fn the_youtube_lounge_stream_is_read_chunk_by_chunk() {
    use crate::youtube::{Chunks, Recorder, Session, Videos};
    let events = r#"[[1,["c","SID-1","",8]],[2,["S","GS-1"]]]"#;
    let more = r#"[[3,["nowPlaying",{"videoId":"dQw4w9WgXcQ","currentTime":"12.5","duration":"212.0","state":"1"}]],[4,["onStateChange",{"currentTime":"80.25","duration":"212.0","state":"2"}]]]"#;
    let stream = format!(
        "{}\n{events}\n{}\n{more}\n",
        events.len() + 1,
        more.len() + 1
    );
    let mut chunks = Chunks::default();
    let mut session = Session::default();
    let mut recorder = Recorder::new(Videos::default());
    // Bytes arrive in pieces that cut through lengths and JSON alike.
    let mut seen = vec![];
    for piece in stream.as_bytes().chunks(7) {
        seen.extend(chunks.feed(piece));
    }
    assert_eq!(seen.len(), 4);
    for event in &seen {
        recorder.event(&mut session, event, 1_800_000_000);
    }
    assert_eq!(session.sid.as_deref(), Some("SID-1"));
    assert_eq!(session.gsession.as_deref(), Some("GS-1"));
    assert_eq!(session.aid, 4);
    let video = &recorder.videos.videos[0];
    assert_eq!(video.id, "dQw4w9WgXcQ");
    assert_eq!((video.position, video.duration), (80.25, 212.));
    // Anything that is not a video id is ignored.
    let bad = serde_json::json!([5, ["nowPlaying", {"videoId": "../../etc", "currentTime": "1"}]]);
    recorder.event(&mut session, &bad, 1_800_000_001);
    assert_eq!(recorder.videos.videos.len(), 1);
}

#[test]
fn where_a_youtube_video_stopped_is_saved_at_once() {
    use crate::youtube::{Recorder, Session, Videos, load};
    let f = Fixture::new();
    let mut recorder = Recorder::new(Videos::default());
    let mut session = Session::default();
    let t = 1_800_000_000;
    let mut play = |kind: &str, data: serde_json::Value, at: u64| {
        recorder.event(&mut session, &json!([1, [kind, data]]), at);
        recorder.save(&f, false);
        let saved = load(&f).videos[0].clone();
        (saved.id, saved.position)
    };
    let video = "dQw4w9WgXcQ";
    let started = json!({"videoId": video, "currentTime": "0", "duration": "212", "state": "3"});
    assert_eq!(play("nowPlaying", started, t), (video.into(), 0.));
    // While it plays, positions wait for the minute's save (flash wear)…
    let playing = json!({"currentTime": "5.5", "duration": "212", "state": "1"});
    assert_eq!(play("onStateChange", playing, t + 5), (video.into(), 0.));
    // …but where it stopped (YouTube pauses as it leaves the front) is saved at once, before
    // Home reads it.
    let paused = json!({"currentTime": "95", "duration": "212", "state": "2"});
    assert_eq!(play("onStateChange", paused, t + 95), (video.into(), 95.));
    let again = json!({"currentTime": "96", "duration": "212", "state": 1});
    assert_eq!(play("onStateChange", again, t + 96), (video.into(), 95.));
    // Another video is saved at once too.
    let next =
        json!({"videoId": "aaaaaaaaaaa", "currentTime": "0", "duration": "60", "state": "1"});
    assert_eq!(
        play("nowPlaying", next, t + 200),
        ("aaaaaaaaaaa".into(), 0.)
    );
}

// ---------------------------------------------------------------- companion apps

const PLAYER_DIR: &str = "/media/developer/apps/usr/palm/applications/uk.scoty.splendid.player";

fn ipk(body: &[u8]) -> Vec<u8> {
    [b"!<arch>\n".as_slice(), body].concat()
}

/// Puts a catalog with Splendid Player (these exact bytes) in the launcher's package.
fn player_catalog(f: &Fixture, bytes: &[u8]) -> crate::packages::Package {
    use sha2::Digest;
    let package = crate::packages::Package {
        id: crate::packages::PLAYER.into(),
        title: "Splendid Player".into(),
        version: "0.12.0".into(),
        url: "https://github.com/Scoty/Splendid/releases/download/player-v0.12.0/uk.scoty.splendid.player_0.12.0_arm.ipk".into(),
        sha256: format!("{:x}", sha2::Sha256::digest(bytes)),
        size: bytes.len() as u64,
    };
    f.put_json(
        &format!("{DIR}/packages.json"),
        json!({"packages": [package]}),
    );
    package
}

#[test]
fn catalog_accepts_only_files_from_this_repositorys_releases() {
    use crate::packages::{Package, validate};
    let good = Package {
        id: crate::packages::WEB_PLAYER.into(),
        title: "Web player".into(),
        version: "0.1.0".into(),
        url: "https://github.com/Scoty/Splendid/releases/download/v0.1.0/uk.scoty.splendid.webplayer_0.1.0_all.ipk".into(),
        sha256: "a".repeat(64),
        size: 1000,
    };
    assert!(validate(&good).is_ok());
    let bad = |change: &dyn Fn(&mut Package)| {
        let mut p = good.clone();
        change(&mut p);
        validate(&p).is_err()
    };
    for url in [
        "https://github.com/Other/Splendid/releases/download/v0.1.0/x.ipk",
        "http://github.com/Scoty/Splendid/releases/download/v0.1.0/x.ipk",
        "https://github.com/Scoty/Splendid/releases/download/v0.1.0/../x.ipk",
        "https://github.com/Scoty/Splendid/releases/download/v0.1.0/sub/x.ipk",
        "https://github.com/Scoty/Splendid/releases/download/v0.1.0/x.sh",
        "https://github.com/Scoty/Splendid/releases/download/x.ipk",
    ] {
        assert!(bad(&|p| p.url = url.into()), "{url} must be refused");
    }
    assert!(bad(&|p| p.id = "com.example.other".into()));
    assert!(bad(&|p| p.sha256 = "zz".into()));
    assert!(bad(&|p| p.size = 0));
    assert!(bad(&|p| p.version = "1.0; rm".into()));
}

#[test]
fn a_player_is_downloaded_verified_installed_and_recorded() {
    let f = Fixture::new();
    let bytes = ipk(b"splendid player");
    player_catalog(&f, &bytes);
    f.reply(
        "install",
        Ok(json!({"returnValue": true, "details": {"state": "installed"}})),
    );
    let mut seen = vec![];
    let reply = crate::packages::install(&f, crate::packages::PLAYER, &mut |p, progress| {
        seen.push(p.url.clone());
        progress(bytes.len() as u64);
        Ok(bytes.clone())
    })
    .unwrap();
    assert_eq!(reply["version"], "0.12.0");
    assert_eq!(seen.len(), 1);
    assert!(
        f.calls()
            .iter()
            .any(|c| c.contains("appInstallService/dev/install"))
    );
    // It was installed from a private folder of its own, which is gone now with the file; the app
    // is recorded and Settings sees it installed.
    let install = f
        .calls()
        .into_iter()
        .find(|c| c.contains("appInstallService/dev/install"))
        .unwrap();
    assert!(install.contains("/media/developer/temp/splendid-"));
    assert!(install.contains(&format!("/{}.ipk", crate::packages::PLAYER)));
    assert!(!f.p("/media/developer/temp").read_dir().unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("splendid-")
    }));
    assert_eq!(
        system::text(&f, crate::packages::INSTALLED).unwrap().trim(),
        crate::packages::PLAYER
    );
    let board = crate::packages::board(&f);
    assert_eq!(board[crate::packages::PLAYER].state, "installed");
}

#[test]
fn a_download_that_does_not_match_the_catalog_is_never_installed() {
    let f = Fixture::new();
    let bytes = ipk(b"splendid player");
    player_catalog(&f, &bytes);
    let mut tampered = bytes.clone();
    *tampered.last_mut().unwrap() ^= 1;
    let error =
        crate::packages::install(
            &f,
            crate::packages::PLAYER,
            &mut |_, _| Ok(tampered.clone()),
        )
        .unwrap_err();
    assert!(error.contains("Checksum"), "{error}");
    let short = crate::packages::install(&f, crate::packages::PLAYER, &mut |_, _| {
        Ok(bytes[..4].to_vec())
    })
    .unwrap_err();
    assert!(short.contains("bytes"), "{short}");
    assert!(!f.calls().iter().any(|c| c.contains("dev/install")));
    assert!(!system::exists(&f, crate::packages::INSTALLED));
    let board = crate::packages::board(&f);
    assert_eq!(board[crate::packages::PLAYER].state, "error");
    // Only the two companion apps, and only from the catalog.
    assert!(
        crate::packages::install(&f, crate::packages::WEB_PLAYER, &mut |_, _| Ok(vec![]))
            .unwrap_err()
            .contains("not part of this Splendid build")
    );
}

#[test]
fn one_install_at_a_time() {
    let f = Fixture::new();
    let bytes = ipk(b"splendid player");
    player_catalog(&f, &bytes);
    let other = f.spawn("/usr/bin/sh", &["splendid-helper", "package", "install"]);
    system::mkdir(&f, crate::RUN).unwrap();
    system::write_json(
        &f,
        crate::packages::PROGRESS,
        &json!({crate::packages::WEB_PLAYER: {"state": "downloading", "pid": other, "at": 1}}),
    )
    .unwrap();
    let error =
        crate::packages::install(&f, crate::packages::PLAYER, &mut |_, _| Ok(bytes.clone()))
            .unwrap_err();
    assert!(error.contains("still being installed"), "{error}");
}

#[test]
fn removing_splendid_removes_the_players_it_installed_and_updates_follow_the_build() {
    let f = Fixture::new();
    let bytes = ipk(b"splendid player");
    player_catalog(&f, &bytes);
    f.put_json(
        &format!("{PLAYER_DIR}/appinfo.json"),
        json!({"id": crate::packages::PLAYER, "version": "0.11.0"}),
    );
    // An older player than this build's: the supervisor's sync will update it.
    let outdated = crate::packages::outdated(&f, DIR);
    assert_eq!(outdated.len(), 1);
    assert_eq!(outdated[0].version, "0.12.0");

    system::mkdir(&f, crate::STATE).unwrap();
    system::write(
        &f,
        crate::packages::INSTALLED,
        b"uk.scoty.splendid.player\nnot.ours\n",
        0o644,
    )
    .unwrap();
    f.reply("remove", Ok(json!({"returnValue": true})));
    crate::packages::remove_installed(&f);
    let removes: Vec<_> = f
        .calls()
        .into_iter()
        .filter(|c| c.contains("dev/remove"))
        .collect();
    assert_eq!(removes.len(), 1);
    assert!(removes[0].contains(crate::packages::PLAYER));
    assert!(!system::exists(&f, crate::packages::INSTALLED));
}

// ---------------------------------------------------------------- LG behaviour answered for Home

/// Calls of one luna method, in order.
fn luna_calls(f: &Fixture, method: &str) -> Vec<String> {
    f.calls()
        .into_iter()
        .filter(|c| c.contains(&format!("/{method} ")))
        .collect()
}

#[test]
fn home_preloading_is_off_while_splendid_holds_home_and_given_back_after() {
    let f = Fixture::new();
    let config = enabled(&f);
    let mut s = supervisor(&f);
    s.tick(&[]);
    assert!(
        luna_calls(&f, "setPreloadPolicy").is_empty(),
        "LG's Home keeps its own"
    );

    Home::new(&f).apply(&config, true).unwrap();
    f.advance(60_000);
    s.tick(&[]);
    let calls = luna_calls(&f, "setPreloadPolicy");
    assert_eq!(calls.len(), 1);
    assert!(calls[0].contains(r#"{"application":{"id":"com.webos.app.home","isEnabled":false}}"#));
    // Sent again each minute: the preload manager forgets it when it restarts.
    for _ in 0..59 {
        f.advance(1_000);
        s.tick(&[]);
    }
    assert_eq!(luna_calls(&f, "setPreloadPolicy").len(), 1);
    f.advance(1_000);
    s.tick(&[]);
    assert_eq!(luna_calls(&f, "setPreloadPolicy").len(), 2);
    // And at once after a wake from standby.
    f.advance(3_600_000);
    s.tick(&[]);
    assert_eq!(luna_calls(&f, "setPreloadPolicy").len(), 3);

    // Given back to LG: its Home may preload again, once.
    s.tick(&[Gesture::HomeHeld]);
    f.advance(1_000);
    s.tick(&[]);
    let calls = luna_calls(&f, "setPreloadPolicy");
    assert_eq!(calls.len(), 4);
    assert!(calls[3].contains(r#""isEnabled":true"#));
    for _ in 0..120 {
        f.advance(1_000);
        s.tick(&[]);
    }
    assert_eq!(luna_calls(&f, "setPreloadPolicy").len(), 4);
}

#[test]
fn a_tv_that_refuses_the_preload_switch_is_asked_again_later_and_logged_once() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    for _ in 0..2 {
        f.reply(
            "setPreloadPolicy",
            Ok(json!({"returnValue": false, "errorText": "Not allowed"})),
        );
    }
    let mut s = supervisor(&f);
    for _ in 0..599 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert_eq!(
        luna_calls(&f, "setPreloadPolicy").len(),
        1,
        "every 10 minutes"
    );
    for _ in 0..2 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert_eq!(luna_calls(&f, "setPreloadPolicy").len(), 2);
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert_eq!(log.matches("the TV keeps preloading Home").count(), 1);
    assert!(log.contains("Not allowed"));
    // A refusal is never undone on release: there is nothing to give back.
    s.tick(&[Gesture::HomeHeld]);
    s.tick(&[]);
    assert!(
        !luna_calls(&f, "setPreloadPolicy")
            .iter()
            .any(|c| c.contains(r#""isEnabled":true"#))
    );
    // Accepted later (the third call): it is logged that it works now.
    for _ in 0..3 {
        *f.front.borrow_mut() = "com.netflix.app".into();
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(Home::new(&f).mounted());
    s.tick(&[]);
    let calls = luna_calls(&f, "setPreloadPolicy");
    assert!(
        calls.last().unwrap().contains(r#""isEnabled":false"#),
        "{calls:?}"
    );
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert!(log.contains("the preload manager now leaves Home alone"));
}

#[test]
fn new_launchers_run_at_nice_minus_ten_unless_they_already_do() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    let stat = |pid: u32, tid: u32, nice: i32| {
        // Fields 3-19 after the command name, which may hold spaces and parentheses.
        f.put(
            &format!("/proc/{pid}/task/{tid}/stat"),
            format!("{tid} (splendid (main)) S 1 1 1 0 -1 0 0 0 0 0 0 0 0 0 20 {nice} 3 0 0")
                .as_bytes(),
        );
    };
    let pid = f.launcher();
    stat(pid, pid, 0);
    stat(pid, pid + 100, 0);
    stat(pid, pid + 101, -10);
    s.tick(&[]);
    let renices: Vec<_> = f
        .calls()
        .into_iter()
        .filter(|c| c.starts_with("renice"))
        .collect();
    assert_eq!(
        renices,
        vec![
            format!("renice -10 {pid}"),
            format!("renice -10 {}", pid + 100)
        ]
    );
    // Only once per launcher.
    s.tick(&[]);
    assert_eq!(
        f.calls().iter().filter(|c| c.starts_with("renice")).count(),
        2
    );
    // A launcher that raised itself (as Home, it runs as root) is left as it is.
    let pid = f.launcher();
    stat(pid, pid, -10);
    s.tick(&[]);
    assert_eq!(
        f.calls().iter().filter(|c| c.starts_with("renice")).count(),
        2
    );
    assert_eq!(system::nice(&f, pid, pid), Some(-10));
    assert_eq!(system::threads(&f, 999_999), vec![999_999]);
}

#[test]
fn preferences_reach_the_server_page_without_sign_in_secrets() {
    use splendid_protocol::Command;
    let f = Fixture::new();
    let path = "/media/developer/uk.scoty.splendid/preferences.json";
    f.put_json(
        path,
        json!({
            "language": "en",
            "jellyfin": {"server": "http://192.0.2.20:8096", "token": "jf-secret"},
            "plex": {"account_token": "plex-account", "server_token": "plex-server", "server_uri": "http://192.0.2.21:32400"},
            "youtube": {"client_id": "yt-id", "client_secret": "yt-secret", "refresh_token": ""},
        }),
    );
    let got = crate::agent::execute(&f, &Command::GetPreferences, "", "").unwrap();
    let text = got.to_string();
    for secret in ["jf-secret", "plex-account", "plex-server", "yt-secret"] {
        assert!(!text.contains(secret), "{secret} left the TV");
    }
    let mut preferences = got["preferences"].clone();
    assert_eq!(preferences["jellyfin"]["token"], crate::agent::KEPT);
    assert_eq!(
        preferences["youtube"]["refresh_token"], "",
        "an empty secret stays empty"
    );
    assert_eq!(preferences["plex"]["server_uri"], "http://192.0.2.21:32400");

    // Sent back from the page: kept secrets come back, a changed or cleared one is taken as given.
    preferences["language"] = json!("de");
    preferences["plex"]["account_token"] = json!("");
    preferences["youtube"]["client_secret"] = json!("new-secret");
    crate::agent::execute(&f, &Command::SetPreferences { preferences }, "", "").unwrap();
    let saved: Value = serde_json::from_slice(&f.read(path)).unwrap();
    assert_eq!(saved["language"], "de");
    assert_eq!(saved["jellyfin"]["token"], "jf-secret");
    assert_eq!(saved["plex"]["server_token"], "plex-server");
    assert_eq!(saved["plex"]["account_token"], "");
    assert_eq!(saved["youtube"]["client_secret"], "new-secret");
}

fn settings_replies(f: &Fixture) {
    // tv::read asks one category at a time, in name order, then the promotion keys.
    for settings in [
        json!({"quickStartMode": "on"}),
        json!({"gameGenre": "FPS", "inputOptimization": "on"}),
        json!({"pictureMode": "cinema", "backlight": "85", "screenShift": "off"}),
        json!({"soundOutput": "external_arc"}),
        json!({"sleepTimer": "0"}),
        json!({"homePromotion": "off"}),
        json!({"screenSaverAd": "off"}),
        json!({"contentRecommendation": "off"}),
    ] {
        f.reply(
            "getSystemSettings",
            Ok(json!({"returnValue": true, "settings": settings})),
        );
    }
}

#[test]
fn settings_reach_the_page_from_preferences_and_the_tv() {
    use splendid_protocol::Command;
    let f = Fixture::new();
    f.put_json(
        "/media/developer/uk.scoty.splendid/preferences.json",
        json!({"hour_24": true, "accent": {"id": "Ruby"}}),
    );
    settings_replies(&f);
    let got = crate::agent::execute(&f, &Command::GetSettings, "", "").unwrap();
    let values = &got["values"];
    assert_eq!(values["general.hour_24"], true);
    assert_eq!(values["appearance.accent"], "Ruby");
    assert_eq!(
        values["general.language"], "en",
        "absent: the launcher's default"
    );
    // Read out by name for the page and Home Assistant, never offered as a list.
    assert_eq!(values["tv.picture_mode"], "Cinema");
    assert_eq!(values["tv.backlight"], 85);
    // The game input's settings, as the TV gives them for what is on screen.
    assert_eq!(values["game.genre"], "FPS");
    assert_eq!(values["game.input_delay"], "on");
    assert_eq!(values["tv.quick_start"], true);
    assert_eq!(values["tv.promotions"], false);
    assert_eq!(values["tv.panel_hours"], "4769 h");
    assert_eq!(got["root"], true);
    assert_eq!(got["launcher"], false);
    assert!(got["schema"]["settings"].as_array().unwrap().len() > 40);
}

#[test]
fn settings_changes_go_to_the_tv_the_launcher_or_the_file() {
    use splendid_protocol::Command;
    let f = Fixture::new();
    let path = "/media/developer/uk.scoty.splendid/preferences.json";
    f.put_json(
        path,
        json!({"hour_24": true, "jellyfin": {"token": "kept"}}),
    );
    let set = |changes: Value| {
        let changes = serde_json::from_value(changes).unwrap();
        crate::agent::execute(&f, &Command::SetSettings { changes }, "", "")
    };

    // No launcher running: Splendid's preference goes into its file, LG's to the TV.
    let got = set(json!({
        "general.hour_24": false,
        "tv.screen_shift": true,
        "general.run_setup": null,
    }))
    .unwrap();
    assert_eq!(got["results"]["general.hour_24"], "ok");
    assert_eq!(got["results"]["tv.screen_shift"], "ok");
    assert_eq!(
        got["results"]["general.run_setup"],
        "Splendid isn't running on the TV"
    );
    let saved: Value = serde_json::from_slice(&f.read(path)).unwrap();
    assert_eq!(saved["hour_24"], false);
    assert_eq!(
        saved["jellyfin"]["token"], "kept",
        "the rest of the file stays"
    );
    assert!(
        f.calls
            .borrow()
            .iter()
            .any(|c| c.contains("setSystemSettings") && c.contains(r#""screenShift":"on""#))
    );

    // A running launcher gets the change and answers; the request is gone afterwards.
    let pid = f.launcher();
    f.beat(pid, "0.1.0");
    f.answers.set(true);
    let got = set(json!({"appearance.accent": "Mint"})).unwrap();
    assert_eq!(got["results"]["appearance.accent"], "ok");
    assert!(!system::exists(&f, crate::settings::REQUEST));
    assert!(!system::exists(&f, crate::settings::DONE));
    let saved: Value = serde_json::from_slice(&f.read(path)).unwrap();
    assert!(
        saved.get("accent").is_none(),
        "the launcher saves its own file"
    );

    // A launcher that never answers: the request is withdrawn.
    f.answers.set(false);
    let got = set(json!({"general.show_seconds": true})).unwrap();
    assert!(
        got["results"]["general.show_seconds"]
            .as_str()
            .unwrap()
            .contains("did not answer")
    );
    assert!(!system::exists(&f, crate::settings::REQUEST));

    // Bad input is refused before anything changes.
    assert!(set(json!({"nope.x": 1})).is_err());
    assert!(set(json!({"tv.backlight": 300})).is_err());
    assert!(set(json!({"tv.panel_hours": "1"})).is_err());
}

#[test]
fn the_service_menu_opens_only_while_allowed() {
    use splendid_protocol::Command;
    let f = Fixture::new();
    let path = "/media/developer/uk.scoty.splendid/preferences.json";
    f.put_json(path, json!({}));
    let set = |changes: Value| {
        let changes = serde_json::from_value(changes).unwrap();
        crate::agent::execute(&f, &Command::SetSettings { changes }, "", "").unwrap()
    };
    let opened = || {
        f.calls
            .borrow()
            .iter()
            .filter(|c| c.contains("com.webos.app.factorywin"))
            .count()
    };
    // Not allowed: nothing reaches the TV, and the page says why.
    let got = set(json!({"service.in_start": null, "service.locked": false}));
    assert_eq!(
        got["results"]["service.in_start"],
        "Open In Start: turn on Allow opening first"
    );
    assert!(
        got["results"]["service.locked"]
            .as_str()
            .unwrap()
            .ends_with("turn on Allow opening first")
    );
    assert_eq!(opened(), 0);
    assert!(!f.calls.borrow().iter().any(|c| c.contains("svcMenuFlag")));
    // Allowed (in Splendid's file, with no launcher running): it opens.
    assert_eq!(
        set(json!({"service.allowed": true}))["results"]["service.allowed"],
        "ok"
    );
    let got = set(json!({"service.ez_adjust": null}));
    assert_eq!(got["results"]["service.ez_adjust"], "ok");
    assert_eq!(opened(), 1);
    assert!(
        f.calls
            .borrow()
            .iter()
            .any(|c| c.contains(r#""irKey":"ezAdjust""#))
    );
}

#[test]
fn inbox_files_from_other_users_are_ignored() {
    // Files can be given another owner only as root (as on the TV); elsewhere this has nothing
    // to show.
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("skipped: needs root to give files another owner");
        return;
    }
    let chown = |f: &Fixture, path: &str, uid: u32| {
        let c = std::ffi::CString::new(f.p(path).to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::lchown(c.as_ptr(), uid, uid) }, 0);
    };
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    let pid = f.launcher();
    f.beat(pid, "0.1.0");
    s.tick(&[]);

    // A request from another app's user is dropped, not obeyed.
    f.put(safety::REQUEST, b"stock\n");
    chown(&f, safety::REQUEST, 5000);
    s.tick(&[]);
    assert!(!system::exists(&f, safety::REQUEST));
    assert!(safety::safe_mode(&f).is_none());
    assert!(Home::new(&f).mounted());

    // A beat or relaunch pid another user forged for the launcher's pid is not believed.
    assert!(safety::read_beat(&f).is_some());
    chown(&f, safety::BEAT, 5000);
    assert!(safety::read_beat(&f).is_none());
    f.put(safety::RELAUNCH_SIGNAL, format!("{pid}\n").as_bytes());
    assert_eq!(safety::read_pid(&f, safety::RELAUNCH_SIGNAL), Some(pid));
    chown(&f, safety::RELAUNCH_SIGNAL, 5000);
    assert_eq!(safety::read_pid(&f, safety::RELAUNCH_SIGNAL), None);

    // A launcher running as its own user may write for itself.
    chown(&f, &format!("/proc/{pid}"), 5000);
    assert!(safety::read_beat(&f).is_some());
    f.put(safety::REQUEST, b"stock\n");
    chown(&f, safety::REQUEST, 5000);
    s.tick(&[]);
    assert!(safety::safe_mode(&f).is_some());
}

#[test]
fn a_server_that_takes_the_connection_and_says_nothing_does_not_hold_the_agent() {
    use tungstenite::client::IntoClientRequest;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let _held = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        std::thread::sleep(Duration::from_secs(5));
        drop(stream);
    });
    let request = format!("ws://{address}/api/agent")
        .into_client_request()
        .unwrap();
    let started = std::time::Instant::now();
    let result = crate::agent::connect_bounded(request, Duration::from_millis(300));
    assert!(result.is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn launchers_that_die_between_two_scans_still_count_as_crashes() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[]);
    // Each start beats once and is gone before the next scan: three in a minute is a crash loop.
    for pid in 5000..5003 {
        f.beat(pid, "0.1.0");
        f.advance(500);
        s.tick(&[]);
        s.tick(&[]);
        f.advance(15_000);
    }
    assert!(
        safety::bad_versions(&f).contains(&"0.1.0".to_string())
            || system::exists(&f, safety::DEGRADED)
            || system::exists(&f, safety::RELEASED),
        "the crash ladder fired"
    );
}

#[test]
fn a_bad_build_is_never_confirmed_and_a_refused_rollback_marks_nothing() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    // No snapshot yet: the requested rollback is refused and 0.1.0 is not marked bad.
    f.put(safety::PID, std::process::id().to_string().as_bytes());
    f.put(safety::REQUEST, b"rollback\n");
    s.tick(&[]);
    assert!(safety::bad_versions(&f).is_empty());
    // A version remembered as bad runs healthily but never becomes last-known-good.
    safety::mark_bad(&f, "0.1.0");
    run_healthy(&f, &mut s, "0.1.0");
    assert!(safety::confirmed_version(&f).is_none());
    assert!(safety::lkg_version(&f).is_none());
}

#[test]
fn taking_home_back_waits_longer_after_each_failure() {
    let f = Fixture::new();
    enabled(&f);
    let mut s = supervisor(&f);
    f.put(safety::RELEASED, b"lg-home\n");
    *f.front.borrow_mut() = "com.netflix.app".into();
    for _ in 0..20 {
        f.reply("blockSystemApp", Err("bus timeout".into()));
    }
    let tries = |f: &Fixture| {
        String::from_utf8_lossy(&f.read(safety::LOG))
            .matches("could not take Home back")
            .count()
    };
    // Each failed try restores (and so stops) LG's Home: one try, then a minute's wait.
    for _ in 0..50 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert_eq!(tries(&f), 1);
    for _ in 0..20 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert_eq!(tries(&f), 2);
    // Then two minutes.
    for _ in 0..100 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert_eq!(tries(&f), 2);
}

#[test]
fn holding_home_keeps_a_crash_loop_release_held() {
    let f = Fixture::new();
    let config = enabled(&f);
    Home::new(&f).apply(&config, true).unwrap();
    let mut s = supervisor(&f);
    s.tick(&[]);
    s.release(false, "crash-loop", "Splendid kept crashing");
    assert_eq!(
        system::text(&f, safety::RELEASED).unwrap(),
        "hold:crash-loop"
    );
    s.tick(&[Gesture::HomeHeld]);
    assert_eq!(
        system::text(&f, safety::RELEASED).unwrap(),
        "hold:crash-loop"
    );
    // Another app opens: the crashing build does not come back as Home.
    *f.front.borrow_mut() = "com.netflix.app".into();
    for _ in 0..5 {
        s.tick(&[]);
        f.advance(1_000);
    }
    assert!(!Home::new(&f).mounted());
}

#[test]
fn a_tv_without_panel_hours_is_not_asked_every_sample() {
    let f = Fixture::new();
    let mut sampler = crate::telemetry::Sampler::default();
    let asked = |f: &Fixture| {
        f.calls()
            .iter()
            .filter(|c| c.contains("getPanelUsageTime"))
            .count()
    };
    for _ in 0..10 {
        f.reply("getPanelUsageTime", Err("Unknown method".into()));
        f.reply("getSystemProperties", Err("Unknown method".into()));
    }
    for _ in 0..5 {
        assert_eq!(sampler.sample(&f).panel_hours, None);
        f.advance(5_000);
    }
    assert_eq!(asked(&f), 1);
    f.advance(600_000);
    sampler.sample(&f);
    assert_eq!(asked(&f), 2);
}

// ---------------------------------------------------------------- ready apps

mod ready {
    use super::*;
    use crate::warmup::{self, Warmup};

    const MB: u64 = 1024;
    const TOTAL: u64 = 3000 * MB;

    /// Used memory in % of a 3000 MB TV.
    fn memory(f: &Fixture, used_pct: u64) {
        let available = TOTAL - TOTAL * used_pct / 100;
        f.put(
            "/proc/meminfo",
            format!("MemTotal: {TOTAL} kB\nMemFree: 100 kB\nMemAvailable: {available} kB\n")
                .as_bytes(),
        );
    }

    fn lg(id: &str, mode: &str, mb: u64) -> Value {
        json!({"id": id, "isEnabled": true, "isAllowed": true, "preloadMode": mode,
               "preloadType": "periodic", "requiredMemory": mb})
    }

    /// A C4-like TV: LG preloads its list, Home (Splendid) in front, 60 % of the memory used.
    fn tv() -> Fixture {
        let f = Fixture::new();
        *f.policy.borrow_mut() = vec![
            lg("netflix", "full", 150),
            lg("youtube.leanback.v4", "partial", 200),
            lg("amazon", "full", 180),
            lg("com.webos.app.browser", "full", 250),
            json!({"id": HOME, "isEnabled": true, "isAllowed": true, "preloadMode": "criu",
                   "extPolicy": ["memory"]}),
            lg("com.webos.app.livetv", "full", 60),
            lg("com.webos.app.hdmi1", "full", 40),
        ];
        for id in [
            "netflix",
            "youtube.leanback.v4",
            "amazon",
            "com.webos.app.browser",
            "com.webos.app.livetv",
            "com.webos.app.hdmi1",
        ] {
            f.running
                .borrow_mut()
                .push(json!({"id": id, "appType": "native_builtin"}));
        }
        f.put_json(
            "/usr/palm/applications/org.jellyfin.webos/appinfo.json",
            json!({"id": "org.jellyfin.webos", "type": "web"}),
        );
        f.put_json(
            "/usr/palm/applications/com.moonlight-stream.moonlight/appinfo.json",
            json!({"id": "com.moonlight-stream.moonlight", "type": "native"}),
        );
        f.put_json(
            "/usr/palm/applications/com.disney.disneyplus-prod/appinfo.json",
            json!({"id": "com.disney.disneyplus-prod", "type": "web"}),
        );
        *f.front.borrow_mut() = HOME.into();
        memory(&f, 60);
        f
    }

    fn plan(f: &Fixture, apps: usize, favourites: &[&str]) {
        f.put_json(
            warmup::PLAN,
            json!({"apps": apps, "limit": 80, "favourites": favourites}),
        );
    }

    /// One look every 5 s and a memory check every second, for `seconds`.
    fn run(f: &Fixture, w: &mut Warmup, seconds: u64) {
        for i in 0..seconds {
            let now = f.uptime.get();
            if i % 5 == 0 && w.active(f, &[]) {
                let front = f.front.borrow().clone();
                w.step(f, now, &front);
            }
            w.guard(f, now);
            f.advance(1_000);
        }
    }

    fn running(f: &Fixture) -> Vec<String> {
        f.running
            .borrow()
            .iter()
            .map(|e| e["id"].as_str().unwrap().to_owned())
            .collect()
    }

    fn policy_calls(f: &Fixture, enabled: bool) -> Vec<String> {
        luna_calls(f, "setPreloadPolicy")
            .into_iter()
            .filter(|c| c.contains(&format!("\"isEnabled\":{enabled}")))
            .map(|c| {
                let payload: Value = serde_json::from_str(c.rsplit_once(' ').unwrap().1).unwrap();
                payload["application"]["id"].as_str().unwrap().to_owned()
            })
            .collect()
    }

    fn starts(f: &Fixture) -> Vec<String> {
        luna_calls(f, "launch")
            .into_iter()
            .filter(|c| c.contains("\"preload\""))
            .map(|c| {
                let payload: Value = serde_json::from_str(c.rsplit_once(' ').unwrap().1).unwrap();
                format!(
                    "{} {}",
                    payload["id"].as_str().unwrap(),
                    payload["preload"].as_str().unwrap()
                )
            })
            .collect()
    }

    #[test]
    fn nothing_happens_until_the_launcher_asks() {
        let f = tv();
        let mut w = Warmup::default();
        run(&f, &mut w, 60);
        assert!(luna_calls(&f, "getPreloadPolicy").is_empty());
        assert!(luna_calls(&f, "setPreloadPolicy").is_empty());
        assert!(starts(&f).is_empty());
        assert_eq!(running(&f).len(), 6);
    }

    #[test]
    fn lgs_list_is_switched_off_but_for_home_live_tv_and_inputs_and_its_unused_apps_close() {
        let f = tv();
        plan(&f, 3, &["netflix", "amazon", "org.jellyfin.webos"]);
        let mut w = Warmup::default();
        run(&f, &mut w, 1);
        assert_eq!(
            policy_calls(&f, false),
            vec![
                "netflix",
                "youtube.leanback.v4",
                "amazon",
                "com.webos.app.browser"
            ]
        );
        // The entry goes back as LG had it, only switched off.
        assert!(luna_calls(&f, "setPreloadPolicy")[0].contains(
            r#"{"application":{"id":"netflix","isAllowed":true,"isEnabled":false,"preloadMode":"full","preloadType":"periodic","requiredMemory":150}}"#
        ));
        // Ready (the favourites, nothing used yet) stay; LG's others go; Live TV and inputs stay.
        assert_eq!(
            running(&f),
            vec![
                "netflix",
                "amazon",
                "com.webos.app.livetv",
                "com.webos.app.hdmi1"
            ]
        );
        // LG switches its list on again at each switch-on: switched off again.
        f.policy.borrow_mut()[1]["isEnabled"] = json!(true);
        run(&f, &mut w, 65);
        assert_eq!(
            policy_calls(&f, false)
                .iter()
                .filter(|id| *id == "youtube.leanback.v4")
                .count(),
            2
        );
        // Off: LG gets its preloading back, as it had it.
        plan(&f, 0, &[]);
        run(&f, &mut w, 5);
        let mut back = policy_calls(&f, true);
        back.sort();
        assert_eq!(
            back,
            vec![
                "amazon",
                "com.webos.app.browser",
                "netflix",
                "youtube.leanback.v4"
            ]
        );
    }

    #[test]
    fn the_last_apps_used_are_started_hidden_one_at_a_time_favourites_filling_in() {
        let f = tv();
        f.running.borrow_mut().clear();
        plan(&f, 3, &["amazon", "org.jellyfin.webos", "netflix"]);
        let mut w = Warmup::default();
        // Used: Moonlight (cannot start hidden), then YouTube, each a while in front.
        for app in ["com.moonlight-stream.moonlight", "youtube.leanback.v4"] {
            *f.front.borrow_mut() = app.into();
            run(&f, &mut w, 15);
        }
        assert!(
            starts(&f).is_empty(),
            "nothing starts while another app is in front"
        );
        *f.front.borrow_mut() = HOME.into();
        run(&f, &mut w, 4);
        assert!(starts(&f).is_empty(), "Home settles first");
        run(&f, &mut w, 6);
        // YouTube (last used, in LG's own mode), then the favourites fill the places.
        assert_eq!(starts(&f), vec!["youtube.leanback.v4 partial"]);
        run(&f, &mut w, 30);
        assert_eq!(
            starts(&f),
            vec!["youtube.leanback.v4 partial", "amazon full"]
        );
        run(&f, &mut w, 60);
        assert_eq!(
            starts(&f),
            vec![
                "youtube.leanback.v4 partial",
                "amazon full",
                "org.jellyfin.webos full"
            ]
        );
        // Three are ready: Netflix, the fourth, is not started.
        run(&f, &mut w, 120);
        assert_eq!(starts(&f).len(), 3);
        assert_eq!(*f.front.borrow(), HOME);
        let status = system::json(&f, warmup::STATUS).unwrap();
        assert_eq!(status["ready"].as_array().unwrap().len(), 3);
        // The order is kept over a restart of the helper.
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(
            saved["recent"],
            json!(["youtube.leanback.v4", "com.moonlight-stream.moonlight"])
        );
    }

    /// Seen on the C4: LG's Apps store and Universal Control Settings were each in front for a
    /// while, and were then kept ready like apps (about 70 MB), as was nothing else of use.
    #[test]
    fn lgs_own_screens_and_hidden_apps_are_never_kept_ready() {
        let f = tv();
        f.running.borrow_mut().clear();
        for (id, system_app, visible) in [
            ("com.webos.app.discovery", true, true),
            ("com.webos.app.connectionwizard", true, false),
            ("com.example.hidden", false, false),
        ] {
            f.put_json(
                &format!("/usr/palm/applications/{id}/appinfo.json"),
                json!({"id": id, "type": "web", "systemApp": system_app, "visible": visible}),
            );
        }
        plan(&f, 3, &["org.jellyfin.webos"]);
        let mut w = Warmup::default();
        for app in [
            "org.jellyfin.webos",
            "com.example.hidden",
            "com.webos.app.connectionwizard",
            "com.webos.app.discovery",
            // LG's own app, but on LG's own list: it stays one to keep ready.
            "com.webos.app.browser",
        ] {
            *f.front.borrow_mut() = app.into();
            run(&f, &mut w, 15);
        }
        *f.front.borrow_mut() = HOME.into();
        run(&f, &mut w, 180);
        assert_eq!(
            starts(&f),
            vec!["com.webos.app.browser full", "org.jellyfin.webos full"]
        );
    }

    #[test]
    fn an_app_starts_only_if_memory_stays_under_the_limit() {
        let f = tv();
        f.running.borrow_mut().clear();
        plan(&f, 3, &["netflix"]);
        // 75 % used: Netflix's 150 MB (5 %) would take it to 80 %, past the 2-point margin.
        memory(&f, 75);
        let mut w = Warmup::default();
        run(&f, &mut w, 60);
        assert!(starts(&f).is_empty());
        memory(&f, 70);
        run(&f, &mut w, 30);
        assert_eq!(starts(&f), vec!["netflix full"]);
    }

    #[test]
    fn a_start_that_took_memory_over_the_limit_is_closed_and_left_alone() {
        let f = tv();
        f.running.borrow_mut().clear();
        plan(&f, 1, &["netflix"]);
        memory(&f, 70);
        let mut w = Warmup::default();
        run(&f, &mut w, 10);
        assert_eq!(starts(&f), vec!["netflix full"]);
        // It took far more than LG said: 82 % once it settled.
        memory(&f, 82);
        run(&f, &mut w, 25);
        assert!(!running(&f).contains(&"netflix".to_owned()));
        memory(&f, 60);
        run(&f, &mut w, 300);
        assert_eq!(starts(&f).len(), 1, "left alone for half an hour");
        // Its measured size (12 % of 3000 MB) is what counts next time.
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["sizes"]["netflix"], json!(360));
    }

    #[test]
    fn ready_apps_close_least_wanted_first_when_the_app_in_front_needs_memory() {
        let f = tv();
        f.running.borrow_mut().clear();
        plan(&f, 3, &["netflix", "amazon", "org.jellyfin.webos"]);
        let mut w = Warmup::default();
        run(&f, &mut w, 120);
        assert_eq!(starts(&f).len(), 3);
        // Netflix opened from Home, then Disney+ (not ready) takes memory over the limit.
        *f.front.borrow_mut() = "netflix".into();
        run(&f, &mut w, 5);
        *f.front.borrow_mut() = "com.disney.disneyplus-prod".into();
        f.running
            .borrow_mut()
            .push(json!({"id": "com.disney.disneyplus-prod", "appType": "web"}));
        memory(&f, 90);
        run(&f, &mut w, 1);
        // The least wanted first (Jellyfin, a web app, through WebAppMgr), one at a time.
        assert_eq!(luna_calls(&f, "killApp").len(), 1);
        assert!(!running(&f).contains(&"org.jellyfin.webos".to_owned()));
        run(&f, &mut w, 1);
        assert_eq!(
            luna_calls(&f, "closeByAppId").len(),
            0,
            "a few seconds apart"
        );
        memory(&f, 81);
        run(&f, &mut w, 4);
        assert_eq!(running(&f), vec!["netflix", "com.disney.disneyplus-prod"]);
        // Under the limit: nothing more closes, and the app in front is never closed.
        memory(&f, 79);
        run(&f, &mut w, 30);
        assert_eq!(running(&f), vec!["netflix", "com.disney.disneyplus-prod"]);
        // Nothing starts again until Home is back in front, under the limit.
        let before = starts(&f).len();
        run(&f, &mut w, 60);
        assert_eq!(starts(&f).len(), before);
        *f.front.borrow_mut() = HOME.into();
        memory(&f, 60);
        f.running
            .borrow_mut()
            .retain(|e| e["id"] != "com.disney.disneyplus-prod");
        run(&f, &mut w, 30);
        assert!(starts(&f).len() > before);
    }

    #[test]
    fn an_app_that_comes_to_the_front_twice_when_started_hidden_is_not_started_again() {
        let jellyfin = "org.jellyfin.webos";
        let f = tv();
        f.running.borrow_mut().clear();
        f.shows.borrow_mut().push(jellyfin.into());
        plan(&f, 1, &[jellyfin, "netflix"]);
        let mut w = Warmup::default();
        run(&f, &mut w, 10);
        assert_eq!(starts(&f), vec!["org.jellyfin.webos full"]);
        // Left in front: it may be someone opening it just then.
        run(&f, &mut w, 10);
        assert_eq!(*f.front.borrow(), jellyfin);
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["suspects"], json!([jellyfin]));
        assert_eq!(saved["shows"], json!([]));
        // Closed, and back on Home: tried once more, and it comes to the front again.
        f.running.borrow_mut().retain(|e| e["id"] != jellyfin);
        *f.front.borrow_mut() = HOME.into();
        run(&f, &mut w, 10);
        assert_eq!(starts(&f).len(), 2);
        assert_eq!(*f.front.borrow(), jellyfin);
        run(&f, &mut w, 5);
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["suspects"], json!([]));
        assert_eq!(saved["shows"], json!([jellyfin]));
        // Not started again: the next app takes the place.
        f.running.borrow_mut().retain(|e| e["id"] != jellyfin);
        *f.front.borrow_mut() = HOME.into();
        run(&f, &mut w, 20);
        assert_eq!(
            starts(&f),
            vec![
                "org.jellyfin.webos full",
                "org.jellyfin.webos full",
                "netflix full"
            ]
        );
    }

    #[test]
    fn an_app_opened_as_it_started_hidden_stays_ready_once_it_stays_hidden() {
        let jellyfin = "org.jellyfin.webos";
        let f = tv();
        f.running.borrow_mut().clear();
        f.shows.borrow_mut().push(jellyfin.into());
        plan(&f, 1, &[jellyfin]);
        let mut w = Warmup::default();
        run(&f, &mut w, 15);
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["suspects"], json!([jellyfin]));
        // The next start stays behind Home: it was someone opening it, so it is forgotten.
        f.shows.borrow_mut().clear();
        f.running.borrow_mut().retain(|e| e["id"] != jellyfin);
        *f.front.borrow_mut() = HOME.into();
        run(&f, &mut w, 35);
        assert_eq!(starts(&f).len(), 2);
        assert_eq!(*f.front.borrow(), HOME);
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["suspects"], json!([]));
        assert_eq!(saved["shows"], json!([]));
        assert_eq!(running(&f), vec![jellyfin]);
    }

    #[test]
    fn safe_mode_gives_lg_its_list_back() {
        let f = tv();
        plan(&f, 3, &["netflix"]);
        let mut w = Warmup::default();
        run(&f, &mut w, 5);
        assert!(!policy_calls(&f, false).is_empty());
        safety::enter_safe_mode(&f, "test").unwrap();
        run(&f, &mut w, 5);
        assert!(!policy_calls(&f, true).is_empty());
        assert!(!w.active(&f, &[]));
    }

    #[test]
    fn the_supervisor_keeps_apps_ready() {
        let f = tv();
        plan(&f, 3, &["netflix"]);
        let mut s = Supervisor::new(&f, DIR.into());
        for _ in 0..30 {
            s.tick(&[]);
            f.advance(1_000);
        }
        assert_eq!(policy_calls(&f, false).len(), 4);
        // Forgetting Continue watching's history forgets the apps used too.
        system::write(&f, safety::REQUEST, b"forget-played\n", 0o644).unwrap();
        s.tick(&[]);
        let saved = system::json(&f, warmup::SAVED).unwrap();
        assert_eq!(saved["recent"], json!([]));
    }
}

// ---------------------------------------------------------------- watch time

mod watch_time {
    use super::*;
    use crate::watch;
    use std::os::unix::fs::PermissionsExt;

    fn preferences(f: &Fixture, on: bool) {
        f.put_json(
            "/media/developer/uk.scoty.splendid/preferences.json",
            json!({ "watch_time": on }),
        );
    }

    #[test]
    fn watch_time_counts_seconds_in_front_and_not_asleep() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut recorder = watch::Recorder::default();
        assert!(!recorder.on(&f));
        preferences(&f, true);
        f.advance(60_000);
        assert!(recorder.on(&f));
        for _ in 0..4 {
            f.reply(
                "getPowerState",
                Ok(json!({"returnValue": true, "state": "Active"})),
            );
        }
        recorder.update(&f, Some("com.netflix.app"));
        for _ in 0..6 {
            f.advance(5_000);
            recorder.update(&f, Some("com.netflix.app"));
        }
        // Asleep: a long gap counts for nothing.
        f.advance(600_000);
        recorder.update(&f, Some("com.netflix.app"));
        f.put_json(
            "/media/cryptofs/apps/usr/palm/applications/com.netflix.app/appinfo.json",
            json!({"id": "com.netflix.app", "title": "Netflix"}),
        );
        let live = watch::read(&f);
        assert!(live.on);
        assert_eq!(live.titles["com.netflix.app"], "Netflix");
        let total: u32 = live
            .hours
            .values()
            .filter_map(|h| h.get("com.netflix.app"))
            .sum();
        assert_eq!(total, 30);
        // Saved to flash after ten minutes, readable by root alone.
        assert!(system::exists(&f, watch::STORE));
        for path in [watch::STORE, watch::LIVE] {
            let mode = fs::metadata(f.p(path)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{path}");
        }

        // Off deletes the record.
        preferences(&f, false);
        f.advance(60_000);
        assert!(!recorder.on(&f));
        assert!(!system::exists(&f, watch::STORE));
        assert!(!system::exists(&f, watch::LIVE));
        assert!(watch::read(&f).hours.is_empty());
    }

    #[test]
    fn the_supervisor_records_watch_time_only_when_asked() {
        let f = Fixture::new();
        enabled(&f);
        let mut s = supervisor(&f);
        *f.front.borrow_mut() = "com.netflix.app".into();
        for _ in 0..3 {
            s.tick(&[]);
            f.advance(5_000);
        }
        assert!(!f.calls().iter().any(|c| c.contains("getPowerState")));
        assert!(!system::exists(&f, watch::LIVE));
    }
}

// ---------------------------------------------------------------- metrics

mod metrics {
    use super::*;
    use crate::metrics::Reader;

    const C4_2160P: &str =
        include_str!("../../protocol/tests/fixtures/hdmi20-c4/port3-2160p.status");

    fn replies(f: &Fixture) {
        f.reply(
            "getSystemProperties",
            Ok(
                json!({"returnValue": true, "modelName": "OLED48C4", "firmwareVersion": "33.21.65",
                      "boardType": "K24", "sdkVersion": "9.2.0"}),
            ),
        );
        f.reply(
            "getOledCellInfo",
            Ok(json!({"returnValue": true, "cellInfo": "LD48A"})),
        );
        f.reply(
            "getPowerOnReason",
            Ok(json!({"returnValue": true, "reason": "remoteKey"})),
        );
        f.reply(
            "getAllInputStatus",
            Ok(json!({"returnValue": true, "devices": [
            {"id": "HDMI_1", "label": "HDMI 1", "deviceName": "Apple TV"}]})),
        );
        f.reply(
            "getDeviceInfo",
            Ok(json!({"returnValue": true, "batteryLevel": "MID"})),
        );
        f.reply("getConfigs", Ok(json!({"returnValue": false})));
    }

    #[test]
    fn metrics_read_the_tv_and_ask_luna_only_when_needed() {
        let f = Fixture::new();
        *f.front.borrow_mut() = "com.webos.app.hdmi1".into();
        // HDMI 1 is on receiver 3 by default.
        f.put("/proc/lg/hdmi20/port3/status", C4_2160P.as_bytes());
        f.put(
            "/proc/lg/hdmi20/port2/status",
            b"is5Vconnected[0] PHY Lock[0]",
        );
        f.put(
            "/mnt/lg/cmn_data/mrcu/mrcu1.info",
            b"Name = MR24GN\nBattery = 52(M) 35(L)\n",
        );
        f.put_json(
            "/var/run/nyx/device_info.json",
            json!({"storage_size": "32GB", "serial_number": "SER1AL", "nduid": "secret-id"}),
        );
        f.put("/proc/sys/kernel/osrelease", b"5.4.268\n");
        fs::create_dir_all(f.p("/mnt/lg/appstore")).unwrap();
        f.put(
            "/proc/self/mounts",
            b"/dev/mmcblk0p30 /mnt/lg/appstore ext4 rw 0 0\n",
        );
        // As on the TV: /proc/mounts is only a link.
        std::os::unix::fs::symlink("self/mounts", f.p("/proc/mounts")).unwrap();
        f.put("/proc/77/comm", b"surface-manager\n");
        f.put("/proc/77/statm", b"50000 2560 0 0 0 0 0\n");
        replies(&f);
        f.reply(
            "getStatus",
            Ok(json!({"returnValue": true, "video": [{"connected": true,
            "videoInfo": {"hdrType": "HDR10", "isGameMode": false}}]})),
        );
        f.reply(
            "getStatus",
            Ok(json!({"returnValue": true,
            "wifi": {"state": "connected", "ssid": "Home", "ipAddress": "192.0.2.10"}})),
        );

        let mut reader = Reader::default();
        let m = reader.read(&f);
        assert_eq!(m.system.model.as_deref(), Some("OLED48C4"));
        assert_eq!(m.system.webos.as_deref(), Some("10.3.1"));
        assert_eq!(m.system.kernel.as_deref(), Some("5.4.268"));
        assert_eq!(m.system.serial.as_deref(), Some("SER1AL"));
        assert_eq!(m.system.oled_cell.as_deref(), Some("LD48A"));
        assert_eq!(m.system.power_on_reason.as_deref(), Some("remoteKey"));
        assert!(!serde_json::to_string(&m).unwrap().contains("secret-id"));
        assert_eq!(m.screen.app_id.as_deref(), Some("com.webos.app.hdmi1"));
        assert_eq!(m.screen.hdmi, Some(1));
        assert_eq!(m.screen.input_label.as_deref(), Some("Apple TV"));
        assert_eq!(m.screen.hdr.as_deref(), Some("HDR10"));
        let remote = m.remote.unwrap();
        assert_eq!(remote.model.as_deref(), Some("MR24GN"));
        assert_eq!(
            (remote.battery_percent, remote.battery_step.as_deref()),
            (Some(50), Some("mid"))
        );
        assert_eq!(m.hdmi.len(), 1);
        let hdmi = &m.hdmi[0];
        assert_eq!((hdmi.input, hdmi.receiver), (1, 3));
        assert_eq!(hdmi.label.as_deref(), Some("Apple TV"));
        assert_eq!(
            (hdmi.width, hdmi.height, hdmi.hz),
            (Some(3840), Some(2160), Some(60))
        );
        assert_eq!(m.storage.partitions.len(), 1);
        assert!(m.storage.partitions[0].total_mb > 0);
        assert_eq!(m.network.ssid.as_deref(), Some("Home"));
        assert_eq!(m.network.ipv4.as_deref(), Some("192.0.2.10"));
        assert_eq!(m.processes[0].name, "surface-manager");
        assert!(!m.watch_time);

        // A second read a few seconds later asks only what is on screen.
        f.advance(5_000);
        f.reply("getStatus", Ok(json!({"returnValue": true, "video": []})));
        let before = f.calls().len();
        let again = reader.read(&f);
        let asked: Vec<String> = f.calls()[before..].to_vec();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert_eq!(again.system.model.as_deref(), Some("OLED48C4"));
    }
}

// ---------------------------------------------------------------- remote buttons

mod remote_keys {
    use super::*;
    use crate::remote_keys::{JOURNAL, Keeper, STATUS};

    const PREFS: &str = "/media/developer/uk.scoty.splendid/preferences.json";

    fn choose(f: &Fixture, keys: Value) {
        f.put_json(PREFS, json!({ "remote_keys": keys }));
    }

    fn lg_list() -> Value {
        json!([
            {"netflix": {"app_id": "netflix", "launch_param": null, "isActive": true}},
            {"amazon": {"app_id": "amazon", "launch_param": {"src": "remote"}, "isActive": true}},
            {"hulu": {"app_id": "hulu", "launch_param": null, "isActive": false}},
        ])
    }

    /// A webOS 11 TV: native key filters, LG's Guide action, the ? button.
    fn webos11(f: &Fixture, list: Value) {
        f.reply(
            "getConfigs",
            Ok(json!({"returnValue": true, "configs": {
                "com.webos.surfacemanager.keyFiltersCpp": [{"lib": "libappLaunch.so"}],
                "com.webos.keyaction.tvGuide": {"action": "launch", "id": "com.webos.app.tvguide",
                                                 "fgAppIdsForByPass": ["com.webos.app.livetv"]},
            }})),
        );
        // Home Hub and the held ? are not on this TV: the answer says false, with what it has.
        f.reply(
            "getSystemSettings",
            Ok(json!({"returnValue": false, "settings": {
                "mapping_info": list,
                "customShortPress": {"id": "com.webos.app.accessibility", "type": "app", "params": {}},
            }})),
        );
    }

    fn payloads(f: &Fixture, method: &str) -> Vec<Value> {
        luna_calls(f, method)
            .iter()
            .map(|c| {
                let (_, payload) = c.split_once(&format!("/{method} ")).unwrap();
                serde_json::from_str(payload).unwrap()
            })
            .collect()
    }

    fn entry<'a>(list: &'a Value, name: &str) -> &'a Value {
        list.as_array()
            .unwrap()
            .iter()
            .find_map(|i| i.get(name))
            .unwrap()
    }

    #[test]
    fn nothing_chosen_costs_nothing() {
        let f = Fixture::new();
        let mut keeper = Keeper::default();
        keeper.woke(f.uptime_ms());
        choose(&f, json!({"netflix": "lg", "guide": "lg"}));
        for _ in 0..3 {
            keeper.step(&f, f.uptime_ms(), false);
            f.advance(5_000);
        }
        assert!(f.calls().is_empty(), "{:?}", f.calls());
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn buttons_open_the_chosen_apps_and_lg_gets_its_own_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(
            &f,
            json!({"netflix": "org.jellyfin.webos", "amazon": "nothing", "guide": "splendid",
                   "help": "splendid", "help_hold": "nothing", "movies": "lg"}),
        );
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), true);

        let sets = payloads(&f, "setSystemSettings");
        assert_eq!(sets.len(), 1, "one write for every LG setting");
        let list = &sets[0]["settings"]["mapping_info"];
        assert_eq!(
            entry(list, "netflix"),
            &json!({"app_id": "org.jellyfin.webos", "launch_param": null, "isActive": true})
        );
        // Nothing: LG's own entry, switched off.
        assert_eq!(
            entry(list, "amazon"),
            &json!({"app_id": "amazon", "launch_param": {"src": "remote"}, "isActive": false})
        );
        assert_eq!(entry(list, "hulu"), entry(&lg_list(), "hulu"));
        // Splendid is Home: the ? button opens Home's id.
        assert_eq!(
            sets[0]["settings"]["customShortPress"],
            json!({"id": HOME, "type": "app", "params": {}})
        );
        let configs = payloads(&f, "setConfigs");
        assert_eq!(
            configs[0]["configs"]["com.webos.keyaction.tvGuide"],
            json!({"action": "launch", "id": HOME, "fgAppIdsForByPass": ["com.webos.app.livetv"]})
        );
        // LG's values are kept, root's alone; the status lists what this TV has.
        let journal = system::json(&f, JOURNAL).unwrap();
        assert_eq!(
            journal["held"]["netflix"]["lg"],
            json!({"app_id": "netflix", "launch_param": null, "isActive": true})
        );
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(f.p(JOURNAL)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let status = crate::remote_keys::read_status(&f).unwrap();
        assert_eq!(status.mechanism, "native");
        assert_eq!(
            status.buttons,
            ["netflix", "amazon", "guide", "help"].map(String::from)
        );
        assert_eq!(
            status.held,
            ["netflix", "amazon", "guide", "help"].map(String::from)
        );

        // Nothing changes: no check until the next is due.
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms(), true);
        assert_eq!(payloads(&f, "getConfigs").len(), 1);

        // LG writes its own back at power-on; the checks after the wake put ours back.
        keeper.woke(f.uptime_ms());
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), true);
        let sets = payloads(&f, "setSystemSettings");
        // After a wake: a nudge with launch_param flipped, then the list as wanted.
        let nudge = &sets[sets.len() - 2]["settings"]["mapping_info"];
        assert_eq!(entry(nudge, "netflix")["launch_param"], json!(""));
        let list = &sets[sets.len() - 1]["settings"]["mapping_info"];
        assert_eq!(entry(list, "netflix")["app_id"], "org.jellyfin.webos");

        assert_eq!(payloads(&f, "setConfigs").len(), 2, "the Guide too");

        // Back to LG's: its values go back and nothing is left.
        choose(&f, json!({}));
        let held_list = list.clone();
        f.reply(
            "getConfigs",
            Ok(json!({"returnValue": true, "configs": {
                "com.webos.surfacemanager.keyFiltersCpp": [{"lib": "libappLaunch.so"}],
                "com.webos.keyaction.tvGuide": configs[0]["configs"]["com.webos.keyaction.tvGuide"],
            }})),
        );
        f.reply(
            "getSystemSettings",
            Ok(json!({"returnValue": true, "settings": {
                "mapping_info": held_list,
                "customShortPress": {"id": HOME, "type": "app", "params": {}},
            }})),
        );
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms(), true);
        let sets = payloads(&f, "setSystemSettings");
        let last = &sets[sets.len() - 1]["settings"];
        assert_eq!(last["mapping_info"], lg_list());
        assert_eq!(
            last["customShortPress"],
            json!({"id": "com.webos.app.accessibility", "type": "app", "params": {}})
        );
        let configs = payloads(&f, "setConfigs");
        assert_eq!(
            configs[configs.len() - 1]["configs"]["com.webos.keyaction.tvGuide"]["id"],
            "com.webos.app.tvguide"
        );
        assert!(!system::exists(&f, JOURNAL));
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn a_new_lg_value_is_the_one_given_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), false);
        // An LG update points the button somewhere new.
        let mut updated = lg_list();
        updated[0]["netflix"]["launch_param"] = json!({"v": 2});
        webos11(&f, updated.clone());
        f.advance(PERIODIC);
        keeper.step(&f, f.uptime_ms(), false);
        let journal = system::json(&f, JOURNAL).unwrap();
        assert_eq!(journal["held"]["netflix"]["lg"], updated[0]["netflix"]);
    }

    const PERIODIC: u64 = 30 * 60_000;

    /// Seen on the C4: "As LG has it" lost LG's Netflix entry when the TV turned the write away.
    #[test]
    fn a_refused_give_back_keeps_lgs_value_until_the_tv_takes_it() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        let held_list = sets[sets.len() - 1]["settings"]["mapping_info"].clone();
        assert_eq!(
            entry(&held_list, "netflix")["app_id"],
            "youtube.leanback.v4"
        );

        // Back to LG's, and the TV refuses the write.
        choose(&f, json!({"netflix": "lg"}));
        webos11(&f, held_list.clone());
        f.reply(
            "setSystemSettings",
            Ok(json!({"returnValue": false, "errorText": "refused"})),
        );
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms(), false);
        let journal = system::json(&f, JOURNAL).unwrap();
        assert_eq!(
            journal["held"]["netflix"]["lg"],
            entry(&lg_list(), "netflix").clone()
        );
        let status = crate::remote_keys::read_status(&f).unwrap();
        assert_eq!(status.held, ["netflix"].map(String::from));
        assert!(status.error.is_some_and(|e| e.contains("refused")));

        // The check a minute later gives it back, and then nothing is left.
        webos11(&f, held_list);
        f.advance(60_000);
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        assert_eq!(sets[sets.len() - 1]["settings"]["mapping_info"], lg_list());
        assert!(!system::exists(&f, JOURNAL));
        assert!(!system::exists(&f, STATUS));
    }

    /// What a webOS 11.2 C4 reads back when several keys are asked at once: each element gets
    /// its row's `_id`, and null fields are left out.
    fn as_read(list: &Value) -> Value {
        let rows = list
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let mut row = serde_json::Map::new();
                row.insert("_id".into(), json!(format!("e7c{}", 24 + i)));
                for (name, entry) in item.as_object().unwrap() {
                    if name == "_id" {
                        continue;
                    }
                    let kept = entry
                        .as_object()
                        .unwrap()
                        .iter()
                        .filter(|(_, v)| !v.is_null())
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    row.insert(name.clone(), Value::Object(kept));
                }
                Value::Object(row)
            });
        Value::Array(rows.collect())
    }

    #[test]
    fn a_list_read_back_without_its_null_fields_still_gives_lgs_value_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        webos11(&f, as_read(&lg_list()));
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        let held_list = sets[sets.len() - 1]["settings"]["mapping_info"].clone();
        assert_eq!(
            entry(&held_list, "netflix")["app_id"],
            "youtube.leanback.v4"
        );
        let lg_netflix = entry(&as_read(&lg_list()), "netflix").clone();

        // The half-hourly check reads Splendid's value back without its null launch_param: it is
        // still Splendid's, so nothing is written and LG's value stays in the journal.
        webos11(&f, as_read(&held_list));
        let writes = sets.len();
        f.advance(31 * 60_000);
        keeper.step(&f, f.uptime_ms(), false);
        assert_eq!(payloads(&f, "setSystemSettings").len(), writes);
        let journal = system::json(&f, JOURNAL).unwrap();
        assert_eq!(journal["held"]["netflix"]["lg"], lg_netflix);

        // Back to LG's: its value is written back, and only then is nothing left.
        choose(&f, json!({"netflix": "lg"}));
        webos11(&f, as_read(&held_list));
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        assert_eq!(sets.len(), writes + 1);
        assert_eq!(
            entry(&sets[writes]["settings"]["mapping_info"], "netflix"),
            &lg_netflix
        );
        assert!(!system::exists(&f, JOURNAL));
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn a_wake_nudge_reaches_entries_read_back_with_their_row_id() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        webos11(&f, as_read(&lg_list()));
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        let held_list = sets[sets.len() - 1]["settings"]["mapping_info"].clone();

        // After a wake the setting reads right, each row with its `_id` first: the nudge must
        // still differ from it, or LG's key library is not made to read it again.
        keeper.woke(f.uptime_ms());
        webos11(&f, as_read(&held_list));
        keeper.step(&f, f.uptime_ms(), false);
        let sets = payloads(&f, "setSystemSettings");
        let nudge = &sets[sets.len() - 2]["settings"]["mapping_info"];
        assert_eq!(entry(nudge, "netflix")["launch_param"], json!(""));
        assert_eq!(entry(nudge, "amazon")["launch_param"], Value::Null);
        assert_eq!(entry(nudge, "hulu").get("launch_param"), None, "not active");
        let list = &sets[sets.len() - 1]["settings"]["mapping_info"];
        assert_eq!(entry(list, "netflix")["app_id"], "youtube.leanback.v4");
    }

    #[test]
    fn older_key_filters_are_left_alone() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        f.put("/usr/lib/qt5/qml/KeyFilters/appLaunch.js", b"// LG's");
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        f.reply(
            "getConfigs",
            Ok(json!({"returnValue": true, "configs": {}})),
        );
        keeper.step(&f, f.uptime_ms(), false);
        assert!(luna_calls(&f, "setSystemSettings").is_empty());
        assert!(luna_calls(&f, "getSystemSettings").is_empty());
        assert_eq!(
            crate::remote_keys::read_status(&f).unwrap().mechanism,
            "filter"
        );
        assert!(
            crate::remote_keys::page_note(&f)
                .unwrap()
                .contains("webOS 11")
        );
    }

    #[test]
    fn removing_splendid_gives_every_button_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        choose(&f, json!({"netflix": "youtube.leanback.v4"}));
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), false);
        let ours = payloads(&f, "setSystemSettings")[0]["settings"]["mapping_info"].clone();
        webos11(&f, ours);
        keeper.give_back(&f);
        let sets = payloads(&f, "setSystemSettings");
        assert_eq!(sets[sets.len() - 1]["settings"]["mapping_info"], lg_list());
        assert!(!system::exists(&f, JOURNAL));
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn at_most_twelve_writes_a_minute() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        let mut keeper = Keeper::default();
        // A choice that changes at every step (the server page, say): each is a write.
        for i in 0..20 {
            choose(
                &f,
                json!({"netflix": if i % 2 == 0 { "youtube.leanback.v4" } else { "org.jellyfin.webos" }}),
            );
            webos11(&f, lg_list());
            keeper.step(&f, f.uptime_ms(), false);
            f.advance(1_000);
        }
        assert_eq!(luna_calls(&f, "setSystemSettings").len(), 12);
        // A minute after the first, writes go on.
        f.advance(60_000);
        choose(&f, json!({"netflix": "com.example.app"}));
        webos11(&f, lg_list());
        keeper.step(&f, f.uptime_ms(), false);
        assert_eq!(luna_calls(&f, "setSystemSettings").len(), 13);
    }

    #[test]
    fn choices_are_checked_before_use() {
        let f = Fixture::new();
        choose(
            &f,
            json!({"netflix": "rm -rf /", "help": "nothing", "guide": "com.example.app",
                   "unknown": "x", "amazon": "lg"}),
        );
        let wanted = crate::remote_keys::wanted(&f);
        assert_eq!(
            wanted.into_iter().collect::<Vec<_>>(),
            [("guide".to_owned(), "com.example.app".to_owned())]
        );
    }
}

// ---------------------------------------------------------------- privacy

mod privacy {
    use super::*;
    use crate::privacy::{Keeper, STATUS};

    const PREFS: &str = "/media/developer/uk.scoty.splendid/preferences.json";

    fn keep_off(f: &Fixture, kinds: Value) {
        f.put_json(PREFS, json!({ "privacy": kinds }));
    }

    fn payloads(f: &Fixture, method: &str) -> Vec<Value> {
        luna_calls(f, method)
            .iter()
            .map(|c| {
                let (_, payload) = c.split_once(&format!("/{method} ")).unwrap();
                serde_json::from_str(payload).unwrap()
            })
            .collect()
    }

    fn settings(value: Value) -> crate::Result<Value> {
        Ok(json!({"returnValue": true, "settings": value}))
    }

    fn mapping(f: &Fixture) {
        f.put_json(
            "/var/palm/license/eulaInfoNetwork.json",
            json!({"eulaMappingList": {"eulaInfo": [
                {"settingKey": "generalTermsAllowed", "mandatory": ["terms"]},
                {"settingKey": "acrAllowed", "mandatory": ["acr"]},
                {"settingKey": "customAdAllowed", "mandatory": ["ads", "terms"]},
                {"settingKey": "voiceAllowed", "mandatory": ["voice"]},
            ]}}),
        );
    }

    fn documents() -> Value {
        json!({"eulaList": [
            {"id": "terms", "accepted": true},
            {"id": "acr", "accepted": true},
            {"id": "ads", "accepted": true},
            {"id": "voice", "accepted": true},
        ]})
    }

    #[test]
    fn nothing_kept_off_costs_nothing() {
        let f = Fixture::new();
        let mut keeper = Keeper::default();
        keeper.woke(f.uptime_ms());
        keep_off(&f, json!({"viewing": "lg", "logs": "lg"}));
        for _ in 0..20 {
            keeper.step(&f, f.uptime_ms());
            f.advance(5_000);
        }
        assert!(f.calls().is_empty(), "{:?}", f.calls());
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn each_kind_kept_off_goes_off_and_nothing_else_does() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        mapping(&f);
        keep_off(
            &f,
            json!({"viewing": "off", "ads": "off", "logs": "off", "reports": "lg"}),
        );
        // general (lmt), option (Live Plus, logs), the flags, the documents, the flags again.
        f.reply("getSystemSettings", settings(json!({"lmt": "off"})));
        f.reply(
            "getSystemSettings",
            settings(json!({"livePlus": "on", "dbgLogUpload": true, "faultLogUpload": false})),
        );
        f.reply(
            "getSystemSettings",
            settings(
                json!({"eulaStatus": {"generalTermsAllowed": true, "acrAllowed": true,
                "customAdAllowed": true, "voiceAllowed": true, "remoteDiagAllowed": true}}),
            ),
        );
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaInfoNetwork": documents()})),
        );
        f.reply(
            "getSystemSettings",
            settings(
                json!({"eulaStatus": {"generalTermsAllowed": true, "acrAllowed": false,
                "customAdAllowed": false, "voiceAllowed": true, "remoteDiagAllowed": true}}),
            ),
        );
        let mut keeper = Keeper::default();
        keeper.step(&f, f.uptime_ms());

        let sets = payloads(&f, "setSystemSettings");
        assert_eq!(sets.len(), 3, "{sets:?}");
        assert_eq!(
            sets[0],
            json!({"category": "general", "settings": {"lmt": "on"}})
        );
        // faultLogUpload already off: only what is on is written.
        assert_eq!(
            sets[1],
            json!({"category": "option", "settings": {"livePlus": "off", "dbgLogUpload": false}})
        );
        let consent = &sets[2]["settings"];
        assert!(sets[2].get("category").is_none());
        assert_eq!(consent["eulaStatus"]["acrAllowed"], false);
        assert_eq!(consent["eulaStatus"]["customAdAllowed"], false);
        // Voice and the usage reports (left to LG) stay on; the terms stay accepted.
        assert_eq!(consent["eulaStatus"]["voiceAllowed"], true);
        assert_eq!(consent["eulaStatus"]["remoteDiagAllowed"], true);
        let accepted: Vec<&str> = consent["eulaInfoNetwork"]["eulaList"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["accepted"] == true)
            .map(|d| d["id"].as_str().unwrap())
            .collect();
        assert_eq!(accepted, ["terms", "voice"]);
        let status = crate::privacy::read_status(&f).unwrap();
        assert_eq!(status.held, ["viewing", "ads", "logs"]);
        // The ad consent shares the terms' document: said so.
        assert!(status.notes["ads"].contains("LG may turn it back on"));
        assert!(!status.notes.contains_key("viewing"));
        assert!(
            String::from_utf8(f.read(safety::LOG))
                .unwrap()
                .contains("privacy: consents off acrAllowed, customAdAllowed")
        );

        // Not due again for a while: nothing is read.
        let before = f.calls().len();
        for _ in 0..10 {
            f.advance(5_000);
            keeper.step(&f, f.uptime_ms());
        }
        assert_eq!(f.calls().len(), before);
        // A minute after a wake it is read again; all off, nothing is written.
        keeper.woke(f.uptime_ms());
        f.advance(60_000);
        f.reply("getSystemSettings", settings(json!({"lmt": "on"})));
        f.reply(
            "getSystemSettings",
            settings(json!({"livePlus": "off", "dbgLogUpload": false, "faultLogUpload": false})),
        );
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaStatus": {"acrAllowed": false, "customAdAllowed": false}})),
        );
        keeper.step(&f, f.uptime_ms());
        assert!(f.calls().len() > before);
        assert_eq!(payloads(&f, "setSystemSettings").len(), 3);

        // Back to LG's setting: no longer held, and nothing switched on.
        keep_off(&f, json!({}));
        keeper.step(&f, f.uptime_ms());
        assert!(!system::exists(&f, STATUS));
        assert_eq!(payloads(&f, "setSystemSettings").len(), 3);
    }

    #[test]
    fn without_lgs_map_no_consent_is_written() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        keep_off(&f, json!({"reports": "off"}));
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaStatus": {"additionalDataAllowed": true}})),
        );
        Keeper::default().step(&f, f.uptime_ms());
        assert!(payloads(&f, "setSystemSettings").is_empty());
        assert!(
            crate::privacy::page_note(&f)
                .unwrap()
                .starts_with("Usage reports: This TV doesn't map")
        );
    }

    #[test]
    fn a_refused_or_unkept_change_is_reported() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        let _ = system::mkdir(&f, crate::STATE);
        mapping(&f);
        keep_off(&f, json!({"viewing": "off"}));
        f.reply("getSystemSettings", settings(json!({})));
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaStatus": {"acrAllowed": true}})),
        );
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaInfoNetwork": documents()})),
        );
        // Accepted, but still on when read back.
        f.reply(
            "getSystemSettings",
            settings(json!({"eulaStatus": {"acrAllowed": true}})),
        );
        Keeper::default().step(&f, f.uptime_ms());
        let status = crate::privacy::read_status(&f).unwrap();
        assert!(status.notes["viewing"].contains("kept it on"));
    }
}

// ---------------------------------------------------------------- ad blocker

mod adblock {
    use super::*;
    use crate::adblock::{HOSTS, Keeper, STATUS, TABLE, names, table};
    use std::os::unix::fs::PermissionsExt;

    const PREFS: &str = "/media/developer/uk.scoty.splendid/preferences.json";
    const LG_HOSTS: &str = "127.0.0.1\tlocalhost.localdomain\tlocalhost\n::1\tlocalhost ip6-localhost\n192.0.2.5\tbox.example\n";
    const JAIL: &str = "/var/palm/jail/netflix/etc/hosts";

    fn blocker(f: &Fixture, on: bool) {
        f.put_json(PREFS, json!({"privacy": {"blocker": on}}));
    }

    #[test]
    fn names_cover_regions_and_never_the_clock() {
        let all = names(Some("se"), false);
        for name in [
            "ad.lgappstv.com",
            "eulacheck.alphonso.tv",
            "gb.info.lgsmartad.com",
            "eu7.info.lgsmartad.com",
            "se.ads.lgtvcommon.com",
            "aic.api.adts.lgtvcommon.com",
        ] {
            assert!(all.iter().any(|n| n == name), "{name}");
        }
        assert!(
            all.iter()
                .all(|n| !n.ends_with("nextlgsdp.com") && !n.ends_with("tv.wiselg.com"))
        );
        assert!(!all.iter().any(|n| n == "su.lge.com"));
        assert!(names(None, true).iter().any(|n| n == "su.lge.com"));
        let unique: std::collections::BTreeSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
    }

    #[test]
    fn the_table_keeps_the_tvs_lines_and_is_rebuilt_cleanly() {
        let list = vec!["ad.example".to_owned()];
        let once = table(LG_HOSTS, &list);
        assert!(once.starts_with(LG_HOSTS));
        assert!(once.contains("0.0.0.0\tad.example\n::\tad.example\n"));
        // Built again from itself: the same, not a second block.
        assert_eq!(table(&once, &list), once);
        assert_eq!(once.matches("# splendid-adblock begin").count(), 1);
        // No localhost at all: one is added.
        assert!(table("192.0.2.5 box\n", &list).starts_with("127.0.0.1\tlocalhost\n"));
    }

    #[test]
    fn safe_mode_takes_the_table_off() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        f.put(HOSTS, LG_HOSTS.as_bytes());
        blocker(&f, true);
        let mut keeper = Keeper::default();
        keeper.step(&f, f.uptime_ms());
        assert!(crate::adblock::mounted(&f));
        crate::safety::enter_safe_mode(&f, "test").unwrap();
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms());
        assert!(!crate::adblock::mounted(&f));
        assert_eq!(fs::read_to_string(f.p(HOSTS)).unwrap(), LG_HOSTS);
        assert!(!system::exists(&f, TABLE));
    }

    #[test]
    fn a_refused_mount_is_reported_left_alone_and_tried_again_later() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        f.put(HOSTS, LG_HOSTS.as_bytes());
        f.put(JAIL, b"127.0.0.1 localhost\n");
        f.refuses_bind.set(true);
        blocker(&f, true);
        let mut keeper = Keeper::default();
        keeper.step(&f, f.uptime_ms());
        let status = crate::adblock::read_status(&f).unwrap();
        assert!(!status.on);
        assert!(status.error.unwrap().contains("permission denied"));
        assert_eq!(fs::read_to_string(f.p(HOSTS)).unwrap(), LG_HOSTS);
        // The app's copy isn't given the TV's file instead of the table.
        assert_eq!(
            fs::read_to_string(f.p(JAIL)).unwrap(),
            "127.0.0.1 localhost\n"
        );
        assert!(
            crate::adblock::page_note(&f)
                .unwrap()
                .contains("couldn't block")
        );
        // Not tried every few seconds; tried again after a rest.
        let tries = |f: &Fixture| f.calls().iter().filter(|c| c.contains("--bind")).count();
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms());
        assert_eq!(tries(&f), 1);
        f.refuses_bind.set(false);
        f.advance(10 * 60_000);
        keeper.step(&f, f.uptime_ms());
        assert_eq!(tries(&f), 2);
        assert!(crate::adblock::mounted(&f));
        assert!(crate::adblock::read_status(&f).unwrap().on);
    }

    #[test]
    fn on_mounts_a_private_table_and_off_gives_everything_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        f.put(HOSTS, LG_HOSTS.as_bytes());
        f.put(JAIL, LG_HOSTS.as_bytes());
        fs::set_permissions(f.p(JAIL), fs::Permissions::from_mode(0o640)).unwrap();
        // The mount under /etc/hosts is shared: it is made a slave before the bind.
        f.put(
            "/proc/self/mountinfo",
            b"20 1 0:1 / / rw shared:1 - ext4 /dev/root rw\n30 20 0:5 /hosts /etc/hosts rw shared:7 - tmpfs tmpfs rw\n",
        );
        blocker(&f, true);
        let mut keeper = Keeper::default();
        keeper.step(&f, f.uptime_ms());
        let mounts: Vec<String> = f
            .calls()
            .into_iter()
            .filter(|c| c.starts_with("/bin/mount"))
            .collect();
        assert_eq!(
            mounts,
            [
                format!("/bin/mount --make-slave {HOSTS}"),
                format!("/bin/mount --bind {TABLE} {HOSTS}"),
                format!("/bin/mount --make-slave {HOSTS}"),
            ]
        );
        let seen = fs::read_to_string(f.p(HOSTS)).unwrap();
        assert!(seen.starts_with(LG_HOSTS), "the TV's own lines stay first");
        assert!(seen.contains("0.0.0.0\tad.lgappstv.com\n::\tad.lgappstv.com\n"));
        assert!(crate::adblock::mounted(&f));
        assert!(crate::adblock::read_status(&f).unwrap().on);
        // A running app's copy follows, keeping its mode.
        assert_eq!(fs::read_to_string(f.p(JAIL)).unwrap(), seen);
        assert_eq!(
            fs::metadata(f.p(JAIL)).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert!(
            crate::adblock::page_note(&f)
                .unwrap()
                .starts_with("Ad blocker: blocking")
        );

        // Nothing changes: no new mount.
        let before = f.calls().len();
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms());
        assert!(
            f.calls()[before..]
                .iter()
                .all(|c| !c.contains("/bin/mount"))
        );

        // The Homebrew Channel starts blocking updates: rewritten in place, its names kept.
        let inode = system::file_id(&f, TABLE);
        f.put("/var/luna/preferences/webosbrew_block_updates", b"");
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms());
        assert_eq!(
            system::file_id(&f, TABLE),
            inode,
            "the mount holds this inode"
        );
        assert!(
            fs::read_to_string(f.p(HOSTS))
                .unwrap()
                .contains("0.0.0.0\tsu.lge.com\n")
        );
        assert!(f.calls()[before..].iter().all(|c| !c.contains("--bind")));

        // Off: unmounted, the table gone, the app's copy LG's again.
        blocker(&f, false);
        f.advance(5_000);
        keeper.step(&f, f.uptime_ms());
        assert!(
            f.calls()
                .iter()
                .any(|c| c == &format!("/bin/umount {HOSTS}"))
        );
        assert_eq!(fs::read_to_string(f.p(HOSTS)).unwrap(), LG_HOSTS);
        assert!(!system::exists(&f, TABLE));
        assert!(!system::exists(&f, STATUS));
        assert_eq!(fs::read_to_string(f.p(JAIL)).unwrap(), LG_HOSTS);
        // And nothing more after that.
        let before = f.calls().len();
        f.advance(60_000);
        keeper.step(&f, f.uptime_ms());
        assert!(f.calls()[before..].iter().all(|c| !c.contains("mount")));
    }

    #[test]
    fn removal_takes_the_table_off() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        f.put(HOSTS, LG_HOSTS.as_bytes());
        blocker(&f, true);
        let mut keeper = Keeper::default();
        keeper.step(&f, f.uptime_ms());
        assert!(crate::adblock::mounted(&f));
        keeper.give_back(&f);
        assert!(!crate::adblock::mounted(&f));
        assert_eq!(fs::read_to_string(f.p(HOSTS)).unwrap(), LG_HOSTS);
        assert!(!system::exists(&f, TABLE));
    }

    #[test]
    fn off_and_never_on_costs_nothing() {
        let f = Fixture::new();
        f.put(HOSTS, LG_HOSTS.as_bytes());
        blocker(&f, false);
        let mut keeper = Keeper::default();
        for _ in 0..5 {
            keeper.step(&f, f.uptime_ms());
            f.advance(5_000);
        }
        assert!(f.calls().is_empty(), "{:?}", f.calls());
    }
}

mod game {
    use super::*;
    use crate::game::{JOURNAL, Keeper, MOONLIGHT, STATUS, game_mode};

    const PREFS: &str = "/media/developer/uk.scoty.splendid/preferences.json";

    fn moonlight(f: &Fixture, on: bool) {
        f.put_json(PREFS, json!({"game": {"moonlight": on}}));
    }
    fn mode_now(f: &Fixture, mode: &str) {
        f.reply(
            "getSystemSettings",
            Ok(json!({"returnValue": true, "settings": {"pictureMode": mode}})),
        );
    }
    fn offers(f: &Fixture, modes: &[&str]) {
        let list: Vec<Value> = modes.iter().map(|m| json!({"value": m})).collect();
        f.reply(
            "getSystemSettingDesc",
            Ok(json!({"returnValue": true, "results": [
                {"key": "pictureMode", "values": {"arrayExt": list}}
            ]})),
        );
    }
    fn writes(f: &Fixture) -> Vec<String> {
        f.calls()
            .into_iter()
            .filter(|c| c.contains("setSystemSettings"))
            .collect()
    }

    #[test]
    fn moonlight_plays_in_game_optimizer_and_the_mode_comes_back() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        moonlight(&f, true);
        let mut keeper = Keeper::default();
        assert!(keeper.needs_front(&f));
        keeper.step(&f, Some(crate::APP));
        assert!(
            f.calls().is_empty(),
            "nothing asked while another app plays"
        );

        mode_now(&f, "cinema");
        offers(&f, &["cinema", "game", "expert1"]);
        mode_now(&f, "game");
        keeper.step(&f, Some(MOONLIGHT));
        assert_eq!(writes(&f).len(), 1);
        assert!(writes(&f)[0].contains(r#""pictureMode":"game""#));
        let journal = system::json(&f, JOURNAL).unwrap();
        assert_eq!(journal, json!({"was": "cinema", "set": "game"}));
        let status = crate::game::read_status(&f).unwrap();
        assert!(status.on);
        assert_eq!(status.was.as_deref(), Some("cinema"));
        assert!(crate::game::page_note(&f).is_some());

        // Still playing, then an HDMI input: nothing written (that input has its own mode).
        let before = f.calls().len();
        keeper.step(&f, Some(MOONLIGHT));
        keeper.step(&f, Some("com.webos.app.hdmi2"));
        assert_eq!(f.calls().len(), before);
        assert!(system::exists(&f, JOURNAL));

        // An app again: the old mode back, the journal and status gone.
        mode_now(&f, "game");
        keeper.step(&f, Some(crate::APP));
        assert_eq!(writes(&f).len(), 2);
        assert!(writes(&f)[1].contains(r#""pictureMode":"cinema""#));
        assert!(!system::exists(&f, JOURNAL));
        assert!(!system::exists(&f, STATUS));
    }

    #[test]
    fn a_mode_chosen_meanwhile_stays_and_off_gives_back_at_once() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        moonlight(&f, true);
        let mut keeper = Keeper::default();
        mode_now(&f, "standard");
        offers(&f, &["standard", "game"]);
        mode_now(&f, "game");
        keeper.step(&f, Some(MOONLIGHT));
        // The person picks Vivid in LG's menu while streaming: kept.
        mode_now(&f, "vivid");
        keeper.step(&f, Some(crate::APP));
        assert_eq!(writes(&f).len(), 1);
        assert!(!system::exists(&f, JOURNAL));

        // Switched off while Moonlight plays: the mode comes back straight away.
        mode_now(&f, "standard");
        offers(&f, &["standard", "game"]);
        mode_now(&f, "game");
        keeper.step(&f, Some(MOONLIGHT));
        moonlight(&f, false);
        mode_now(&f, "game");
        keeper.step(&f, Some(MOONLIGHT));
        assert!(
            writes(&f)
                .last()
                .unwrap()
                .contains(r#""pictureMode":"standard""#)
        );
        assert!(!system::exists(&f, JOURNAL));
        // And not again while it stays in front.
        let before = writes(&f).len();
        keeper.step(&f, Some(MOONLIGHT));
        assert_eq!(writes(&f).len(), before);
    }

    #[test]
    fn a_tv_without_game_optimizer_for_apps_is_left_alone() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::RUN);
        moonlight(&f, true);
        let mut keeper = Keeper::default();
        mode_now(&f, "standard");
        offers(&f, &["standard", "vivid", "cinema"]);
        keeper.step(&f, Some(MOONLIGHT));
        assert!(writes(&f).is_empty());
        assert!(!system::exists(&f, JOURNAL));
        let status = crate::game::read_status(&f).unwrap();
        assert!(status.error.unwrap().contains("no Game Optimizer"));
        // Not asked again while Moonlight stays in front.
        let before = f.calls().len();
        keeper.step(&f, Some(MOONLIGHT));
        assert_eq!(f.calls().len(), before);
        // Already in a game mode: nothing to do or put back.
        keeper.step(&f, Some(crate::APP));
        assert!(!system::exists(&f, STATUS));
        mode_now(&f, "hdrGame");
        keeper.step(&f, Some(MOONLIGHT));
        assert!(writes(&f).is_empty());
        assert!(!system::exists(&f, JOURNAL));
        assert!(crate::game::read_status(&f).unwrap().on);
    }

    #[test]
    fn the_game_mode_matches_the_picture_and_off_costs_nothing() {
        assert_eq!(game_mode("standard"), "game");
        assert_eq!(game_mode("hdrStandard"), "hdrGame");
        assert_eq!(game_mode("dolbyHdrCinema"), "dolbyHdrGame");
        let f = Fixture::new();
        moonlight(&f, false);
        let mut keeper = Keeper::default();
        assert!(!keeper.needs_front(&f));
        keeper.step(&f, Some(MOONLIGHT));
        assert!(f.calls().is_empty());
    }

    #[test]
    fn removal_never_changes_an_inputs_own_mode() {
        let f = Fixture::new();
        let _ = system::mkdir(&f, crate::STATE);
        f.put_json(JOURNAL, json!({"was": "cinema", "set": "game"}));
        let mut keeper = Keeper::default();
        keeper.give_back(&f, Some("com.webos.app.hdmi1"));
        assert!(writes(&f).is_empty());
        assert!(!system::exists(&f, JOURNAL));
        f.put_json(JOURNAL, json!({"was": "cinema", "set": "game"}));
        mode_now(&f, "game");
        keeper.give_back(&f, Some(crate::APP));
        assert!(writes(&f)[0].contains(r#""pictureMode":"cinema""#));
    }
}

// ---------------------------------------------------------------- screen time

mod screen_time {
    use super::*;
    use crate::screen_time::{self as st, Keeper, Limits, STATE, STATUS};
    use crate::watch;

    const PREFS: &str = "/media/developer/uk.scoty.splendid/preferences.json";
    /// 2026-12-07 00:00 UTC.
    const MIDNIGHT: u64 = 1_796_601_600;

    fn limits(f: &Fixture, limits: Value) {
        f.put_json(PREFS, json!({"watch_time": true, "screen_time": limits}));
    }

    /// The TV's clock at this local time of 7 December (UTC+2), and watch time so far today.
    fn tv_at(f: &Fixture, hour: u64, minute: u64, watched: &[(&str, u32)]) {
        let _ = system::mkdir(f, crate::RUN);
        let _ = system::mkdir(f, crate::STATE);
        f.utc_offset.set(120);
        let now = MIDNIGHT + hour * 3600 + minute * 60 - 7200;
        f.wall.set(Some(now - f.uptime_ms() / 1000));
        let hour = (now / 3600).to_string();
        let apps: serde_json::Map<String, Value> = watched
            .iter()
            .map(|(k, s)| ((*k).into(), json!(s)))
            .collect();
        f.put_json(watch::LIVE, json!({"on": true, "hours": {hour: apps}}));
    }

    /// The supervisor's 5 s steps for `ms`, the front app counted first.
    fn run(f: &Fixture, keeper: &mut Keeper, recorder: &mut watch::Recorder, ms: u64) {
        let mut left = ms;
        loop {
            let front = f.front.borrow().clone();
            if recorder.on(f) {
                recorder.update(f, Some(&front));
            }
            keeper.step(f, f.uptime_ms(), st::wanted(f), Some(&front), recorder);
            if left < 5_000 {
                break;
            }
            f.advance(5_000);
            left -= 5_000;
        }
    }

    fn toasts(f: &Fixture) -> Vec<String> {
        f.calls()
            .into_iter()
            .filter(|c| c.contains("createToast"))
            .map(|c| {
                let json = &c[c.find('{').unwrap()..];
                serde_json::from_str::<Value>(json).unwrap()["message"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    fn count(f: &Fixture, method: &str) -> usize {
        f.calls()
            .iter()
            .filter(|c| c.contains(&format!("/{method} ")))
            .count()
    }

    #[test]
    fn bedtime_runs_past_midnight_and_limits_warn_first() {
        let mut l = Limits {
            bedtime: "22:30".into(),
            wake: "07:00".into(),
            ..Limits::default()
        };
        let at = |h: i64, m: i64| h * 3600 + m * 60;
        assert_eq!(st::bedtime(&l, at(23, 0)), Some((true, 23 * 3600 + 1800)));
        assert!(st::bedtime(&l, at(6, 59)).unwrap().0);
        assert_eq!(st::bedtime(&l, at(7, 0)), Some((false, at(15, 30))));
        l.bedtime.clear();
        assert_eq!(st::bedtime(&l, at(23, 0)), None);

        l.daily = 60;
        l.app_1 = "com.netflix.app".into();
        l.app_1_minutes = 30;
        let today: BTreeMap<String, u64> = [
            ("com.netflix.app".into(), 1500),
            ("com.webos.app.hdmi1".into(), 1800),
            ("screen-off".into(), 9000),
        ]
        .into();
        let a = st::assess(&l, at(20, 0), &today, Some("com.netflix.app"), true);
        assert_eq!(a.tv, None);
        assert_eq!(a.left, Some(300));
        assert_eq!(
            a.warnings,
            vec![
                (
                    "soon:daily".into(),
                    "5 minutes of screen time left today.".into()
                ),
                (
                    "soon:app:com.netflix.app".into(),
                    "5 minutes left for this app today.".into()
                ),
            ]
        );
        let more: BTreeMap<String, u64> = [("com.netflix.app".into(), 3600)].into();
        let a = st::assess(&l, at(20, 0), &more, Some("com.netflix.app"), true);
        assert_eq!(a.tv.unwrap().id, "daily");
        assert_eq!(a.app.unwrap().action, "home");
        // Bedtime sooner than the day's limit is what the notice is about.
        l.bedtime = "20:03".into();
        let a = st::assess(&l, at(20, 0), &BTreeMap::new(), None, true);
        assert_eq!(a.warnings[0].1, "Bedtime in 3 minutes.");
        assert_eq!(st::duration(3900), "1 h 05 min");
        assert_eq!(
            st::utc_offset(&json!({"utc": 1_796_601_600 - 7200,
                "localtime": {"year": 2026, "month": 12, "day": 7, "hour": 0, "minute": 0, "second": 7}})),
            Some(120)
        );
    }

    #[test]
    fn the_days_limit_warns_then_turns_the_screen_off_and_keeps_it_off() {
        let f = Fixture::new();
        *f.front.borrow_mut() = "com.netflix.app".into();
        tv_at(&f, 20, 0, &[("com.netflix.app", 30 * 60 - 290)]);
        limits(&f, json!({"on": true, "daily": 30, "action": "screen_off"}));
        let (mut keeper, mut recorder) = (Keeper::default(), watch::Recorder::default());
        run(&f, &mut keeper, &mut recorder, 10_000);
        assert_eq!(toasts(&f), ["5 minutes of screen time left today."]);
        let status = st::read_status(&f).unwrap();
        assert!(status.left.unwrap() <= 290);
        // The limit (290 s on): a notice, then the screen off a minute later.
        let mut waited = 0;
        while count(&f, "turnOffScreen") == 0 && waited < 400_000 {
            run(&f, &mut keeper, &mut recorder, 0);
            f.advance(5_000);
            waited += 5_000;
        }
        assert_eq!(
            toasts(&f)[1],
            "Today's screen time is used up. The screen goes off in a minute."
        );
        assert!((340_000..=360_000).contains(&waited), "{waited}");
        assert_eq!(count(&f, "powerOff"), 0);
        // LG's screen saver brought it straight back: off again.
        *f.power.borrow_mut() = "Screen Saver".into();
        run(&f, &mut keeper, &mut recorder, 0);
        assert_eq!(count(&f, "turnOffScreen"), 2);
        // Turned on again later: told again, and off again a minute after.
        *f.power.borrow_mut() = "Active".into();
        run(&f, &mut keeper, &mut recorder, 100_000);
        assert_eq!(toasts(&f).len(), 3);
        assert_eq!(count(&f, "turnOffScreen"), 3);
        let note = st::page_note(&f).unwrap();
        assert!(note.starts_with("Today: 3"), "{note}");
        assert!(note.ends_with(" min · 0 min left · Today's screen time is used up."));
    }

    #[test]
    fn bedtime_switches_the_tv_off_and_again_after_it_is_switched_on() {
        let f = Fixture::new();
        tv_at(&f, 22, 10, &[]);
        limits(
            &f,
            json!({"on": true, "bedtime": "22:00", "wake": "07:00", "action": "off"}),
        );
        let (mut keeper, mut recorder) = (Keeper::default(), watch::Recorder::default());
        run(&f, &mut keeper, &mut recorder, 70_000);
        assert_eq!(
            toasts(&f),
            ["It's bedtime. The TV switches off in a minute."]
        );
        assert_eq!(count(&f, "powerOff"), 1);
        assert_eq!(
            system::json(&f, STATE).unwrap()["switched_off"],
            json!(["bedtime"])
        );
        // Asleep: nothing.
        run(&f, &mut keeper, &mut recorder, 60_000);
        assert_eq!(count(&f, "powerOff"), 1);

        // Switched on again, still bedtime: told, the screen off 10 s later, the TV off in 5 min.
        *f.power.borrow_mut() = "Active".into();
        keeper.woke();
        run(&f, &mut keeper, &mut recorder, 20_000);
        assert!(toasts(&f)[1].starts_with("It's bedtime. The screen goes off now"));
        assert_eq!(count(&f, "turnOffScreen"), 1);
        run(&f, &mut keeper, &mut recorder, 300_000);
        assert_eq!(count(&f, "powerOff"), 2);

        // A changed limit ends it, and forgets the switch-off.
        *f.power.borrow_mut() = "Active".into();
        limits(&f, json!({"on": true, "bedtime": "", "action": "off"}));
        run(&f, &mut keeper, &mut recorder, 30_000);
        assert!(!system::exists(&f, STATE));
        assert_eq!(count(&f, "powerOff"), 2);
    }

    #[test]
    fn an_apps_limit_goes_home_and_off_or_safe_mode_clears_everything() {
        let f = Fixture::new();
        *f.front.borrow_mut() = "com.netflix.app".into();
        tv_at(&f, 18, 0, &[("com.netflix.app", 15 * 60)]);
        limits(
            &f,
            json!({"on": true, "app_1": "com.netflix.app", "app_1_minutes": 15}),
        );
        let (mut keeper, mut recorder) = (Keeper::default(), watch::Recorder::default());
        run(&f, &mut keeper, &mut recorder, 70_000);
        assert_eq!(
            toasts(&f),
            ["Today's time for this app is used up. Going to Home in a minute."]
        );
        assert_eq!(f.front.borrow().as_str(), HOME);
        // Home itself has no limit: nothing more.
        run(&f, &mut keeper, &mut recorder, 60_000);
        assert_eq!(toasts(&f).len(), 1);
        assert!(system::exists(&f, STATUS));

        // Safe mode: the limits stop and their files go.
        let _ = safety::enter_safe_mode(&f, "test");
        run(&f, &mut keeper, &mut recorder, 5_000);
        assert!(!system::exists(&f, STATUS));
        assert!(!keeper.active(&f));
    }

    #[test]
    fn limits_wait_for_watch_time_and_cost_nothing_when_off() {
        let f = Fixture::new();
        tv_at(&f, 12, 0, &[]);
        f.put_json(PREFS, json!({"screen_time": {"on": true, "daily": 30}}));
        let (mut keeper, mut recorder) = (Keeper::default(), watch::Recorder::default());
        run(&f, &mut keeper, &mut recorder, 10_000);
        assert_eq!(
            st::page_note(&f).unwrap(),
            "Paused: Record watch time is off"
        );
        assert!(f.calls().iter().all(|c| !c.contains("getPowerState")));

        // Off: the supervisor never asks the TV for any of it.
        f.put_json(PREFS, json!({"screen_time": {"on": false}}));
        let mut s = supervisor(&f);
        for _ in 0..3 {
            s.tick(&[]);
            f.advance(5_000);
        }
        assert!(!system::exists(&f, STATUS));
        assert!(f.calls().iter().all(|c| !c.contains("getSystemTime")));
    }
}

/// One call to the fake server: method, URL, bearer and body.
type ServerCall = (String, String, Option<String>, Value);

/// The server's API as a script: answers in the order they are asked for.
#[derive(Default)]
struct FakeServer {
    calls: RefCell<Vec<ServerCall>>,
    answers: RefCell<VecDeque<crate::Result<(u16, Value)>>>,
}

impl FakeServer {
    fn answer(&self, status: u16, body: Value) -> &Self {
        self.answers.borrow_mut().push_back(Ok((status, body)));
        self
    }
    fn unreachable(&self) -> &Self {
        self.answers
            .borrow_mut()
            .push_back(Err("connection refused".into()));
        self
    }
    fn next(
        &self,
        method: &str,
        url: &str,
        bearer: Option<&str>,
        body: Value,
    ) -> crate::Result<(u16, Value)> {
        self.calls
            .borrow_mut()
            .push((method.into(), url.into(), bearer.map(str::to_owned), body));
        self.answers
            .borrow_mut()
            .pop_front()
            .unwrap_or_else(|| panic!("no answer scripted for {method} {url}"))
    }
}

impl crate::pair::Server for FakeServer {
    fn get(&self, url: &str, bearer: Option<&str>) -> crate::Result<(u16, Value)> {
        self.next("GET", url, bearer, Value::Null)
    }
    fn post(&self, url: &str, body: &Value) -> crate::Result<(u16, Value)> {
        self.next("POST", url, None, body.clone())
    }
    fn delete(&self, url: &str, bearer: &str) -> crate::Result<u16> {
        self.next("DELETE", url, Some(bearer), Value::Null)
            .map(|(status, _)| status)
    }
}

const PAIR_ID: &str = "0123456789abcdef0123456789abcdef";
const PAIR_SECRET: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn pair_server() -> (FakeServer, String) {
    let key = splendid_protocol::SigningKey::from_seed([9; 32]).public_hex();
    let server = FakeServer::default();
    server
        .answer(
            200,
            json!({"service": "splendid-server", "version": "0.1.0", "url": "http://192.0.2.10:5299"}),
        )
        .answer(200, json!({"id": PAIR_ID, "secret": PAIR_SECRET, "key": key}));
    (server, key)
}

fn pair_fixture() -> Fixture {
    let f = Fixture::new();
    f.reply(
        "getSystemSettings",
        Ok(json!({"returnValue": true, "settings": {"deviceName": "Bedroom TV"}})),
    );
    f.reply(
        "getSystemInfo",
        Ok(json!({"returnValue": true, "modelName": "OLED65C4PUA"})),
    );
    f
}

#[test]
fn pairing_from_the_tv_shows_the_code_and_connects_once_approved() {
    use crate::pair::{self, BOARD, SECRET};
    use std::os::unix::fs::PermissionsExt;
    let f = pair_fixture();
    let (server, key) = pair_server();
    let board = pair::start(&f, &server, "http://192.0.2.10:5299/").unwrap();
    let calls = server.calls.borrow().clone();
    assert_eq!(calls[0].1, "http://192.0.2.10:5299/api/hello");
    assert_eq!(calls[1].1, "http://192.0.2.10:5299/api/pair");
    let asked = &calls[1].3;
    assert_eq!(asked["name"], "Bedroom TV");
    assert_eq!(asked["model"], "OLED65C4PUA");
    assert!(asked["webos"].as_str().unwrap().contains("10.3.1"));
    let nonce = asked["nonce"].as_str().unwrap();
    assert!(splendid_protocol::pairing::valid_nonce(nonce));
    let code = splendid_protocol::pairing::code(&key, PAIR_ID, nonce);
    assert_eq!(board.state, "waiting");
    assert_eq!(board.code.as_deref(), Some(code.as_str()));
    assert_eq!(board.url, "http://192.0.2.10:5299");
    // Settings may read the board; only root reads the secret.
    let mode = |p: &str| fs::metadata(f.p(p)).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(BOARD), 0o644);
    assert_eq!(mode(SECRET), 0o600);
    assert!(!String::from_utf8_lossy(&f.read(BOARD)).contains(PAIR_SECRET));
    assert_eq!(pair::board(&f).unwrap().code, Some(code));

    server
        .answer(200, json!({"status": "pending"}))
        .unreachable()
        .answer(200, json!({"status": "approved", "token": "t".repeat(48)}));
    let mut connected = None;
    let done = pair::wait(&f, &server, |url, token, key| {
        connected = Some((url.to_owned(), token.to_owned(), key.to_owned()));
        Ok(())
    })
    .unwrap();
    assert_eq!(done.state, "connected");
    assert_eq!(
        connected,
        Some(("http://192.0.2.10:5299".into(), "t".repeat(48), key))
    );
    let polls: Vec<_> = server.calls.borrow()[2..].to_vec();
    assert!(polls.iter().all(|(m, url, bearer, _)| m == "GET"
        && url == &format!("http://192.0.2.10:5299/api/pair/{PAIR_ID}")
        && bearer.as_deref() == Some(PAIR_SECRET)));
    assert!(!f.p(SECRET).exists(), "the secret goes when pairing ends");
    let board = pair::board(&f).unwrap();
    assert_eq!(
        (board.state.as_str(), board.code, board.error),
        ("connected", None, None)
    );
}

#[test]
fn pairing_ends_when_denied_forgotten_taken_back_or_refused() {
    use crate::pair::{self, BOARD, SECRET};
    let never = |_: &str, _: &str, _: &str| -> crate::Result<()> { panic!("not approved") };

    // Denied on the page.
    let f = pair_fixture();
    let (server, _) = pair_server();
    pair::start(&f, &server, "http://192.0.2.10:5299").unwrap();
    server.answer(200, json!({"status": "denied"}));
    assert_eq!(pair::wait(&f, &server, never).unwrap().state, "denied");
    assert!(!f.p(SECRET).exists());

    // The server restarted and forgot it.
    let f = pair_fixture();
    let (server, _) = pair_server();
    pair::start(&f, &server, "http://192.0.2.10:5299").unwrap();
    server.answer(401, json!({"error": "No such request"}));
    assert_eq!(pair::wait(&f, &server, never).unwrap().state, "expired");

    // Taken back on the TV: the server hears of it, the board goes, and a waiter still running
    // leaves at once without writing anything.
    let f = pair_fixture();
    let (server, _) = pair_server();
    pair::start(&f, &server, "http://192.0.2.10:5299").unwrap();
    server.answer(200, json!({"withdrawn": PAIR_ID}));
    assert_eq!(
        pair::cancel(&f, &server),
        json!({"pairing": false, "withdrawn": true})
    );
    let last = server.calls.borrow().last().cloned().unwrap();
    assert_eq!(
        (last.0.as_str(), last.2.as_deref()),
        ("DELETE", Some(PAIR_SECRET))
    );
    assert!(!f.p(SECRET).exists() && !f.p(BOARD).exists());
    assert!(pair::wait(&f, &server, never).is_err());

    // Expired on the TV's side.
    let f = pair_fixture();
    let (server, _) = pair_server();
    pair::start(&f, &server, "http://192.0.2.10:5299").unwrap();
    let mut pending: Value = serde_json::from_slice(&f.read(SECRET)).unwrap();
    pending["expires"] = json!(1);
    f.put_json(SECRET, pending);
    assert_eq!(pair::wait(&f, &server, never).unwrap().state, "expired");
    assert!(!f.p(SECRET).exists());

    // Not a Splendid server, a full list, and addresses the agent could not use.
    let f = pair_fixture();
    let server = FakeServer::default();
    server.answer(200, json!({"service": "something-else"}));
    let error = pair::start(&f, &server, "http://192.0.2.10:5299").unwrap_err();
    assert!(error.contains("No Splendid server"), "{error}");
    let f = pair_fixture();
    let server = FakeServer::default();
    server
        .answer(
            200,
            json!({"service": "splendid-server", "version": "0.1.0"}),
        )
        .answer(429, json!({"error": "Too many TVs are asking to connect"}));
    let error = pair::start(&f, &server, "http://192.0.2.10:5299").unwrap_err();
    assert_eq!(error, "Too many TVs are asking to connect");
    assert!(!f.p(SECRET).exists() && !f.p(BOARD).exists());
    for bad in [
        "ftp://192.0.2.10",
        "192.0.2.10:5299",
        "http://192.0.2.10/?x=1",
    ] {
        assert!(pair::base(bad).is_err(), "{bad}");
    }
}

#[test]
fn youtube_log_lines_never_carry_lounge_tokens() {
    use crate::youtube::without_queries;
    assert_eq!(
        without_queries(
            "youtube: io: https://www.youtube.com/api/lounge/bc/bind?loungeIdToken=SECRET&SID=1 failed"
        ),
        "youtube: io: https://www.youtube.com/api/lounge/bc/bind?… failed"
    );
    assert_eq!(
        without_queries("youtube: connect: HTTP 404"),
        "youtube: connect: HTTP 404"
    );
}

/// A DIAL server like LG's (C4, webOS 11.2): the YouTube app's state only for a request with an
/// Origin header, 403 with no body otherwise. Without `screen`, YouTube has no screen id yet.
fn lg_dial_server(screen: bool) -> String {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        if let Ok((stream, _)) = listener.accept() {
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut origin = false;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                origin |= line
                    .to_ascii_lowercase()
                    .starts_with("origin: https://www.youtube.com");
            }
            let screen = if screen {
                format!("<screenId>{}</screenId>", "a".repeat(64))
            } else {
                String::new()
            };
            let body = format!(
                "<?xml version=\"1.0\"?><service xmlns=\"urn:dial-multiscreen-org:schemas:dial\" \
                 dialVer=\"2.2\"><name>YouTube</name><state>running</state><additionalData>\
                 <brand>LG</brand>{screen}</additionalData></service>"
            );
            let reply = if origin {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                )
            } else {
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            };
            let mut stream = stream;
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    format!("http://{address}/apps/")
}

#[test]
fn the_youtube_screen_is_read_from_a_dial_server_that_wants_an_origin() {
    use crate::youtube::screen_from_app_url;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .http_status_as_error(false)
        .build()
        .into();
    assert_eq!(
        screen_from_app_url(&agent, &lg_dial_server(true)).as_deref(),
        Ok("a".repeat(64).as_str())
    );
    // YouTube still starting: the log says so (and never carries an id).
    assert_eq!(
        screen_from_app_url(&agent, &lg_dial_server(false)),
        Err("DIAL YouTube state (running) has no screen id yet".into())
    );
}

/// A YouTube lounge that links a remote, then says the TV's screen disconnected, with `data`.
fn lounge_that_disconnects(data: &str) -> String {
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let replies = [
        r#"[[0,["c","SID-1","",8]],[1,["S","GS-1"]]]"#.to_owned(),
        format!(r#"[[2,["loungeScreenDisconnected"{data}]]]"#),
    ];
    std::thread::spawn(move || {
        for events in replies {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
            }
            let _ = reader.read_exact(&mut vec![0; length]);
            let body = format!("{}\n{events}", events.len());
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            );
        }
    });
    format!("http://{address}")
}

#[test]
fn disconnect_in_youtube_ends_the_link_for_good() {
    use crate::youtube::{End, Recorder, Videos, listen};
    let f = Fixture::new();
    let end = |data: &str| {
        let mut recorder = Recorder::new(Videos::default());
        let lounge = lounge_that_disconnects(data);
        listen(&f, &mut recorder, &lounge, "token", "device")
    };
    assert_eq!(
        end(r#",{"reason":"disconnectedByUserScreenInitiated"}"#),
        Ok(End::Disconnected)
    );
    // Any other reason, or none, is a link that dropped: made again.
    assert_eq!(
        end(r#",{"reason":"other"}"#),
        Ok(End::Dropped("other".into()))
    );
    assert_eq!(end(""), Ok(End::Dropped("none".into())));
}

#[test]
fn youtube_is_followed_again_only_once_it_was_closed_after_disconnect() {
    use crate::youtube::{Act, Follow};
    let mut follow = Follow::default();
    assert_eq!(follow.step(true, 0), Act::Run);
    // A look at Home keeps the link; a minute away ends it.
    assert_eq!(follow.step(false, 5_000), Act::Leave);
    assert_eq!(follow.step(true, 60_000), Act::Run);
    assert_eq!(follow.step(false, 65_000), Act::Leave);
    assert_eq!(follow.step(false, 125_000), Act::Stop);
    // Disconnect: not linked again while YouTube is open, nor after a look at Home…
    assert_eq!(follow.step(true, 130_000), Act::Run);
    follow.disconnected();
    assert_eq!(follow.step(true, 135_000), Act::Leave);
    assert_eq!(follow.step(false, 140_000), Act::Leave);
    assert_eq!(follow.step(true, 195_000), Act::Leave);
    assert_eq!(follow.step(true, 900_000), Act::Leave);
    // …but the next time it is opened.
    assert_eq!(follow.step(false, 905_000), Act::Leave);
    assert_eq!(follow.step(false, 965_000), Act::Stop);
    assert_eq!(follow.step(true, 970_000), Act::Run);
}

/// A store app as LG installs it: its folder, package record and services.
fn store_app(f: &Fixture, root: &str, id: &str, title: &str, version: &str, services: &[&str]) {
    f.put_json(
        &format!("{root}/usr/palm/applications/{id}/appinfo.json"),
        json!({"id": id, "title": title, "version": version, "type": "web"}),
    );
    f.put(
        &format!("{root}/usr/palm/applications/{id}/index.html"),
        b"<html>",
    );
    f.put_json(
        &format!("{root}/usr/palm/packages/{id}/packageinfo.json"),
        json!({"app": id, "id": id, "version": version, "services": services}),
    );
    for service in services {
        f.put_json(
            &format!("{root}/usr/palm/services/{service}/package.json"),
            json!({"name": service, "main": "index.js"}),
        );
        f.put(
            &format!("{root}/usr/palm/services/{service}/index.js"),
            b"//",
        );
    }
}

/// A fixture with the run directory the supervisor makes at its start.
fn unwanted_fixture() -> Fixture {
    let f = Fixture::new();
    fs::create_dir_all(f.p(crate::RUN)).unwrap();
    f
}

fn unwanted_board(f: &Fixture) -> splendid_protocol::unwanted::Board {
    serde_json::from_slice(&f.read(splendid_protocol::unwanted::STATUS)).unwrap()
}

fn store_removals(f: &Fixture) -> Vec<String> {
    f.calls()
        .into_iter()
        .filter(|c| c.contains("appInstallService/"))
        .collect()
}

#[test]
fn unwanted_apps_found_at_the_first_look_are_reported_and_left() {
    let f = unwanted_fixture();
    const STORE: &str = "/media/cryptofs/apps";
    store_app(
        &f,
        STORE,
        "com.example.stickjump",
        "Stick Jump",
        "1.0.3",
        &["com.example.stickjump.brd_sdk"],
    );
    store_app(
        &f,
        STORE,
        "com.example.clean",
        "Clean Game",
        "2.0.0",
        &["com.example.clean.service"],
    );
    // LG's own apps are never looked at, whatever they carry.
    store_app(
        &f,
        STORE,
        "com.webos.app.test",
        "LG",
        "1.0.0",
        &["com.webos.app.test.brd_sdk"],
    );
    // An app that dropped the SDK in an update: its package lists no services, and the old
    // service folder holds only the data the SDK wrote (as Arrow Tap Puzzle on a C4).
    store_app(&f, STORE, "com.example.arrow", "Arrow Puzzle", "1.0.2", &[]);
    f.put_json(
        &format!("{STORE}/usr/palm/packages/com.example.arrow/packageinfo.json"),
        json!({"app": "com.example.arrow", "id": "com.example.arrow", "version": "1.0.2"}),
    );
    f.put(
        &format!("{STORE}/usr/palm/services/com.example.arrow.brd_sdk/data/consent"),
        b"{\"consent\":true}",
    );
    // webOS 11.2 rewrites a JS service's command line to its id.
    let sdk = f.spawn("/usr/bin/node", &["com.example.stickjump.brd_sdk"]);
    f.put(
        &format!("/proc/{sdk}/status"),
        b"Name:\tnode\nVmRSS:\t  155648 kB\n",
    );
    let mut keeper = crate::unwanted::Keeper::default();
    // Nothing is read in the first minutes after a boot.
    keeper.step(&f, f.uptime_ms(), &[]);
    assert!(!f.p(splendid_protocol::unwanted::STATUS).exists());
    f.advance(200_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let board = unwanted_board(&f);
    assert_eq!(board.checked, 3);
    assert!(board.block, "blocking is on by default");
    assert_eq!(board.apps.len(), 1);
    let app = &board.apps[0];
    assert_eq!(app.id, "com.example.stickjump");
    assert_eq!(app.title, "Stick Jump");
    assert_eq!(app.families, ["bright-data"]);
    assert_eq!(app.services, ["com.example.stickjump.brd_sdk"]);
    assert!(app.running);
    assert_eq!(app.memory_kb, 155_648);
    // Already on the TV: reported, never removed behind the person's back.
    assert!(store_removals(&f).is_empty());
    assert!(f.alive(sdk));
    let log = String::from_utf8(f.read(safety::LOG)).unwrap();
    assert!(
        log.contains(
            "unwanted app found: Stick Jump (com.example.stickjump) with Bright Data's SDK"
        )
    );
    // A restart keeps that: still reported, still not removed.
    let mut keeper = crate::unwanted::Keeper::default();
    f.advance(5_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    assert_eq!(unwanted_board(&f).apps.len(), 1);
    assert!(store_removals(&f).is_empty());
}

#[test]
fn an_unwanted_app_that_installs_while_blocking_is_on_is_removed() {
    let f = unwanted_fixture();
    const STORE: &str = "/media/cryptofs/apps";
    f.uptime.set(400_000);
    store_app(&f, STORE, "com.example.clean", "Clean Game", "2.0.0", &[]);
    let mut keeper = crate::unwanted::Keeper::default();
    keeper.step(&f, f.uptime_ms(), &[]);
    assert!(unwanted_board(&f).apps.is_empty());
    // A new install: the folder's time changes and the next look finds it.
    std::thread::sleep(Duration::from_millis(20));
    store_app(
        &f,
        STORE,
        "portal",
        "Free Games",
        "1.2.0",
        &["portal.brd_sdk"],
    );
    let sdk = f.spawn(
        "/usr/bin/node",
        &["/media/cryptofs/apps/usr/palm/services/portal.brd_sdk"],
    );
    f.reply("remove", Ok(json!({"returnValue": true})));
    f.advance(5_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let calls = f.calls();
    let close = calls
        .iter()
        .position(|c| c.contains("closeByAppId") && c.contains("portal"))
        .unwrap();
    let remove = calls
        .iter()
        .position(|c| c.ends_with(r#"appInstallService/remove {"id":"portal"}"#))
        .unwrap();
    assert!(close < remove, "closed first: {calls:?}");
    assert!(unwanted_board(&f).apps[0].removing);
    // LG removes the files; the service that outlived them is ended, then the removal is done.
    fs::remove_dir_all(f.p(&format!("{STORE}/usr/palm/applications/portal"))).unwrap();
    f.advance(1_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    assert!(f.calls().contains(&format!("kill -15 {sdk}")));
    f.advance(1_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let board = unwanted_board(&f);
    assert!(board.apps.is_empty());
    assert_eq!(board.removed.len(), 1);
    assert_eq!(board.removed[0].title, "Free Games");
    assert!(board.removed[0].blocked);
    // The TV said so.
    assert!(f.calls().iter().any(|c| c.contains("createToast")
        && c.contains(
            "Splendid removed Free Games: it sells this TV's internet connection (Bright Data)"
        )));
}

#[test]
fn with_blocking_off_a_new_unwanted_app_is_only_reported() {
    let f = unwanted_fixture();
    const STORE: &str = "/media/cryptofs/apps";
    f.uptime.set(400_000);
    f.put_json(
        "/media/developer/uk.scoty.splendid/preferences.json",
        json!({"privacy": {"block_unwanted": false}}),
    );
    let mut keeper = crate::unwanted::Keeper::default();
    keeper.step(&f, f.uptime_ms(), &[]);
    std::thread::sleep(Duration::from_millis(20));
    store_app(
        &f,
        STORE,
        "com.example.game",
        "Game",
        "1.0",
        &["com.example.game.hg_sdk"],
    );
    f.advance(5_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let board = unwanted_board(&f);
    assert!(!board.block);
    assert_eq!(board.apps[0].families, ["honeygain"]);
    assert!(store_removals(&f).is_empty());
}

#[test]
fn unwanted_apps_are_removed_when_the_launcher_asks_and_nothing_else() {
    let f = unwanted_fixture();
    f.uptime.set(400_000);
    const DEV: &str = "/media/developer/apps";
    store_app(
        &f,
        DEV,
        "com.example.sideloaded",
        "Side",
        "1.0",
        &["com.example.sideloaded.massivesdk"],
    );
    store_app(&f, DEV, "com.example.clean", "Clean", "1.0", &[]);
    let mut keeper = crate::unwanted::Keeper::default();
    keeper.step(&f, f.uptime_ms(), &[]);
    assert_eq!(unwanted_board(&f).apps.len(), 1);
    // A request for an app that was not found is ignored.
    f.put(
        splendid_protocol::unwanted::REQUEST,
        br#"{"remove": ["com.example.clean", "com.webos.app.home"]}"#,
    );
    f.advance(1_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    assert!(store_removals(&f).is_empty());
    assert!(!f.p(splendid_protocol::unwanted::REQUEST).exists());
    // A developer-mode app goes through the developer remove.
    f.reply("remove", Ok(json!({"returnValue": true})));
    f.put(
        splendid_protocol::unwanted::REQUEST,
        br#"{"remove": ["com.example.sideloaded"]}"#,
    );
    f.advance(1_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    assert_eq!(
        store_removals(&f),
        [
            r#"/usr/bin/luna-send -n 1 -w 4000 luna://com.webos.appInstallService/dev/remove {"id":"com.example.sideloaded"}"#
        ]
    );
    fs::remove_dir_all(f.p(&format!(
        "{DEV}/usr/palm/applications/com.example.sideloaded"
    )))
    .unwrap();
    f.advance(1_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let board = unwanted_board(&f);
    assert!(board.apps.is_empty());
    assert!(!board.removed[0].blocked);
    // Asked for, so no notice: the person saw it go.
    assert!(!f.calls().iter().any(|c| c.contains("createToast")));
}

#[test]
fn an_unwanted_app_the_tv_refuses_to_remove_is_reported_once() {
    let f = unwanted_fixture();
    const STORE: &str = "/media/cryptofs/apps";
    f.uptime.set(400_000);
    let mut keeper = crate::unwanted::Keeper::default();
    keeper.step(&f, f.uptime_ms(), &[]);
    std::thread::sleep(Duration::from_millis(20));
    store_app(&f, STORE, "com.example.miner", "Clock", "1.0", &[]);
    f.put(
        &format!("{STORE}/usr/palm/applications/com.example.miner/js/coinhive.min.js"),
        b"//",
    );
    f.reply(
        "remove",
        Ok(json!({"returnValue": false, "errorText": "busy"})),
    );
    f.advance(5_000);
    keeper.step(&f, f.uptime_ms(), &[]);
    let board = unwanted_board(&f);
    assert_eq!(board.apps[0].families, ["miner"]);
    assert_eq!(
        board.apps[0].error.as_deref(),
        Some("The TV refused to remove it")
    );
    assert!(!board.apps[0].removing);
    // Reported now: the next looks leave it to the person.
    f.advance(RESCAN_FOR_TESTS);
    keeper.step(&f, f.uptime_ms(), &[]);
    assert_eq!(store_removals(&f).len(), 1);
}

const RESCAN_FOR_TESTS: u64 = 31 * 60_000;
