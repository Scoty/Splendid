//! The ad blocker (Settings › System › Privacy › Block LG's ad servers): LG's ad, tracking and
//! screen-recognition servers answered with nowhere, through the TV's hosts file. The names and
//! the mount sequence are GlassHouse's research (MIT, Rory Gallagher), re-implemented; only its
//! "ads and telemetry" tier, never the one that also cuts LG's store, updates and clock.
//!
//! `/etc/hosts` is never written: Splendid's table (`/var/lib/splendid/hosts`, the TV's own
//! lines first, then the blocked names) is bind-mounted over it, and taken off again when the
//! blocker goes off or Splendid is removed. Nothing survives a restart without the supervisor
//! putting it back. Details that matter:
//!
//! - The mount is made a slave, before (when the mount under it is shared) and after binding:
//!   otherwise it propagates to other mount namespaces' files (GlassHouse saw it land on
//!   `/tmp/hosts` on a C2 and on another tool's file on a B4).
//! - Once mounted the table is rewritten in place, never renamed: the mount holds its inode.
//! - LG's names that also serve the TV's clock (`*.nextlgsdp.com`, `*.tv.wiselg.com`) are never
//!   blocked: webOS sets its clock from them, and blocking them with a wrong clock leaves every
//!   HTTPS connection failing until the next restart.
//! - Apps in LG's jails have a copy of the hosts file from their launch: the copies of running
//!   apps are brought up to date, and given back when the blocker goes off.
//! - When the Homebrew Channel blocks TV updates through the hosts file, its names are kept in
//!   the table, since the table covers its file.
use crate::system::{self, System};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};
use std::io::Write;
use std::path::Path;

pub const HOSTS: &str = "/etc/hosts";
pub const TABLE: &str = "/var/lib/splendid/hosts";
pub const STATUS: &str = "/var/run/splendid/adblock.json";
const JAILS: &str = "/var/palm/jail";
const BEGIN: &str =
    "# splendid-adblock begin: LG's ad and tracking servers (Settings › System › Privacy)";
const END: &str = "# splendid-adblock end";
/// The Homebrew Channel's switch for blocking TV updates, and the names it blocks.
const BLOCK_UPDATES: &str = "/var/luna/preferences/webosbrew_block_updates";
const UPDATE_HOSTS: [&str; 6] = [
    "snu.lge.com",
    "su.lge.com",
    "su-ssl.lge.com",
    "snu-dev.lge.com",
    "su-dev.lge.com",
    "nsu.lge.com",
];

/// LG's ad servers, Alphonso's screen recognition (LG Ad Solutions), beacons, remote
/// diagnostics.
const ADS: &[&str] = &[
    "ad.lgappstv.com",
    "ad.lgsmartad.com",
    "info.lgsmartad.net",
    "lgad.cjpowercast.com",
    "ibis.lgappstv.com",
    "ibs.lgappstv.com",
    "lgsmartad.com",
    "rdx.lgtvcommon.com",
    "aic.lgtvcommon.com",
    "smartad.lge.com",
    "smartclip.com",
    "smartclip-services.com",
    "yumenetworks.com",
    "alphonso.tv",
    "lgads.tv",
    "ad-inserter.alphonso.tv",
    "config-overlay-ads.alphonso.tv",
    "prov-lg.alphonso.tv",
    "prov.alphonso.tv",
    "eulacheck.alphonso.tv",
    "bl-server.alphonso.tv",
    "clockskew.alphonso.tv",
    "acrdb.alphonso.tv",
    "ads.alphonso.tv",
    "api.alphonso.tv",
    "tvads.alphonso.tv",
    "sync.alphonso.tv",
    "tr.alphonso.tv",
    "tn.alphonso.tv",
    "insights.alphonso.tv",
    "bwlkup.alphonso.tv",
    "eu-acr86.alphonso.tv",
    "ruc.cdpbeacon.lgtvcommon.com",
    "eic-rum.elsa.lgecloudapm.com",
    "lgecloudapm.com",
    "tracking.lgtvsdp.com",
    "rone-aic.lge.com",
    "rone-eic.lge.com",
    "rone-kic.lge.com",
    "rone-saic.lge.com",
    "rone-tv-aic.lge.com",
    "rone-tv-cic.lge.com",
    "rone-tv-eic.lge.com",
    "rone-tv-kic.lge.com",
    "rone-tv-saic.lge.com",
];

