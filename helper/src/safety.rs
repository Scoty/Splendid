//! The safety net's persistent state and its decisions.
//!
//! Layers (outermost first):
//! 0. Homebrew Channel failsafe: a boot that dies during the hooks skips them next time.
//! 1. Boot hook (`tv/boot.sh`, pure shell): purge if uninstalled, release stale blocks, honour
//!    safe mode and a `SPLENDID_SAFE` file on any USB stick, count unconfirmed boots.
//! 2. Supervisor (this crate, own process): watchdog, crash policy, Home-key escapes.
//! 3. Last-known-good: the last build that ran healthy is kept and restored automatically when a
//!    new build crash-loops.
//! 4. User routes back: Settings, LG Home tile, hold Home, 5x Home, `splendidctl`, uninstall.
//!
//! Nothing outside Splendid's own directories is changed persistently: the Home takeover is a
//! bind mount, so any reboot returns the TV to stock until the hook decides to re-apply it.
use crate::{
    APP, BOOT_LOG, EXE, HELPER, HOOK, RUN, Result, STATE, home,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub const ENABLED: &str = "/var/lib/splendid/enabled";
pub const SAFE_MODE: &str = "/var/lib/splendid/safe-mode";
pub const BOOT_ATTEMPTS: &str = "/var/lib/splendid/boot-attempts";
/// Left by Splendid's Restart; the boot hook moves it to [`RESTART_BOOT`] for the supervisor.
pub const RESTARTED: &str = splendid_protocol::settings::tv::RESTARTED;
/// This boot followed a restart asked for in Splendid: it comes back on Splendid's Home.
pub const RESTART_BOOT: &str = "/var/run/splendid/restarted";
pub const TRIPS: &str = "/var/lib/splendid/trips";
pub const CONFIRMED: &str = "/var/lib/splendid/confirmed.json";
pub const BAD_VERSIONS: &str = "/var/lib/splendid/bad-versions";
pub const LKG_META: &str = "/var/lib/splendid/lkg.json";
pub const BIN: &str = "/var/lib/splendid/bin";
pub const LOG: &str = "/var/lib/splendid/supervisor.log";
pub const AGENT_CONFIG: &str = "/var/lib/splendid/agent.json";
/// Same filesystem as the installed app on webOS, so snapshots can use hard links.
pub const LKG_DIR: &str = "/media/developer/splendid/lkg";

pub const BEAT: &str = "/var/run/splendid/inbox/beat";
/// The pid of the last launcher that ended normally (it writes this on its way out).
pub const BYE: &str = "/var/run/splendid/inbox/bye";
/// The pid of a launcher that takes SIGUSR1 as "relaunched" (builds that do write it at start).
pub const RELAUNCH_SIGNAL: &str = "/var/run/splendid/inbox/relaunch";
pub const STARTS: &str = "/var/run/splendid/starts";
pub const RELEASED: &str = "/var/run/splendid/released";
pub const DEGRADED: &str = "/var/run/splendid/degraded";
/// One-word request to the supervisor: lg-home, stock, resume, restart, rollback.
pub const REQUEST: &str = "/var/run/splendid/inbox/request";
pub const PID: &str = "/var/run/splendid/supervisor.pid";
pub const STATUS: &str = "/var/run/splendid/status.json";
pub const TELEMETRY: &str = "/var/run/splendid/telemetry.json";

/// Unconfirmed boots in a row before the hook stops taking over.
pub const BOOT_LIMIT: u32 = 2;
/// Crash-loop trips (across boots) before safe mode.
pub const TRIP_LIMIT: u32 = 3;
/// Continuous healthy time before a build is confirmed and becomes last-known-good.
pub const HEALTHY_MS: u64 = 90_000;
/// A heartbeat older than this while the launcher is in front counts as a stall.
pub const STALE_MS: u64 = 8_000;

/// Starts that make a crash loop: 3 within a minute, or 5 within ten minutes.
pub fn crash_loop(starts: &[u64], now: u64) -> bool {
    let within = |window: u64| {
        starts
            .iter()
            .filter(|t| **t <= now && now - **t <= window)
            .count()
    };
    within(60_000) >= 3 || within(600_000) >= 5
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Escalation {
    /// A new, unconfirmed build crash-loops and an older healthy build exists: go back to it.
    Rollback,
    /// First trip on a confirmed build: restart with add-ons, video and network widgets off.
    Degrade,
    /// Already degraded and still failing: give Home back to LG until the next boot.
    Release,
}

pub fn escalate(trial: bool, has_lkg: bool, degraded: bool) -> Escalation {
    if trial && has_lkg {
        Escalation::Rollback
    } else if !degraded {
        Escalation::Degrade
    } else {
        Escalation::Release
    }
}

/// The launcher's heartbeat line: `<uptime_ms> <pid> <version> <frames> <shown|hidden>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Beat {
    pub at: u64,
    pub pid: u32,
    pub version: String,
    pub frames: u64,
    /// Whether the launcher's window is on screen (`shown`) or the TV hid or minimized it
    /// (`hidden`); `None` from a launcher too old to say.
    pub shown: Option<bool>,
}

impl Beat {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split_whitespace();
        let at = parts.next()?.parse().ok()?;
        let pid = parts.next()?.parse().ok()?;
        let version = parts.next()?.to_owned();
        let frames = parts.next().and_then(|f| f.parse().ok()).unwrap_or(0);
        let shown = match parts.next() {
            Some("shown") => Some(true),
            Some("hidden") => Some(false),
            _ => None,
        };
        valid_version(&version).then_some(Self {
            at,
            pid,
            version,
            frames,
            shown,
        })
    }
}

