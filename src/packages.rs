//! Splendid Player and the web player as add-ons you download when you want them.
//!
//! Splendid's package carries `packages.json` (written by the release build): each player's
//! version, size, URL and SHA-256 in this repository's GitHub release. The root helper downloads,
//! checks and installs (`helper/src/packages.rs`); this side only reads the catalog, the installed
//! versions and the helper's progress board, all on the platform thread.
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

pub use crate::platform::{NATIVE_PLAYER_ID as PLAYER, WEB_PLAYER_ID as WEB_PLAYER};

/// The helper's progress board (`helper/src/packages.rs` `PROGRESS`).
pub const PROGRESS: &str = "/var/run/splendid/packages.json";
/// Where webOS installs apps (as in the helper).
const ROOTS: [&str; 2] = [
    "/media/developer/apps/usr/palm/applications",
    "/media/cryptofs/apps/usr/palm/applications",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Package {
    pub id: String,
    pub title: String,
    pub version: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Progress {
    pub state: String,
    #[serde(default)]
    pub done: u64,
    #[serde(default)]
    pub total: u64,
    #[serde(default)]
    pub error: Option<String>,
    /// The helper process doing the install.
    #[serde(default)]
    pub pid: Option<u32>,
}

/// What Settings knows about the players.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packages {
    pub catalog: Vec<Package>,
    pub installed: BTreeMap<String, String>,
    pub progress: BTreeMap<String, Progress>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// No root: the helper cannot install apps.
    NeedsRoot,
    NotInstalled,
    /// Bytes received, total.
    Downloading(u64, u64),
    Installing,
    Installed,
    /// The installed version differs from this build's.
    Update(String),
    Failed(String),
}

#[derive(Deserialize)]
struct Catalog {
    packages: Vec<Package>,
}

fn known(id: &str) -> bool {
    id == PLAYER || id == WEB_PLAYER
}

/// The catalog in Splendid's app directory (or `SPLENDID_PACKAGES` on a desktop build).
pub fn load_catalog(app_dir: Option<&Path>) -> Vec<Package> {
    let path = std::env::var_os("SPLENDID_PACKAGES")
        .filter(|_| !cfg!(feature = "webos"))
        .map(std::path::PathBuf::from)
        .or_else(|| app_dir.map(|d| d.join("packages.json")));
    let Some(path) = path else { return vec![] };
    let Ok(bytes) = std::fs::read(path) else {
        return vec![];
    };
    let mut packages = serde_json::from_slice::<Catalog>(&bytes)
        .map(|c| c.packages)
        .unwrap_or_default();
    packages.retain(|p| known(&p.id) && !p.title.is_empty() && p.title.len() <= 64);
    // Settings order: the native player first.
    packages.sort_by_key(|p| p.id != PLAYER);
    packages
}

/// Reads the installed versions and the progress board for a catalog.
pub fn read(catalog: Vec<Package>, root: &Path) -> Packages {
    let rooted = |p: &str| root.join(p.trim_start_matches('/'));
    let installed = catalog
        .iter()
        .filter_map(|p| {
            ROOTS.iter().find_map(|dir| {
                let bytes = std::fs::read(rooted(&format!("{dir}/{}/appinfo.json", p.id))).ok()?;
                let info: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
                (info["id"] == p.id.as_str()).then(|| {
                    info["version"]
                        .as_str()
                        .map(|v| (p.id.clone(), v.to_owned()))
                })?
            })
        })
        .collect();
    let mut progress: BTreeMap<String, Progress> = std::fs::read(rooted(PROGRESS))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    // An install whose helper is gone (its service was stopped, the TV slept) will never move
    // on: say so instead of showing "Downloading" until the next reboot.
    for p in progress.values_mut() {
        if matches!(p.state.as_str(), "downloading" | "installing")
            && p.pid
                .is_some_and(|pid| !rooted(&format!("/proc/{pid}")).exists())
        {
            p.state = "error".into();
            p.error = Some("The install stopped. Try again".into());
        }
    }
    Packages {
        catalog,
        installed,
        progress,
    }
}

impl Packages {
    pub fn get(&self, id: &str) -> Option<&Package> {
        self.catalog.iter().find(|p| p.id == id)
    }

    pub fn status(&self, id: &str, root: bool) -> Status {
        let Some(package) = self.get(id) else {
            return Status::NotInstalled;
        };
        let installed = self.installed.get(id);
        match self.progress.get(id).map(|p| (p.state.as_str(), p)) {
            Some(("downloading", p)) => return Status::Downloading(p.done, package.size),
            Some(("installing", _)) => return Status::Installing,
            Some(("error", p)) if installed.is_none_or(|v| v != &package.version) => {
                return Status::Failed(p.error.clone().unwrap_or_else(|| "It failed".into()));
            }
            _ => {}
        }
        match installed {
            Some(v) if v == &package.version => Status::Installed,
            Some(v) if root => Status::Update(v.clone()),
            Some(_) => Status::Installed,
            None if root => Status::NotInstalled,
            None => Status::NeedsRoot,
        }
    }

    pub fn busy(&self) -> bool {
        self.progress
            .values()
            .any(|p| matches!(p.state.as_str(), "downloading" | "installing"))
    }

    /// Marks an install as started before the helper's first report arrives.
    pub fn started(&mut self, id: &str) {
        self.progress.insert(
            id.to_owned(),
            Progress {
                state: "downloading".into(),
                ..Default::default()
            },
        );
    }
}

/// "12.4 MB".
pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.)
}

