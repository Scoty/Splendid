//! TV telemetry: one snapshot type and pure parsers for the files it comes from. The helper reads
//! the files as root and publishes `/var/run/splendid/telemetry.json`; the launcher's TV widget
//! reads that file, or the same `/proc` files itself when no helper runs.
//!
//! Sources (verified by GlassHouse on LG sets, webOS 4-11):
//! - CPU: per-core lines of `/proc/stat` (LG hot-plugs cores, so the aggregate line can go
//!   backwards); online cores in `/sys/devices/system/cpu/online`.
//! - Memory: `/proc/meminfo`. Load and uptime: `/proc/loadavg`, `/proc/uptime`.
//! - SoC temperature: `/proc/lg/pm/temperature` (plain degrees C), else
//!   `/sys/class/thermal/thermal_zone0/temp` (millidegrees). Never read `/proc/lg/pm/ts_enable`:
//!   it crashes the reader. Reads 0 for about 80 s after boot.
//! - OLED panel hours: `com.webos.service.panelcontroller/getPanelUsageTime` (webOS 9+) or
//!   `com.webos.service.tv.systemproperty/getSystemProperties {"keys":["panelUsageTime"]}`
//!   (older), in 10-minute units; fallback `/mnt/lg/cmn_data/pnwash/autoOffRsLastTime` (hours at
//!   the last short compensation cycle).
//! - eMMC wear: `/sys/block/mmcblk0/device/life_time` and `pre_eol_info`.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    /// Busy share of all online cores since the previous sample, 0-100.
    pub cpu_percent: Option<f32>,
    pub cores_online: Option<u32>,
    pub mem_total_mb: Option<u32>,
    pub mem_available_mb: Option<u32>,
    pub swap_used_mb: Option<u32>,
    pub temperature_c: Option<f32>,
    pub uptime_s: Option<u64>,
    pub load1: Option<f32>,
    /// OLED (or LCD) panel power-on time in hours.
    pub panel_hours: Option<f32>,
    /// eMMC wear estimate, percent of rated life used (upper bound of the JEDEC band).
    pub emmc_wear_percent: Option<u32>,
    pub net_rx_kbps: Option<f32>,
    pub net_tx_kbps: Option<f32>,
}

impl Telemetry {
    pub fn mem_used_percent(&self) -> Option<f32> {
        let total = self.mem_total_mb? as f32;
        let available = self.mem_available_mb? as f32;
        (total > 0.).then(|| ((total - available) / total * 100.).clamp(0., 100.))
    }
}

/// Busy and total jiffies per core from `/proc/stat`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CpuSample {
    pub cores: Vec<(u32, u64, u64)>,
}

impl CpuSample {
    pub fn parse(stat: &str) -> Self {
        let cores = stat
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let name = fields.next()?;
                let index: u32 = name.strip_prefix("cpu")?.parse().ok()?;
                let values: Vec<u64> = fields.filter_map(|f| f.parse().ok()).collect();
                if values.len() < 4 {
                    return None;
                }
                // user nice system idle iowait irq softirq steal
                let idle = values[3] + values.get(4).copied().unwrap_or(0);
                let total: u64 = values.iter().take(8).sum();
                Some((index, total - idle, total))
            })
            .collect();
        Self { cores }
    }

    /// Busy percentage between two samples over the cores present in both. Cores that went
    /// offline or whose counters went backwards are skipped.
    pub fn percent_since(&self, previous: &CpuSample) -> Option<f32> {
        let (mut busy, mut total) = (0u64, 0u64);
        for (index, b, t) in &self.cores {
            if let Some((_, pb, pt)) = previous.cores.iter().find(|(i, ..)| i == index)
                && t > pt
                && b >= pb
            {
                busy += b - pb;
                total += t - pt;
            }
        }
        (total > 0).then(|| (busy as f32 / total as f32 * 100.).clamp(0., 100.))
    }
}

/// `MemTotal` and `MemAvailable` (or free + buffers + cached on old kernels), swap used, in MB.
pub fn meminfo(text: &str) -> (Option<u32>, Option<u32>, Option<u32>) {
    let field = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name) && l[name.len()..].starts_with(':'))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let total = field("MemTotal");
    let available = field("MemAvailable").or_else(|| {
        Some(field("MemFree")? + field("Buffers").unwrap_or(0) + field("Cached").unwrap_or(0))
    });
    let swap = match (field("SwapTotal"), field("SwapFree")) {
        (Some(t), Some(f)) if t >= f => Some(t - f),
        _ => None,
    };
    let mb = |kb: Option<u64>| kb.map(|kb| (kb / 1024) as u32);
    (mb(total), mb(available), mb(swap))
}

pub fn uptime_seconds(text: &str) -> Option<u64> {
    text.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .map(|s| s as u64)
}

pub fn load1(text: &str) -> Option<f32> {
    text.split_whitespace().next()?.parse().ok()
}

/// Number of CPUs in a sysfs range list such as `0-3` or `0,2-3`.
pub fn online_cores(text: &str) -> Option<u32> {
    let mut count = 0;
    for part in text.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
                count += b.checked_sub(a)? + 1;
            }
            None => {
                part.parse::<u32>().ok()?;
                count += 1;
            }
        }
    }
    (count > 0).then_some(count)
}

