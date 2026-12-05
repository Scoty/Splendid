//! Splendid's companion apps, Splendid Player and the web player, installed on request from the
//! GitHub release they were published with.
//!
//! The launcher's own package carries `packages.json`, written by the release build: for each
//! companion app the exact file URL, its size and its SHA-256. The helper downloads only from this
//! repository's releases, refuses any byte stream that does not match, and installs the file with
//! appinstalld (root). The catalog is as trustworthy as the helper binary next to it: both come
//! from the same package.
//!
//! Progress goes to [`PROGRESS`] (world-readable), where Settings reads it. The apps Splendid
//! installed are recorded in [`INSTALLED`] so that removing Splendid can remove them too.
use crate::{
    ROOTS, RUN, Result, agent,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, io::Read, time::Duration};

pub const PLAYER: &str = "uk.scoty.splendid.player";
pub const WEB_PLAYER: &str = "uk.scoty.splendid.webplayer";
/// The only apps this module ever installs or removes.
pub const IDS: [&str; 2] = [PLAYER, WEB_PLAYER];
/// The catalog file inside the launcher's app directory.
pub const CATALOG: &str = "packages.json";
pub const PROGRESS: &str = "/var/run/splendid/packages.json";
/// Ids of the companion apps Splendid installed, one per line.
pub const INSTALLED: &str = "/var/lib/splendid/packages-installed";
const RELEASES: &str = "https://github.com/Scoty/Splendid/releases/download/";
const MAX_SIZE: u64 = 128 * 1024 * 1024;
const TEMP: &str = "/media/developer/temp";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Package {
    pub id: String,
    pub title: String,
    pub version: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct Catalog {
    packages: Vec<Package>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Progress {
    /// downloading, installing, installed or error.
    pub state: String,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default)]
    pub at: u64,
}

/// Downloads one package, reporting the bytes received so far.
pub type Fetch<'a> = dyn FnMut(&Package, &mut dyn FnMut(u64)) -> Result<Vec<u8>> + 'a;

fn safe_name(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 128
        && !part.starts_with('.')
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

pub fn validate(package: &Package) -> Result<()> {
    if !IDS.contains(&package.id.as_str()) {
        return Err(format!("Unknown companion app {:?}", package.id));
    }
    let version_ok = !package.version.is_empty()
        && package.version.len() <= 32
        && package
            .version
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    let path = package.url.strip_prefix(RELEASES).unwrap_or("");
    let url_ok = match path.split_once('/') {
        Some((tag, file)) => safe_name(tag) && safe_name(file) && file.ends_with(".ipk"),
        None => false,
    };
    if !version_ok
        || !url_ok
        || !splendid_protocol::valid_sha256(&package.sha256)
        || package.size == 0
        || package.size > MAX_SIZE
        || package.title.is_empty()
        || package.title.len() > 64
    {
        return Err(format!("Invalid catalog entry for {}", package.id));
    }
    Ok(())
}

/// The companion apps this Splendid build was released with.
pub fn catalog(system: &impl System, app_dir: &str) -> Result<Vec<Package>> {
    let bytes = system::read(system, format!("{app_dir}/{CATALOG}"), 64 * 1024)
        .map_err(|_| "This Splendid build has no companion app catalog".to_owned())?;
    let catalog: Catalog = serde_json::from_slice(&bytes).map_err(|e| format!("{CATALOG}: {e}"))?;
    for package in &catalog.packages {
        validate(package)?;
    }
    Ok(catalog.packages)
}

/// The installed version of a companion app.
pub fn installed_version(system: &impl System, id: &str) -> Option<String> {
    ROOTS.iter().find_map(|root| {
        let info = system::json(system, format!("{root}/{id}/appinfo.json")).ok()?;
        (info["id"] == id).then(|| info["version"].as_str().map(str::to_owned))?
    })
}

pub fn board(system: &impl System) -> BTreeMap<String, Progress> {
    system::read(system, PROGRESS, 64 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn set(system: &impl System, id: &str, progress: Option<Progress>) {
    let mut board = board(system);
    match progress {
        Some(p) => board.insert(id.to_owned(), p),
        None => board.remove(id),
    };
    let _ = system::mkdir(system, RUN);
    let _ = system::write_json(system, PROGRESS, &board);
}

/// Another install still running (its process is alive).
fn busy(system: &impl System) -> Option<String> {
    let me = std::process::id();
    board(system).into_iter().find_map(|(id, p)| {
        let pid = p.pid?;
        (matches!(p.state.as_str(), "downloading" | "installing")
            && pid != me
            && system::exists(system, format!("/proc/{pid}")))
        .then_some(id)
    })
}

fn recorded(system: &impl System) -> Vec<String> {
    system::text(system, INSTALLED)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|id| IDS.contains(id))
        .map(str::to_owned)
        .collect()
}

fn record(system: &impl System, id: &str, installed: bool) -> Result<()> {
    let mut ids = recorded(system);
    ids.retain(|i| i != id);
    if installed {
        ids.push(id.to_owned());
    }
    if ids.is_empty() {
        return system::remove(system, INSTALLED);
    }
    system::mkdir(system, crate::STATE)?;
    system::write(
        system,
        INSTALLED,
        format!("{}\n", ids.join("\n")).as_bytes(),
        0o644,
    )
}

/// The downloaded bytes are exactly the catalog's file.
pub fn verify(package: &Package, bytes: &[u8]) -> Result<()> {
    if bytes.len() as u64 != package.size {
        return Err(format!(
            "Download of {} has {} bytes, expected {}",
            package.title,
            bytes.len(),
            package.size
        ));
    }
    let actual = format!("{:x}", Sha256::digest(bytes));
    if actual != package.sha256.to_ascii_lowercase() {
        return Err(format!("Checksum mismatch for {}", package.title));
    }
    if !bytes.starts_with(b"!<arch>\n") {
        return Err(format!("{} is not an IPK", package.title));
    }
    Ok(())
}

/// Downloads, verifies and installs one companion app, reporting progress on the board.
pub fn install(system: &impl System, id: &str, fetch: &mut Fetch<'_>) -> Result<Value> {
    let app_dir = crate::app_dir(system).ok_or("Splendid is not installed")?;
    let package = catalog(system, &app_dir)?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("{id} is not part of this Splendid build"))?;
    if let Some(other) = busy(system) {
        return Err(format!("{other} is still being installed"));
    }
    let pid = std::process::id();
    let progress = |state: &str, done: u64, error: Option<String>| Progress {
        state: state.into(),
        done,
        total: package.size,
        version: Some(package.version.clone()),
        error,
        pid: Some(pid),
        at: system.now_s(),
    };
    set(system, id, Some(progress("downloading", 0, None)));
    let result: Result<Value> = (|| {
        let mut last = 0u64;
        let bytes = fetch(&package, &mut |done| {
            let now = system.uptime_ms();
            if now.saturating_sub(last) >= 500 {
                last = now;
                set(system, id, Some(progress("downloading", done, None)));
            }
        })?;
        verify(&package, &bytes)?;
        set(system, id, Some(progress("installing", package.size, None)));
        system::mkdir(system, TEMP)?;
        let file = format!("{TEMP}/splendid-{id}-{pid}.ipk");
        system::write(system, &file, &bytes, 0o644)?;
        let installed = agent::install_ipk(system, &file);
        let _ = system::remove(system, &file);
        installed?;
        record(system, id, true)?;
        Ok(json!({"installed": id, "version": package.version}))
    })();
    match &result {
        Ok(_) => set(system, id, Some(progress("installed", package.size, None))),
        Err(e) => set(system, id, Some(progress("error", 0, Some(e.clone())))),
    }
    result
}

/// Removes a companion app (any of the two, whoever installed it).
pub fn remove(system: &impl System, id: &str) -> Result<Value> {
    if !IDS.contains(&id) {
        return Err(format!("Unknown companion app {id:?}"));
    }
    if installed_version(system, id).is_some() {
        let reply = system::luna(
            system,
            "com.webos.appInstallService",
            "dev/remove",
            &json!({"id": id}),
        )?;
        crate::accepted(reply)?;
    }
    record(system, id, false)?;
    set(system, id, None);
    Ok(json!({"removed": id}))
}

/// The installed companion apps whose version differs from this build's catalog.
pub fn outdated(system: &impl System, app_dir: &str) -> Vec<Package> {
    catalog(system, app_dir)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| installed_version(system, &p.id).is_some_and(|v| v != p.version))
        .collect()
}

