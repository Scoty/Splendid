use crate::model::Preferences;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Opens `path` for writing without following a link planted at it, without waiting on a FIFO,
/// and refuses a file that has other names (a hard link). As Home the launcher runs as root and
/// writes into folders others can write, such as the safety net's inbox. With `append` writes go
/// to the end; the caller empties the file with `set_len(0)` when it wants a fresh one.
pub fn open_for_write(path: &Path, append: bool) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.create(true);
    if append {
        options.append(true);
    } else {
        options.write(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o644);
        #[cfg(feature = "webos")]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    #[cfg(unix)]
    let links = std::os::unix::fs::MetadataExt::nlink(&metadata);
    #[cfg(not(unix))]
    let links = 1;
    if !metadata.is_file() || links > 1 {
        return Err(std::io::Error::other(format!(
            "{}: not a plain file of its own",
            path.display()
        )));
    }
    Ok(file)
}

/// Replaces a file's contents in place, through [`open_for_write`].
pub fn write_file(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = open_for_write(path, false)?;
    file.set_len(0)?;
    file.write_all(bytes.as_ref())
}

/// The owner a file root writes in `folder` should have: the folder's own, when it belongs to
/// someone else. Home (root) and the app (its own user) share one settings folder, the app
/// user's, and the app must still be able to read and replace what Home saved there.
pub fn shared_owner(folder: &Path) -> Option<(u32, u32)> {
    #[cfg(all(unix, feature = "webos"))]
    {
        use std::os::unix::fs::MetadataExt;
        if unsafe { libc::geteuid() } != 0 {
            return None;
        }
        let metadata = fs::symlink_metadata(folder).ok()?;
        (metadata.is_dir() && metadata.uid() != 0).then(|| (metadata.uid(), metadata.gid()))
    }
    #[cfg(not(all(unix, feature = "webos")))]
    {
        let _ = folder;
        None
    }
}

