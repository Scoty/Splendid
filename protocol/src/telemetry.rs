//! TV telemetry: one snapshot type, pure parsers for the files it comes from, and the sampler
//! both readers share. The helper samples as root every 5 s and publishes
//! `/var/run/splendid/telemetry.json`; the launcher's TV widget and status page read that file,
//! or sample what they can read themselves when no helper runs.
//!
//! Sources (verified by GlassHouse on LG sets, webOS 4-11):
//! - CPU: per-core lines of `/proc/stat` (LG parks cores, so the aggregate line can go
//!   backwards); cores in `/sys/devices/system/cpu/present` and `online`. Clock:
//!   `/proc/lg/pm/frequency` (MHz, or kHz above 10000), top clock `cpuinfo_max_freq` (kHz).
//! - Memory: `/proc/meminfo` (cache = Cached + Buffers - Shmem), swap kind from `/proc/swaps`.
//!   Load and uptime: `/proc/loadavg`, `/proc/uptime`.
//! - SoC temperature: `/proc/lg/pm/temperature` (plain degrees C), else
//!   `/sys/class/thermal/thermal_zone0/temp` (millidegrees). Never read `/proc/lg/pm/ts_enable`:
//!   it crashes the reader. Reads 0 for about 80 s after boot.
//! - OLED panel hours: `com.webos.service.panelcontroller/getPanelUsageTime` (webOS 9+) or
//!   `com.webos.service.tv.systemproperty/getSystemProperties {"keys":["panelUsageTime"]}`
//!   (older), in 10-minute units; fallback `/mnt/lg/cmn_data/pnwash/autoOffRsLastTime` (hours at
//!   the last short compensation cycle). Only the helper asks (root, luna).
//! - eMMC wear: `/sys/block/mmcblk0/device/life_time`. App storage: `statvfs` of
//!   `/mnt/lg/appstore`.
//! - Network: `/proc/net/dev` for the interface in use (ranked by `operstate`), Wi-Fi signal in
//!   `/proc/net/wireless`.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;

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
    // Added for the Metrics screen. Older agents leave these out; older servers ignore them.
    /// Cores the SoC has; those not online are parked by LG's power manager.
    #[serde(default)]
    pub cores_present: Option<u32>,
    /// Busy share of each core since the previous sample, by core number; `None` for a parked
    /// core. At most [`MAX_CORES`].
    #[serde(default)]
    pub core_percent: Option<Vec<Option<f32>>>,
    /// The busy share split: user (and nice), system (and interrupts), waiting for storage.
    #[serde(default)]
    pub cpu_user_percent: Option<f32>,
    #[serde(default)]
    pub cpu_system_percent: Option<f32>,
    #[serde(default)]
    pub cpu_iowait_percent: Option<f32>,
    #[serde(default)]
    pub cpu_mhz: Option<u32>,
    #[serde(default)]
    pub cpu_max_mhz: Option<u32>,
    #[serde(default)]
    pub load5: Option<f32>,
    #[serde(default)]
    pub load15: Option<f32>,
    /// Page cache the kernel gives back when apps need it.
    #[serde(default)]
    pub mem_cache_mb: Option<u32>,
    #[serde(default)]
    pub swap_total_mb: Option<u32>,
    /// `zram` (compressed memory), `file` or `flash` (a partition).
    #[serde(default)]
    pub swap_kind: Option<String>,
    /// Lowest and highest temperature in the last hour of samples.
    #[serde(default)]
    pub temperature_min_c: Option<f32>,
    #[serde(default)]
    pub temperature_max_c: Option<f32>,
    /// The interface in use (`eth0`, `wlan0`) and its byte counters since boot.
    #[serde(default)]
    pub net_interface: Option<String>,
    #[serde(default)]
    pub net_rx_bytes: Option<u64>,
    #[serde(default)]
    pub net_tx_bytes: Option<u64>,
    /// Wi-Fi signal level and link quality, while on Wi-Fi.
    #[serde(default)]
    pub wifi_dbm: Option<i32>,
    #[serde(default)]
    pub wifi_quality: Option<u32>,
    /// The app partition (`/mnt/lg/appstore`): where apps are installed.
    #[serde(default)]
    pub storage_total_mb: Option<u64>,
    #[serde(default)]
    pub storage_free_mb: Option<u64>,
}