/// Brings every installed companion app to this build's version (after a launcher update).
pub fn sync(system: &impl System, fetch: &mut Fetch<'_>) -> Result<Value> {
    let app_dir = crate::app_dir(system).ok_or("Splendid is not installed")?;
    let mut updated = vec![];
    let mut errors = vec![];
    for package in outdated(system, &app_dir) {
        match install(system, &package.id, fetch) {
            Ok(_) => updated.push(package.id),
            Err(e) => errors.push(format!("{}: {e}", package.id)),
        }
    }
    if errors.is_empty() {
        Ok(json!({"updated": updated}))
    } else {
        Err(errors.join("; "))
    }
}

/// Removes the companion apps Splendid installed (Splendid itself is being removed).
pub fn remove_installed(system: &impl System) {
    for id in recorded(system) {
        if installed_version(system, &id).is_some() {
            let _ = system::luna(
                system,
                "com.webos.appInstallService",
                "dev/remove",
                &json!({"id": id}),
            );
        }
    }
    let _ = system::remove(system, INSTALLED);
}

/// The catalog, what is installed and any progress, for `splendidctl package list`.
pub fn list(system: &impl System) -> Result<Value> {
    let app_dir = crate::app_dir(system).ok_or("Splendid is not installed")?;
    let board = board(system);
    let packages: Vec<Value> = catalog(system, &app_dir)?
        .into_iter()
        .map(|p| {
            json!({
                "id": p.id,
                "title": p.title,
                "version": p.version,
                "size": p.size,
                "installed": installed_version(system, &p.id),
                "progress": board.get(&p.id),
            })
        })
        .collect();
    Ok(json!({"packages": packages}))
}

/// Downloads from GitHub over HTTPS (redirects to GitHub's file host included), at most the
/// catalog's size. The bytes are verified afterwards; the host only has to deliver them.
pub fn download(package: &Package, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .https_only(true)
        .max_redirects(5)
        .user_agent("Splendid")
        .build()
        .into();
    let mut response = agent
        .get(&package.url)
        .call()
        .map_err(|e| format!("Download: {e}"))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(if status == 404 {
            format!("{} is not published for this build yet", package.title)
        } else {
            format!("Download: HTTP {status}")
        });
    }
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(package.size + 1)
        .reader();
    let mut bytes = Vec::with_capacity(package.size as usize);
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = reader
            .read(&mut chunk)
            .map_err(|e| format!("Download: {e}"))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if bytes.len() as u64 > package.size {
            return Err(format!("Download of {} is too large", package.title));
        }
        progress(bytes.len() as u64);
    }
    Ok(bytes)
}