/// Replaces `path` with `bytes` all at once, without following a link planted in its folder: a
/// temporary file under a name nobody else has, synced, given the folder's owner when root
/// writes into the app user's folder ([`shared_owner`]), then renamed over `path` (a link there
/// is replaced, not followed). `mode` is the new file's.
pub fn replace_file(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no file name"))?;
    let temporary = folder.join(format!(
        ".{}.{}-{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = fs::OpenOptions::new();
    // create_new: never an existing file, and never through a link (O_EXCL does not follow).
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options.open(&temporary)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        #[cfg(unix)]
        if let Some((uid, gid)) = shared_owner(folder) {
            std::os::unix::fs::fchown(&file, Some(uid), Some(gid))?;
        }
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Reads a plain file of at most `limit` bytes, never through a link (as root, the settings
/// folder belongs to the app user) and never waiting on a FIFO.
pub fn read_file(path: &Path, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(all(unix, feature = "webos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other(format!(
            "{}: not a plain file",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other(format!(
            "{}: too large",
            path.display()
        )));
    }
    Ok(bytes)
}

/// Settings files are small; this is far above any real one.
const PREFERENCES_MAX: u64 = 8 * 1024 * 1024;

pub fn default_path(webos: bool) -> Result<PathBuf, String> {
    if webos {
        #[cfg(all(feature = "webos", unix))]
        return tv_path();
        #[cfg(not(all(feature = "webos", unix)))]
        return Err("TV storage requires a webOS build".into());
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .ok_or("Set HOME, XDG_CONFIG_HOME or --preferences for native preferences")?;
    Ok(base.join("splendid-native/preferences.json"))
}

#[cfg(all(feature = "webos", unix))]
fn tv_path() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let legacy = executable.with_file_name("preferences.json");
    let id = crate::platform::APP_ID;
    // These volumes persist across boots. The app-specific directory also
    // survives replacement of the installed payload on an ordinary update.
    // Production native jails expose internal storage instead of developer.
    let developer = PathBuf::from("/media/developer")
        .join(id)
        .join("preferences.json");
    let shared_developer = PathBuf::from("/media/developer/temp")
        .join(id)
        .join("preferences.json");
    let internal = PathBuf::from("/media/internal")
        .join(format!(".{id}"))
        .join("preferences.json");
    let candidates = if executable.starts_with("/media/cryptofs") {
        [internal, developer, shared_developer]
    } else {
        [developer, shared_developer, internal]
    };
    choose(&candidates, unsafe { libc::geteuid() }, &legacy)
}

/// The settings files kept in the settings folder, which move together.
#[cfg(all(feature = "webos", unix))]
const SETTINGS_FILES: [&str; 3] = [
    "preferences.json",
    "preferences.weather.json",
    "ha-auth.json",
];

/// Picks the settings file among `candidates` (preferences.json in each possible folder) for a
/// process running as `euid`.
///
/// As Home, Splendid runs as root; opened as an app, it runs as the app's own user, which can't
/// use a folder root made. Each used to keep a folder of its own, so a setting changed in one was
/// missing in the other. Now root takes the app user's folder whenever one exists (and writes
/// there as that user, see [`replace_file`]); its own older folder's newer settings move in once
/// and its files there are renamed `*.moved`, so nothing reads them again.
#[cfg(all(feature = "webos", unix))]
pub(crate) fn choose(candidates: &[PathBuf], euid: u32, legacy: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

    let owner = |path: &Path| {
        let metadata = fs::symlink_metadata(path.parent()?).ok()?;
        metadata.is_dir().then(|| metadata.uid())
    };
    // The app user's folder first (root shares it), then one that already has settings (do not
    // restart with fresh ones because another folder became writable), then the given order.
    let mut ordered: Vec<&PathBuf> = candidates.iter().collect();
    ordered.sort_by_key(|path| {
        let shared = euid == 0 && owner(path).is_some_and(|uid| uid != 0);
        (!shared, !path.exists())
    });
    let mut failures = Vec::new();
    for path in ordered {
        let directory = path.parent().ok_or("Invalid TV storage directory")?;
        // Create only this app's leaf, not a missing system mount hierarchy.
        let created = fs::DirBuilder::new().mode(0o700).create(directory);
        if let Err(error) = created
            && error.kind() != std::io::ErrorKind::AlreadyExists
        {
            failures.push(format!("{}: {error}", directory.display()));
            continue;
        }
        let metadata = match fs::symlink_metadata(directory) {
            Ok(metadata) => metadata,
            Err(error) => {
                failures.push(format!("{}: {error}", directory.display()));
                continue;
            }
        };
        // Never a link. Another user's folder only for root, which can't be locked out of it
        // and writes there as that user; the app user can't use root's folder.
        if !metadata.is_dir() || (metadata.uid() != euid && euid != 0) {
            failures.push(format!(
                "{} is not owned by the app user",
                directory.display()
            ));
            continue;
        }
        let probe = directory.join(format!(".write-probe-{}", std::process::id()));
        let writable = (|| {
            use std::io::Write;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&probe)?;
            let result = file
                .write_all(b"Splendid storage probe")
                .and_then(|_| file.sync_all());
            drop(file);
            // Only remove a probe that this process created successfully.
            let cleanup = fs::remove_file(&probe);
            result.and(cleanup)
        })();
        if let Err(error) = writable {
            failures.push(format!("{}: {error}", directory.display()));
            continue;
        }
        if euid == 0 && metadata.uid() != 0 {
            move_in_roots_settings(candidates, path);
        }
        if !path.exists() {
            import_legacy(legacy, path)?;
        }
        eprintln!("Splendid persistent storage: {}", directory.display());
        return Ok(path.clone());
    }
    Err(format!(
        "No writable persistent TV storage found: {}",
        failures.join("; ")
    ))
}

/// Root is about to use the app user's folder for `chosen`: settings root saved in a folder of
/// its own move in when they are newer (or the shared folder has none), and root's copies are
/// renamed `*.moved` either way, so root, the app and the helper all read one set.
#[cfg(all(feature = "webos", unix))]
fn move_in_roots_settings(candidates: &[PathBuf], chosen: &Path) {
    use std::os::unix::fs::MetadataExt;
    let Some(shared) = chosen.parent() else {
        return;
    };
    let modified = |path: &Path| fs::symlink_metadata(path).and_then(|m| m.modified()).ok();
    for candidate in candidates {
        let Some(folder) = candidate.parent().filter(|folder| *folder != shared) else {
            continue;
        };
        let roots = fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && m.uid() == 0);
        if !roots {
            continue;
        }
        for name in SETTINGS_FILES {
            let old = folder.join(name);
            let Some(old_time) = modified(&old) else {
                continue;
            };
            let new = shared.join(name);
            if modified(&new).is_none_or(|time| time < old_time) {
                let Ok(bytes) = read_file(&old, PREFERENCES_MAX) else {
                    continue;
                };
                if let Err(error) = replace_file(&new, &bytes, 0o600) {
                    eprintln!("Splendid settings move {}: {error}", old.display());
                    continue;
                }
                eprintln!(
                    "Splendid settings moved from {} to {}",
                    old.display(),
                    new.display()
                );
            }
            let _ = fs::rename(&old, folder.join(format!("{name}.moved")));
        }
    }
}

/// Imports the settings an old build kept beside the executable, from THIS installation only
/// (never browser storage or another app ID's preferences).
#[cfg(all(feature = "webos", unix))]
fn import_legacy(legacy: &Path, path: &Path) -> Result<(), String> {
    match fs::read(legacy) {
        Ok(bytes) => {
            let mut preferences: Preferences = serde_json::from_slice(&bytes).map_err(|e| {
                format!(
                    "Existing preferences {} could not be read: {e}",
                    legacy.display()
                )
            })?;
            migrate_selection(&bytes, &mut preferences);
            preferences.sanitize();
            save(path, &preferences)?;
            eprintln!(
                "Splendid preferences migrated from {} to {}",
                legacy.display(),
                path.display()
            );
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "Existing preferences {} could not be read: {error}",
                legacy.display()
            ));
        }
    }
    let old_cache = crate::weather_service::cache_path(legacy);
    let cache = crate::weather_service::cache_path(path);
    if !cache.exists()
        && let Some(reading) = crate::weather_service::load_cache(&old_cache)
        && let Err(error) = crate::weather_service::save_cache(&cache, &reading)
    {
        eprintln!("Splendid weather cache migration: {error}");
    }
    Ok(())
}