/// Cores kept per sample: a TV cannot grow the server's memory with a long list.
pub const MAX_CORES: usize = 64;
const MAX_NAME: usize = 32;

impl Telemetry {
    pub fn mem_used_percent(&self) -> Option<f32> {
        let total = self.mem_total_mb? as f32;
        let available = self.mem_available_mb? as f32;
        (total > 0.).then(|| ((total - available) / total * 100.).clamp(0., 100.))
    }

    /// Cuts lists and names to their limits (the server keeps an hour of samples per TV).
    pub fn bound(&mut self) {
        if let Some(cores) = &mut self.core_percent {
            cores.truncate(MAX_CORES);
        }
        for name in [&mut self.swap_kind, &mut self.net_interface]
            .into_iter()
            .flatten()
        {
            if name.len() > MAX_NAME || !name.bytes().all(|b| b.is_ascii_graphic()) {
                name.clear();
                name.push('?');
            }
        }
    }
}

/// One core's jiffies from `/proc/stat`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CoreTimes {
    pub index: u32,
    /// user + nice
    pub user: u64,
    /// system + irq + softirq + steal
    pub system: u64,
    pub iowait: u64,
    pub total: u64,
}

impl CoreTimes {
    fn busy(&self) -> u64 {
        self.user + self.system
    }
}

/// Per-core jiffies from `/proc/stat`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CpuSample {
    pub cores: Vec<CoreTimes>,
}

/// What the cores did between two samples.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CpuUse {
    pub busy: f32,
    pub user: f32,
    pub system: f32,
    pub iowait: f32,
    /// Busy share by core number, for the cores that ran in both samples.
    pub cores: Vec<(u32, f32)>,
}

impl CpuSample {
    pub fn parse(stat: &str) -> Self {
        let cores = stat
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let name = fields.next()?;
                let index: u32 = name.strip_prefix("cpu")?.parse().ok()?;
                let v: Vec<u64> = fields.filter_map(|f| f.parse().ok()).collect();
                if v.len() < 4 {
                    return None;
                }
                let at = |i: usize| v.get(i).copied().unwrap_or(0);
                // user nice system idle iowait irq softirq steal
                Some(CoreTimes {
                    index,
                    user: at(0) + at(1),
                    system: at(2) + at(5) + at(6) + at(7),
                    iowait: at(4),
                    total: v.iter().take(8).sum(),
                })
            })
            .collect();
        Self { cores }
    }

    /// Use between two samples over the cores present in both. Cores that were parked or whose
    /// counters went backwards are skipped.
    pub fn use_since(&self, previous: &CpuSample) -> Option<CpuUse> {
        let (mut busy, mut user, mut system, mut iowait, mut total) = (0, 0, 0, 0, 0u64);
        let mut cores = vec![];
        for now in &self.cores {
            let Some(before) = previous.cores.iter().find(|c| c.index == now.index) else {
                continue;
            };
            if now.total <= before.total
                || now.busy() < before.busy()
                || now.user < before.user
                || now.system < before.system
                || now.iowait < before.iowait
            {
                continue;
            }
            let t = now.total - before.total;
            let b = now.busy() - before.busy();
            busy += b;
            user += now.user - before.user;
            system += now.system - before.system;
            iowait += now.iowait - before.iowait;
            total += t;
            cores.push((now.index, share(b, t)));
        }
        (total > 0).then(|| CpuUse {
            busy: share(busy, total),
            user: share(user, total),
            system: share(system, total),
            iowait: share(iowait, total),
            cores,
        })
    }

    /// Busy percentage between two samples (see [`CpuSample::use_since`]).
    pub fn percent_since(&self, previous: &CpuSample) -> Option<f32> {
        self.use_since(previous).map(|u| u.busy)
    }
}

fn share(part: u64, total: u64) -> f32 {
    (part as f32 / total.max(1) as f32 * 100.).clamp(0., 100.)
}

/// What `/proc/meminfo` says, in MB.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Memory {
    pub total: Option<u32>,
    /// `MemAvailable`, or free + buffers + cached on old kernels.
    pub available: Option<u32>,
    /// Cached + Buffers - Shmem.
    pub cache: Option<u32>,
    pub swap_total: Option<u32>,
    pub swap_used: Option<u32>,
}

