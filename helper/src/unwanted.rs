//! Unwanted apps (Settings › System › Privacy, and the setup's check): apps that carry an SDK
//! which sells the TV's internet connection or mines crypto on it. The rules are
//! `splendid_protocol::unwanted`; this side looks, removes the apps the person asks to, and with
//! "Block unwanted apps" on removes such an app as soon as it installs.
//!
//! - Only the store and developer app folders are read, never LG's own, and only names and
//!   manifests (no app code). A folder's modification time says when to look again (an install,
//!   update or removal changes it); a package is inspected again only when its version changes.
//!   Nothing is read in the first three minutes after a boot unless the launcher asks.
//! - Blocking acts on apps that install while it is on. An unwanted app found at the first look,
//!   or while blocking was off, is reported and stays until the person removes it: an app is
//!   never removed behind their back except as it arrives.
//! - Removal is LG's own (`appInstallService` `remove`, `dev/remove` for developer apps), after
//!   closing the app; the SDK's service is then ended if it outlived its files. LG's system apps,
//!   the Homebrew Channel and Splendid are never touched (`unwanted::protected`).
use crate::{
    safety,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use splendid_protocol::unwanted::{
    self as rules, APP_ROOTS, Board, DEVELOPER_ROOT, Found, REQUEST, Removed, Request, STATE,
    STATUS,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::SystemTime;

/// How often the folders' times are compared.
const LOOK_MS: u64 = 5_000;
/// Everything is looked at again this often anyway (a time that did not change).
const RESCAN_MS: u64 = 30 * 60_000;
/// Whether a found app's service runs, and its memory, while any is found.
const RUNNING_MS: u64 = 60_000;
/// No reading at boot.
const BOOT_MS: u64 = 180_000;
/// How long the TV has to remove an app.
const REMOVE_MS: u64 = 90_000;
const KEEP_REMOVED: usize = 10;
/// The walk of an app folder for SDK file names.
const WALK_ENTRIES: usize = 4_000;
const WALK_DEPTH: usize = 5;
const SERVICE_FILES: usize = 256;
const MAX_REQUEST: usize = 32;

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Saved {
    /// Unwanted apps the person has been told about: blocking leaves them alone.
    known: BTreeSet<String>,
    /// The last removals, newest first.
    removed: Vec<Removed>,
    /// What each installed package carried, by id, for its version.
    cache: BTreeMap<String, Cached>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
struct Cached {
    version: String,
    families: Vec<String>,
    evidence: Vec<String>,
    services: Vec<String>,
}

#[derive(Debug)]
struct Removal {
    since: u64,
    blocked: bool,
    /// Its leftover service processes were sent SIGTERM.
    terminated: bool,
}

#[derive(Default)]
pub struct Keeper {
    saved: Option<Saved>,
    /// No saved state existed: the first look reports and removes nothing.
    fresh: bool,
    stamps: Vec<Option<SystemTime>>,
    next_look: u64,
    next_scan: u64,
    next_running: u64,
    board: Board,
    published: Option<Board>,
    removing: BTreeMap<String, Removal>,
}

/// "Block unwanted apps" (on unless the person turned it off).
pub fn block_wanted(system: &impl System) -> bool {
    crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .and_then(|prefs| prefs["privacy"]["block_unwanted"].as_bool())
        .unwrap_or(true)
}

pub fn read_board(system: &impl System) -> Option<Board> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// "Found on this TV" for the server page.
pub fn summary(system: &impl System) -> Option<String> {
    read_board(system).map(|board| rules::summary(&board))
}

/// The last removals, for the server page's Privacy note.
pub fn page_note(system: &impl System) -> Option<String> {
    rules::removed_note(&read_board(system)?)
}

fn applications(root: &str) -> String {
    format!("{root}/usr/palm/applications")
}

fn services_dir(root: &str) -> String {
    format!("{root}/usr/palm/services")
}

fn modified(system: &impl System, path: &str) -> Option<SystemTime> {
    std::fs::metadata(system.path(Path::new(path)))
        .and_then(|m| m.modified())
        .ok()
}

/// Entry names of a folder that are valid app or service ids, sorted.
fn ids_in(system: &impl System, dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(system.path(Path::new(dir))) else {
        return vec![];
    };
    let mut ids: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|id| splendid_protocol::settings::valid_app_id(id))
        .collect();
    ids.sort();
    ids
}

/// File names anywhere under `dir`, at most [`WALK_ENTRIES`] entries and [`WALK_DEPTH`] deep;
/// links are not followed.
fn walk(system: &impl System, dir: &str) -> Vec<String> {
    let mut names = vec![];
    let mut seen = 0;
    let mut stack = vec![(system.path(Path::new(dir)), 0)];
    while let Some((path, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > WALK_ENTRIES {
                return names;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth + 1 < WALK_DEPTH {
                    stack.push((entry.path(), depth + 1));
                }
            } else if kind.is_file()
                && let Ok(name) = entry.file_name().into_string()
            {
                names.push(name);
            }
        }
    }
    names
}

/// `description` and `author` of a manifest (an author may be `{"name": …}`).
fn manifest(system: &impl System, path: &str) -> (Option<String>, Option<String>) {
    let Ok(value) = system::json(system, path) else {
        return (None, None);
    };
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let author = text(&value["author"]).or_else(|| text(&value["author"]["name"]));
    (text(&value["description"]), author)
}

fn read_service(system: &impl System, root: &str, id: &str) -> rules::Service {
    let dir = format!("{}/{id}", services_dir(root));
    let mut service = rules::Service {
        id: id.to_owned(),
        ..rules::Service::default()
    };
    for file in ["package.json", "services.json"] {
        let path = format!("{dir}/{file}");
        service.registered |= system::exists(system, &path);
        let (description, author) = manifest(system, &path);
        service.descriptions.extend(description);
        service.authors.extend(author);
    }
    if let Ok(entries) = std::fs::read_dir(system.path(Path::new(&dir))) {
        service.files = entries
            .flatten()
            .take(SERVICE_FILES)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
    }
    service
}

/// One installed app as found in a root.
struct Installed {
    id: String,
    title: String,
    version: String,
    services: Vec<String>,
    developer: bool,
}

fn installed(system: &impl System, root: &str) -> Vec<Installed> {
    let all_services = ids_in(system, &services_dir(root));
    ids_in(system, &applications(root))
        .into_iter()
        .filter(|id| !rules::protected(id))
        .map(|id| {
            let info = system::json(system, format!("{}/{id}/appinfo.json", applications(root)))
                .unwrap_or_default();
            let package = system::json(
                system,
                format!("{root}/usr/palm/packages/{id}/packageinfo.json"),
            )
            .unwrap_or_default();
            // The package lists its services; without the file, LG's naming says whose they are.
            let own = format!("{id}.");
            let services = match package["services"].as_array() {
                Some(list) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| splendid_protocol::settings::valid_app_id(s))
                    .map(str::to_owned)
                    .collect(),
                None => all_services
                    .iter()
                    .filter(|s| s.starts_with(&own))
                    .cloned()
                    .collect(),
            };
            let version = package["version"]
                .as_str()
                .or(info["version"].as_str())
                .unwrap_or_default()
                .chars()
                .take(32)
                .collect();
            let title: String = info["title"]
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(&id)
                .chars()
                .take(64)
                .collect();
            Installed {
                developer: root == DEVELOPER_ROOT,
                id,
                title,
                version,
                services,
            }
        })
        .collect()
}

fn inspect(system: &impl System, root: &str, app: &Installed) -> Cached {
    let package = rules::Package {
        id: app.id.clone(),
        services: app
            .services
            .iter()
            .map(|id| read_service(system, root, id))
            .collect(),
        app_files: walk(system, &format!("{}/{}", applications(root), app.id)),
    };
    let hits = rules::inspect(&package);
    Cached {
        version: app.version.clone(),
        families: hits.iter().map(|h| h.family.to_owned()).collect(),
        evidence: hits.into_iter().map(|h| h.evidence).collect(),
        services: app.services.clone(),
    }
}

/// Whether an argument names service `id`: the id itself (webOS 11.2 rewrites a JS service's
/// command line to its id, started by `ls-hubd` from `/usr/bin/node` or a jail's copy), or a
/// path to its folder.
fn names_service(arg: &str, id: &str) -> bool {
    arg == id || arg.ends_with(&format!("/{id}")) || arg.contains(&format!("/{id}/"))
}

/// Processes running one of `services`.
fn service_processes(
    processes: &[(u32, Vec<String>, Option<std::path::PathBuf>)],
    services: &[String],
) -> Vec<u32> {
    let own = std::process::id();
    processes
        .iter()
        .filter(|(pid, args, _)| {
            *pid > 1
                && *pid != own
                && args
                    .iter()
                    .any(|a| services.iter().any(|s| names_service(a, s)))
        })
        .map(|(pid, ..)| *pid)
        .collect()
}

/// A process's resident memory (kB).
fn resident(system: &impl System, pid: u32) -> u64 {
    system::text(system, format!("/proc/{pid}/status"))
        .and_then(|status| {
            status.lines().find_map(|l| {
                l.strip_prefix("VmRSS:")?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
        })
        .unwrap_or(0)
}

impl Keeper {
    /// Called every supervisor tick: requests at once, the folders every few seconds.
    pub fn step(&mut self, system: &impl System, now: u64, users: &[u32]) {
        let mut forced = false;
        let mut remove = vec![];
        if system::exists(system, REQUEST) {
            let text = safety::inbox_text(system, REQUEST, users);
            let _ = system::remove(system, REQUEST);
            if let Some(request) = text.and_then(|t| serde_json::from_str::<Request>(&t).ok()) {
                forced = true;
                remove = request.remove;
                remove.truncate(MAX_REQUEST);
            }
        }
        if forced || now >= self.next_look {
            self.next_look = now + LOOK_MS;
            let stamps: Vec<Option<SystemTime>> = APP_ROOTS
                .iter()
                .flat_map(|root| [applications(root), services_dir(root)])
                .map(|dir| modified(system, &dir))
                .collect();
            let changed = stamps != self.stamps;
            let due = now >= self.next_scan && now >= BOOT_MS;
            if forced || (changed && now >= BOOT_MS) || due {
                self.stamps = stamps;
                self.next_scan = now + RESCAN_MS;
                self.scan(system, now);
            }
        }
        for id in remove {
            self.start(system, now, &id, false);
        }
        self.progress(system, now);
        if now >= self.next_running {
            self.next_running = now + RUNNING_MS;
            self.update_running(system);
        }
        if self.published.as_ref() != Some(&self.board)
            && self.saved.is_some()
            && system::write_json(system, STATUS, &self.board).is_ok()
        {
            self.published = Some(self.board.clone());
        }
    }

    fn saved(&mut self, system: &impl System) -> &mut Saved {
        if self.saved.is_none() {
            let loaded = system::json(system, STATE)
                .ok()
                .and_then(|v| serde_json::from_value::<Saved>(v).ok());
            self.fresh = loaded.is_none();
            self.saved = Some(loaded.unwrap_or_default());
        }
        self.saved.get_or_insert_with(Saved::default)
    }

    fn save(&self, system: &impl System) {
        if let Some(saved) = &self.saved {
            let _ = system::mkdir(system, crate::STATE);
            let _ = system::write_json(system, STATE, saved);
        }
    }

    /// Looks at every installed app, and blocks the unwanted ones new since the last look.
    fn scan(&mut self, system: &impl System, now: u64) {
        let before = self.saved(system).clone();
        let fresh = self.fresh;
        let block = block_wanted(system);
        let mut found = vec![];
        let mut checked = 0;
        let mut present = BTreeSet::new();
        for root in APP_ROOTS {
            for app in installed(system, root) {
                checked += 1;
                present.insert(app.id.clone());
                let cached = self
                    .saved(system)
                    .cache
                    .get(&app.id)
                    .filter(|c| {
                        !c.version.is_empty()
                            && c.version == app.version
                            && c.services == app.services
                    })
                    .cloned();
                let cached = cached.unwrap_or_else(|| inspect(system, root, &app));
                self.saved(system)
                    .cache
                    .insert(app.id.clone(), cached.clone());
                if cached.families.is_empty() {
                    continue;
                }
                let old = self.board.apps.iter().find(|f| f.id == app.id);
                found.push(Found {
                    title: app.title,
                    version: app.version,
                    families: cached.families,
                    services: cached.services,
                    evidence: cached.evidence,
                    developer: app.developer,
                    running: old.is_some_and(|f| f.running),
                    memory_kb: old.map_or(0, |f| f.memory_kb),
                    removing: self.removing.contains_key(&app.id),
                    error: old.and_then(|f| f.error.clone()),
                    id: app.id,
                });
            }
        }
        let flagged: BTreeSet<String> = found.iter().map(|f| f.id.clone()).collect();
        let saved = self.saved(system);
        saved.cache.retain(|id, _| present.contains(id));
        // An app that left, or no longer carries an SDK, is new again if it comes back with one.
        saved.known.retain(|id| flagged.contains(id));
        let new: Vec<String> = flagged
            .iter()
            .filter(|id| !saved.known.contains(*id))
            .cloned()
            .collect();
        let blocking = block && !fresh && safety::safe_mode(system).is_none();
        let mut to_block = vec![];
        for id in &new {
            let app = found.iter().find(|f| &f.id == id).expect("flagged");
            if blocking && !self.removing.contains_key(id) {
                to_block.push(id.clone());
            } else {
                self.saved(system).known.insert(id.clone());
            }
            safety::log(
                system,
                &format!(
                    "unwanted app found: {} ({id}) with {}'s SDK ({})",
                    app.title,
                    rules::names(&app.families),
                    app.evidence.join(", ")
                ),
            );
        }
        let new_running = !new.is_empty();
        self.fresh = false;
        self.board = Board {
            at: system.now_s(),
            checked,
            block,
            apps: found,
            removed: self.saved(system).removed.clone(),
        };
        for id in to_block {
            self.start(system, now, &id, true);
        }
        if new_running {
            self.update_running(system);
        }
        if self.saved.as_ref() != Some(&before) || fresh {
            self.save(system);
        }
    }

    /// Starts removing a flagged app: closes it, then asks LG's installer to remove it.
    fn start(&mut self, system: &impl System, now: u64, id: &str, blocked: bool) {
        if self.removing.contains_key(id) || rules::protected(id) {
            return;
        }
        let Some(app) = self.board.apps.iter_mut().find(|f| f.id == id) else {
            return;
        };
        let _ = system::luna(
            system,
            "com.webos.applicationManager",
            "closeByAppId",
            &json!({"id": id}),
        );
        let method = if app.developer {
            "dev/remove"
        } else {
            "remove"
        };
        let result = system::luna(
            system,
            "com.webos.appInstallService",
            method,
            &json!({"id": id}),
        )
        .and_then(crate::accepted);
        let how = if blocked { "blocking" } else { "asked" };
        match result {
            Ok(_) => {
                app.removing = true;
                app.error = None;
                safety::log(system, &format!("unwanted app: removing {id} ({how})"));
                self.removing.insert(
                    id.to_owned(),
                    Removal {
                        since: now,
                        blocked,
                        terminated: false,
                    },
                );
            }
            Err(e) => {
                safety::log(system, &format!("unwanted app: removing {id} refused: {e}"));
                app.error = Some("The TV refused to remove it".into());
                if blocked {
                    // Reported instead: blocking does not try again at every look.
                    let title = app.title.clone();
                    self.saved(system).known.insert(id.to_owned());
                    self.save(system);
                    system::toast(
                        system,
                        &format!(
                            "Splendid couldn't remove {title}, an unwanted app. Settings › System › Privacy"
                        ),
                    );
                }
            }
        }
    }

    /// Removals in progress: done once the app's folder is gone and its service has ended.
    fn progress(&mut self, system: &impl System, now: u64) {
        let ids: Vec<String> = self.removing.keys().cloned().collect();
        for id in ids {
            let Some(app) = self.board.apps.iter().find(|f| f.id == id).cloned() else {
                self.removing.remove(&id);
                continue;
            };
            let root = if app.developer {
                DEVELOPER_ROOT
            } else {
                APP_ROOTS[0]
            };
            let gone = !system::exists(system, format!("{}/{id}", applications(root)));
            let removal = self.removing.get_mut(&id).expect("listed");
            if !gone {
                if now.saturating_sub(removal.since) > REMOVE_MS {
                    self.removing.remove(&id);
                    safety::log(system, &format!("unwanted app: {id} still installed"));
                    if let Some(found) = self.board.apps.iter_mut().find(|f| f.id == id) {
                        found.removing = false;
                        found.error = Some("The TV didn't remove it".into());
                    }
                }
                continue;
            }
            // A service that was running may outlive its files.
            let left = if app.services.is_empty() {
                vec![]
            } else {
                service_processes(&system::processes(system), &app.services)
            };
            if !left.is_empty() {
                let hard = removal.terminated;
                removal.terminated = true;
                for pid in &left {
                    let _ = system.signal(*pid, hard);
                }
                if !hard {
                    continue;
                }
            }
            let blocked = removal.blocked;
            self.removing.remove(&id);
            let record = Removed {
                id: id.clone(),
                title: app.title.clone(),
                families: app.families.clone(),
                at: system.now_s(),
                blocked,
            };
            let saved = self.saved(system);
            saved.known.remove(&id);
            saved.cache.remove(&id);
            saved.removed.retain(|r| r.id != id);
            saved.removed.insert(0, record);
            saved.removed.truncate(KEEP_REMOVED);
            let removed = saved.removed.clone();
            self.save(system);
            self.board.apps.retain(|f| f.id != id);
            self.board.removed = removed;
            safety::log(system, &format!("unwanted app removed: {id}"));
            if blocked {
                system::toast(
                    system,
                    &format!(
                        "Splendid removed {}: it {} ({}). Settings › System › Privacy",
                        app.title,
                        rules::what(&app.families),
                        rules::names(&app.families)
                    ),
                );
            }
        }
    }

    fn update_running(&mut self, system: &impl System) {
        if self.board.apps.is_empty() {
            return;
        }
        let all = system::processes(system);
        for app in &mut self.board.apps {
            let pids = service_processes(&all, &app.services);
            app.running = !pids.is_empty();
            app.memory_kb = pids.iter().map(|pid| resident(system, *pid)).sum();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::names_service;

    #[test]
    fn service_arguments_are_matched_whole() {
        let id = "portal.brd_sdk";
        assert!(names_service("portal.brd_sdk", id));
        assert!(names_service(
            "/media/cryptofs/apps/usr/palm/services/portal.brd_sdk",
            id
        ));
        assert!(names_service(
            "/media/cryptofs/apps/usr/palm/services/portal.brd_sdk/index.js",
            id
        ));
        assert!(!names_service("xportal.brd_sdk", id));
        assert!(!names_service("/x/portal.brd_sdk2", id));
    }
}