// The inbox is world-writable (1777) so the launcher can write it when it runs jailed, not as
// root. So a file there counts only when root wrote it (the run directory's owner) or the user
// the launcher it speaks for runs as: anyone else on the TV can create files there too.

/// Whether a file owned by `owner` may speak for process `pid`: root or `pid`'s own user.
pub fn written_by(system: &impl System, owner: u32, pid: u32) -> bool {
    system::owner(system, RUN) == Some(owner)
        || system::owner(system, format!("/proc/{pid}")) == Some(owner)
}

/// The launcher's heartbeat, when root or the process it names wrote it.
pub fn read_beat(system: &impl System) -> Option<Beat> {
    let (text, owner) = system::text_and_owner(system, BEAT)?;
    let beat = Beat::parse(&text)?;
    written_by(system, owner, beat.pid).then_some(beat)
}

/// A pid left in the inbox (`relaunch`), when root or that process wrote it.
pub fn read_pid(system: &impl System, path: &str) -> Option<u32> {
    let (text, owner) = system::text_and_owner(system, path)?;
    let pid = text.parse().ok()?;
    written_by(system, owner, pid).then_some(pid)
}

/// The users the running launchers run as.
pub fn launcher_users(system: &impl System) -> Vec<u32> {
    let Some(dir) = crate::app_dir(system) else {
        return vec![];
    };
    let exe = system.path(Path::new(&format!("{dir}/{EXE}")));
    system::processes(system)
        .into_iter()
        .filter(|(_, _, path)| {
            path.as_deref().is_some_and(|p| {
                Path::new(p.to_str().unwrap_or("").trim_end_matches(" (deleted)")) == exe
            })
        })
        .filter_map(|(pid, ..)| system::owner(system, format!("/proc/{pid}")))
        .collect()
}

/// An inbox file that names no process (a request, the YouTube code), when root or one of
/// `users` wrote it.
pub fn inbox_text(system: &impl System, path: &str, users: &[u32]) -> Option<String> {
    let (text, owner) = system::text_and_owner(system, path)?;
    (system::owner(system, RUN) == Some(owner) || users.contains(&owner)).then_some(text)
}

pub fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 32
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SafeMode {
    pub reason: String,
    pub at: String,
}

pub fn now_text(system: &impl System) -> String {
    format!("uptime {}s", system.uptime_ms() / 1000)
}