/// One line on what the player is for.
pub fn summary(id: &str) -> &'static str {
    if id == PLAYER {
        "Jellyfin in Dolby Vision, HDR10 and Atmos"
    } else {
        "Plex, music, and the fallback for any title"
    }
}

/// The row's value and description in Settings › System › Add-ons.
pub fn row_text(package: &Package, status: &Status) -> (String, String) {
    let summary = summary(&package.id);
    match status {
        Status::NeedsRoot => (
            "Needs root".into(),
            "Install it from the Homebrew Channel".into(),
        ),
        Status::NotInstalled => (
            "Install".into(),
            format!("{summary} · {} from GitHub", megabytes(package.size)),
        ),
        Status::Downloading(done, total) => (
            format!(
                "{} %",
                (done * 100).checked_div(*total).unwrap_or(0).min(99)
            ),
            format!("Downloading {} of {}", megabytes(*done), megabytes(*total)),
        ),
        Status::Installing => ("Installing".into(), "Checked, now installing…".into()),
        Status::Installed => (
            "Installed".into(),
            format!("{summary} · version {}", package.version),
        ),
        Status::Update(from) => (
            "Update".into(),
            format!("Version {from} → {}", package.version),
        ),
        Status::Failed(error) => ("Retry".into(), error.chars().take(90).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Package {
        Package {
            id: PLAYER.into(),
            title: "Splendid Player".into(),
            version: "0.12.0".into(),
            size: 12_400_000,
        }
    }

    #[test]
    fn status_follows_install_progress_and_versions() {
        let mut p = Packages {
            catalog: vec![player()],
            ..Default::default()
        };
        assert_eq!(p.status(PLAYER, false), Status::NeedsRoot);
        assert_eq!(p.status(PLAYER, true), Status::NotInstalled);
        p.started(PLAYER);
        assert!(p.busy());
        p.progress.get_mut(PLAYER).unwrap().done = 6_200_000;
        assert_eq!(
            p.status(PLAYER, true),
            Status::Downloading(6_200_000, 12_400_000)
        );
        let (value, desc) = row_text(&player(), &p.status(PLAYER, true));
        assert_eq!(value, "50 %");
        assert_eq!(desc, "Downloading 6.2 MB of 12.4 MB");
        p.progress.get_mut(PLAYER).unwrap().state = "installed".into();
        p.installed.insert(PLAYER.into(), "0.12.0".into());
        assert_eq!(p.status(PLAYER, true), Status::Installed);
        p.installed.insert(PLAYER.into(), "0.11.0".into());
        assert_eq!(p.status(PLAYER, true), Status::Update("0.11.0".into()));
        // A failed update keeps saying what went wrong; a working older install is not hidden.
        p.progress.get_mut(PLAYER).unwrap().state = "error".into();
        p.progress.get_mut(PLAYER).unwrap().error = Some("Checksum mismatch".into());
        assert_eq!(
            p.status(PLAYER, true),
            Status::Failed("Checksum mismatch".into())
        );
    }

    #[test]
    fn catalog_and_installed_versions_are_read_from_disk() {
        let dir = std::env::temp_dir().join(format!("splendid-packages-{}", std::process::id()));
        let app = dir.join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(
            app.join("packages.json"),
            serde_json::json!({"packages": [
                {"id": WEB_PLAYER, "title": "Web player", "version": "0.1.0", "size": 90000,
                 "url": "https://github.com/Scoty/Splendid/releases/download/v0.1.0/w.ipk", "sha256": "0"},
                {"id": PLAYER, "title": "Splendid Player", "version": "0.12.0", "size": 1,
                 "url": "https://github.com/Scoty/Splendid/releases/download/player-v0.12.0/p.ipk", "sha256": "0"},
                {"id": "com.example.other", "title": "Other", "version": "1", "size": 1}
            ]})
            .to_string(),
        )
        .unwrap();
        let catalog = load_catalog(Some(&app));
        assert_eq!(
            catalog.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            [PLAYER, WEB_PLAYER]
        );
        let installed = dir.join(format!(
            "media/developer/apps/usr/palm/applications/{PLAYER}"
        ));
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::write(
            installed.join("appinfo.json"),
            format!(r#"{{"id":"{PLAYER}","version":"0.12.0"}}"#),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("var/run/splendid")).unwrap();
        std::fs::write(
            dir.join("var/run/splendid/packages.json"),
            format!(r#"{{"{WEB_PLAYER}":{{"state":"downloading","done":300,"total":90000,"pid":4321}}}}"#),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("proc/4321")).unwrap();
        let packages = read(catalog.clone(), &dir);
        assert_eq!(packages.status(PLAYER, true), Status::Installed);
        assert_eq!(
            packages.status(WEB_PLAYER, true),
            Status::Downloading(300, 90000)
        );
        // The helper doing it is gone: the install has stopped, not "Downloading" for ever.
        std::fs::remove_dir(dir.join("proc/4321")).unwrap();
        assert_eq!(
            read(catalog, &dir).status(WEB_PLAYER, true),
            Status::Failed("The install stopped. Try again".into())
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
