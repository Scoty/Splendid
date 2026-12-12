//! Bounded access to the TV: commands with deadlines and output caps, luna calls through
//! `luna-send`, and atomic file writes. Everything goes through [`System`] so tests can run the
//! real logic against a temporary root directory and scripted service replies.
//!
//! Ported from ecklf/lg-luma `tv-helper/src/system.rs` (MIT, Copyright (c) 2026 Luma
//! contributors) with additions for the safety net (uptime, signals).
use crate::Result;
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub success: bool,
}

pub trait System {
    /// Maps an absolute TV path onto the filesystem this system works on.
    fn path(&self, path: &Path) -> PathBuf;
    fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
        limit: usize,
    ) -> Result<Output>;
    fn pause(&self) {
        thread::sleep(Duration::from_secs(1));
    }
    /// A short wait while polling for an answer.
    fn nap(&self, ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }
    /// SIGTERM (or SIGKILL when `hard`) one validated process.
    fn signal(&self, pid: u32, hard: bool) -> Result<()>;
    /// SIGUSR1 to the launcher running as Home: SAM relaunched it, so it raises its window
    /// (`src/lifecycle.rs`). Only for a launcher that announced it takes the signal: SIGUSR1's
    /// default action would end it.
    fn relaunch(&self, pid: u32) -> Result<()>;
    /// Sets one thread's nice value (`setpriority` on its thread id).
    fn renice(&self, tid: u32, nice: i32) -> Result<()>;
    fn uid(&self) -> u32;
    /// Wall-clock seconds since 1970.
    fn now_s(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }
    /// Milliseconds since boot, including suspended time (`/proc/uptime`).
    fn uptime_ms(&self) -> u64
    where
        Self: Sized,
    {
        read(self, "/proc/uptime", 256)
            .ok()
            .and_then(|bytes| {
                String::from_utf8_lossy(&bytes)
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<f64>().ok())
            })
            .map_or(0, |seconds| (seconds * 1000.) as u64)
    }
}

pub struct Tv;

#[cfg(unix)]
unsafe extern "C" {
    fn geteuid() -> u32;
    fn kill(pid: i32, signal: i32) -> i32;
}

impl System for Tv {
    fn path(&self, path: &Path) -> PathBuf {
        path.into()
    }
    fn run(
        &self,
        program: &str,
        args: &[String],
        timeout: Duration,
        limit: usize,
    ) -> Result<Output> {
        run_bounded(program, args, timeout, limit)
    }
    fn signal(&self, pid: u32, hard: bool) -> Result<()> {
        #[cfg(unix)]
        {
            if pid <= 1 || pid > i32::MAX as u32 {
                return Err("Invalid process id".into());
            }
            // SAFETY: signals only a PID selected by the caller's process matcher.
            if unsafe { kill(pid as i32, if hard { 9 } else { 15 }) } == 0
                || std::io::Error::last_os_error().raw_os_error() == Some(3)
            {
                return Ok(());
            }
            Err(std::io::Error::last_os_error().to_string())
        }
        #[cfg(not(unix))]
        {
            let _ = (pid, hard);
            Err("TV signals require Unix".into())
        }
    }
    fn relaunch(&self, pid: u32) -> Result<()> {
        #[cfg(unix)]
        {
            if pid <= 1 || pid > i32::MAX as u32 {
                return Err("Invalid process id".into());
            }
            // SAFETY: kill(2) with SIGUSR1 to a PID the caller checked is the Home launcher.
            if unsafe { kill(pid as i32, libc::SIGUSR1) } == 0 {
                return Ok(());
            }
            Err(std::io::Error::last_os_error().to_string())
        }
        #[cfg(not(unix))]
        {
            let _ = pid;
            Err("TV signals require Unix".into())
        }
    }
    fn renice(&self, tid: u32, nice: i32) -> Result<()> {
        #[cfg(unix)]
        {
            if tid <= 1 || tid > i32::MAX as u32 {
                return Err("Invalid thread id".into());
            }
            // SAFETY: setpriority only changes the scheduling priority of the given thread.
            if unsafe { libc::setpriority(libc::PRIO_PROCESS, tid as libc::id_t, nice) } == 0 {
                return Ok(());
            }
            Err(std::io::Error::last_os_error().to_string())
        }
        #[cfg(not(unix))]
        {
            let _ = (tid, nice);
            Err("TV priorities require Unix".into())
        }
    }
    fn uid(&self) -> u32 {
        #[cfg(unix)]
        {
            // SAFETY: geteuid has no preconditions.
            unsafe { geteuid() }
        }
        #[cfg(not(unix))]
        {
            u32::MAX
        }
    }
}