pub fn log(system: &impl System, line: &str) {
    let _ = system::mkdir(system, STATE);
    // Keep the log small: rotate once at 256 KiB.
    if fs::metadata(system.path(Path::new(LOG))).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = fs::rename(
            system.path(Path::new(LOG)),
            system.path(Path::new(&format!("{LOG}.old"))),
        );
    }
    let _ = system::append(system, LOG, &format!("[{}] {line}", now_text(system)));
    eprintln!("splendid: {line}");
}

pub fn read_u32(system: &impl System, path: &str) -> u32 {
    system::text(system, path)
        .and_then(|t| t.parse().ok())
        .unwrap_or(0)
}

pub fn write_u32(system: &impl System, path: &str, value: u32) -> Result<()> {
    system::write(system, path, format!("{value}\n").as_bytes(), 0o644)
}

pub fn enter_safe_mode(system: &impl System, reason: &str) -> Result<()> {
    log(system, &format!("safe mode: {reason}"));
    system::mkdir(system, STATE)?;
    system::write_json(
        system,
        SAFE_MODE,
        &SafeMode {
            reason: reason.into(),
            at: now_text(system),
        },
    )
}

pub fn safe_mode(system: &impl System) -> Option<SafeMode> {
    system::exists(system, SAFE_MODE).then(|| {
        system::json(system, SAFE_MODE)
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or(SafeMode {
                reason: "unknown".into(),
                at: String::new(),
            })
    })
}

pub fn confirmed_version(system: &impl System) -> Option<String> {
    system::json(system, CONFIRMED)
        .ok()
        .and_then(|v| v["version"].as_str().map(str::to_owned))
}

pub fn lkg_version(system: &impl System) -> Option<String> {
    system::json(system, LKG_META)
        .ok()
        .and_then(|v| v["version"].as_str().map(str::to_owned))
        .filter(|_| system::exists(system, format!("{LKG_DIR}/{EXE}")))
}

pub fn bad_versions(system: &impl System) -> Vec<String> {
    system::text(system, BAD_VERSIONS)
        .map(|t| {
            t.lines()
                .map(str::to_owned)
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn mark_bad(system: &impl System, version: &str) {
    if valid_version(version) && !bad_versions(system).iter().any(|v| v == version) {
        let _ = system::append(system, BAD_VERSIONS, version);
    }
}

/// The installed build as the safety net tells builds apart (`splendid_protocol::build::identity`).
/// The launcher's heartbeat reports the same.
pub fn installed_version(system: &impl System, app_dir: &str) -> Option<String> {
    let version = system::json(system, format!("{app_dir}/appinfo.json"))
        .ok()
        .and_then(|v| v["version"].as_str().map(str::to_owned))?;
    let build = system::json(system, format!("{app_dir}/build.json")).ok();
    let id = splendid_protocol::build::identity(&version, build.as_ref());
    valid_version(&id).then_some(id)
}

/// Files whose content must match exactly for a snapshot to be trusted.
fn critical(relative: &Path) -> bool {
    let name = relative.to_string_lossy();
    name == EXE
        || name == HELPER
        || name == "appinfo.json"
        || name.ends_with(".sh")
        || name.starts_with("lib/")
        || name == "splendidctl"
}

/// SHA-256 and size of a plain file, opened without following a link.
fn sha256_file(path: &Path) -> Result<(String, u64)> {
    use std::io::Read;
    let mut file = system::open_read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err(format!("{}: not a plain file", path.display()));
    }
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
        size += n as u64;
    }
    Ok((format!("{:x}", hasher.finalize()), size))
}

/// Files above this size are hard-linked into a snapshot instead of copied (fonts, wallpapers,
/// video stills). Everything is hashed, so a linked file changed in place by a later install makes
/// the snapshot fail verification: rollback then refuses and Home goes back to LG instead.
const LINK_ABOVE: u64 = 4 * 1024 * 1024;

/// Makes a new directory that nobody else can write. It must not exist yet, so a directory or
/// link someone planted at the path fails the copy instead of receiving it.
fn new_dir(path: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o755);
    builder
        .create(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Copies one plain file into a new file with no group or other write, so nobody else can open
/// it for writing once it is there.
fn copy_file(source: &Path, target: &Path) -> Result<()> {
    let mut input = system::open_read(source).map_err(|e| format!("{}: {e}", source.display()))?;
    let metadata = input.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err(format!("{}: not a plain file", source.display()));
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(metadata.permissions().mode() & 0o755);
    }
    let mut output = options
        .open(target)
        .map_err(|e| format!("{}: {e}", target.display()))?;
    std::io::copy(&mut input, &mut output).map_err(|e| format!("{}: {e}", source.display()))?;
    Ok(())
}

/// Copies a directory tree into `to`, which must not exist. Only plain files and directories are
/// copied: a link, FIFO or device anywhere in the tree fails the copy (Splendid's package has
/// none). With `hardlink`, large non-critical files are linked instead of copied.
fn copy_tree(from: &Path, to: &Path, hardlink: bool) -> Result<()> {
    new_dir(to)?;
    for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let source = entry.path();
        let target = to.join(entry.file_name());
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            copy_tree(&source, &target, hardlink)?;
        } else if !kind.is_file() {
            return Err(format!("{}: not a plain file", source.display()));
        } else if !(hardlink
            && fs::symlink_metadata(&source).is_ok_and(|m| m.is_file() && m.len() > LINK_ABOVE)
            && fs::hard_link(&source, &target).is_ok())
        {
            copy_file(&source, &target)?;
        }
    }
    Ok(())
}

