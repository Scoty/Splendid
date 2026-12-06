//! Settings › System › TV status: the TV's own numbers, read from the telemetry the helper
//! publishes every 5 s (the same as the TV status widget and the server's Metrics tab).

use splendid_protocol::Telemetry;

/// One row of the page: always the same rows in the same order, so the remote's position
/// never jumps when a number appears.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub heading: Option<&'static str>,
    pub name: &'static str,
    pub value: String,
    pub desc: Option<String>,
}

/// Rows on the page.
pub const ROWS: usize = 13;

/// Shown for a number the TV does not report.
const UNKNOWN: &str = "–";

pub fn hours_text(hours: f32) -> String {
    let h = hours.round() as u64;
    if h >= 1000 {
        format!("{},{:03} h", h / 1000, h % 1000)
    } else {
        format!("{h} h")
    }
}

pub fn uptime_text(seconds: u64) -> String {
    let (d, h, m) = (
        seconds / 86_400,
        seconds % 86_400 / 3600,
        seconds % 3600 / 60,
    );
    if d > 0 {
        format!("{d} d {h} h")
    } else if h > 0 {
        format!("{h} h {m} min")
    } else {
        format!("{m} min")
    }
}

pub fn rate_text(kbps: f32) -> String {
    if kbps >= 1000. {
        format!("{:.1} Mb/s", kbps / 1000.)
    } else {
        format!("{kbps:.0} kb/s")
    }
}

/// Megabytes as people read them: "640 MB", "1.6 GB".
pub fn size_text(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.)
    } else {
        format!("{mb} MB")
    }
}

fn bytes_text(bytes: u64) -> String {
    size_text(bytes / (1024 * 1024))
}

/// "1,800" for clocks.
pub fn thousands(n: u32) -> String {
    if n >= 1000 {
        format!("{},{:03}", n / 1000, n % 1000)
    } else {
        n.to_string()
    }
}

/// Wi-Fi signal in words, the same steps as the server page.
pub fn signal_word(dbm: i32) -> &'static str {
    match dbm {
        d if d >= -55 => "excellent",
        d if d >= -67 => "good",
        d if d >= -75 => "fair",
        _ => "weak",
    }
}

/// Cores online of those present, and each online core's use.
fn cores(t: &Telemetry) -> (String, Option<String>) {
    let present = t
        .cores_present
        .or_else(|| t.core_percent.as_ref().map(|c| c.len() as u32));
    let value = match (t.cores_online, present) {
        (Some(on), Some(all)) if all > on => format!("{on} of {all} online"),
        (Some(on), _) => format!("{on} online"),
        _ => UNKNOWN.into(),
    };
    let each = t.core_percent.as_ref().and_then(|cores| {
        let parts: Vec<String> = cores
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|p| format!("{} {p:.0}%", i + 1)))
            .collect();
        (!parts.is_empty()).then(|| {
            let parked = present.is_some_and(|all| all > t.cores_online.unwrap_or(all));
            let mut line = format!("Core {}", parts.join(" · "));
            if parked {
                line.push_str(" · LG parks the others when idle");
            }
            line
        })
    });
    (value, each)
}

