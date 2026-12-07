//! Reads TV telemetry as root: the shared sampler (`splendid_protocol::telemetry`) plus the OLED
//! panel hours, which only luna knows.
use crate::system::{self, System};
use splendid_protocol::telemetry::{self as parse, Telemetry};

#[derive(Default)]
pub struct Sampler {
    files: parse::Sampler,
    /// The last panel-hours lookup and when it ran, answered or not.
    panel: Option<(Option<f32>, u64)>,
}

/// Panel hours change slowly and cost up to two luna calls of several seconds each: look them up
/// every ten minutes, and on a TV that has none, ask again only as often.
const PANEL_REFRESH_MS: u64 = 600_000;

/// The shared sampler reads through the helper's bounded file access.
struct Files<'a, S: System>(&'a S);

impl<S: System> parse::Source for Files<'_, S> {
    fn text(&self, path: &str) -> Option<String> {
        system::text(self.0, path)
    }
    fn space(&self, path: &str) -> Option<(u64, u64)> {
        system::space(self.0, path)
    }
    fn now_ms(&self) -> u64 {
        self.0.uptime_ms()
    }
}

impl Sampler {
    pub fn sample(&mut self, system: &impl System) -> Telemetry {
        let now = system.uptime_ms();
        let mut t = self.files.sample(&Files(system));
        t.panel_hours = match self.panel {
            Some((hours, at)) if now.saturating_sub(at) < PANEL_REFRESH_MS => hours,
            _ => {
                let hours = panel_hours(system);
                self.panel = Some((hours, now));
                hours
            }
        };
        t
    }
}

fn panel_hours(system: &impl System) -> Option<f32> {
    let luna = |service: &str, method: &str, payload: serde_json::Value| {
        system::luna(system, service, method, &payload)
            .ok()
            .filter(|r| r["returnValue"] == true)
    };
    luna(
        "com.webos.service.panelcontroller",
        "getPanelUsageTime",
        serde_json::json!({"subscribe": false}),
    )
    .and_then(|r| parse::panel_hours(&r))
    .or_else(|| {
        luna(
            "com.webos.service.tv.systemproperty",
            "getSystemProperties",
            serde_json::json!({"keys": ["panelUsageTime"]}),
        )
        .and_then(|r| parse::panel_hours(&r))
    })
    .or_else(|| {
        ["autoOffRsLastTime", "autoOffRsTime"]
            .iter()
            .find_map(|name| {
                system::text(system, format!("/mnt/lg/cmn_data/pnwash/{name}"))
                    // Whole panel hours at the last short compensation cycle (lags by < 4 h).
                    .and_then(|s| s.split_whitespace().next()?.parse::<f32>().ok())
            })
    })
}
