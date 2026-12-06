//! The launcher's side of the safety net (see docs/SAFETY-NET.md and helper/).
//!
//! The launcher never mounts, unmounts or rolls anything back itself. It only:
//! - writes a heartbeat once a second from its render loop (`/var/run/splendid/beat`), so the
//!   supervisor can tell "running" from "hung";
//! - starts in safe start when the supervisor left `/var/run/splendid/degraded`;
//! - appends its own log to `/var/run/splendid/launcher.log` for the remote agent;
//! - reads the published status and telemetry, and hands requests (open LG Home, resume, roll
//!   back) to the supervisor through `/var/run/splendid/request`.
//!
//! On the desktop the directory is `$SPLENDID_RUN` when set, and nothing otherwise.
use splendid_protocol::telemetry::{self as parse, CpuSample, Telemetry};
use std::{
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The run directory, if the safety net (or a desktop test) provides one.
pub fn run_dir(webos: bool) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SPLENDID_RUN").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    webos.then(|| PathBuf::from("/var/run/splendid"))
}

fn uptime_ms() -> Option<u64> {
    std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .map(|s| (s * 1000.) as u64)
}

pub struct Heartbeat {
    dir: Option<PathBuf>,
    last: Option<Instant>,
    version: String,
    /// `inbox/hold-saver` holds this launcher's pid.
    holding: bool,
}

impl Heartbeat {
    pub fn new(dir: Option<PathBuf>) -> Self {
        Self {
            dir,
            last: None,
            version: build_identity(),
            holding: false,
        }
    }

    /// Asks the supervisor to keep LG's screen saver away (`inbox/hold-saver` holds this
    /// launcher's pid while `hold`), or stops asking. Written only when it changes. The supervisor
    /// acts on it only while this launcher beats in front.
    pub fn hold_saver(&mut self, hold: bool) {
        let Some(dir) = &self.dir else { return };
        if hold == self.holding {
            return;
        }
        let path = inbox(dir).join("hold-saver");
        let done = if hold {
            write_inbox(&path, &format!("{}\n", std::process::id())).is_ok()
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            }
        };
        if done {
            self.holding = hold;
        }
    }

    /// Called every loop iteration; writes at most once a second. Only the render loop calls it,
    /// so a stalled loop stops the beat.
    pub fn tick(&mut self, frames: u64) {
        let Some(dir) = &self.dir else { return };
        if self
            .last
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.last = Some(Instant::now());
        let Some(now) = uptime_ms() else { return };
        let line = format!("{now} {} {} {frames}\n", std::process::id(), self.version);
        // In place, in the launcher's inbox (the run directory itself is root's): the supervisor
        // tolerates a torn read.
        let inbox = inbox(dir);
        let beat = inbox.join("beat");
        if write_inbox(&beat, &line).is_err() {
            let _ = std::fs::create_dir_all(&inbox);
            let _ = write_inbox(&beat, &line);
        }
    }
}

/// Where the launcher writes (`run/inbox`): the heartbeat, requests and its log.
fn inbox(dir: &Path) -> PathBuf {
    dir.join("inbox")
}

/// Writes one file of the inbox, in place. The inbox is world-writable and sticky (1777), so a
/// file another user left there can't be opened for writing, even by root: the kernel's
/// `fs.protected_regular` refuses it. That happens after an update, when a launcher that ran as
/// the app user (Splendid opened as an app) wrote the heartbeat before Home, which runs as root:
/// Home's beat then stayed stale until a reboot, so the supervisor stopped passing the Home key
/// on and could not tell a hung launcher. Such a file is replaced instead (a new file renamed
/// over it, which root may do), and from then on it is written in place again.
pub fn write_inbox(path: &Path, text: &str) -> std::io::Result<()> {
    crate::storage::write_file(path, text)
        .or_else(|_| crate::storage::replace_file(path, text.as_bytes(), 0o644))
}