/// Names the TV builds with a region or country in front (`gb.info.lgsmartad.com`): a hosts
/// file matches whole names only.
const REGIONAL: &[&str] = &[
    "ad.lgsmartad.com",
    "info.lgsmartad.com",
    "ads.lgtvcommon.com",
    "videoads.lgtvcommon.com",
    "rdx2.lgtvsdp.com",
    "elastic.lgwebostv.com",
    "ibs.lgappstv.com",
    "ibsstat.lgappstv.com",
    "cdpbeacon.lgtvcommon.com",
    "cdpbeacon2.lgtvcommon.com",
    "wau.lgtvcommon.com",
    "api.adts.lgtvcommon.com",
];
const REGIONS: [&str; 10] = [
    "aic", "eic", "kic", "eu", "eu7", "af", "as", "la", "me", "na",
];
/// Countries LG is seen using, besides the TV's own.
const COUNTRIES: [&str; 7] = ["us", "gb", "au", "br", "ca", "de", "fr"];

/// Never blocked: they set the TV's clock.
fn clock_host(name: &str) -> bool {
    ["nextlgsdp.com", "tv.wiselg.com"]
        .iter()
        .any(|d| name == *d || name.ends_with(&format!(".{d}")))
}

/// Every name blocked, for a TV in `country` (two letters, if known).
pub fn names(country: Option<&str>, block_updates: bool) -> Vec<String> {
    let mut prefixes: Vec<&str> = REGIONS.to_vec();
    prefixes.extend(COUNTRIES);
    if let Some(c) = country
        && !prefixes.contains(&c)
    {
        prefixes.push(c);
    }
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    let mut add = |name: String| {
        if !clock_host(&name) && seen.insert(name.clone()) {
            out.push(name);
        }
    };
    for name in ADS {
        add((*name).to_owned());
    }
    for name in REGIONAL {
        add((*name).to_owned());
        for prefix in &prefixes {
            add(format!("{prefix}.{name}"));
        }
    }
    if block_updates {
        for name in UPDATE_HOSTS {
            add(name.to_owned());
        }
    }
    out
}

