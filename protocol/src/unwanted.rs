//! Unwanted apps: apps that carry an SDK which sells the TV's internet connection to other
//! companies' customers (a "residential proxy", which Bright Data calls "web indexing"), or which
//! mine crypto on it. LG's webOS TV Privacy Guideline bans these SDKs for every app, published
//! ones included, but copies already installed keep running: five were found on a C4 in
//! December 2026, two of them with a background service of about 150 MB that ran all day.
//!
//! These are the rules and the shapes the root helper (`helper/src/unwanted.rs`) scans with and
//! publishes, and the launcher and the server page read. Sources and what each marker rests on:
//! `docs/research/unwanted-apps.md`.
//!
//! Only names and manifests are matched: a store app's own code is encrypted on disk, its
//! service folder and JSON manifests are not. A vendor's service suffix (`<app id>.brd_sdk`) is
//! required by its integration guide and is enough alone; an SDK's client file in the app
//! folder only counts when the package also has a background service (without one the SDK
//! cannot run). Generic names (`index.js`, `service.js`) and words in an id or title never count.
use serde::{Deserialize, Serialize};

/// What the helper found (world-readable, rewritten when it changes).
pub const STATUS: &str = "/var/run/splendid/unwanted.json";
/// What the helper keeps between starts: the apps already reported, removals, the scan cache.
pub const STATE: &str = "/var/lib/splendid/unwanted.json";
/// The launcher's request: `{"remove": [app id, …]}` or `{"scan": true}`.
pub const REQUEST: &str = "/var/run/splendid/inbox/unwanted";

/// Where the TV installs store apps and developer apps. LG's own and its preinstalled partner
/// apps live elsewhere (`/usr/palm`, `/mnt/otycabi`, `/mnt/otncabi`) and are never looked at.
pub const APP_ROOTS: [&str; 2] = ["/media/cryptofs/apps", "/media/developer/apps"];
/// The developer root: its apps are removed with `dev/remove`.
pub const DEVELOPER_ROOT: &str = "/media/developer/apps";

/// Never flagged or removed, whatever they contain: LG's system apps, the Homebrew Channel
/// (root and Splendid's safety net depend on it) and Splendid's own apps.
const PROTECTED: [&str; 6] = [
    "com.webos.",
    "com.lge.",
    "com.palm.",
    "com.lgsmartplatform.",
    "org.webosbrew.",
    "uk.scoty.splendid",
];

pub fn protected(id: &str) -> bool {
    PROTECTED.iter().any(|p| id.starts_with(p))
}

/// What an SDK does with the TV.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Use {
    /// Lends the TV's internet connection to the vendor's customers.
    Proxy,
    /// Uses the TV's processor to mine crypto.
    Mining,
}

/// A file name: exactly this, or starting and ending with these (`brd_api_v1.625.64.js`).
#[derive(Clone, Copy, Debug)]
pub enum Name {
    Exact(&'static str),
    Pattern(&'static str, &'static str),
}

impl Name {
    pub fn matches(self, name: &str) -> bool {
        match self {
            Name::Exact(exact) => name.eq_ignore_ascii_case(exact),
            Name::Pattern(start, end) => {
                name.len() > start.len() + end.len()
                    && name
                        .get(..start.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(start))
                    && name
                        .get(name.len() - end.len()..)
                        .is_some_and(|s| s.eq_ignore_ascii_case(end))
            }
        }
    }
}

/// One SDK and how it shows in a webOS package.
#[derive(Debug)]
pub struct Family {
    /// Stable key, as the helper's files and the server keep it.
    pub key: &'static str,
    /// Who it works for, as people know them.
    pub name: &'static str,
    pub uses: Use,
    /// The service id suffix its vendor requires: `<app id><suffix>`.
    pub suffix: Option<&'static str>,
    /// The `description` of its service's `package.json` or `services.json`.
    pub descriptions: &'static [&'static str],
    /// The `author` of its service's `package.json`.
    pub authors: &'static [&'static str],
    /// Files only it puts in a service folder.
    pub service_files: &'static [Name],
    /// Its files in the app folder. With a suffix family these count only when the package also
    /// has a service; a miner runs in the app itself, so its files count alone.
    pub app_files: &'static [Name],
}

