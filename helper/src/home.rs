//! Taking over LG's Home slot and giving it back.
//!
//! Method ("manifest", webOS 25/26 = internal 10.x/11.x): a directory holding a native manifest
//! with LG's Home id and symlinks to the installed Splendid files is bind-mounted over
//! `/usr/palm/applications/com.webos.app.home`. SAM re-reads that one app through
//! `blockSystemApp` + `releaseBlockSystemApp`; only after `getAppInfo` reports the staged manifest
//! is LG's Home process stopped. Everything is volatile: a reboot or an unmount restores stock.
//!
//! Ported from ecklf/lg-luma `tv-helper/src/home.rs` (MIT, Copyright (c) 2026 Luma
//! contributors), reduced to the manifest method. GlassHouse's findings (MIT, Rory Gallagher)
//! shaped the ordering rules: never restart SAM, never block without a proven release, verify
//! before killing, release stale blocks at every boot.
use crate::{
    APP, EXE, RUN, Result, STATE, accepted,
    system::{self, System},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub const HOME: &str = "com.webos.app.home";
pub const CONFIG: &str = "/var/lib/splendid/state.json";
pub const STAGE: &str = "/var/lib/splendid/stage";
pub const TARGET: &str = "/usr/palm/applications/com.webos.app.home";
/// Present while the takeover mount is active (volatile).
pub const MARKER: &str = "/var/run/splendid/home";
const BLOCK_SCHEMA: &str = "/etc/palm/schemas/sam/applicationManager.blockSystemApp.schema";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub enabled: bool,
    #[serde(default = "default_method")]
    pub method: String,
    pub app_dir: String,
    /// LG's own Home manifest, saved before the first takeover.
    pub stock: Value,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_method() -> String {
    "manifest".into()
}

impl Config {
    fn validate(&self) -> Result<()> {
        if self.method != "manifest" {
            return Err("Unsupported Home method".into());
        }
        let dir = Path::new(&self.app_dir);
        if !dir.is_absolute()
            || dir
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err("Invalid installed directory".into());
        }
        if self.stock["id"] != HOME {
            return Err("Saved stock Home identity does not match".into());
        }
        Ok(())
    }
}

pub fn load(system: &impl System) -> Result<Option<Config>> {
    if !system::exists(system, CONFIG) {
        return Ok(None);
    }
    let config: Config =
        serde_json::from_value(system::json(system, CONFIG)?).map_err(|e| e.to_string())?;
    config.validate()?;
    Ok(Some(config))
}

/// webOS major version from `/etc/starfish-release` ("Rockhopper release 10.3.1-...").
pub fn webos_major(release: &str) -> Option<u32> {
    release
        .split("release")
        .nth(1)
        .and_then(|s| s.trim_start().split('.').next())
        .and_then(|s| s.parse::<u32>().ok())
}

/// Whether this firmware supports the manifest takeover. webOS 9 (2024) has no
/// `releaseBlockSystemApp`, so a mounted manifest is never re-read there (verified upstream on
/// a G4 with 9.2.4); webOS 5/6 lose Widevine/ESN when LG's Home is mounted over (GlassHouse).
pub fn supported(release: &str) -> Result<()> {
    match webos_major(release) {
        Some(10 | 11) => Ok(()),
        Some(v) => Err(format!(
            "Splendid can take over Home on webOS 25/26 (internal 10.x/11.x). This TV runs \
             internal webOS {v}; use Splendid as a normal app with \"Open at power on\"."
        )),
        None => Err("Unknown webOS release".into()),
    }
}

pub struct Home<'a, S: System> {
    system: &'a S,
}

impl<'a, S: System> Home<'a, S> {
    pub fn new(system: &'a S) -> Self {
        Self { system }
    }

    fn luna(&self, method: &str, payload: Value) -> Result<Value> {
        system::luna(
            self.system,
            "com.webos.applicationManager",
            method,
            &payload,
        )
    }

    pub fn foreground(&self) -> Result<String> {
        accepted(self.luna("getForegroundAppInfo", json!({}))?)?["appId"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| "Invalid foreground app".into())
    }

    /// Our stage is what is mounted on LG's Home directory.
    pub fn mounted(&self) -> bool {
        system::same_file(self.system, STAGE, TARGET)
    }

    /// Someone else's mount over LG's Home: never touched.
    pub fn foreign_mount(&self) -> Result<bool> {
        Ok(!self.mounted()
            && system::mounts(self.system)?
                .iter()
                .any(|(_, p)| p == TARGET || p.starts_with(&format!("{TARGET}/"))))
    }

    fn unmount(&self) -> Result<()> {
        if let Err(error) = system::command(self.system, "/bin/umount", &[TARGET]) {
            eprintln!("Splendid Home: {error}; detaching the mount");
            system::command(self.system, "/bin/umount", &["-l", TARGET])?;
        }
        Ok(())
    }

    /// Every Home instance: LG's native or Flutter Home, or Splendid running under Home's id.
    fn home_pids(&self, app_dir: &str) -> Vec<u32> {
        system::processes(self.system)
            .into_iter()
            .filter(|(_, args, exe)| is_home_process(args, exe.as_deref(), app_dir, self.system))
            .map(|(pid, ..)| pid)
            .collect()
    }