/// Every plain file under `dir`, relative to `base`. Anything else but a directory is an error.
fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let relative = entry
            .path()
            .strip_prefix(base)
            .map_err(|e| e.to_string())?
            .to_path_buf();
        if kind.is_dir() {
            walk(base, &entry.path(), out)?;
        } else if kind.is_file() {
            out.push(relative);
        } else {
            return Err(format!(
                "Snapshot has a link or special file: {}",
                relative.display()
            ));
        }
    }
    Ok(())
}

/// Size and SHA-256 of every file.
fn manifest(dir: &Path) -> Result<Value> {
    let mut files = vec![];
    walk(dir, dir, &mut files)?;
    files.sort();
    let mut entries = serde_json::Map::new();
    for relative in files {
        if relative.to_string_lossy() == ".splendid-lkg.json" {
            continue;
        }
        let (sha256, size) = sha256_file(&dir.join(&relative))?;
        entries.insert(
            relative.to_string_lossy().into_owned(),
            json!({ "size": size, "sha256": sha256, "critical": critical(&relative) }),
        );
    }
    Ok(Value::Object(entries))
}

/// Records the installed build as last-known-good.
pub fn snapshot(system: &impl System, app_dir: &str, version: &str) -> Result<()> {
    let source = system.path(Path::new(app_dir));
    let target = system.path(Path::new(LKG_DIR));
    let staging = target.with_file_name("lkg.new");
    if let Some(parent) = staging.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let _ = fs::remove_dir_all(&staging);
    copy_tree(&source, &staging, true)?;
    let files = manifest(&staging)?;
    let meta = json!({ "version": version, "files": files });
    let manifest_bytes = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    fs::write(staging.join(".splendid-lkg.json"), &manifest_bytes).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&target);
    fs::rename(&staging, &target).map_err(|e| e.to_string())?;
    // The manifest's own hash lives in root's state directory: the snapshot sits on a partition
    // other processes can write, so it cannot vouch for itself.
    system::write_json(
        system,
        LKG_META,
        &json!({
            "version": version,
            "at": now_text(system),
            "manifest": format!("{:x}", Sha256::digest(&manifest_bytes)),
        }),
    )
}