pub fn root(system: &impl System) -> Result<()> {
    if system.uid() == 0 {
        Ok(())
    } else {
        Err("Run splendid-helper as root".into())
    }
}

/// Each pipe is read independently so stderr cannot deadlock a stdout reader. A shared event
/// loop bounds the combined output and the deadline, then kills and reaps on every path.
pub(crate) enum Pipe {
    Out(Vec<u8>),
    Err(Vec<u8>),
    Closed,
    Failure(String),
}

pub(crate) fn spawn(
    program: &str,
    args: &[String],
) -> Result<(Child, mpsc::Receiver<Pipe>, Vec<thread::JoinHandle<()>>)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let (tx, rx) = mpsc::sync_channel(8);
    let mut threads = vec![];
    for (pipe, stderr) in [
        (
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            false,
        ),
        (
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
            true,
        ),
    ] {
        let tx = tx.clone();
        threads.push(thread::spawn(move || {
            if let Some(mut pipe) = pipe {
                let mut buffer = [0; 4096];
                loop {
                    match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = buffer[..n].to_vec();
                            let message = if stderr {
                                Pipe::Err(chunk)
                            } else {
                                Pipe::Out(chunk)
                            };
                            if tx.send(message).is_err() {
                                return;
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            let _ = tx.send(Pipe::Failure(e.to_string()));
                            break;
                        }
                    }
                }
            }
            let _ = tx.send(Pipe::Closed);
        }));
    }
    Ok((child, rx, threads))
}

pub(crate) fn reap(child: &mut Child, threads: Vec<thread::JoinHandle<()>>) {
    let _ = child.kill();
    let _ = child.wait();
    for t in threads {
        let _ = t.join();
    }
}

pub fn run_bounded(
    program: &str,
    args: &[String],
    timeout: Duration,
    limit: usize,
) -> Result<Output> {
    let (mut child, rx, threads) = spawn(program, args)?;
    let deadline = Instant::now() + timeout;
    let mut stdout = vec![];
    let mut stderr = vec![];
    let mut closed = 0;
    let result = (|| {
        while closed < 2 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("{program}: timed out"));
            }
            match rx
                .recv_timeout(remaining)
                .map_err(|_| format!("{program}: timed out"))?
            {
                Pipe::Out(bytes) => stdout.extend(bytes),
                Pipe::Err(bytes) => stderr.extend(bytes),
                Pipe::Closed => closed += 1,
                Pipe::Failure(e) => return Err(e),
            }
            if stdout.len() + stderr.len() > limit {
                return Err(format!("{program}: output limit exceeded"));
            }
        }
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                return Ok(Output {
                    stdout,
                    stderr,
                    success: status.success(),
                });
            }
            if Instant::now() >= deadline {
                return Err(format!("{program}: timed out"));
            }
            thread::sleep(Duration::from_millis(5));
        }
    })();
    drop(rx);
    reap(&mut child, threads);
    result
}

pub fn command(system: &impl System, program: &str, args: &[&str]) -> Result<()> {
    let result = system.run(
        program,
        &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        Duration::from_secs(8),
        2 * 1024 * 1024,
    )?;
    if result.success {
        Ok(())
    } else {
        Err(format!(
            "{program}: {}",
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(480)
                .collect::<String>()
        ))
    }
}