    fn stop_home(&self, app_dir: &str) -> Result<()> {
        let pids = self.home_pids(app_dir);
        for pid in &pids {
            self.system.signal(*pid, false)?;
        }
        for _ in 0..5 {
            if pids
                .iter()
                .all(|pid| !system::exists(self.system, format!("/proc/{pid}")))
            {
                return Ok(());
            }
            self.system.pause();
        }
        for pid in &pids {
            let _ = self.system.signal(*pid, true);
        }
        Ok(())
    }

    pub fn launch(&self, id: &str) -> Result<()> {
        accepted(self.luna("launch", json!({ "id": id }))?).map(|_| ())
    }

    /// Releases a block of LG's Home. Safe to call when nothing is blocked; the boot hook calls
    /// it every boot because a block left by an interrupted run persists across reboots.
    pub fn release_block(&self) -> Result<()> {
        let mut last = String::new();
        for _ in 0..3 {
            match self.luna("releaseBlockSystemApp", json!({ "id": HOME })) {
                Ok(reply) => {
                    let text = reply["errorText"]
                        .as_str()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if reply["returnValue"] == true
                        || (text.contains("not") && text.contains("blocked"))
                    {
                        return Ok(());
                    }
                    last = reply.to_string();
                }
                Err(error) => last = error,
            }
            self.system.pause();
        }
        Err(format!("Could not release Home: {last}"))
    }

    /// Makes SAM read Home's manifest again and waits until it reports `expected`.
    fn reread(&self, expected: &Value) -> Result<()> {
        let mut payload = json!({ "id": HOME });
        if system::read(self.system, BLOCK_SCHEMA, 256 * 1024)
            .is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains("\"forceBlockSystemApp\""))
        {
            payload["forceBlockSystemApp"] = json!(false);
        }
        // Release even if the block timed out after taking effect; keep the first error.
        let blocked = self.luna("blockSystemApp", payload).and_then(|reply| {
            let text = reply["errorText"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase();
            if text.contains("already") && text.contains("blocked") {
                Ok(reply)
            } else {
                accepted(reply)
            }
        });
        let released = self.release_block();
        match (blocked, released) {
            (Err(block), Err(release)) => {
                return Err(format!("{block}; release also failed: {release}"));
            }
            (Err(error), _) | (_, Err(error)) => return Err(error),
            _ => {}
        }
        for _ in 0..15 {
            let reply = accepted(self.luna("getAppInfo", json!({ "id": HOME }))?)?;
            let info = &reply["appInfo"];
            let main = expected["main"].as_str();
            if info.is_object()
                && info["type"] == expected["type"]
                && main.is_none_or(|main| {
                    Path::new(info["main"].as_str().unwrap_or("")).file_name()
                        == Path::new(main).file_name()
                })
            {
                return Ok(());
            }
            self.system.pause();
        }
        Err("SAM did not read the expected Home manifest".into())
    }

    /// Builds the stage: our manifest under Home's id plus links to the installed files.
    pub fn stage(&self, app_dir: &str) -> Result<()> {
        let mut manifest = system::json(self.system, format!("{app_dir}/appinfo.json"))?;
        if manifest["id"] != APP || manifest["type"] != "native" || manifest["main"] != EXE {
            return Err("Enable this from an installed native Splendid package".into());
        }
        system::mkdir(self.system, STAGE)?;
        let mut links = vec![EXE.to_owned(), "assets".into(), "lib".into()];
        for key in ["icon", "largeIcon", "splashBackground"] {
            if let Some(name) = manifest[key].as_str() {
                let path = Path::new(name);
                if path.is_absolute()
                    || path
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                {
                    return Err("Invalid package artwork path".into());
                }
                links.push(name.into());
            }
        }
        links.sort();
        links.dedup();
        for name in links {
            let link = Path::new(STAGE).join(&name);
            let tmp = Path::new(STAGE).join(format!(".{name}.new"));
            system::remove(self.system, &tmp)?;
            system::link(self.system, Path::new(app_dir).join(&name), &tmp)?;
            std::fs::rename(self.system.path(&tmp), self.system.path(&link))
                .map_err(|e| e.to_string())?;
        }
        manifest["id"] = json!(HOME);
        manifest["title"] = json!("Home");
        manifest["visible"] = json!(false);
        manifest["appCategory"] = json!(["home"]);
        // The staged Home is a lifecycle v1 app: the launcher registers with registerNativeApp
        // itself (src/lifecycle.rs). A v2 key makes SAM expect registerApp, refuse
        // registerNativeApp and close an unregistered app with SIGKILL instead of SIGTERM.
        if let Some(fields) = manifest.as_object_mut() {
            fields.remove("nativeLifeCycleInterfaceVersion");
        }
        system::write_json(self.system, format!("{STAGE}/appinfo.json"), &manifest)?;
        // Read by the launcher (src/platform.rs is_home_marker): a tile launch then opens Home.
        system::write(
            self.system,
            format!("{STAGE}/.splendid-home"),
            b"splendid\n",
            0o644,
        )
    }