/// Checks a snapshot tree against the manifest hash pinned in root's state: every file the
/// manifest lists must match its size and SHA-256, and the tree must hold nothing else: no
/// unlisted file, link or special file. Returns its version.
fn verify_tree(system: &impl System, dir: &Path) -> Result<String> {
    let manifest_bytes = system::open_read(&dir.join(".splendid-lkg.json"))
        .ok()
        .filter(|file| file.metadata().is_ok_and(|m| m.is_file()))
        .and_then(|file| {
            let mut bytes = vec![];
            std::io::Read::read_to_end(&mut std::io::Read::take(file, 8 * 1024 * 1024), &mut bytes)
                .ok()?;
            Some(bytes)
        })
        .ok_or("No last-known-good build")?;
    let pinned = system::json(system, LKG_META).map_err(|_| "No last-known-good build")?;
    if pinned["manifest"].as_str()
        != Some(format!("{:x}", Sha256::digest(&manifest_bytes)).as_str())
    {
        return Err("Snapshot manifest changed".into());
    }
    let meta: Value = serde_json::from_slice(&manifest_bytes).map_err(|e| e.to_string())?;
    let version = meta["version"]
        .as_str()
        .filter(|v| valid_version(v))
        .ok_or("Invalid last-known-good metadata")?
        .to_owned();
    let expected = meta["files"].as_object().ok_or("Invalid manifest")?;
    let mut found = vec![];
    walk(dir, dir, &mut found)?;
    for relative in &found {
        let name = relative.to_string_lossy();
        if name != ".splendid-lkg.json" && !expected.contains_key(name.as_ref()) {
            return Err(format!("Snapshot has a file it should not: {name}"));
        }
    }
    for (relative, entry) in expected {
        let path = dir.join(relative);
        if !found
            .iter()
            .any(|f| f.to_string_lossy() == relative.as_str())
        {
            return Err(format!("Snapshot file missing: {relative}"));
        }
        let (hash, size) = sha256_file(&path)?;
        if Some(size) != entry["size"].as_u64() {
            return Err(format!("Snapshot file changed: {relative}"));
        }
        if entry["sha256"].as_str() != Some(hash.as_str()) {
            return Err(format!("Snapshot file corrupted: {relative}"));
        }
    }
    if !expected.contains_key(EXE) {
        return Err("Snapshot has no launcher".into());
    }
    Ok(version)
}

/// Checks the snapshot against its manifest. Returns its version.
pub fn verify_lkg(system: &impl System) -> Result<String> {
    verify_tree(system, &system.path(Path::new(LKG_DIR)))
}

/// Puts the last-known-good build back in place of the installed one. The launcher must have
/// been stopped. The snapshot is copied into a new directory only root can write, and that copy
/// is what gets checked and installed, so nothing can change between the check and the swap. The
/// swap is two renames in the same directory.
pub fn rollback(system: &impl System, app_dir: &str) -> Result<String> {
    verify_lkg(system)?;
    let app = system.path(Path::new(app_dir));
    let fresh = app.with_file_name(format!("{APP}.splendid-rollback"));
    let old = app.with_file_name(format!("{APP}.splendid-bad"));
    let _ = fs::remove_dir_all(&fresh);
    let _ = fs::remove_dir_all(&old);
    // A real copy: the restored files get their own inodes.
    let version = copy_tree(&system.path(Path::new(LKG_DIR)), &fresh, false)
        .and_then(|()| verify_tree(system, &fresh))
        .and_then(|version| {
            fs::remove_file(fresh.join(".splendid-lkg.json")).map_err(|e| e.to_string())?;
            Ok(version)
        });
    let version = match version {
        Ok(version) => version,
        Err(error) => {
            let _ = fs::remove_dir_all(&fresh);
            return Err(error);
        }
    };
    fs::rename(&app, &old).map_err(|e| format!("Rollback: {e}"))?;
    if let Err(error) = fs::rename(&fresh, &app) {
        // Put the original back rather than leave no app at all.
        let _ = fs::rename(&old, &app);
        return Err(format!("Rollback: {error}"));
    }
    let _ = fs::remove_dir_all(&old);
    log(system, &format!("rolled back to {version}"));
    Ok(version)
}

