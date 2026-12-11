//! Settings handed from a copy of Splendid opened as an app to the launcher that becomes Home.
//!
//! Taking Home over starts a new launcher, as root under LG Home's id, beside the copy that asked
//! for it (opened as an app, to run the first setup, say). Both mean to use one settings folder
//! (`src/storage.rs`), but SAM starts the app copy in LG's jail for the app (seen on a G5,
//! webOS 11), and what it sees there need not be what Home sees: it may not even reach the run
//! directory. So, just before `enable`, the launcher has this copy what it saved, read through
//! its own view of its folder (`/proc/<pid>/root`, which is right whether or not it is jailed),
//! into [`DIR`]. Home takes it from there as it starts (`storage::take_hand_over` in the
//! launcher) unless it has the same or something newer. supervisor.log says whether the copy's
//! folder is the one Home sees, so a TV test shows which way the settings went.
use crate::{
    Result, safety,
    system::{self, System},
};
use serde_json::{Value, json};
use std::path::Path;

/// Where the copy's settings wait for Home (root's alone; gone at the next boot).
pub const DIR: &str = "/var/run/splendid/hand-over";
/// The settings files handed over: the preferences and the Home Assistant sign-in.
pub const FILES: [&str; 2] = ["preferences.json", "ha-auth.json"];
/// The launcher's own limit for a settings file.
const LIMIT: usize = 8 * 1024 * 1024;

/// The copy `pid` (when it is one; else the copy opened as an app that saved last) and its
/// settings `folder`, one of Splendid's, as it sees it.
pub fn run(system: &impl System, pid: Option<u32>, folder: &str) -> Result<Value> {
    if !crate::agent::PREFERENCE_DIRS.contains(&folder) {
        return Err(format!("{folder} is not a settings folder of Splendid"));
    }
    let app_dir = crate::app_dir(system).ok_or("Splendid is not installed")?;
    let copies = crate::supervise::app_copies(system, &app_dir);
    let seen = |pid: u32| format!("/proc/{pid}/root{folder}");
    let saved_at = |pid: u32| {
        std::fs::symlink_metadata(
            system.path(Path::new(&format!("{}/preferences.json", seen(pid)))),
        )
        .and_then(|m| m.modified())
        .ok()
    };
    let chosen = pid.filter(|pid| copies.contains(pid)).or_else(|| {
        copies
            .iter()
            .copied()
            .filter(|pid| saved_at(*pid).is_some())
            .max_by_key(|pid| saved_at(*pid))
    });
    let Some(from) = chosen else {
        safety::log(
            system,
            &format!(
                "settings hand-over: no copy of Splendid opened as an app runs (asked by {}): \
                 nothing handed over",
                pid.map_or("nobody".into(), |pid| pid.to_string())
            ),
        );
        return Ok(json!({"handedOver": false}));
    };
    let source = seen(from);
    // Its folder as it sees it: a real folder, never a link to somewhere else.
    if !std::fs::symlink_metadata(system.path(Path::new(&source))).is_ok_and(|m| m.is_dir()) {
        safety::log(
            system,
            &format!(
                "settings hand-over: launcher {from} has no folder {folder}: nothing handed over"
            ),
        );
        return Ok(json!({"handedOver": false, "pid": from}));
    }
    system::remove_tree(system, DIR)?;
    system::mkdir(system, crate::RUN)?;
    system::mkdir(system, DIR)?;
    system::chmod(system, DIR, 0o700)?;
    let mut copied = vec![];
    for name in FILES {
        // Not there (no Home Assistant sign-in, say), or not a plain file: not handed over.
        let Ok(bytes) = system::read(system, format!("{source}/{name}"), LIMIT) else {
            continue;
        };
        system::write(system, format!("{DIR}/{name}"), &bytes, 0o600)?;
        copied.push(name);
    }
    let same = system::same_file(
        system,
        format!("{source}/preferences.json"),
        format!("{folder}/preferences.json"),
    );
    let seen_by_home = if same {
        "the file Home sees there too"
    } else {
        "not what Home sees there"
    };
    safety::log(
        system,
        &format!(
            "settings hand-over from launcher {from} (opened as an app): {folder}/preferences.json \
             as it sees it is {seen_by_home}; copied for Home: {}",
            if copied.is_empty() {
                "nothing (no settings saved)".into()
            } else {
                copied.join(", ")
            }
        ),
    );
    Ok(json!({
        "handedOver": !copied.is_empty(),
        "pid": from,
        "files": copied,
        "same": same,
    }))
}