/// Web crypto miners (Coinhive and its successors), by the script names the NoCoin lists block.
/// Generic names (`miner.js`, `hash.wasm`) are left out: they say nothing alone.
const MINER_FILES: &[Name] = &[
    Name::Exact("coinhive.min.js"),
    Name::Exact("authedminer.js"),
    Name::Exact("deepMiner.js"),
    Name::Exact("deepMiner.min.js"),
    Name::Exact("cryptonight.wasm"),
    Name::Pattern("cryptonight-worker.", ".js"),
    Name::Exact("webxmr.js"),
    Name::Exact("xmr.min.js"),
    Name::Exact("xmr-monero.js"),
    Name::Exact("xminer.js"),
];

pub const FAMILIES: &[Family] = &[
    // Bright SDK (Bright Data, once Luminati / Hola): "Keep the .brd_sdk postfix" (its webOS
    // guide), and its integration tool renames the service with /.+(\.brd_sdk)$/. Seen on the
    // C4 as `com.mediahunterstudios.stickjump.brd_sdk` and `portal.brd_sdk`.
    Family {
        key: "bright-data",
        name: "Bright Data",
        uses: Use::Proxy,
        suffix: Some(".brd_sdk"),
        descriptions: &["Bright SDK"],
        authors: &["brightdata"],
        service_files: &[],
        app_files: &[
            Name::Exact("brd_api.js"),
            Name::Pattern("brd_api_v", ".js"),
            Name::Exact("brd_api.helper.js"),
            Name::Exact("brd_api.helper.min.js"),
            Name::Exact("brd_iframe.js"),
        ],
    },
    // Massive (joinmassive.com): the service id "must end with .massivesdk".
    Family {
        key: "massive",
        name: "Massive",
        uses: Use::Proxy,
        suffix: Some(".massivesdk"),
        descriptions: &["Massive SDK Web Service"],
        authors: &[],
        service_files: &[Name::Exact("MassiveService.js")],
        app_files: &[Name::Exact("MassiveClient.js")],
    },
    // Honeygain (Oxylabs): service `<app id>.hg_sdk`, described "Honeygain SDK".
    Family {
        key: "honeygain",
        name: "Honeygain",
        uses: Use::Proxy,
        suffix: Some(".hg_sdk"),
        descriptions: &["Honeygain SDK"],
        authors: &[],
        service_files: &[],
        app_files: &[Name::Exact("hgsdk.js")],
    },
    Family {
        key: "miner",
        name: "a crypto miner",
        uses: Use::Mining,
        suffix: None,
        descriptions: &[],
        authors: &[],
        service_files: MINER_FILES,
        app_files: MINER_FILES,
    },
];

pub fn family(key: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|f| f.key == key)
}

/// A background service of a package, as read from its folder.
#[derive(Clone, Debug, Default)]
pub struct Service {
    pub id: String,
    /// `description` of its `package.json` and `services.json`.
    pub descriptions: Vec<String>,
    /// `author` of its `package.json`.
    pub authors: Vec<String>,
    /// File names in its folder (top level).
    pub files: Vec<String>,
    /// It has a `services.json` or `package.json`, so LG can start it. An app that dropped an
    /// SDK in an update keeps the folder with only the data the SDK wrote (`data/`, its logs):
    /// that is not a service and says nothing about the app now.
    pub registered: bool,
}

/// What the helper read of one installed app.
#[derive(Clone, Debug, Default)]
pub struct Package {
    pub id: String,
    pub services: Vec<Service>,
    /// File names anywhere in the app folder (a bounded walk).
    pub app_files: Vec<String>,
}

/// One reason a package is flagged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub family: &'static str,
    /// What was seen, for the log and the server page: `service com.x.brd_sdk`.
    pub evidence: String,
}

