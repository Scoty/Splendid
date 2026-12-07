//! One piece of LG behaviour a Home replacement has to answer, found by native-tv's research
//! (github.com/ihtisham1211/native-tv, `docs/development/tv-research.md`) and GlassHouse's:
//!
//! - **The preload manager** launches `com.webos.app.home` when memory runs low. During playback
//!   that brings Home over the film and gets the player closed (a B4 on webOS 10.3: three times in
//!   90 s with 4K Dolby Vision). `setPreloadPolicy` with `isEnabled: false` for Home stops it. The
//!   setting is not saved: the preload manager forgets it when it restarts and at the next
//!   switch-on, so it is sent again every minute. Some TVs refuse it (a C5 on webOS 11.2), and a
//!   C2 on webOS 9.2 never answers.
use crate::{
    home::HOME,
    system::{self, System},
};
use serde_json::json;

/// Home's preload switch is sent again this often while Splendid holds Home's place.
pub const PRELOAD_EVERY_MS: u64 = 60_000;
/// After a refusal it is asked again this much later (at once after a wake).
pub const PRELOAD_RETRY_MS: u64 = 600_000;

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
