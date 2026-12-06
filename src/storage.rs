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
    use std::{
        io::Write,
        os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    };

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
    let mut candidates = if executable.starts_with("/media/cryptofs") {
        [internal, developer, shared_developer]
    } else {
        [developer, shared_developer, internal]
    };
    // Keep a previously used destination even if another candidate becomes
    // writable after a reboot; do not accidentally restart with fresh settings.
    candidates.sort_by_key(|path| !path.exists());
    let mut failures = Vec::new();
    for path in candidates {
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
        // Do not silently reuse a symlink or root-created debug directory as
        // another process's private app storage.
        if !metadata.is_dir() || metadata.uid() != unsafe { libc::geteuid() } {
            failures.push(format!(
                "{} is not owned by the app user",
                directory.display()
            ));
            continue;
        }
        let probe = directory.join(format!(".write-probe-{}", std::process::id()));
        let writable = (|| {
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
        if !path.exists() {
            // Import JSON only from the old path in THIS installation, never
            // browser storage or another app ID's preferences.
            match fs::read(&legacy) {
                Ok(bytes) => {
                    let mut preferences: Preferences =
                        serde_json::from_slice(&bytes).map_err(|e| {
                            format!(
                                "Existing preferences {} could not be read: {e}",
                                legacy.display()
                            )
                        })?;
                    migrate_selection(&bytes, &mut preferences);
                    preferences.sanitize();
                    save(&path, &preferences)?;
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
            let old_cache = crate::weather_service::cache_path(&legacy);
            let cache = crate::weather_service::cache_path(&path);
            if !cache.exists()
                && let Some(reading) = crate::weather_service::load_cache(&old_cache)
                && let Err(error) = crate::weather_service::save_cache(&cache, &reading)
            {
                eprintln!("Splendid weather cache migration: {error}");
            }
        }
        eprintln!("Splendid persistent storage: {}", directory.display());
        return Ok(path);
    }
    Err(format!(
        "No writable persistent TV storage found: {}",
        failures.join("; ")
    ))
}

pub fn load(path: &Path) -> Result<Preferences, String> {
    match fs::read(path) {
        Ok(bytes) => {
            let mut preferences: Preferences = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Preferences could not be read: {e}"))?;
            migrate_selection(&bytes, &mut preferences);
            preferences.sanitize();
            Ok(preferences)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Preferences::default()),
        Err(e) => Err(format!("Preferences could not be read: {e}")),
    }
}

/// Loads the preferences without ever refusing to start over them. A file this build cannot
/// read (a setting a newer build saved, before a rollback; a file cut short) is copied to
/// `preferences.json.broken` first, and every setting that can still be read is kept. The note
/// says so, for a toast.
pub fn load_or_recover(path: &Path) -> (Preferences, Option<String>) {
    let error = match load(path) {
        Ok(preferences) => return (preferences, None),
        Err(error) => error,
    };
    eprintln!("Splendid: {error}");
    let Ok(bytes) = fs::read(path) else {
        return (
            Preferences::default(),
            Some("Settings could not be read: Splendid started with its defaults".into()),
        );
    };
    let backup = path.with_extension("json.broken");
    let kept_copy = fs::write(&backup, &bytes).is_ok();
    let mut preferences = readable_part(&bytes).unwrap_or_default();
    migrate_selection(&bytes, &mut preferences);
    preferences.sanitize();
    let note = if kept_copy {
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

pub fn save(path: &Path, preferences: &Preferences) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "Could not prepare preferences directory {}: {e}",
                parent.display()
            )
        })?;
    }
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(preferences)
        .map_err(|e| format!("Could not encode preferences: {e}"))?;
    fs::write(&temporary, bytes).map_err(|e| {
        format!(
            "Could not write preferences temporary file {}: {e}",
            temporary.display()
        )
    })?;
    fs::rename(&temporary, path)
        .map_err(|e| format!("Could not replace preferences file {}: {e}", path.display()))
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