/// The build the safety net tells apart: the version, plus `+b<number>` for a dev build (every
/// dev build carries the version being worked on). Read from the package's own `build.json`,
/// next to the executable; the helper derives the same from the installed package.
pub fn build_identity() -> String {
    let build = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::read(exe.with_file_name("build.json")).ok())
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
    identity(env!("CARGO_PKG_VERSION"), build.as_ref())
}

fn identity(version: &str, build: Option<&serde_json::Value>) -> String {
    match build {
        Some(b) if b["channel"] == "dev" => match b["build"].as_u64() {
            Some(n) if n > 0 && n < 1_000_000_000 => format!("{version}+b{n}"),
            _ => version.to_owned(),
        },
        _ => version.to_owned(),
    }
}

/// Tells the supervisor this launcher takes SIGUSR1 as "relaunched" (`lifecycle::catch_relaunch`),
/// so it may register it with SAM as Home and pass relaunches on. Older builds never write it.
pub fn announce_relaunch_signal(dir: Option<&Path>) {
    if let Some(dir) = dir {
        let _ = write_inbox(
            &inbox(dir).join("relaunch"),
            &format!("{}\n", std::process::id()),
        );
    }
}

/// Records a normal end, so the supervisor does not count the next start as a crash.
pub fn goodbye(dir: Option<&Path>) {
    if let Some(dir) = dir {
        let _ = std::fs::remove_file(inbox(dir).join("hold-saver"));
        let _ = write_inbox(
            &inbox(dir).join("bye"),
            &format!("{}\n", std::process::id()),
        );
    }
}

pub fn degraded(dir: Option<&Path>) -> bool {
    dir.is_some_and(|d| d.join("degraded").exists())
}

/// Hands a one-word request to the supervisor (lg-home, resume, rollback, restart, stock).
pub fn request(dir: Option<&Path>, word: &str) -> bool {
    let Some(dir) = dir else { return false };
    dir.join("supervisor.pid").exists()
        && write_inbox(&inbox(dir).join("request"), &format!("{word}\n")).is_ok()
}

/// Sends stderr to the run directory's launcher log (rotated at 512 KiB) for remote debugging.
pub fn capture_log(dir: Option<&Path>) {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        let Some(dir) = dir else { return };
        let dir = inbox(dir);
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("launcher.log");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 512 * 1024) {
            let _ = std::fs::rename(&path, dir.join("launcher.log.old"));
        }
        // A log another user left (see `write_inbox`) is moved aside, as when it grows too long.
        let file = crate::storage::open_for_write(&path, true).or_else(|_| {
            std::fs::rename(&path, dir.join("launcher.log.old"))?;
            crate::storage::open_for_write(&path, true)
        });
        let Ok(file) = file else {
            return;
        };
        let _ = writeln!(&file, "--- Splendid {} started", env!("CARGO_PKG_VERSION"));
        // SAFETY: dup2 onto stderr with a valid descriptor we own; the file stays open for the
        // life of the process because it is leaked below.
        unsafe extern "C" {
            fn dup2(old: i32, new: i32) -> i32;
        }
        unsafe {
            dup2(file.as_raw_fd(), 2);
        }
        std::mem::forget(file);
    }
}

/// What Settings shows about the safety net (subset of `splendid-helper status`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SafetyStatus {
    pub enabled: bool,
    pub mounted: bool,
    pub released: Option<String>,
    pub degraded: bool,
    pub safe_mode: Option<String>,
    pub installed: Option<String>,
    pub confirmed: Option<String>,
    pub last_known_good: Option<String>,
    pub supervisor: bool,
    pub release: Option<String>,
    pub remote: Option<bool>,
    /// The address the TV's agent connects to.
    pub remote_server: Option<String>,
}