/// The settings files a hand-over carries (helper/src/hand_over.rs `FILES`).
const HAND_OVER_FILES: [&str; 2] = ["ha-auth.json", "preferences.json"];
/// A hand-over is for the Home that starts right after it; one older than this is left over.
const HAND_OVER_FRESH: std::time::Duration = std::time::Duration::from_secs(600);

/// Settings handed to Home as it starts by the root helper (`splendid-helper hand-over`): what
/// the copy opened as an app that made Splendid Home saved, read through that copy's own view of
/// its folder, which, from LG's jail, may not be the folder Home sees. Taken into the settings
/// folder of `preferences` unless Home already has the same settings or newer ones; Home's own
/// older settings are kept beside as `*.before-hand-over` (unless they were only a first setup
/// not finished yet), so nothing is lost. The hand-over goes either way. Says what was done,
/// for the log; None without a hand-over.
pub fn take_hand_over(dir: &Path, preferences: &Path) -> Option<String> {
    let folder = fs::symlink_metadata(dir).ok()?;
    // Only the helper's own (root's; only root can write the run directory on the TV).
    #[cfg(all(unix, feature = "webos"))]
    let theirs = {
        // Tests make the folder as whoever runs them.
        #[cfg(test)]
        let root = unsafe { libc::geteuid() };
        #[cfg(not(test))]
        let root = 0;
        std::os::unix::fs::MetadataExt::uid(&folder) != root
    };
    #[cfg(not(all(unix, feature = "webos")))]
    let theirs = false;
    if !folder.is_dir() || theirs {
        return Some(format!(
            "{} is not root's folder: left alone",
            dir.display()
        ));
    }
    let outcome = take_handed(dir, preferences);
    for name in HAND_OVER_FILES {
        let _ = fs::remove_file(dir.join(name));
    }
    let _ = fs::remove_dir(dir);
    Some(outcome)
}