/// Which unwanted SDKs a package carries, and why. Empty for protected apps.
pub fn inspect(package: &Package) -> Vec<Hit> {
    let mut hits: Vec<Hit> = vec![];
    if protected(&package.id) {
        return hits;
    }
    let mut add = |family: &'static str, evidence: String| {
        if !hits.iter().any(|h| h.family == family) {
            hits.push(Hit { family, evidence });
        }
    };
    let own = format!("{}.", package.id);
    let services: Vec<&Service> = package.services.iter().filter(|s| s.registered).collect();
    for family in FAMILIES {
        for service in &services {
            // LG makes a service's id begin with its app's: `<app id>.brd_sdk`.
            if let Some(suffix) = family.suffix
                && service
                    .id
                    .strip_suffix(suffix)
                    .is_some_and(|rest| rest == package.id || rest.starts_with(&own))
            {
                add(family.key, format!("service {}", service.id));
            }
            if service.descriptions.iter().any(|d| {
                family
                    .descriptions
                    .iter()
                    .any(|f| d.trim().eq_ignore_ascii_case(f))
            }) {
                add(
                    family.key,
                    format!("service {} described as its SDK", service.id),
                );
            }
            if service.authors.iter().any(|a| {
                family
                    .authors
                    .iter()
                    .any(|f| a.trim().eq_ignore_ascii_case(f))
            }) {
                add(family.key, format!("service {} by its vendor", service.id));
            }
            if let Some(file) = service
                .files
                .iter()
                .find(|file| family.service_files.iter().any(|n| n.matches(file)))
            {
                add(family.key, format!("service {} has {file}", service.id));
            }
        }
        // A client file says the SDK was built in; it runs only with a background service.
        let runs = family.suffix.is_none() || !services.is_empty();
        if runs
            && let Some(file) = package
                .app_files
                .iter()
                .find(|file| family.app_files.iter().any(|n| n.matches(file)))
        {
            add(family.key, format!("app file {file}"));
        }
    }
    hits
}

/// An app the helper flagged.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Found {
    pub id: String,
    pub title: String,
    pub version: String,
    /// Family keys ([`FAMILIES`]).
    pub families: Vec<String>,
    /// Its background services (the ones that do the work).
    pub services: Vec<String>,
    /// Why it was flagged.
    pub evidence: Vec<String>,
    /// Installed in developer mode (removed with `dev/remove`).
    pub developer: bool,
    /// One of its services or the app itself runs now.
    pub running: bool,
    /// Their memory (resident, kB) when last looked.
    pub memory_kb: u64,
    /// Being removed now.
    pub removing: bool,
    /// Why the last removal failed.
    pub error: Option<String>,
}

/// An app the helper removed.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Removed {
    pub id: String,
    pub title: String,
    pub families: Vec<String>,
    /// Wall-clock seconds.
    pub at: u64,
    /// Removed by "Block unwanted apps" as it installed, not asked for.
    pub blocked: bool,
}

/// The helper's board ([`STATUS`]).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Board {
    /// Wall-clock seconds of the last check.
    pub at: u64,
    /// Apps looked at.
    pub checked: usize,
    /// "Block unwanted apps" as the last check read it.
    pub block: bool,
    pub apps: Vec<Found>,
    /// The last removals, newest first.
    pub removed: Vec<Removed>,
}