impl SafetyStatus {
    pub fn parse(value: &serde_json::Value) -> Self {
        let text = |k: &str| value[k].as_str().map(str::to_owned);
        Self {
            enabled: value["enabled"] == true,
            mounted: value["mounted"] == true,
            released: text("released"),
            degraded: value["degraded"] == true,
            safe_mode: value["safeMode"]
                .get("reason")
                .and_then(|r| r.as_str())
                .map(str::to_owned),
            installed: text("installed"),
            confirmed: text("confirmed"),
            last_known_good: text("lastKnownGood"),
            supervisor: value["supervisor"].is_number(),
            release: text("release"),
            remote: value["remote"].as_bool(),
            remote_server: text("remoteServer"),
        }
    }

    /// webOS 25/26 (internal 10.x/11.x) is where the Home takeover is supported.
    pub fn takeover_supported(&self) -> bool {
        self.release.as_deref().is_some_and(|r| {
            r.split("release")
                .nth(1)
                .and_then(|s| s.trim_start().split('.').next())
                .is_some_and(|v| v == "10" || v == "11")
        })
    }

    /// One word for the Settings row.
    pub fn summary(&self) -> &'static str {
        if self.safe_mode.is_some() {
            "Paused"
        } else if self.mounted {
            "On"
        } else if self.enabled && self.released.is_some() {
            "LG Home for now"
        } else if self.enabled {
            "Starting"
        } else {
            "Off"
        }
    }
}

