//! Splendid's privileged helper. It runs as root on rooted TVs (Homebrew Channel) and owns every
//! change Splendid makes outside its own app directory, so the launcher itself never has to.
//!
//! Layers (see docs/SAFETY-NET.md):
//! - [`home`]: take over and release LG's Home slot (bind mount + SAM re-read).
//! - [`safety`]: persistent state, boot-loop guard, crash policy, last-known-good snapshots.
//! - [`supervise`]: the watchdog daemon started by the boot hook.
//! - [`keys`]: Home-key escape hatches read straight from the remote's input device.
//! - [`agent`]: the outbound connection to a Splendid server for remote debugging and control.
//! - [`packages`]: Splendid Player and the web player, installed from Splendid's GitHub release.
//! - [`webos`]: LG behaviour answered for Home: the screen-saver timer and the preload manager.
//! - [`warmup`]: ready apps, the last apps used kept loaded in place of LG's preload list.
//! - [`remote_keys`]: what the remote's app buttons, Guide and ? open, in LG's own settings.
//! - [`unwanted`]: apps that sell the TV's connection or mine crypto, found, removed, blocked.
//! - [`hand_over`]: the settings a copy opened as an app saved, handed to Home as it takes over.
//!
//! No SDL, GL, image decoding or browser engine is linked here: the thing that restores LG Home
//! must not depend on the thing that might have broken it.
pub mod adblock;
pub mod agent;
pub mod game;
pub mod hand_over;
pub mod home;
pub mod keys;
pub mod metrics;
pub mod packages;
pub mod pair;
pub mod played;
pub mod privacy;
pub mod remote_keys;
pub mod safety;
pub mod screen_time;
pub mod settings;
pub mod supervise;
pub mod system;
pub mod telemetry;
pub mod unwanted;
pub mod warmup;
pub mod watch;
pub mod webos;
pub mod youtube;

pub type Result<T> = std::result::Result<T, String>;

/// Splendid's webOS app id.
pub const APP: &str = "uk.scoty.splendid";
/// The launcher executable inside the app directory (appinfo.json `main`).
pub const EXE: &str = "splendid";
/// This helper's file name inside the app directory and in the recovery copy.
pub const HELPER: &str = "splendid-helper";
/// Persistent state, recovery tools and the staged Home manifest.
pub const STATE: &str = "/var/lib/splendid";
/// Volatile run state (tmpfs): heartbeat, start log, markers. Cleared by every reboot.
pub const RUN: &str = "/var/run/splendid";
/// The one place the launcher (not root) writes: its heartbeat, requests and log. `RUN` itself is
/// root's (0755), so nothing unprivileged can plant a file or symlink where root writes.
pub const INBOX: &str = "/var/run/splendid/inbox";
/// Homebrew Channel boot hook. No dot in the name: BusyBox run-parts skips such files.
pub const HOOK: &str = "/var/lib/webosbrew/init.d/50-splendid";
pub const BOOT_LOG: &str = "/var/lib/webosbrew/splendid-boot.log";

/// Where webOS installs apps, in the order they are probed.
pub const ROOTS: [&str; 3] = [
    "/media/developer/apps/usr/palm/applications",
    "/media/cryptofs/apps/usr/palm/applications",
    "/usr/palm/applications",
];

/// The installed Splendid app directory, if the package is (still) installed.
pub fn app_dir(system: &impl system::System) -> Option<String> {
    ROOTS
        .iter()
        .map(|root| format!("{root}/{APP}"))
        .find(|dir| system::exists(system, format!("{dir}/appinfo.json")))
}

pub fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub fn accepted(reply: serde_json::Value) -> Result<serde_json::Value> {
    if reply
        .get("returnValue")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        Ok(reply)
    } else {
        Err(format!("TV service refused: {reply}"))
    }
}

/// True only on the real TV build. Host builds refuse to mutate the developer's machine.
pub const ON_TV: bool = cfg!(all(
    feature = "webos",
    target_os = "linux",
    target_arch = "arm"
));

#[cfg(test)]
mod tests;