/// One luna call as root (`luna-send -n 1`), bounded to 4 s on the bus and 8 s overall.
pub fn luna(system: &impl System, service: &str, method: &str, payload: &Value) -> Result<Value> {
    let uri = format!("luna://{service}/{method}");
    let result = system.run(
        "/usr/bin/luna-send",
        &[
            "-n".into(),
            "1".into(),
            "-w".into(),
            "4000".into(),
            uri.clone(),
            payload.to_string(),
        ],
        Duration::from_secs(8),
        2 * 1024 * 1024,
    )?;
    if !result.success {
        return Err(format!(
            "{uri}: {}",
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .take(480)
                .collect::<String>()
        ));
    }
    let reply: Value =
        serde_json::from_slice(&result.stdout).map_err(|e| format!("{uri}: invalid JSON: {e}"))?;
    if !reply.is_object() || !reply["returnValue"].is_boolean() {
        return Err(format!("{uri}: invalid reply"));
    }
    Ok(reply)
}

/// A best-effort on-screen notice. Failures are ignored: a toast must never block recovery.
pub fn toast(system: &impl System, message: &str) {
    let _ = luna(
        system,
        "com.webos.notification",
        "createToast",
        &serde_json::json!({"sourceId": crate::APP, "message": message}),
    );
}

/// Opens for reading without following a symlink in the last component and without blocking on
/// a FIFO: the supervisor (root) reads files that unprivileged processes can create.
pub fn open_read(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    options.open(path)
}

pub fn read(system: &impl System, path: impl AsRef<Path>, limit: usize) -> Result<Vec<u8>> {
    let file = open_read(&system.path(path.as_ref()))
        .map_err(|e| format!("{}: {e}", path.as_ref().display()))?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        // /proc files report size 0, so only regular files with a real size are rejected here.
        if !(metadata.is_file() && metadata.len() == 0) {
            return Err("File size/type limit exceeded".into());
        }
    }
    let mut bytes = vec![];
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err("File size limit exceeded".into());
    }
    Ok(bytes)
}

pub fn text(system: &impl System, path: impl AsRef<Path>) -> Option<String> {
    read(system, path, 64 * 1024)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
}

pub fn json(system: &impl System, path: impl AsRef<Path>) -> Result<Value> {
    serde_json::from_slice(&read(system, path, 1024 * 1024)?).map_err(|e| e.to_string())
}

/// Owner of a path, not following a link.
pub fn owner(system: &impl System, path: impl AsRef<Path>) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(system.path(path.as_ref()))
            .ok()
            .map(|m| m.uid())
    }
    #[cfg(not(unix))]
    {
        let _ = (system, path);
        None
    }
}

/// A small text file (trimmed) and its owner, read like [`read`]: no link followed, no FIFO
/// waited on. The owner comes from the opened file, so it is the file that was read.
pub fn text_and_owner(system: &impl System, path: impl AsRef<Path>) -> Option<(String, u32)> {
    let file = open_read(&system.path(path.as_ref())).ok()?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > 64 * 1024 {
        return None;
    }
    #[cfg(unix)]
    let uid = std::os::unix::fs::MetadataExt::uid(&metadata);
    #[cfg(not(unix))]
    let uid = 0;
    let mut bytes = vec![];
    file.take(64 * 1024).read_to_end(&mut bytes).ok()?;
    Some((String::from_utf8_lossy(&bytes).trim().to_owned(), uid))
}