/// `/proc/lg/pm/temperature` holds degrees, thermal zones millidegrees. 0 means "not yet".
pub fn temperature(text: &str) -> Option<f32> {
    let value: f32 = text.trim().parse().ok()?;
    let celsius = if value > 1000. { value / 1000. } else { value };
    (celsius > 0. && celsius < 150.).then_some(celsius)
}

/// Panel hours from either luna reply (`panelUsageTime` is in 10-minute units).
pub fn panel_hours(reply: &Value) -> Option<f32> {
    let units = reply
        .get("panelUsageTime")
        .or_else(|| reply.get("values").and_then(|v| v.get("panelUsageTime")))?;
    let units = units
        .as_f64()
        .or_else(|| units.as_str().and_then(|s| s.trim().parse().ok()))?;
    (units >= 0.).then(|| (units / 6.) as f32)
}

/// JEDEC eMMC `life_time` ("0x01 0x02": two estimates, 0x01 = 0-10 % used ... 0x0B = exceeded).
pub fn emmc_wear(text: &str) -> Option<u32> {
    text.split_whitespace()
        .filter_map(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .filter(|v| (1..=0x0b).contains(v))
        .max()
        .map(|band| (band * 10).min(100))
}

/// Received and transmitted bytes summed over non-loopback interfaces of `/proc/net/dev`.
pub fn net_bytes(text: &str) -> (u64, u64) {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            if name.trim() == "lo" {
                return None;
            }
            let fields: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|f| f.parse().ok())
                .collect();
            Some((*fields.first()?, *fields.get(8)?))
        })
        .fold((0, 0), |(r, t), (a, b)| (r + a, t + b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const STAT_A: &str =
        "cpu  10 0 10 80 0 0 0 0\ncpu0 5 0 5 40 0 0 0 0\ncpu1 5 0 5 40 0 0 0 0\nintr 1\n";
    const STAT_B: &str =
        "cpu  40 0 20 100 0 0 0 0\ncpu0 20 0 10 50 0 0 0 0\ncpu1 20 0 10 50 0 0 0 0\n";

    #[test]
    fn cpu_percent_uses_per_core_deltas() {
        let a = CpuSample::parse(STAT_A);
        let b = CpuSample::parse(STAT_B);
        assert_eq!(a.cores.len(), 2);
        // Each core: busy +20, total +30.
        let pct = b.percent_since(&a).unwrap();
        assert!((pct - 66.666).abs() < 0.01, "{pct}");
    }

    #[test]
    fn hot_unplugged_and_backwards_cores_are_skipped() {
        let a = CpuSample::parse(STAT_A);
        let b = CpuSample::parse("cpu0 20 0 10 50 0 0 0 0\ncpu1 1 0 1 1 0 0 0 0\n");
        let pct = b.percent_since(&a).unwrap();
        assert!((pct - 66.666).abs() < 0.01);
        assert_eq!(b.percent_since(&b), None);
    }

    #[test]
    fn meminfo_prefers_available_and_falls_back_on_old_kernels() {
        let (t, a, s) = meminfo(
            "MemTotal:  2048000 kB\nMemFree: 100000 kB\nMemAvailable: 1024000 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n",
        );
        assert_eq!((t, a, s), (Some(2000), Some(1000), Some(0)));
        let (_, a, _) =
            meminfo("MemTotal: 2048 kB\nMemFree: 1024 kB\nBuffers: 512 kB\nCached: 512 kB\n");
        assert_eq!(a, Some(2));
    }

    #[test]
    fn temperatures_accept_degrees_or_millidegrees_and_reject_boot_zero() {
        assert_eq!(temperature("52\n"), Some(52.));
        assert_eq!(temperature("48500"), Some(48.5));
        assert_eq!(temperature("0"), None);
        assert_eq!(temperature("garbage"), None);
    }

    #[test]
    fn panel_hours_come_in_ten_minute_units() {
        assert_eq!(
            panel_hours(&json!({"returnValue": true, "panelUsageTime": 28614})),
            Some(4769.)
        );
        assert_eq!(
            panel_hours(&json!({"values": {"panelUsageTime": "20576"}})),
            Some(20576. / 6.)
        );
        assert_eq!(panel_hours(&json!({"returnValue": false})), None);
    }

    #[test]
    fn small_parsers() {
        assert_eq!(online_cores("0-3\n"), Some(4));
        assert_eq!(online_cores("0,2-3"), Some(3));
        assert_eq!(online_cores(""), None);
        assert_eq!(uptime_seconds("1234.56 999.00"), Some(1234));
        assert_eq!(load1("0.52 0.40 0.30 1/200 1234"), Some(0.52));
        assert_eq!(emmc_wear("0x01 0x02"), Some(20));
        assert_eq!(emmc_wear("0x00 0x00"), None);
        let dev = "Inter-|...\n face |...\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  eth0: 1000 10 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n";
        assert_eq!(net_bytes(dev), (1000, 500));
        let t = Telemetry {
            mem_total_mb: Some(2000),
            mem_available_mb: Some(500),
            ..Default::default()
        };
        assert_eq!(t.mem_used_percent(), Some(75.));
    }
}