fn take_handed(dir: &Path, preferences: &Path) -> String {
    let given_path = dir.join("preferences.json");
    let given = match read_file(&given_path, PREFERENCES_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return format!("no settings in it ({error})"),
    };
    if serde_json::from_slice::<Preferences>(&given).is_err() {
        return "not settings this build can read: ignored".into();
    }
    let modified = |path: &Path| fs::symlink_metadata(path).and_then(|m| m.modified()).ok();
    let given_at = modified(&given_path);
    if let Some(age) = given_at.and_then(|at| at.elapsed().ok())
        && age > HAND_OVER_FRESH
    {
        return format!("left from {} minutes ago: ignored", age.as_secs() / 60);
    }
    let own = match read_file(preferences, PREFERENCES_MAX) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return format!("Home's own settings could not be read ({error}): kept"),
    };
    let unfinished = |bytes: &[u8]| {
        serde_json::from_slice::<serde_json::Value>(bytes)
            .is_ok_and(|value| value["setup_pending"] == true)
    };
    let (how, keep) = match &own {
        None => ("Home had none yet", false),
        Some(own) if *own == given => {
            return "Home's settings are the file the app saved: nothing to take".into();
        }
        Some(_) if modified(preferences) > given_at => {
            return "Home's own settings are newer: kept".into();
        }
        Some(own) if unfinished(own) => ("Home's own were an unfinished first setup", false),
        Some(_) => ("Home's own were older", true),
    };
    let mut kept = vec![];
    // The sign-in first, the preferences that use it last.
    for name in HAND_OVER_FILES {
        let Ok(bytes) = read_file(&dir.join(name), PREFERENCES_MAX) else {
            continue;
        };
        let path = preferences.with_file_name(name);
        if keep && let Ok(old) = read_file(&path, PREFERENCES_MAX) {
            let backup = preferences.with_file_name(format!("{name}.before-hand-over"));
            if let Err(error) = replace_file(&backup, &old, 0o600) {
                return format!("{how}, but {} could not be kept: {error}", path.display());
            }
            kept.push(backup.display().to_string());
        }
        if let Err(error) = replace_file(&path, &bytes, 0o600) {
            return format!(
                "{how}, but {} could not be written: {error}",
                path.display()
            );
        }
    }
    if kept.is_empty() {
        format!("took the settings the app saved ({how})")
    } else {
        format!(
            "took the settings the app saved ({how}; kept as {})",
            kept.join(", ")
        )
    }
}

pub fn load(path: &Path) -> Result<Preferences, String> {
    match read_file(path, PREFERENCES_MAX) {
        Ok(bytes) => {
            let mut preferences: Preferences = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Preferences could not be read: {e}"))?;
            migrate_selection(&bytes, &mut preferences);
            preferences.sanitize();
            preferences.as_read = AsRead::new(&bytes, &preferences);
            // After `as_read`, so what these two change is saved as changed.
            preferences.drop_old_input_names();
            preferences.drop_old_ui_resolution();
            Ok(preferences)
        }
        // No settings file: a first start, which opens the setup.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Preferences {
            setup_pending: true,
            old_input_names_dropped: true,
            ..Preferences::default()
        }),
        Err(e) => Err(format!("Preferences could not be read: {e}")),
    }
}

/// Loads the preferences without ever refusing to start over them. A file this build cannot
/// read (a setting a newer build saved, before a rollback; a file cut short) is copied to
/// `preferences.json.broken` first, and every setting that can still be read is kept. A setting
/// it can't read stays in the file too ([`AsRead`]), for the build that saved it. The note says
/// so, for a toast.
pub fn load_or_recover(path: &Path) -> (Preferences, Option<String>) {
    let error = match load(path) {
        Ok(preferences) => return (preferences, None),
        Err(error) => error,
    };
    eprintln!("Splendid: {error}");
    let Ok(bytes) = read_file(path, PREFERENCES_MAX) else {
        return (
            Preferences {
                old_input_names_dropped: true,
                ..Preferences::default()
            },
            Some("Settings could not be read: Splendid started with its defaults".into()),
        );
    };
    let backup = path.with_extension("json.broken");
    let kept_copy = replace_file(&backup, &bytes, 0o600).is_ok();
    let readable = readable_part(&bytes);
    let kept_in_file = readable.is_some();
    let mut preferences = readable.unwrap_or_default();
    migrate_selection(&bytes, &mut preferences);
    preferences.sanitize();
    preferences.as_read = AsRead::new(&bytes, &preferences);
    preferences.drop_old_input_names();
    preferences.drop_old_ui_resolution();
    let note = if kept_in_file {
        "Some settings could not be read: Splendid uses its defaults for them and keeps them for the version that saved them"
    } else if kept_copy {
        "Some settings could not be read and were reset. The old file is kept as preferences.json.broken"
    } else {
        "Some settings could not be read and were reset"
    };
    (preferences, Some(note.into()))
}

/// The settings of a preferences file that this build can read, one top-level key at a time
/// (unknown keys are ignored by serde; a key whose value no longer fits is left out).
fn readable_part(bytes: &[u8]) -> Option<Preferences> {
    let serde_json::Value::Object(saved) = serde_json::from_slice(bytes).ok()? else {
        return None;
    };
    let mut kept = serde_json::Map::new();
    for (key, value) in saved {
        let mut trial = kept.clone();
        trial.insert(key.clone(), value.clone());
        if serde_json::from_value::<Preferences>(serde_json::Value::Object(trial)).is_ok() {
            kept.insert(key, value);
        }
    }
    serde_json::from_value(serde_json::Value::Object(kept)).ok()
}