/// Total and free bytes of the filesystem that holds `path` (`statvfs`); free counts what an
/// unprivileged process may use.
pub fn space(system: &impl System, path: impl AsRef<Path>) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path =
            std::ffi::CString::new(system.path(path.as_ref()).as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs writes only into the zeroed struct it is given.
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut stat) } != 0 {
            return None;
        }
        let unit = stat.f_frsize as u64;
        let total = (stat.f_blocks as u64).checked_mul(unit)?;
        let free = (stat.f_bavail as u64).checked_mul(unit)?;
        (total > 0).then_some((total, free.min(total)))
    }
    #[cfg(not(unix))]
    {
        let _ = (system, path);
        None
    }
}

pub fn exists(system: &impl System, path: impl AsRef<Path>) -> bool {
    fs::symlink_metadata(system.path(path.as_ref())).is_ok()
}

/// Atomic replace: a private temporary file in the same directory, fsync, rename.
pub fn write(system: &impl System, path: impl AsRef<Path>, bytes: &[u8], mode: u32) -> Result<()> {
    write_owned(system, path, bytes, mode, None)
}

/// [`write`], with the new file given to `owner` (uid, gid) through its descriptor before the
/// rename: in a directory someone else owns, a chown by path afterwards could be redirected.
pub fn write_owned(
    system: &impl System,
    path: impl AsRef<Path>,
    bytes: &[u8],
    mode: u32,
    owner: Option<(u32, u32)>,
) -> Result<()> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let destination = system.path(path.as_ref());
    let name = destination
        .file_name()
        .ok_or("Invalid destination")?
        .to_string_lossy();
    let tmp = destination.with_file_name(format!(
        ".{name}.new-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    let mut file = options
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    let result = (|| {
        file.write_all(bytes)?;
        #[cfg(unix)]
        if let Some((uid, gid)) = owner {
            std::os::unix::fs::fchown(&file, Some(uid), Some(gid))?;
        }
        #[cfg(not(unix))]
        let _ = owner;
        file.sync_all()?;
        fs::rename(&tmp, &destination)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| e.to_string())
}

pub fn write_json(
    system: &impl System,
    path: impl AsRef<Path>,
    value: &impl serde::Serialize,
) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    write(system, path, &bytes, 0o644)
}

/// Appends one line (O_APPEND), creating the file. Used for small logs and journals.
pub fn append(system: &impl System, path: impl AsRef<Path>, line: &str) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options
        .open(system.path(path.as_ref()))
        .map_err(|e| e.to_string())?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Not a regular file".into());
    }
    file.write_all(line.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .map_err(|e| e.to_string())
}

pub fn remove(system: &impl System, path: impl AsRef<Path>) -> Result<()> {
    match fs::remove_file(system.path(path.as_ref())) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn remove_tree(system: &impl System, path: impl AsRef<Path>) -> Result<()> {
    let path = system.path(path.as_ref());
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&path).map_err(|e| e.to_string()),
        Ok(_) => fs::remove_file(&path).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// A file's identity (device, inode), through links: a running program's `/proc/<pid>/exe`
/// keeps the identity of the file it was started from, even once that file was replaced.
pub fn file_id(system: &impl System, path: impl AsRef<Path>) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(system.path(path.as_ref()))
            .ok()
            .map(|m| (m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = (system, path);
        None
    }
}

pub fn same_file(system: &impl System, a: impl AsRef<Path>, b: impl AsRef<Path>) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (
            fs::metadata(system.path(a.as_ref())),
            fs::metadata(system.path(b.as_ref())),
        ) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (system, a, b);
        false
    }
}

pub fn mkdir(system: &impl System, path: impl AsRef<Path>) -> Result<()> {
    let path = system.path(path.as_ref());
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_dir() => return Ok(()),
        Ok(_) => return Err(format!("{}: expected a real directory", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    fs::create_dir_all(path).map_err(|e| e.to_string())
}

pub fn chmod(system: &impl System, path: impl AsRef<Path>, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(system.path(path.as_ref()), fs::Permissions::from_mode(mode))
            .map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = (system, path, mode);
        Ok(())
    }
}

pub fn link(
    system: &impl System,
    source: impl AsRef<Path>,
    target: impl AsRef<Path>,
) -> Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(system.path(source.as_ref()), system.path(target.as_ref()))
            .map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = (system, source, target);
        Err("TV symlinks require Unix".into())
    }
}

