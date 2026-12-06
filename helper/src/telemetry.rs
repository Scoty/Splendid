//! Reads TV telemetry as root and keeps the previous CPU/network samples for rates.
use crate::system::{self, System};
use splendid_protocol::telemetry::{self as parse, CpuSample, Telemetry};

#[derive(Default)]
pub struct Sampler {
    cpu: Option<CpuSample>,
    net: Option<((u64, u64), u64)>,
    /// The last panel-hours lookup and when it ran, answered or not.
    panel: Option<(Option<f32>, u64)>,
}

/// Panel hours change slowly and cost up to two luna calls of several seconds each: look them up
/// every ten minutes, and on a TV that has none, ask again only as often.
const PANEL_REFRESH_MS: u64 = 600_000;

impl Sampler {
    pub fn sample(&mut self, system: &impl System) -> Telemetry {
        let read = |path: &str| system::text(system, path);
        let now = system.uptime_ms();
        let mut t = Telemetry::default();
        if let Some(stat) = read("/proc/stat") {
            let sample = CpuSample::parse(&stat);
            t.cpu_percent = self.cpu.as_ref().and_then(|p| sample.percent_since(p));
            self.cpu = Some(sample);
        }
        t.cores_online =
            read("/sys/devices/system/cpu/online").and_then(|s| parse::online_cores(&s));
        if let Some(mem) = read("/proc/meminfo") {
            (t.mem_total_mb, t.mem_available_mb, t.swap_used_mb) = parse::meminfo(&mem);
        }
        t.temperature_c = read("/proc/lg/pm/temperature")
            .and_then(|s| parse::temperature(&s))
            .or_else(|| {
                read("/sys/class/thermal/thermal_zone0/temp").and_then(|s| parse::temperature(&s))
            });
        t.uptime_s = read("/proc/uptime").and_then(|s| parse::uptime_seconds(&s));
        t.load1 = read("/proc/loadavg").and_then(|s| parse::load1(&s));
        t.emmc_wear_percent =
            read("/sys/block/mmcblk0/device/life_time").and_then(|s| parse::emmc_wear(&s));
        if let Some(dev) = read("/proc/net/dev") {
            let bytes = parse::net_bytes(&dev);
            if let Some(((rx, tx), at)) = self.net
                && now > at
            {
                let seconds = (now - at) as f32 / 1000.;
                t.net_rx_kbps = Some(bytes.0.saturating_sub(rx) as f32 * 8. / 1000. / seconds);
                t.net_tx_kbps = Some(bytes.1.saturating_sub(tx) as f32 * 8. / 1000. / seconds);
            }
            self.net = Some((bytes, now));
        }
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