/// Copies the recovery tools out of the package so they keep working if the package is
/// removed or broken: the helper, the boot hook and splendidctl.
pub fn install_tools(system: &impl System, app_dir: &str) -> Result<()> {
    system::mkdir(system, BIN)?;
    for (from, to, mode) in [
        (HELPER, HELPER, 0o755),
        ("tv/boot.sh", "boot.sh", 0o755),
        ("tv/splendidctl", "splendidctl", 0o755),
    ] {
        let bytes = system::read(system, format!("{app_dir}/{from}"), 32 * 1024 * 1024)?;
        system::write(system, format!("{BIN}/{to}"), &bytes, mode)?;
    }
    Ok(())
}

pub fn hook_owned(system: &impl System) -> bool {
    fs::read_link(system.path(Path::new(HOOK)))
        .is_ok_and(|p| p == system.path(Path::new(&format!("{BIN}/boot.sh"))))
}

pub fn install_hook(system: &impl System) -> Result<()> {
    if system::exists(system, HOOK) {
        if hook_owned(system) {
            return Ok(());
        }
        return Err(format!("{HOOK} belongs to something else"));
    }
    system::mkdir(system, "/var/lib/webosbrew/init.d")?;
    system::link(system, format!("{BIN}/boot.sh"), HOOK)
}

pub fn remove_hook(system: &impl System) -> Result<()> {
    if hook_owned(system) {
        system::remove(system, HOOK)?;
    }
    Ok(())
}

/// The running supervisor's pid, if any.
pub fn supervisor_pid(system: &impl System) -> Option<u32> {
    let pid: u32 = system::text(system, PID)?.parse().ok()?;
    let cmdline = system::read(system, format!("/proc/{pid}/cmdline"), 4096).ok()?;
    let args: Vec<_> = cmdline.split(|b| *b == 0).collect();
    (args.first().is_some_and(|a| a.ends_with(HELPER.as_bytes()))
        && args.iter().any(|a| *a == b"supervise"))
    .then_some(pid)
}

/// The persistent state as one JSON object, for Settings, splendidctl and the remote server.
pub fn status(system: &impl System) -> Value {
    let config = home::load(system).ok().flatten();
    let app_dir = config
        .as_ref()
        .map(|c| c.app_dir.clone())
        .or_else(|| crate::app_dir(system));
    let home = home::Home::new(system);
    json!({
        "enabled": system::exists(system, ENABLED),
        "mounted": home.mounted(),
        "released": system::text(system, RELEASED),
        "degraded": system::exists(system, DEGRADED),
        "safeMode": safe_mode(system),
        "bootAttempts": read_u32(system, BOOT_ATTEMPTS),
        "trips": read_u32(system, TRIPS),
        "installed": app_dir.as_deref().and_then(|d| installed_version(system, d)),
        "confirmed": confirmed_version(system),
        "lastKnownGood": lkg_version(system),
        "badVersions": bad_versions(system),
        "hook": hook_owned(system),
        "supervisor": supervisor_pid(system),
        "remote": system::exists(system, AGENT_CONFIG),
        // Only the address: the token in the same file stays root's.
        "remoteServer": system::json(system, AGENT_CONFIG)
            .ok()
            .and_then(|c| c["url"].as_str().map(str::to_owned)),
        "release": system::text(system, "/etc/starfish-release"),
        "appDir": app_dir,
    })
}

/// Removes every trace of Splendid outside its package: the Home mount, the boot hook, the state
/// directory, the snapshot, logs and volatile files. Used by `uninstall --purge` and by the
/// reaper after the package was removed from the Homebrew Channel.
pub fn purge(system: &impl System) -> Result<()> {
    let mut errors = vec![];
    if let Ok(Some(config)) = home::load(system)
        && let Err(e) = home::Home::new(system).restore(&config)
    {
        errors.push(e);
    } else {
        let _ = home::Home::new(system).release_block();
    }
    if let Err(e) = remove_hook(system) {
        errors.push(e);
    }
    for path in [STATE, LKG_DIR, RUN] {
        if let Err(e) = system::remove_tree(system, path) {
            errors.push(format!("{path}: {e}"));
        }
    }
    let _ = system::remove_tree(system, "/media/developer/splendid");
    for log in [BOOT_LOG.to_owned(), format!("{BOOT_LOG}.old")] {
        let _ = system::remove(system, log);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}