/// Top-level settings a build stopped keeping on purpose (a secret moved to a file of its own,
/// say): [`save`] never carries them forward for a newer build.
const RETIRED: [&str; 0] = [];

/// The settings file as this build read it: each top-level entry as saved, and as this build
/// understood it (after `migrate_selection` and `sanitize`). [`save`] writes an entry back as
/// saved while this build still has it as it understood it, so a setting from a newer build (a
/// key this build doesn't know, or a value it can't use, such as a font added later) is there
/// again when that build runs after a rollback or a step back to an older version. A setting
/// changed here is written as changed.
#[derive(Clone, Debug, Default)]
pub struct AsRead {
    saved: serde_json::Map<String, serde_json::Value>,
    understood: serde_json::Map<String, serde_json::Value>,
}

impl AsRead {
    fn new(bytes: &[u8], preferences: &Preferences) -> Self {
        let object = |value| match value {
            Ok(serde_json::Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        };
        Self {
            saved: object(serde_json::from_slice(bytes)),
            understood: object(serde_json::to_value(preferences)),
        }
    }

    /// Puts back into `out` (what this build is about to write) each saved entry it didn't
    /// write or left as it understood it.
    fn keep_in(&self, out: &mut serde_json::Map<String, serde_json::Value>) {
        for (key, saved) in &self.saved {
            if RETIRED.contains(&key.as_str()) {
                continue;
            }
            let unchanged = match out.get(key) {
                None => true,
                Some(now) => self.understood.get(key) == Some(now),
            };
            if unchanged {
                out.insert(key.clone(), saved.clone());
            }
        }
    }
}

pub fn save(path: &Path, preferences: &Preferences) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Could not prepare preferences directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let mut value = serde_json::to_value(preferences)
        .map_err(|e| format!("Could not encode preferences: {e}"))?;
    if let serde_json::Value::Object(out) = &mut value {
        preferences.as_read.keep_in(out);
    }
    let bytes = serde_json::to_vec_pretty(&value)
        .map_err(|e| format!("Could not encode preferences: {e}"))?;
    replace_file(path, &bytes, 0o600)
        .map_err(|e| format!("Could not save preferences {}: {e}", path.display()))
}

/// A missing modern field (not an explicitly empty set) activates one-time migration.
fn migrate_selection(bytes: &[u8], preferences: &mut Preferences) {
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) {
        // Migrate the original five paired presets only if no independent choice was saved.
        if value.get("heading_font").is_none() && value.get("text_font").is_none() {
            let old = value
                .get("font_pair")
                .and_then(|v| v.as_str())
                .unwrap_or("cinema");
            use crate::typography::{HeadingFont as H, TextFont as T};
            let (h, t) = match old {
                "editorial" => (H::Fraunces, T::Inter),
                "geometric" => (H::Unbounded, T::Manrope),
                "classic" | "original" => (H::Inter, T::Inter),
                _ => (H::Archivo, T::Inter),
            };
            preferences.heading_font = h;
            preferences.text_font = t;
        }
    }
    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes)
        && value.get("video_excluded").is_none()
    {
        let permitted = crate::video_catalog::filtered(preferences.video_sources_mask);
        for (i, video) in crate::video_catalog::all().iter().enumerate() {
            if !permitted.contains(&i) {
                preferences.video_excluded.insert(video.id.clone());
            }
        }
    }
}

#[cfg(all(test, feature = "webos", unix))]
mod tests {
    use super::*;
    use crate::weather_phrases::GreetingStyle;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    /// The app user's uid in these tests (any uid but root's).
    const APP: u32 = 4242;