pub fn meminfo(text: &str) -> Memory {
    let field = |name: &str| {
        text.lines()
            .find(|l| l.starts_with(name) && l[name.len()..].starts_with(':'))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
    };
    let available = field("MemAvailable").or_else(|| {
        Some(field("MemFree")? + field("Buffers").unwrap_or(0) + field("Cached").unwrap_or(0))
    });
    let cache = field("Cached").map(|cached| {
        (cached + field("Buffers").unwrap_or(0)).saturating_sub(field("Shmem").unwrap_or(0))
    });
    let swap_total = field("SwapTotal");
    let swap_used = match (swap_total, field("SwapFree")) {
        (Some(t), Some(f)) if t >= f => Some(t - f),
        _ => None,
    };
    let mb = |kb: Option<u64>| kb.map(|kb| (kb / 1024) as u32);
    Memory {
        total: mb(field("MemTotal")),
        available: mb(available),
        cache: mb(cache),
        swap_total: mb(swap_total),
        swap_used: mb(swap_used),
    }
}

/// The kind of the largest swap area in `/proc/swaps`: `zram`, `file` or `flash`.
pub fn swap_kind(text: &str) -> Option<String> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            Some((
                f.first()?.to_string(),
                *f.get(1)?,
                f.get(2)?.parse::<u64>().ok()?,
            ))
        })
        .max_by_key(|(.., size)| *size)
        .map(|(name, kind, _)| {
            if name.contains("zram") {
                "zram"
            } else if kind == "file" {
                "file"
            } else {
                "flash"
            }
            .to_owned()
        })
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

/// The 1, 5 and 15 minute load averages.
pub fn loads(text: &str) -> [Option<f32>; 3] {
    let mut fields = text.split_whitespace().map(|f| f.parse().ok());
    [
        fields.next().flatten(),
        fields.next().flatten(),
        fields.next().flatten(),
    ]
}

/// CPU numbers in a sysfs range list such as `0-3` or `0,2-3`.
pub fn cpu_list(text: &str) -> Option<Vec<u32>> {
    let mut list = vec![];
    for part in text.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (u32, u32) = (a.parse().ok()?, b.parse().ok()?);
                if b < a || b - a >= MAX_CORES as u32 {
                    return None;
                }
                list.extend(a..=b);
            }
            None => list.push(part.parse().ok()?),
        }
        if list.len() > MAX_CORES {
            return None;
        }
    }
    (!list.is_empty()).then_some(list)
}

/// Number of CPUs in a sysfs range list.
pub fn online_cores(text: &str) -> Option<u32> {
    cpu_list(text).map(|l| l.len() as u32)
}

/// `/proc/lg/pm/temperature` holds degrees, thermal zones millidegrees. 0 means "not yet".
pub fn temperature(text: &str) -> Option<f32> {
    let value: f32 = text.trim().parse().ok()?;
    let celsius = if value > 1000. { value / 1000. } else { value };
    (celsius > 0. && celsius < 150.).then_some(celsius)
}

/// `/proc/lg/pm/frequency`: MHz, or kHz on some boards (anything above 10000).
pub fn cpu_mhz(text: &str) -> Option<u32> {
    let value: u64 = text.split_whitespace().next()?.parse().ok()?;
    let mhz = if value > 10_000 { value / 1000 } else { value };
    (100..=10_000).contains(&mhz).then_some(mhz as u32)
}

/// `cpuinfo_max_freq` (kHz) in MHz.
pub fn max_mhz(text: &str) -> Option<u32> {
    let khz: u64 = text.trim().parse().ok()?;
    let mhz = khz / 1000;
    (100..=10_000).contains(&mhz).then_some(mhz as u32)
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

/// Byte counters of each interface in `/proc/net/dev`, loopback left out.
pub fn net_interfaces(text: &str) -> Vec<(String, u64, u64)> {
    text.lines()
        .skip(2)
        .filter_map(|line| {
            let (name, rest) = line.split_once(':')?;
            let name = name.trim();
            if name == "lo" || name.is_empty() {
                return None;
            }
            let fields: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|f| f.parse().ok())
                .collect();
            Some((name.to_owned(), *fields.first()?, *fields.get(8)?))
        })
        .collect()
}

