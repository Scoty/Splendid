//! Two pieces of LG behaviour a Home replacement has to answer, found by native-tv's research
//! (github.com/ihtisham1211/native-tv, `docs/development/tv-research.md`) and GlassHouse's:
//!
//! - **LG's screen saver** starts when a nopd timer, `[TIMER]ScreenSaver:<seconds>`, runs out.
//!   The seconds are the TV's "Start after" setting. A key press or a new app in front restarts
//!   it, and screenmanager restarts it every 30 s of full-screen playback. LG's SDL restarts it
//!   for the app it runs, but Splendid runs with SDL's app registration off, so LG's screen saver
//!   came on over Splendid at the TV's time. Root now restarts the timer while the launcher asks.
//! - **The preload manager** launches `com.webos.app.home` when memory runs low. During playback
//!   that brings Home over the film and gets the player closed (a B4 on webOS 10.3: three times in
//!   90 s with 4K Dolby Vision). `setPreloadPolicy` with `isEnabled: false` for Home stops it. The
//!   setting is not saved: the preload manager forgets it when it restarts and at the next
//!   switch-on, so it is sent again every minute. Some TVs refuse it (a C5 on webOS 11.2), and a
//!   C2 on webOS 9.2 never answers.
use crate::{
    Result,
    home::HOME,
    system::{self, System},
};
use serde_json::{Value, json};

/// The screen-saver timer is restarted this often while held: as screenmanager does during
/// playback, well inside the shortest Start-after time (3 minutes).
pub const SAVER_RESET_MS: u64 = 30_000;
/// The Start-after setting is read again this often, since it can change in LG's menu.
pub const SAVER_SETTING_MS: u64 = 600_000;
/// After a refused restart, the next try (with the setting read again) comes this much later.
pub const SAVER_RETRY_MS: u64 = 300_000;
/// Home's preload switch is sent again this often while Splendid holds Home's place.
pub const PRELOAD_EVERY_MS: u64 = 60_000;
/// After a refusal it is asked again this much later (at once after a wake).
pub const PRELOAD_RETRY_MS: u64 = 600_000;

/// LG's Start-after setting (`option.screenSaverTimer`, minutes as text: "3", "10", "20", "30")
/// in seconds. `Ok(None)`: LG's screen saver is off or the TV has no such setting. `Err`: the
/// settings service did not answer, so the caller asks again later.
pub fn saver_seconds(system: &impl System) -> Result<Option<u64>> {
    let mut last = String::new();
    for service in ["com.webos.settingsservice", "com.webos.service.settings"] {
        match system::luna(
            system,
            service,
            "getSystemSettings",
            &json!({"category": "option", "keys": ["screenSaverTimer"]}),
        ) {
            Ok(reply) if reply["returnValue"] == true => {
                return Ok(saver_minutes(&reply["settings"]["screenSaverTimer"]).map(|m| m * 60));
            }
            // Answered without the key: this TV has no such setting.
            Ok(_) => return Ok(None),
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Minutes from the setting's value: leading digits of a string or a number; 0 or anything else
/// means LG's screen saver is off.
pub fn saver_minutes(value: &Value) -> Option<u64> {
    let minutes = match value {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s
            .trim()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok(),
        _ => None,
    }?;
    // Keep the timer id sane: LG offers 3 to 30 minutes, nothing reaches a day.
    (1..=1440).contains(&minutes).then_some(minutes)
}

/// nopd's id for the screen-saver timer of a Start-after time: `[TIMER]ScreenSaver:180`.
pub fn saver_timer(seconds: u64) -> String {
    format!("[TIMER]ScreenSaver:{seconds}")
}

/// Restarts LG's screen-saver timer, as screenmanager does during playback.
pub fn reset_saver_timer(system: &impl System, seconds: u64) -> Result<()> {
    crate::accepted(system::luna(
        system,
        "com.webos.service.nop",
        "removeNopTimer",
        &json!({"timerId": saver_timer(seconds), "option": "reset"}),
    )?)
    .map(|_| ())
}

/// What the preload manager said to Home's preload switch.
#[derive(Debug, PartialEq, Eq)]
pub enum Preload {
    Accepted,
    /// It answered no (`errorText` when it gave one).
    Refused(String),
    /// No answer or no valid one.
    Silent(String),
}

/// Asks the preload manager to keep LG's Home slot loaded in the background, or not.
pub fn preload_home(system: &impl System, enabled: bool) -> Preload {
    match system::luna(
        system,
        "com.webos.service.preloadmanager",
        "setPreloadPolicy",
        &json!({"application": {"id": HOME, "isEnabled": enabled}}),
    ) {
        Ok(reply) if reply["returnValue"] == true => Preload::Accepted,
        Ok(reply) => Preload::Refused(
            reply["errorText"]
                .as_str()
                .map_or_else(|| reply.to_string(), str::to_owned)
                .chars()
                .take(200)
                .collect(),
        ),
        Err(error) => Preload::Silent(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_after_values_become_timer_ids() {
        assert_eq!(saver_minutes(&json!("3")), Some(3));
        assert_eq!(saver_minutes(&json!("10")), Some(10));
        assert_eq!(saver_minutes(&json!(" 20min")), Some(20));
        assert_eq!(saver_minutes(&json!(30)), Some(30));
        for off in [
            json!("0"),
            json!("off"),
            json!(""),
            json!(null),
            json!(-5),
            json!("99999"),
        ] {
            assert_eq!(saver_minutes(&off), None, "{off}");
        }
        assert_eq!(saver_timer(180), "[TIMER]ScreenSaver:180");
    }
}