/// The rows, from the latest telemetry (`None` before the first read).
pub fn rows(t: Option<&Telemetry>) -> Vec<Row> {
    let empty = Telemetry::default();
    let t = t.unwrap_or(&empty);
    let or_unknown = |v: Option<String>| v.unwrap_or_else(|| UNKNOWN.into());
    let row = |heading, name, value: String, desc: Option<String>| Row {
        heading,
        name,
        value,
        desc,
    };

    let split = [
        ("User", t.cpu_user_percent),
        ("System", t.cpu_system_percent),
        ("Waiting for storage", t.cpu_iowait_percent),
    ]
    .iter()
    .filter_map(|(name, v)| v.map(|v| format!("{name} {v:.0}%")))
    .collect::<Vec<_>>();
    let (cores_value, cores_desc) = cores(t);

    let memory = match (t.mem_total_mb, t.mem_available_mb) {
        (Some(total), Some(available)) => Some(format!(
            "{} of {}",
            size_text(total.saturating_sub(available) as u64),
            size_text(total as u64)
        )),
        _ => None,
    };
    let memory_desc = {
        let mut parts = vec![];
        if let Some(available) = t.mem_available_mb {
            parts.push(format!("{} available", size_text(available as u64)));
        }
        if let Some(cache) = t.mem_cache_mb {
            parts.push(format!(
                "{} cache, given back when apps need it",
                size_text(cache as u64)
            ));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    };
    let swap = match (t.swap_used_mb, t.swap_total_mb) {
        (_, Some(0)) => Some("None".to_owned()),
        (Some(used), Some(total)) => Some(format!(
            "{} of {}",
            size_text(used as u64),
            size_text(total as u64)
        )),
        (Some(used), None) => Some(size_text(used as u64)),
        _ => None,
    };
    let swap_desc = match t.swap_kind.as_deref() {
        Some("zram") => Some("Compressed in memory (zram)".to_owned()),
        Some("file" | "flash") => Some("On the flash memory".to_owned()),
        _ => None,
    };

    let range = match (t.temperature_min_c, t.temperature_max_c) {
        (Some(lo), Some(hi)) => Some(format!("{lo:.0}–{hi:.0}°C in the last hour")),
        _ => None,
    };

    let storage = match (t.storage_free_mb, t.storage_total_mb) {
        (Some(free), Some(_)) => Some(format!("{} free", size_text(free))),
        _ => None,
    };
    let storage_desc = match (t.storage_free_mb, t.storage_total_mb) {
        (Some(free), Some(total)) => Some(format!(
            "{} used of {} · where apps are installed",
            size_text(total.saturating_sub(free)),
            size_text(total)
        )),
        _ => None,
    };

    let connection = t.net_interface.as_deref().map(|i| {
        if t.wifi_dbm.is_some() || i.starts_with("wlan") {
            format!("Wi-Fi ({i})")
        } else {
            format!("Wired ({i})")
        }
    });
    let signal = t.wifi_dbm.map(|dbm| {
        let mut line = format!("Signal {dbm} dBm · {}", signal_word(dbm));
        if let Some(q) = t.wifi_quality {
            line.push_str(&format!(" · link quality {q}/70"));
        }
        line
    });
    let traffic = match (t.net_rx_kbps, t.net_tx_kbps) {
        (Some(rx), Some(tx)) => Some(format!("↓ {} · ↑ {}", rate_text(rx), rate_text(tx))),
        _ => None,
    };
    let totals = match (t.net_rx_bytes, t.net_tx_bytes) {
        (Some(rx), Some(tx)) => Some(format!(
            "Since the TV started ↓ {} · ↑ {}",
            bytes_text(rx),
            bytes_text(tx)
        )),
        _ => None,
    };

    let rows = vec![
        row(
            Some("PROCESSOR"),
            "CPU",
            or_unknown(t.cpu_percent.map(|v| format!("{v:.0}% busy"))),
            (!split.is_empty()).then(|| split.join(" · ")),
        ),
        row(None, "Cores", cores_value, cores_desc),
        row(
            None,
            "Clock",
            or_unknown(t.cpu_mhz.map(|v| format!("{} MHz", thousands(v)))),
            t.cpu_max_mhz
                .map(|v| format!("Up to {} MHz · slower when idle", thousands(v))),
        ),
        row(
            None,
            "Load",
            or_unknown(t.load1.map(|l1| match (t.load5, t.load15) {
                (Some(l5), Some(l15)) => format!("{l1:.2} · {l5:.2} · {l15:.2}"),
                _ => format!("{l1:.2}"),
            })),
            t.load5
                .map(|_| "Waiting tasks over the last 1, 5 and 15 minutes".to_owned()),
        ),
        row(Some("MEMORY"), "Memory", or_unknown(memory), memory_desc),
        row(None, "Swap", or_unknown(swap), swap_desc),
        row(
            Some("TEMPERATURE"),
            "Processor (SoC)",
            or_unknown(t.temperature_c.map(|v| format!("{v:.0}°C"))),
            range,
        ),
        row(
            Some("STORAGE"),
            "App storage",
            or_unknown(storage),
            storage_desc,
        ),
        row(
            None,
            "Flash wear",
            or_unknown(t.emmc_wear_percent.map(|w| format!("Up to {w}% used"))),
            t.emmc_wear_percent
                .map(|_| "The chip's own estimate, in steps of 10%".to_owned()),
        ),
        row(
            Some("NETWORK"),
            "Connection",
            or_unknown(connection),
            signal,
        ),
        row(None, "Traffic now", or_unknown(traffic), totals),
        row(
            Some("POWER"),
            "OLED panel",
            or_unknown(t.panel_hours.map(hours_text)),
            t.panel_hours
                .map(|_| "Hours the panel has been on".to_owned()),
        ),
        row(
            None,
            "Up for",
            or_unknown(t.uptime_s.map(uptime_text)),
            t.uptime_s
                .map(|_| "Since the TV last started (not standby)".to_owned()),
        ),
    ];
    debug_assert_eq!(rows.len(), ROWS);
    rows
}

/// The System row's value: "CPU 28% · 60°C", or why there is none.
pub fn summary(on: bool, t: Option<&Telemetry>) -> String {
    if !on {
        return "Off in Add-ons".into();
    }
    let Some(t) = t else {
        return String::new();
    };
    let mut parts = vec![];
    if let Some(cpu) = t.cpu_percent {
        parts.push(format!("CPU {cpu:.0}%"));
    }
    if let Some(temp) = t.temperature_c {
        parts.push(format!("{temp:.0}°C"));
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Telemetry {
        Telemetry {
            cpu_percent: Some(28.4),
            cpu_user_percent: Some(18.),
            cpu_system_percent: Some(8.),
            cpu_iowait_percent: Some(1.),
            cores_online: Some(2),
            cores_present: Some(4),
            core_percent: Some(vec![Some(20.), Some(12.), None, None]),
            cpu_mhz: Some(1399),
            cpu_max_mhz: Some(1800),
            load1: Some(1.2),
            load5: Some(1.05),
            load15: Some(0.98),
            mem_total_mb: Some(2882),
            mem_available_mb: Some(1230),
            mem_cache_mb: Some(640),
            swap_used_mb: Some(120),
            swap_total_mb: Some(512),
            swap_kind: Some("zram".into()),
            temperature_c: Some(60.2),
            temperature_min_c: Some(51.),
            temperature_max_c: Some(61.),
            storage_total_mb: Some(4096),
            storage_free_mb: Some(1530),
            emmc_wear_percent: Some(20),
            net_interface: Some("wlan0".into()),
            wifi_dbm: Some(-58),
            wifi_quality: Some(52),
            net_rx_kbps: Some(2900.),
            net_tx_kbps: Some(320.),
            net_rx_bytes: Some(1_003_487_232),
            net_tx_bytes: Some(200_278_016),
            panel_hours: Some(4769.3),
            uptime_s: Some(86_400 + 3600 * 2),
        }
    }

    fn value<'a>(rows: &'a [Row], name: &str) -> (&'a str, Option<&'a str>) {
        let row = rows.iter().find(|r| r.name == name).unwrap();
        (&row.value, row.desc.as_deref())
    }

    #[test]
    fn every_number_reads_as_a_sentence() {
        let t = sample();
        let rows = rows(Some(&t));
        assert_eq!(rows.len(), ROWS);
        assert_eq!(
            value(&rows, "CPU"),
            (
                "28% busy",
                Some("User 18% · System 8% · Waiting for storage 1%")
            )
        );
        assert_eq!(
            value(&rows, "Cores"),
            (
                "2 of 4 online",
                Some("Core 1 20% · 2 12% · LG parks the others when idle")
            )
        );
        assert_eq!(
            value(&rows, "Clock"),
            ("1,399 MHz", Some("Up to 1,800 MHz · slower when idle"))
        );
        assert_eq!(value(&rows, "Load").0, "1.20 · 1.05 · 0.98");
        assert_eq!(
            value(&rows, "Memory"),
            (
                "1.6 GB of 2.8 GB",
                Some("1.2 GB available · 640 MB cache, given back when apps need it")
            )
        );
        assert_eq!(
            value(&rows, "Swap"),
            ("120 MB of 512 MB", Some("Compressed in memory (zram)"))
        );
        assert_eq!(
            value(&rows, "Processor (SoC)"),
            ("60°C", Some("51–61°C in the last hour"))
        );
        assert_eq!(value(&rows, "App storage").0, "1.5 GB free");
        assert_eq!(value(&rows, "Flash wear").0, "Up to 20% used");
        assert_eq!(
            value(&rows, "Connection"),
            (
                "Wi-Fi (wlan0)",
                Some("Signal -58 dBm · good · link quality 52/70")
            )
        );
        assert_eq!(
            value(&rows, "Traffic now"),
            (
                "↓ 2.9 Mb/s · ↑ 320 kb/s",
                Some("Since the TV started ↓ 957 MB · ↑ 191 MB")
            )
        );
        assert_eq!(value(&rows, "OLED panel").0, "4,769 h");
        assert_eq!(value(&rows, "Up for").0, "1 d 2 h");
        assert_eq!(summary(true, Some(&t)), "CPU 28% · 60°C");
    }

    #[test]
    fn missing_numbers_keep_their_rows() {
        // Before the first read, and from an older helper: the same rows, with a dash.
        let rows = rows(None);
        assert_eq!(rows.len(), ROWS);
        assert!(rows.iter().all(|r| r.value == UNKNOWN && r.desc.is_none()));
        let wired = Telemetry {
            net_interface: Some("eth0".into()),
            swap_total_mb: Some(0),
            cores_online: Some(4),
            cores_present: Some(4),
            ..Default::default()
        };
        let rows = super::rows(Some(&wired));
        assert_eq!(value(&rows, "Connection"), ("Wired (eth0)", None));
        assert_eq!(value(&rows, "Swap").0, "None");
        assert_eq!(value(&rows, "Cores").0, "4 online");
        assert_eq!(summary(false, Some(&wired)), "Off in Add-ons");
        assert_eq!(summary(true, None), "");
    }

    #[test]
    fn signal_words_match_the_server_page() {
        assert_eq!(signal_word(-50), "excellent");
        assert_eq!(signal_word(-67), "good");
        assert_eq!(signal_word(-70), "fair");
        assert_eq!(signal_word(-80), "weak");
    }
}