/// The interface in use: up before unknown before down (`operstate`), then the one that
/// received most.
pub fn active_interface(
    interfaces: Vec<(String, u64, u64)>,
    operstate: impl Fn(&str) -> Option<String>,
) -> Option<(String, u64, u64)> {
    interfaces.into_iter().max_by_key(|(name, rx, _)| {
        let rank = match operstate(name).as_deref().map(str::trim) {
            Some("up") => 2,
            Some("down") => 0,
            _ => 1,
        };
        (rank, *rx)
    })
}

/// Received and transmitted bytes summed over non-loopback interfaces of `/proc/net/dev`.
pub fn net_bytes(text: &str) -> (u64, u64) {
    net_interfaces(text)
        .into_iter()
        .fold((0, 0), |(r, t), (_, a, b)| (r + a, t + b))
}

/// Wi-Fi link quality and signal level (dBm) of `interface` in `/proc/net/wireless`. Old
/// drivers print the level unsigned (above 127: subtract 256). Both zero means no link; a zero
/// quality beside a real level means the driver doesn't fill it in (the C4's), so it is left out.
pub fn wireless(text: &str, interface: &str) -> Option<(Option<u32>, i32)> {
    let line = text.lines().skip(2).find(|l| {
        l.split_once(':')
            .is_some_and(|(name, _)| name.trim() == interface)
    })?;
    let (_, rest) = line.split_once(':')?;
    let mut fields = rest.split_whitespace().skip(1);
    let number = |f: Option<&str>| f?.trim_end_matches('.').parse::<f32>().ok();
    let quality = number(fields.next())?;
    let mut level = number(fields.next())?;
    if level > 127. {
        level -= 256.;
    }
    if quality == 0. && level == 0. {
        return None;
    }
    Some(((quality > 0.).then_some(quality as u32), level as i32))
}

/// What the sampler reads through: files, and the space on a filesystem.
pub trait Source {
    fn text(&self, path: &str) -> Option<String>;
    /// Total and free bytes of the filesystem that holds `path`.
    fn space(&self, path: &str) -> Option<(u64, u64)>;
    /// Milliseconds on a clock that keeps counting while the TV sleeps.
    fn now_ms(&self) -> u64;
}

/// Where apps are installed.
pub const APP_STORAGE: &str = "/mnt/lg/appstore";
/// The temperature range covers this much of the past.
const TEMPERATURE_WINDOW_MS: u64 = 3_600_000;

/// Samples everything but the panel hours (luna, the helper adds them) and keeps the previous
/// counters for rates.
#[derive(Default)]
pub struct Sampler {
    cpu: Option<CpuSample>,
    net: Option<(String, u64, u64, u64)>,
    max_mhz: Option<Option<u32>>,
    temperatures: VecDeque<(u64, f32)>,
}