pub fn read_status(dir: Option<&Path>) -> Option<SafetyStatus> {
    let text = std::fs::read_to_string(dir?.join("status.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(SafetyStatus::parse(&value))
}

/// Telemetry: the helper's published sample when it runs (it can read root-only counters such as
/// OLED panel hours), otherwise the launcher samples what it can read itself.
#[derive(Default)]
pub struct TelemetryReader {
    cpu: Option<CpuSample>,
    net: Option<((u64, u64), Instant)>,
}

impl TelemetryReader {
    pub fn read(&mut self, dir: Option<&Path>) -> Option<Telemetry> {
        if let Some(dir) = dir
            && let Ok(text) = std::fs::read_to_string(dir.join("telemetry.json"))
            && let Ok(t) = serde_json::from_str::<Telemetry>(&text)
            && t.cpu_percent.is_some()
        {
            return Some(t);
        }
        let read = |p: &str| std::fs::read_to_string(p).ok();
        let mut t = Telemetry::default();
        if let Some(stat) = read("/proc/stat") {
            let sample = CpuSample::parse(&stat);
            t.cpu_percent = self.cpu.as_ref().and_then(|p| sample.percent_since(p));
            self.cpu = Some(sample);
        }
        t.cores_online =
            read("/sys/devices/system/cpu/online").and_then(|s| parse::online_cores(&s));
        if let Some(mem) = read("/proc/meminfo") {
            (t.mem_total_mb, t.mem_available_mb, t.swap_used_mb) = parse::meminfo(&mem);
        }
        t.temperature_c = read("/proc/lg/pm/temperature")
            .and_then(|s| parse::temperature(&s))
            .or_else(|| {
                read("/sys/class/thermal/thermal_zone0/temp").and_then(|s| parse::temperature(&s))
            });
        t.uptime_s = read("/proc/uptime").and_then(|s| parse::uptime_seconds(&s));
        t.load1 = read("/proc/loadavg").and_then(|s| parse::load1(&s));
        if let Some(dev) = read("/proc/net/dev") {
            let bytes = parse::net_bytes(&dev);
            if let Some(((rx, tx), at)) = self.net {
                let seconds = at.elapsed().as_secs_f32().max(0.001);
                t.net_rx_kbps = Some(bytes.0.saturating_sub(rx) as f32 * 8. / 1000. / seconds);
                t.net_tx_kbps = Some(bytes.1.saturating_sub(tx) as f32 * 8. / 1000. / seconds);
            }
            self.net = Some((bytes, Instant::now()));
        }
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn status_summary_and_takeover_support() {
        let s = SafetyStatus::parse(&json!({
            "enabled": true, "mounted": true, "safeMode": null,
            "release": "Rockhopper release 10.3.1-1", "supervisor": 123,
            "confirmed": "0.1.0", "lastKnownGood": "0.1.0"
        }));
        assert_eq!(s.summary(), "On");
        assert!(s.takeover_supported());
        assert!(s.supervisor);
        let paused = SafetyStatus::parse(&json!({
            "enabled": true, "safeMode": {"reason": "Home pressed 5 times"},
            "release": "Rockhopper release 9.2.4"
        }));
        assert_eq!(paused.summary(), "Paused");
        assert_eq!(paused.safe_mode.as_deref(), Some("Home pressed 5 times"));
        assert!(!paused.takeover_supported());
    }

    #[test]
    fn dev_builds_are_told_apart() {
        let dev = serde_json::json!({"channel": "dev", "build": 18, "tag": "dev-b18-abc1234"});
        assert_eq!(identity("0.1.0", Some(&dev)), "0.1.0+b18");
        let release = serde_json::json!({"channel": "release", "tag": "v0.1.0"});
        assert_eq!(identity("0.1.0", Some(&release)), "0.1.0");
        let odd = serde_json::json!({"channel": "dev", "build": "18; rm"});
        assert_eq!(identity("0.1.0", Some(&odd)), "0.1.0");
        assert_eq!(identity("0.1.0", None), "0.1.0");
    }

    #[cfg(unix)]
    #[test]
    fn inbox_files_another_user_left_are_replaced() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("splendid-inbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Files this process may not open for writing stand for the TV's case: a heartbeat the
        // app user left, which root may not open in the sticky inbox.
        let precious = dir.join("precious");
        std::fs::write(&precious, "keep me").unwrap();
        let beat = dir.join("beat");
        std::fs::hard_link(&precious, &beat).unwrap();
        write_inbox(&beat, "1 2 0.1.0 3\n").unwrap();
        assert_eq!(std::fs::read_to_string(&beat).unwrap(), "1 2 0.1.0 3\n");
        assert_eq!(std::fs::read_to_string(&precious).unwrap(), "keep me");
        // From then on it is written in place again.
        write_inbox(&beat, "4\n").unwrap();
        assert_eq!(std::fs::read_to_string(&beat).unwrap(), "4\n");
        let relaunch = dir.join("relaunch");
        std::fs::write(&relaunch, "old\n").unwrap();
        std::fs::set_permissions(&relaunch, std::fs::Permissions::from_mode(0o444)).unwrap();
        write_inbox(&relaunch, "new\n").unwrap();
        assert_eq!(std::fs::read_to_string(&relaunch).unwrap(), "new\n");
        // Nothing else is left beside them.
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["beat", "precious", "relaunch"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn heartbeat_writes_the_supervisor_format() {
        let dir = std::env::temp_dir().join(format!("splendid-beat-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut beat = Heartbeat::new(Some(dir.clone()));
        beat.tick(42);
        let line = std::fs::read_to_string(dir.join("inbox/beat")).unwrap();
        let parts: Vec<_> = line.split_whitespace().collect();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[1], std::process::id().to_string());
        assert_eq!(parts[2], env!("CARGO_PKG_VERSION"));
        assert_eq!(parts[3], "42");
        goodbye(Some(&dir));
        assert_eq!(
            std::fs::read_to_string(dir.join("inbox/bye")).unwrap(),
            format!("{}\n", std::process::id())
        );
        assert!(!degraded(Some(&dir)));
        std::fs::write(dir.join("degraded"), "x").unwrap();
        assert!(degraded(Some(&dir)));
        // No supervisor: requests are refused rather than left for nobody.
        assert!(!request(Some(&dir), "lg-home"));
        std::fs::write(dir.join("supervisor.pid"), "1").unwrap();
        assert!(request(Some(&dir), "lg-home"));
        assert_eq!(
            std::fs::read_to_string(dir.join("inbox/request")).unwrap(),
            "lg-home\n"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