    /// Mounts the stage and makes SAM use it. With `open`, Home is brought to the front; without
    /// it Home is only relaunched if it was already in front (never takes another app's screen).
    pub fn apply(&self, config: &Config, open: bool) -> Result<()> {
        if !system::exists(self.system, Path::new(&config.app_dir).join(EXE)) {
            return Err("Splendid is no longer installed".into());
        }
        if self.foreign_mount()? {
            return Err("Another integration is mounted over LG Home".into());
        }
        self.stage(&config.app_dir)?;
        let front = self.foreground().unwrap_or_default();
        let result = (|| {
            if !self.mounted() {
                system::command(self.system, "/bin/mount", &["--bind", STAGE, TARGET])?;
            }
            if !self.mounted() {
                return Err("The Home bind mount did not take".into());
            }
            self.reread(&system::json(self.system, format!("{STAGE}/appinfo.json"))?)?;
            self.stop_home(&config.app_dir)?;
            system::mkdir(self.system, RUN)?;
            system::write(self.system, MARKER, b"mounted\n", 0o644)?;
            if open || front == HOME {
                self.launch(HOME)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            return match self.restore(config) {
                Ok(()) => Err(error),
                Err(recovery) => Err(format!("{error}\nRestore also failed: {recovery}")),
            };
        }
        Ok(())
    }

    /// Gives the slot back to LG. Idempotent; safe when nothing is mounted.
    pub fn restore(&self, config: &Config) -> Result<()> {
        let was_home = self.foreground().map(|id| id == HOME).unwrap_or(false);
        if self.foreign_mount()? {
            return Err("Another integration is mounted over LG Home".into());
        }
        // Stop our instance first so SAM's relaunch finds LG's manifest, not ours.
        let ours: Vec<u32> = self
            .home_pids(&config.app_dir)
            .into_iter()
            .filter(|pid| {
                system::processes(self.system).iter().any(|(p, args, exe)| {
                    p == pid && is_splendid(args, exe.as_deref(), &config.app_dir, self.system)
                })
            })
            .collect();
        for pid in ours {
            let _ = self.system.signal(pid, true);
        }
        if self.mounted() {
            self.unmount()?;
            if self.mounted() {
                return Err("The Home bind mount is still active".into());
            }
        }
        let _ = system::remove(self.system, MARKER);
        self.reread(&system::json(
            self.system,
            format!("{TARGET}/appinfo.json"),
        )?)?;
        self.stop_home(&config.app_dir)?;
        if was_home {
            self.launch(HOME)?;
        }
        Ok(())
    }

    /// Saves LG's manifest and writes an enabled configuration. Does not mount.
    pub fn configure(&self, app_dir: &str) -> Result<Config> {
        let release = system::text(self.system, "/etc/starfish-release").unwrap_or_default();
        supported(&release)?;
        if self.foreign_mount()? {
            return Err("Another integration is mounted over LG Home".into());
        }
        let previous = load(self.system)?;
        let stock = if self.mounted() {
            previous
                .as_ref()
                .map(|c| c.stock.clone())
                .ok_or("Missing saved stock manifest")?
        } else {
            system::json(self.system, format!("{TARGET}/appinfo.json"))?
        };
        if stock["id"] != HOME || stock["main"] == EXE {
            return Err("Could not identify LG's original Home manifest".into());
        }
        let config = Config {
            enabled: true,
            method: default_method(),
            app_dir: app_dir.into(),
            stock,
            extra: previous.map_or_else(BTreeMap::new, |c| c.extra),
        };
        system::mkdir(self.system, STATE)?;
        system::write_json(self.system, CONFIG, &config)?;
        Ok(config)
    }
}

fn is_splendid(
    args: &[String],
    executable: Option<&Path>,
    app_dir: &str,
    system: &impl System,
) -> bool {
    executable.is_some_and(|path| {
        Path::new(path.to_str().unwrap_or("").trim_end_matches(" (deleted)"))
            == system.path(&Path::new(app_dir).join(EXE))
    }) || args.first().is_some_and(|a| {
        Path::new(a) == Path::new(app_dir).join(EXE) || a.ends_with("/com.webos.app.home/splendid")
    })
}

pub fn is_home_process(
    args: &[String],
    executable: Option<&Path>,
    app_dir: &str,
    system: &impl System,
) -> bool {
    let main = args.first().map(String::as_str).unwrap_or("");
    let native = main == format!("/usr/bin/{HOME}");
    let flutter = Path::new(main)
        .file_name()
        .is_some_and(|name| name == "flutter-client")
        && args
            .windows(2)
            .any(|pair| pair[0] == "-i" && pair[1] == HOME);
    let metadata = args
        .get(1)
        .and_then(|arg| serde_json::from_str::<Value>(arg).ok());
    native
        || flutter
        || (is_splendid(args, executable, app_dir, system)
            && metadata.is_some_and(|m| m["nid"] == HOME || m["appId"] == HOME))
}