/// "Bright Data" or "Bright Data and Massive".
pub fn names(families: &[String]) -> String {
    let names: Vec<&str> = families
        .iter()
        .filter_map(|key| family(key).map(|f| f.name))
        .collect();
    match names.as_slice() {
        [] => "an unknown SDK".into(),
        [one] => (*one).into(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What they do, in a few words: "sells this TV's internet connection".
pub fn what(families: &[String]) -> &'static str {
    let mining = families
        .iter()
        .any(|key| family(key).is_some_and(|f| f.uses == Use::Mining));
    let proxy = families
        .iter()
        .any(|key| family(key).is_some_and(|f| f.uses == Use::Proxy));
    match (proxy, mining) {
        (true, true) => "sells this TV's internet connection and mines crypto on it",
        (false, true) => "mines crypto on this TV",
        _ => "sells this TV's internet connection",
    }
}

/// "Found on this TV" as one line (Settings and the server page).
pub fn summary(board: &Board) -> String {
    match board.apps.as_slice() {
        [] => format!(
            "None · {} app{} checked",
            board.checked,
            if board.checked == 1 { "" } else { "s" }
        ),
        apps => apps
            .iter()
            .map(|a| {
                let running = if a.running { ", running now" } else { "" };
                format!("{} ({}{running})", a.title, names(&a.families))
            })
            .collect::<Vec<_>>()
            .join(" · "),
    }
}

/// The last removals, for the server page's note.
pub fn removed_note(board: &Board) -> Option<String> {
    let lines: Vec<String> = board
        .removed
        .iter()
        .take(3)
        .map(|r| {
            let how = if r.blocked {
                "blocked as it installed"
            } else {
                "removed"
            };
            format!("{} {how} ({})", r.title, names(&r.families))
        })
        .collect();
    (!lines.is_empty()).then(|| format!("Unwanted apps: {}", lines.join(" · ")))
}

/// The launcher's request ([`REQUEST`]).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Request {
    pub remove: Vec<String>,
    pub scan: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(id: &str) -> Service {
        Service {
            id: id.into(),
            registered: true,
            ..Service::default()
        }
    }

    fn families(package: &Package) -> Vec<&'static str> {
        inspect(package).into_iter().map(|h| h.family).collect()
    }

    #[test]
    fn vendor_service_suffixes_flag_alone() {
        let stick = Package {
            id: "com.mediahunterstudios.stickjump".into(),
            services: vec![service("com.mediahunterstudios.stickjump.brd_sdk")],
            app_files: vec!["index.html".into()],
        };
        assert_eq!(families(&stick), ["bright-data"]);
        let portal = Package {
            id: "portal".into(),
            services: vec![service("portal.brd_sdk")],
            ..Package::default()
        };
        assert_eq!(inspect(&portal)[0].evidence, "service portal.brd_sdk");
        let massive = Package {
            id: "com.joinmassive.sampleapp".into(),
            services: vec![service("com.joinmassive.sampleapp.massivesdk")],
            ..Package::default()
        };
        assert_eq!(families(&massive), ["massive"]);
        let honey = Package {
            id: "com.example.game".into(),
            services: vec![service("com.example.game.hg_sdk")],
            ..Package::default()
        };
        assert_eq!(families(&honey), ["honeygain"]);
    }

    #[test]
    fn a_suffix_counts_only_on_the_apps_own_service() {
        // Another app's service name, or the suffix inside a word, is not the SDK.
        let other = Package {
            id: "com.example.game".into(),
            services: vec![
                service("com.example.other.brd_sdk"),
                service("com.example.game.brd_sdkx"),
            ],
            ..Package::default()
        };
        assert!(inspect(&other).is_empty());
        // Words in the id say nothing.
        let named = Package {
            id: "com.massive.brightdata.hg_sdk".into(),
            services: vec![service("com.massive.brightdata.hg_sdk.service")],
            ..Package::default()
        };
        assert!(inspect(&named).is_empty());
    }

    #[test]
    fn manifests_and_service_files_flag_a_renamed_service() {
        let renamed = Package {
            id: "com.example.tv".into(),
            services: vec![Service {
                id: "com.example.tv.helper".into(),
                descriptions: vec!["Bright SDK".into()],
                ..service("")
            }],
            ..Package::default()
        };
        assert_eq!(families(&renamed), ["bright-data"]);
        let by_author = Package {
            id: "com.example.tv".into(),
            services: vec![Service {
                id: "com.example.tv.svc".into(),
                authors: vec!["brightdata".into()],
                ..service("")
            }],
            ..Package::default()
        };
        assert_eq!(families(&by_author), ["bright-data"]);
        let massive = Package {
            id: "com.example.tv".into(),
            services: vec![Service {
                id: "com.example.tv.svc".into(),
                files: vec!["package.json".into(), "MassiveService.js".into()],
                ..service("")
            }],
            ..Package::default()
        };
        assert_eq!(families(&massive), ["massive"]);
    }

    #[test]
    fn client_files_need_a_service_but_miners_do_not() {
        let mut package = Package {
            id: "com.example.tv".into(),
            services: vec![],
            app_files: vec!["brd_api_v1.625.64.js".into(), "hgsdk.js".into()],
        };
        // Without a service the SDK cannot run: a remnant, not flagged.
        assert!(inspect(&package).is_empty());
        package.services.push(service("com.example.tv.service"));
        assert_eq!(families(&package), ["bright-data", "honeygain"]);
        let miner = Package {
            id: "com.example.clock".into(),
            app_files: vec!["js".into(), "cryptonight-worker.7f3a.js".into()],
            ..Package::default()
        };
        assert_eq!(families(&miner), ["miner"]);
        // Generic names alone are nothing.
        let plain = Package {
            id: "com.example.clock".into(),
            services: vec![service("com.example.clock.service")],
            app_files: vec!["miner.js".into(), "index.js".into(), "service.js".into()],
        };
        assert!(inspect(&plain).is_empty());
    }

    #[test]
    fn the_c4s_apps_are_read_as_they_are() {
        // Seen on a C4 (webOS 11.2) in December 2026: Neon Spin carries the whole SDK...
        let neon = Package {
            id: "com.desoline.neonspin".into(),
            services: vec![Service {
                descriptions: vec!["Bright SDK".into(), "Bright SDK".into()],
                authors: vec!["brightdata".into()],
                files: vec![
                    "index.js".into(),
                    "package.json".into(),
                    "services.json".into(),
                ],
                ..service("com.desoline.neonspin.brd_sdk")
            }],
            app_files: vec![
                "index.html".into(),
                "qr_brd.png".into(),
                "brd_api.helper.min.js".into(),
                "brd_api.mock.js".into(),
                "brd_api_v1.597.806.js".into(),
            ],
        };
        assert_eq!(families(&neon), ["bright-data"]);
        // ...while Arrow Tap Puzzle dropped it in an update and kept only the data it wrote.
        let arrow = Package {
            id: "com.inlogic.arrowtappuzzle".into(),
            services: vec![Service {
                id: "com.inlogic.arrowtappuzzle.brd_sdk".into(),
                files: vec!["data".into()],
                registered: false,
                ..Service::default()
            }],
            app_files: vec!["index.html".into()],
        };
        assert!(inspect(&arrow).is_empty());
        // Words that only contain a miner's name ("mineral", a locale called xmr) are nothing.
        let tower = Package {
            id: "com.busidol.tower.lgwebos".into(),
            app_files: vec![
                "title_text_mineral.png".into(),
                "8_mineral.mp3".into(),
                "xmr".into(),
            ],
            ..Package::default()
        };
        assert!(inspect(&tower).is_empty());
    }

    #[test]
    fn lg_homebrew_and_splendid_are_never_flagged() {
        for id in [
            "com.webos.app.home",
            "com.lge.app.x",
            "com.palm.app.settings",
            "org.webosbrew.hbchannel",
            "uk.scoty.splendid.player",
        ] {
            let package = Package {
                id: id.into(),
                services: vec![service(&format!("{id}.brd_sdk"))],
                app_files: vec!["coinhive.min.js".into()],
            };
            assert!(inspect(&package).is_empty(), "{id}");
        }
    }

    #[test]
    fn names_and_summaries_read_plainly() {
        assert_eq!(names(&["bright-data".into()]), "Bright Data");
        assert_eq!(
            names(&["bright-data".into(), "massive".into(), "honeygain".into()]),
            "Bright Data, Massive and Honeygain"
        );
        assert_eq!(what(&["miner".into()]), "mines crypto on this TV");
        let mut board = Board {
            checked: 41,
            ..Board::default()
        };
        assert_eq!(summary(&board), "None · 41 apps checked");
        board.apps.push(Found {
            id: "portal".into(),
            title: "Free Games".into(),
            families: vec!["bright-data".into()],
            running: true,
            ..Found::default()
        });
        assert_eq!(summary(&board), "Free Games (Bright Data, running now)");
        assert!(removed_note(&board).is_none());
        board.removed.push(Removed {
            id: "x".into(),
            title: "Stick Jump".into(),
            families: vec!["bright-data".into()],
            at: 1,
            blocked: true,
        });
        assert_eq!(
            removed_note(&board).unwrap(),
            "Unwanted apps: Stick Jump blocked as it installed (Bright Data)"
        );
    }

    #[test]
    fn file_patterns_match_whole_names() {
        let pattern = Name::Pattern("brd_api_v", ".js");
        assert!(pattern.matches("brd_api_v1.625.64.js"));
        assert!(!pattern.matches("brd_api_v.js"));
        assert!(!pattern.matches("my_brd_api_v1.js"));
        assert!(Name::Exact("hgsdk.js").matches("HGSDK.js"));
    }
}