/// The table: the TV's own lines (Splendid's block taken out), then the blocked names, each for
/// IPv4 and IPv6 (without the IPv6 one the connection goes out over IPv6).
pub fn table(current: &str, names: &[String]) -> String {
    let mut out = String::new();
    let mut inside = false;
    let mut localhost = false;
    for line in current.lines() {
        if line.starts_with("# splendid-adblock begin") {
            inside = true;
            continue;
        }
        if line == END {
            inside = false;
            continue;
        }
        if inside {
            continue;
        }
        localhost |= line
            .split('#')
            .next()
            .unwrap_or("")
            .split_whitespace()
            .skip(1)
            .any(|n| n == "localhost");
        out.push_str(line);
        out.push('\n');
    }
    if !localhost {
        out.insert_str(
            0,
            "127.0.0.1\tlocalhost\n::1\tlocalhost ip6-localhost ip6-loopback\n",
        );
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    out.push('\n');
    out.push_str(BEGIN);
    out.push('\n');
    for name in names {
        out.push_str(&format!("0.0.0.0\t{name}\n::\t{name}\n"));
    }
    out.push_str(END);
    out.push('\n');
    out
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    pub on: bool,
    pub names: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn read_status(system: &impl System) -> Option<Status> {
    serde_json::from_value(system::json(system, STATUS).ok()?).ok()
}

/// A hosts file, whole (not trimmed: the table is compared and rebuilt as it is). `/etc/hosts`
/// itself may be a link on some firmware, so it is followed; a jail's copy never is.
fn hosts_text(system: &impl System, path: &str, follow: bool) -> Option<String> {
    const LIMIT: usize = 1024 * 1024;
    let bytes = if follow {
        let bytes = std::fs::read(system.path(Path::new(path))).ok()?;
        (bytes.len() <= LIMIT).then_some(bytes)?
    } else {
        system::read(system, path, LIMIT).ok()?
    };
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What the server page says about the blocker above the Privacy page.
pub fn page_note(system: &impl System) -> Option<String> {
    let status = read_status(system)?;
    Some(match status.error {
        Some(e) => format!("Ad blocker: couldn't block: {e}"),
        None if status.on => format!("Ad blocker: blocking {} names", status.names),
        None => return None,
    })
}

/// Whether the hosts file the TV sees now is Splendid's table.
pub fn mounted(system: &impl System) -> bool {
    system::exists(system, TABLE) && system::same_file(system, HOSTS, TABLE)
}

/// Whether the mount on top at `/etc/hosts` is shared with other mount namespaces.
fn top_shared(system: &impl System) -> bool {
    system::text(system, "/proc/self/mountinfo")
        .unwrap_or_default()
        .lines()
        .rfind(|line| line.split_whitespace().nth(4) == Some(HOSTS))
        .is_some_and(|line| {
            line.split(" - ")
                .next()
                .unwrap_or("")
                .split_whitespace()
                .skip(6)
                .any(|f| f.starts_with("shared:"))
        })
}

#[derive(Default)]
pub struct Keeper {
    /// The inputs the table was built from: (country, Homebrew Channel's update block).
    built: Option<(Option<String>, bool)>,
    country: Option<String>,
    country_read: Option<u64>,
    /// Uptimes (ms) at which the jails' copies are brought up to date again.
    jail_checks: VecDeque<u64>,
    /// The last failure, not repeated every few seconds.
    failed_at: Option<u64>,
}

/// The launcher's choice.
pub fn wanted(system: &impl System) -> bool {
    crate::agent::preferences_path(system)
        .and_then(|p| system::json(system, p).ok())
        .is_some_and(|p| p["privacy"]["blocker"] == true)
}

impl Keeper {
    /// Called every few seconds by the supervisor.
    pub fn step(&mut self, system: &impl System, now: u64) {
        // Safe mode takes it off too: everything Splendid changes stops there.
        let wanted = wanted(system) && crate::safety::safe_mode(system).is_none();
        let mounted = mounted(system);
        let resting = self
            .failed_at
            .is_some_and(|t| now.saturating_sub(t) < 10 * 60_000);
        if !wanted {
            self.built = None;
            if (mounted || system::exists(system, TABLE)) && !resting {
                if self.stop(system) {
                    self.failed_at = None;
                    self.jail_checks = [now, now + 5_000, now + 30_000].into();
                } else {
                    self.failed_at = Some(now);
                }
            }
            self.run_jail_checks(system, now, false);
            return;
        }
        if resting {
            return;
        }
        if self
            .country_read
            .is_none_or(|t| now.saturating_sub(t) >= 60 * 60_000)
        {
            self.country_read = Some(now);
            self.country = country(system);
        }
        let inputs = (self.country.clone(), system::exists(system, BLOCK_UPDATES));
        if mounted && self.built.as_ref() == Some(&inputs) {
            self.run_jail_checks(system, now, true);
            return;
        }
        let result = self.start(system, &inputs, mounted);
        match result {
            Ok(count) => {
                self.failed_at = None;
                self.built = Some(inputs);
                self.jail_checks = [now, now + 5_000, now + 30_000].into();
                let _ = system::write_json(
                    system,
                    STATUS,
                    &Status {
                        on: true,
                        names: count,
                        error: None,
                    },
                );
            }
            Err(e) => {
                self.failed_at = Some(now);
                crate::safety::log(system, &format!("adblock: {e}"));
                let _ = system::write_json(
                    system,
                    STATUS,
                    &Status {
                        on: false,
                        names: 0,
                        error: Some(e),
                    },
                );
            }
        }
        self.run_jail_checks(system, now, true);
    }

    /// Splendid removed: the hosts file and the jails' copies are LG's again.
    pub fn give_back(&mut self, system: &impl System) {
        let _ = self.stop(system);
        sync_jails(system, false);
        let _ = system::remove(system, STATUS);
    }

    /// Builds the table and mounts it, or rewrites it in place when already mounted.
    fn start(
        &mut self,
        system: &impl System,
        inputs: &(Option<String>, bool),
        mounted: bool,
    ) -> crate::Result<usize> {
        let names = names(inputs.0.as_deref(), inputs.1);
        let current = hosts_text(system, HOSTS, true).ok_or("/etc/hosts can't be read")?;
        let content = table(&current, &names);
        if mounted {
            // The mount holds this inode: write it in place.
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(system.path(Path::new(TABLE)))
                .map_err(|e| format!("{TABLE}: {e}"))?;
            file.write_all(content.as_bytes())
                .and_then(|()| file.sync_all())
                .map_err(|e| format!("{TABLE}: {e}"))?;
            return Ok(names.len());
        }
        system::mkdir(system, crate::STATE)?;
        system::write(system, TABLE, content.as_bytes(), 0o644)?;
        system::chmod(system, TABLE, 0o644)?;
        if top_shared(system) {
            system::command(system, "/bin/mount", &["--make-slave", HOSTS])?;
        }
        system::command(system, "/bin/mount", &["--bind", TABLE, HOSTS])?;
        if let Err(e) = system::command(system, "/bin/mount", &["--make-slave", HOSTS]) {
            // A shared mount must not stay: take it off again.
            let _ = system::command(system, "/bin/umount", &[HOSTS]);
            return Err(format!("the hosts mount could not be made private: {e}"));
        }
        crate::safety::log(
            system,
            &format!("adblock: on, {} names blocked", names.len()),
        );
        Ok(names.len())
    }

    /// Takes Splendid's table off `/etc/hosts` (only Splendid's: another layer stays). Returns
    /// whether it is off.
    fn stop(&mut self, system: &impl System) -> bool {
        for _ in 0..3 {
            if !mounted(system) {
                break;
            }
            if system::command(system, "/bin/umount", &[HOSTS]).is_err() {
                let _ = system::command(system, "/bin/umount", &["-l", HOSTS]);
            }
        }
        if mounted(system) {
            crate::safety::log(system, "adblock: /etc/hosts could not be unmounted");
            return false;
        }
        let _ = system::remove(system, TABLE);
        let _ = system::remove(system, STATUS);
        crate::safety::log(system, "adblock: off");
        true
    }

    fn run_jail_checks(&mut self, system: &impl System, now: u64, on: bool) {
        let mut due = false;
        while self.jail_checks.front().is_some_and(|t| now >= *t) {
            self.jail_checks.pop_front();
            due = true;
        }
        if due {
            sync_jails(system, on);
        }
    }
}

/// The TV's two-letter country, for LG's country-prefixed names.
fn country(system: &impl System) -> Option<String> {
    let reply = system::luna(
        system,
        "com.webos.settingsservice",
        "getSystemSettings",
        &json!({"category": "option", "keys": ["smartServiceCountryCode2"]}),
    )
    .ok()?;
    let code = reply["settings"]["smartServiceCountryCode2"]
        .as_str()?
        .to_ascii_lowercase();
    (code.len() == 2 && code.bytes().all(|b| b.is_ascii_lowercase())).then_some(code)
}

/// Brings the copies of the hosts file in LG's app jails in line: on, every copy becomes the
/// table; off, only copies of the table go back to the hosts file the TV has now. A link or a
/// mounted file is left alone, and a copy keeps its owner and mode.
fn sync_jails(system: &impl System, on: bool) {
    use std::os::unix::fs::MetadataExt;
    let Ok(entries) = std::fs::read_dir(system.path(Path::new(JAILS))) else {
        return;
    };
    let Some(wanted) = hosts_text(system, HOSTS, true) else {
        return;
    };
    if on && !wanted.lines().any(|l| l == BEGIN) {
        // The table isn't what the TV sees (the mount failed): copies stay as they are.
        return;
    }
    let mount_points: BTreeSet<String> = system::mounts(system)
        .unwrap_or_default()
        .into_iter()
        .map(|(_, point)| point)
        .collect();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let copy = format!("{JAILS}/{name}/etc/hosts");
        let Ok(meta) = std::fs::symlink_metadata(system.path(Path::new(&copy))) else {
            continue;
        };
        if !meta.file_type().is_file() || mount_points.contains(&copy) {
            continue;
        }
        let Some(text) = hosts_text(system, &copy, false) else {
            continue;
        };
        let ours = text
            .lines()
            .any(|l| l.starts_with("# splendid-adblock begin"));
        if text == wanted || (!on && !ours) {
            continue;
        }
        if let Err(e) = system::write_owned(
            system,
            &copy,
            wanted.as_bytes(),
            meta.mode() & 0o7777,
            Some((meta.uid(), meta.gid())),
        ) {
            crate::safety::log(system, &format!("adblock: {copy}: {e}"));
        }
    }
}