impl Sampler {
    pub fn sample(&mut self, source: &impl Source) -> Telemetry {
        let read = |path: &str| source.text(path);
        let now = source.now_ms();
        let mut t = Telemetry::default();
        let present = read("/sys/devices/system/cpu/present").and_then(|s| cpu_list(&s));
        if let Some(stat) = read("/proc/stat") {
            let sample = CpuSample::parse(&stat);
            if let Some(cpu) = self.cpu.as_ref().and_then(|p| sample.use_since(p)) {
                t.cpu_percent = Some(cpu.busy);
                t.cpu_user_percent = Some(cpu.user);
                t.cpu_system_percent = Some(cpu.system);
                t.cpu_iowait_percent = Some(cpu.iowait);
                let count = present
                    .as_ref()
                    .and_then(|p| p.iter().max())
                    .map_or(0, |max| *max as usize + 1)
                    .max(
                        cpu.cores
                            .iter()
                            .map(|(i, _)| *i as usize + 1)
                            .max()
                            .unwrap_or(0),
                    )
                    .min(MAX_CORES);
                let mut cores = vec![None; count];
                for (index, busy) in cpu.cores {
                    if let Some(slot) = cores.get_mut(index as usize) {
                        *slot = Some(busy);
                    }
                }
                t.core_percent = Some(cores);
            }
            self.cpu = Some(sample);
        }
        t.cores_online = read("/sys/devices/system/cpu/online").and_then(|s| online_cores(&s));
        t.cores_present = present.map(|p| p.len() as u32);
        t.cpu_mhz = read("/proc/lg/pm/frequency").and_then(|s| cpu_mhz(&s));
        t.cpu_max_mhz = *self.max_mhz.get_or_insert_with(|| {
            read("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq").and_then(|s| max_mhz(&s))
        });
        if let Some(text) = read("/proc/meminfo") {
            let m = meminfo(&text);
            t.mem_total_mb = m.total;
            t.mem_available_mb = m.available;
            t.mem_cache_mb = m.cache;
            t.swap_used_mb = m.swap_used;
            t.swap_total_mb = m.swap_total;
            if m.swap_total.is_some_and(|total| total > 0) {
                t.swap_kind = read("/proc/swaps").and_then(|s| swap_kind(&s));
            }
        }
        t.temperature_c = read("/proc/lg/pm/temperature")
            .and_then(|s| temperature(&s))
            .or_else(|| {
                read("/sys/class/thermal/thermal_zone0/temp").and_then(|s| temperature(&s))
            });
        if let Some(temp) = t.temperature_c {
            self.temperatures.push_back((now, temp));
        }
        while self
            .temperatures
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > TEMPERATURE_WINDOW_MS)
        {
            self.temperatures.pop_front();
        }
        let temps = self.temperatures.iter().map(|(_, t)| *t);
        t.temperature_min_c = temps.clone().reduce(f32::min);
        t.temperature_max_c = temps.reduce(f32::max);
        t.uptime_s = read("/proc/uptime").and_then(|s| uptime_seconds(&s));
        [t.load1, t.load5, t.load15] = read("/proc/loadavg").map_or([None; 3], |s| loads(&s));
        t.emmc_wear_percent =
            read("/sys/block/mmcblk0/device/life_time").and_then(|s| emmc_wear(&s));
        if let Some(dev) = read("/proc/net/dev")
            && let Some((name, rx, tx)) = active_interface(net_interfaces(&dev), |name| {
                read(&format!("/sys/class/net/{name}/operstate"))
            })
        {
            if let Some((before, brx, btx, at)) = &self.net
                && *before == name
                && now > *at
                && rx >= *brx
                && tx >= *btx
            {
                let seconds = (now - at) as f32 / 1000.;
                t.net_rx_kbps = Some((rx - brx) as f32 * 8. / 1000. / seconds);
                t.net_tx_kbps = Some((tx - btx) as f32 * 8. / 1000. / seconds);
            }
            if let Some((quality, dbm)) =
                read("/proc/net/wireless").and_then(|s| wireless(&s, &name))
            {
                t.wifi_quality = quality;
                t.wifi_dbm = Some(dbm);
            }
            t.net_rx_bytes = Some(rx);
            t.net_tx_bytes = Some(tx);
            self.net = Some((name.clone(), rx, tx, now));
            t.net_interface = Some(name);
        }
        if let Some((total, free)) = source.space(APP_STORAGE) {
            t.storage_total_mb = Some(total / 1024 / 1024);
            t.storage_free_mb = Some(free / 1024 / 1024);
        }
        t.bound();
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::Cell, collections::HashMap};

    const STAT_A: &str =
        "cpu  10 0 10 80 0 0 0 0\ncpu0 5 0 5 40 0 0 0 0\ncpu1 5 0 5 40 0 0 0 0\nintr 1\n";
    const STAT_B: &str =
        "cpu  40 0 20 100 0 0 0 0\ncpu0 20 0 10 50 0 0 0 0\ncpu1 20 0 10 50 0 0 0 0\n";

    #[test]
    fn cpu_percent_uses_per_core_deltas() {
        let a = CpuSample::parse(STAT_A);
        let b = CpuSample::parse(STAT_B);
        assert_eq!(a.cores.len(), 2);
        // Each core: busy +20 (user 15, system 5), total +30.
        let used = b.use_since(&a).unwrap();
        assert!((used.busy - 66.666).abs() < 0.01, "{used:?}");
        assert!((used.user - 50.).abs() < 0.01);
        assert!((used.system - 16.666).abs() < 0.01);
        assert_eq!(used.iowait, 0.);
        assert_eq!(used.cores.len(), 2);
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
        let m = meminfo(
            "MemTotal:  2048000 kB\nMemFree: 100000 kB\nMemAvailable: 1024000 kB\nBuffers: 10240 kB\nCached: 409600 kB\nShmem: 102400 kB\nSwapTotal: 524288 kB\nSwapFree: 262144 kB\n",
        );
        assert_eq!(
            m,
            Memory {
                total: Some(2000),
                available: Some(1000),
                cache: Some(310),
                swap_total: Some(512),
                swap_used: Some(256),
            }
        );
        let m = meminfo("MemTotal: 2048 kB\nMemFree: 1024 kB\nBuffers: 512 kB\nCached: 512 kB\n");
        assert_eq!(m.available, Some(2));
    }

    #[test]
    fn swap_kind_follows_the_largest_area() {
        let swaps = "Filename\tType\tSize\tUsed\tPriority\n/dev/zram0  partition  524284  1024  100\n/mnt/swapfile  file  1024  0  -2\n";
        assert_eq!(swap_kind(swaps).as_deref(), Some("zram"));
        let swaps = "Filename Type Size Used Priority\n/mnt/lg/swap file 2048 0 -2\n";
        assert_eq!(swap_kind(swaps).as_deref(), Some("file"));
        let swaps = "Filename Type Size Used Priority\n/dev/mmcblk0p40 partition 2048 0 -2\n";
        assert_eq!(swap_kind(swaps).as_deref(), Some("flash"));
        assert_eq!(swap_kind("Filename Type Size Used Priority\n"), None);
    }

    #[test]
    fn temperatures_accept_degrees_or_millidegrees_and_reject_boot_zero() {
        assert_eq!(temperature("52\n"), Some(52.));
        assert_eq!(temperature("48500"), Some(48.5));
        assert_eq!(temperature("0"), None);
        assert_eq!(temperature("garbage"), None);
    }

    #[test]
    fn clocks_come_in_mhz_or_khz() {
        assert_eq!(cpu_mhz("1500\n"), Some(1500));
        assert_eq!(cpu_mhz("1500000"), Some(1500));
        assert_eq!(cpu_mhz("12"), None);
        assert_eq!(max_mhz("1800000\n"), Some(1800));
        assert_eq!(max_mhz("nope"), None);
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
    fn the_interface_in_use_is_up_and_busiest() {
        let dev = "Inter-|...\n face |...\n    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0\n  eth0: 1000 10 0 0 0 0 0 0 500 5 0 0 0 0 0 0\n wlan0: 50 1 0 0 0 0 0 0 20 1 0 0 0 0 0 0\n";
        let list = net_interfaces(dev);
        assert_eq!(list.len(), 2);
        let state = |up: &'static str| {
            move |name: &str| Some(if name == up { "up\n" } else { "down\n" }.to_owned())
        };
        assert_eq!(
            active_interface(list.clone(), state("wlan0")).unwrap().0,
            "wlan0"
        );
        assert_eq!(
            active_interface(list.clone(), state("eth0")).unwrap().0,
            "eth0"
        );
        assert_eq!(active_interface(list, |_| None).unwrap().0, "eth0");
        assert_eq!(net_bytes(dev), (1050, 520));
    }

    #[test]
    fn wifi_signal_is_signed_and_absent_without_a_link() {
        let head = "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise |  nwid  crypt\n";
        let text = format!("{head} wlan0: 0000   58.  -52.  -256        0      0      0\n");
        assert_eq!(wireless(&text, "wlan0"), Some((Some(58), -52)));
        let text = format!("{head} wlan0: 0000   70.  206.  0  0  0  0\n");
        assert_eq!(wireless(&text, "wlan0"), Some((Some(70), -50)));
        // The C4's driver: level only.
        let text = format!("{head} wlan0: 0000   0.  196.  0  0  0  0\n");
        assert_eq!(wireless(&text, "wlan0"), Some((None, -60)));
        let text = format!("{head} wlan0: 0000   0.  0.  0  0  0  0\n");
        assert_eq!(wireless(&text, "wlan0"), None);
        assert_eq!(wireless(&text, "eth0"), None);
    }

    #[test]
    fn small_parsers() {
        assert_eq!(online_cores("0-3\n"), Some(4));
        assert_eq!(online_cores("0,2-3"), Some(3));
        assert_eq!(online_cores(""), None);
        assert_eq!(cpu_list("0-1,4"), Some(vec![0, 1, 4]));
        assert_eq!(cpu_list("0-100000"), None);
        assert_eq!(uptime_seconds("1234.56 999.00"), Some(1234));
        assert_eq!(load1("0.52 0.40 0.30 1/200 1234"), Some(0.52));
        assert_eq!(
            loads("0.52 0.40 0.30 1/200 1234"),
            [Some(0.52), Some(0.4), Some(0.3)]
        );
        assert_eq!(emmc_wear("0x01 0x02"), Some(20));
        assert_eq!(emmc_wear("0x00 0x00"), None);
        let t = Telemetry {
            mem_total_mb: Some(2000),
            mem_available_mb: Some(500),
            ..Default::default()
        };
        assert_eq!(t.mem_used_percent(), Some(75.));
    }

    #[test]
    fn bound_cuts_long_lists_and_odd_names() {
        let mut t = Telemetry {
            core_percent: Some(vec![Some(1.); 500]),
            net_interface: Some("x".repeat(200)),
            swap_kind: Some("zram".into()),
            ..Default::default()
        };
        t.bound();
        assert_eq!(t.core_percent.unwrap().len(), MAX_CORES);
        assert_eq!(t.net_interface.as_deref(), Some("?"));
        assert_eq!(t.swap_kind.as_deref(), Some("zram"));
    }

    #[test]
    fn older_samples_still_read() {
        let t: Telemetry = serde_json::from_value(json!({"cpuPercent": 5.0})).unwrap();
        assert_eq!(t.cpu_percent, Some(5.));
        assert_eq!(t.core_percent, None);
    }

    struct Files {
        files: std::cell::RefCell<HashMap<&'static str, String>>,
        now: Cell<u64>,
    }

    impl Source for Files {
        fn text(&self, path: &str) -> Option<String> {
            self.files.borrow().get(path).cloned()
        }
        fn space(&self, path: &str) -> Option<(u64, u64)> {
            (path == APP_STORAGE).then_some((4096 << 20, 1024 << 20))
        }
        fn now_ms(&self) -> u64 {
            self.now.get()
        }
    }

    #[test]
    fn the_sampler_reads_rates_parked_cores_and_the_temperature_range() {
        let files = Files {
            files: Default::default(),
            now: Cell::new(10_000),
        };
        let put = |path: &'static str, text: &str| {
            files.files.borrow_mut().insert(path, text.to_owned());
        };
        put("/sys/devices/system/cpu/present", "0-3\n");
        put("/sys/devices/system/cpu/online", "0-1\n");
        put("/proc/stat", STAT_A);
        put("/proc/lg/pm/temperature", "50\n");
        put("/proc/lg/pm/frequency", "1100\n");
        put(
            "/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq",
            "1800000",
        );
        put(
            "/proc/net/dev",
            "h\nh\n  eth0: 1000 1 0 0 0 0 0 0 1000 1 0 0 0 0 0 0\n",
        );
        put("/sys/class/net/eth0/operstate", "up\n");
        let mut sampler = Sampler::default();
        let first = sampler.sample(&files);
        assert_eq!(first.cpu_percent, None);
        assert_eq!(first.net_rx_kbps, None);
        assert_eq!(first.cores_present, Some(4));
        assert_eq!(first.cpu_mhz, Some(1100));
        assert_eq!(first.cpu_max_mhz, Some(1800));
        assert_eq!(first.storage_total_mb, Some(4096));
        assert_eq!(first.storage_free_mb, Some(1024));

        files.now.set(15_000);
        put("/proc/stat", STAT_B);
        put("/proc/lg/pm/temperature", "60\n");
        put(
            "/proc/net/dev",
            "h\nh\n  eth0: 626000 1 0 0 0 0 0 0 1000 1 0 0 0 0 0 0\n",
        );
        let second = sampler.sample(&files);
        let cores = second.core_percent.unwrap();
        assert_eq!(cores.len(), 4);
        assert!(cores[0].is_some() && cores[1].is_some());
        assert_eq!((cores[2], cores[3]), (None, None));
        assert_eq!(second.net_rx_kbps, Some(1000.));
        assert_eq!(second.net_interface.as_deref(), Some("eth0"));
        assert_eq!(second.net_rx_bytes, Some(626_000));
        assert_eq!(second.temperature_min_c, Some(50.));
        assert_eq!(second.temperature_max_c, Some(60.));

        // An hour later the first reading has left the range.
        files.now.set(15_000 + TEMPERATURE_WINDOW_MS);
        let third = sampler.sample(&files);
        assert_eq!(third.temperature_min_c, Some(60.));
    }
}