/// Mount table entries `(root, mount point)` from `/proc/self/mountinfo`.
pub fn mounts(system: &impl System) -> Result<Vec<(String, String)>> {
    Ok(
        String::from_utf8(read(system, "/proc/self/mountinfo", 4 * 1024 * 1024)?)
            .map_err(|e| e.to_string())?
            .lines()
            .filter_map(|line| {
                let fields: Vec<_> = line.split_whitespace().collect();
                (fields.len() > 4).then(|| (unescape(fields[3]), unescape(fields[4])))
            })
            .collect(),
    )
}

fn unescape(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}

/// Process ids with their argv and resolved executable, read from `/proc`.
pub fn processes(system: &impl System) -> Vec<(u32, Vec<String>, Option<PathBuf>)> {
    let Ok(entries) = fs::read_dir(system.path(Path::new("/proc"))) else {
        return vec![];
    };
    let mut list = vec![];
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|pid| *pid > 1 && *pid <= i32::MAX as u32)
        else {
            continue;
        };
        let proc = format!("/proc/{pid}");
        let Ok(bytes) = read(system, format!("{proc}/cmdline"), 64 * 1024) else {
            continue;
        };
        let args = bytes
            .split(|b| *b == 0)
            .filter(|b| !b.is_empty())
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .collect();
        let exe = fs::read_link(system.path(Path::new(&format!("{proc}/exe")))).ok();
        list.push((pid, args, exe));
    }
    list.sort_by_key(|(pid, ..)| *pid);
    list
}

/// Every process's executable (`/proc/<pid>/exe`), by pid: one `readlink` a process. Finding the
/// launchers needs no more, and [`processes`] costs about four times as much a look: each command
/// line is copied out of that process's memory. Processes whose executable cannot be read (kernel
/// threads, ones that just ended) are left out.
pub fn executables(system: &impl System) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(system.path(Path::new("/proc"))) else {
        return vec![];
    };
    let mut list: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|pid| *pid > 1 && *pid <= i32::MAX as u32)?;
            let exe = fs::read_link(system.path(Path::new(&format!("/proc/{pid}/exe")))).ok()?;
            Some((pid, exe))
        })
        .collect();
    list.sort_by_key(|(pid, _)| *pid);
    list
}

/// The pids in `list` (see [`executables`]) that run `exe`, copies started before it was
/// replaced included (the kernel adds " (deleted)" to their link).
pub fn running(list: &[(u32, PathBuf)], exe: &Path) -> Vec<u32> {
    list.iter()
        .filter(|(_, path)| {
            Path::new(path.to_str().unwrap_or("").trim_end_matches(" (deleted)")) == exe
        })
        .map(|(pid, _)| *pid)
        .collect()
}

/// The thread ids of process `pid` (`/proc/<pid>/task`), the process itself when the list cannot
/// be read.
pub fn threads(system: &impl System, pid: u32) -> Vec<u32> {
    let mut tids: Vec<u32> = fs::read_dir(system.path(Path::new(&format!("/proc/{pid}/task"))))
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.file_name().to_str()?.parse().ok())
                .filter(|tid| *tid > 1 && *tid <= i32::MAX as u32)
                .collect()
        })
        .unwrap_or_default();
    if tids.is_empty() {
        tids.push(pid);
    }
    tids.sort_unstable();
    tids
}

/// A thread's nice value, from field 19 of `/proc/<pid>/task/<tid>/stat`.
pub fn nice(system: &impl System, pid: u32, tid: u32) -> Option<i32> {
    let stat = text(system, format!("/proc/{pid}/task/{tid}/stat"))?;
    // The command name (field 2) is in parentheses and may hold spaces: count after its end.
    stat.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(16)?
        .parse()
        .ok()
}