    /// A fresh folder with a root-owned settings folder and an app-owned one, or None when the
    /// tests can't give files another owner (only root can, as on the TV).
    fn folders(name: &str) -> Option<(PathBuf, PathBuf, PathBuf)> {
        if unsafe { libc::geteuid() } != 0 {
            eprintln!("skipped: needs root to give files another owner");
            return None;
        }
        let base = std::env::temp_dir().join(format!("splendid-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let roots = base.join("root");
        let apps = base.join("app");
        fs::create_dir_all(&roots).unwrap();
        fs::create_dir_all(&apps).unwrap();
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::chown(&apps, Some(APP), Some(APP)).unwrap();
        Some((base, roots, apps))
    }

    fn saved(path: &Path, style: GreetingStyle) {
        let preferences = Preferences {
            greeting_style: style,
            ..Preferences::default()
        };
        save(path, &preferences).unwrap();
    }

    fn age(path: &Path, seconds: u64) {
        let file = fs::OpenOptions::new().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(seconds))
            .unwrap();
    }

    #[test]
    fn home_as_root_moves_its_settings_into_the_app_users_folder() {
        let Some((base, roots, apps)) = folders("settings-move") else {
            return;
        };
        // Home (root) saved Rude in a folder of its own; the app's folder has nothing yet.
        saved(&roots.join("preferences.json"), GreetingStyle::Rude);
        fs::write(roots.join("ha-auth.json"), r#"{"secret":1}"#).unwrap();
        let candidates = [
            roots.join("preferences.json"),
            apps.join("preferences.json"),
        ];
        let chosen = choose(&candidates, 0, &base.join("none.json")).unwrap();
        assert_eq!(chosen, apps.join("preferences.json"));
        assert_eq!(load(&chosen).unwrap().greeting_style, GreetingStyle::Rude);
        // The app can read and replace what Home saved: the files are the app user's, 0600.
        for name in ["preferences.json", "ha-auth.json"] {
            let metadata = fs::metadata(apps.join(name)).unwrap();
            assert_eq!(metadata.uid(), APP, "{name}");
            assert_eq!(metadata.mode() & 0o777, 0o600, "{name}");
            assert!(!roots.join(name).exists(), "{name} is not read again");
            assert!(roots.join(format!("{name}.moved")).exists());
        }
        // A later save as Home stays the app user's.
        saved(&chosen, GreetingStyle::Classic);
        assert_eq!(fs::metadata(&chosen).unwrap().uid(), APP);
        // The next start (Home or app) reads the one file.
        assert_eq!(
            choose(&candidates, 0, &base.join("none.json")).unwrap(),
            chosen
        );
        assert_eq!(
            choose(&candidates, APP, &base.join("none.json")).unwrap(),
            chosen
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn newer_settings_in_the_app_users_folder_win() {
        let Some((base, roots, apps)) = folders("settings-newer") else {
            return;
        };
        saved(&roots.join("preferences.json"), GreetingStyle::Rude);
        age(&roots.join("preferences.json"), 3600);
        saved(&apps.join("preferences.json"), GreetingStyle::Classic);
        let candidates = [
            roots.join("preferences.json"),
            apps.join("preferences.json"),
        ];
        let chosen = choose(&candidates, 0, &base.join("none.json")).unwrap();
        assert_eq!(chosen, apps.join("preferences.json"));
        assert_eq!(
            load(&chosen).unwrap().greeting_style,
            GreetingStyle::Classic
        );
        assert!(roots.join("preferences.json.moved").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn the_app_user_never_takes_roots_folder() {
        let Some((base, roots, apps)) = folders("settings-app") else {
            return;
        };
        saved(&roots.join("preferences.json"), GreetingStyle::Rude);
        let candidates = [
            roots.join("preferences.json"),
            apps.join("preferences.json"),
        ];
        assert_eq!(
            choose(&candidates, APP, &base.join("none.json")).unwrap(),
            apps.join("preferences.json")
        );
        // Only root moves settings around.
        assert!(roots.join("preferences.json").exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn links_in_the_settings_folder_are_never_followed() {
        let Some((base, roots, apps)) = folders("settings-links") else {
            return;
        };
        // A linked folder is not a settings folder.
        let linked = base.join("linked");
        std::os::unix::fs::symlink(&roots, &linked).unwrap();
        let candidates = [
            linked.join("preferences.json"),
            apps.join("preferences.json"),
        ];
        assert_eq!(
            choose(&candidates, 0, &base.join("none.json")).unwrap(),
            apps.join("preferences.json")
        );
        // A link at the settings file is neither read nor written through.
        let elsewhere = base.join("elsewhere.json");
        fs::write(&elsewhere, "keep").unwrap();
        let path = apps.join("preferences.json");
        std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
        assert!(load(&path).is_err());
        saved(&path, GreetingStyle::Rude);
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "keep");
        assert!(fs::symlink_metadata(&path).unwrap().is_file());
        fs::remove_dir_all(base).unwrap();
    }
}
