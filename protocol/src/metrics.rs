//! The Metrics screen's on-demand read (the `metrics` command): what is worth asking only while
//! someone looks, as opposed to [`crate::telemetry`]'s 5 s sample. Pure parsers here; the agent
//! reads the files and luna services as root and caches what does not change.
//!
//! Sources, as GlassHouse (MIT) found them on LG sets; its research is credited in
//! THIRD_PARTY_NOTICES.md and the HDMI samples in `tests/fixtures/hdmi20-c4/` come from it:
//! - HDMI: `/proc/lg/hdmi20/port<r>/status` per receiver (Realtek boards:
//!   `/proc/lgtv-driver/hdmi_status/hdmi.p<r>`). HDMI n is on receiver
//!   `inputMap.videoInputMapIndexInfo0[0].assignment.hdmi<n>` (configd), by default 3, 2, 1, 0.
//! - Magic Remote: `/mnt/lg/cmn_data/mrcu/mrcu1.info` (or `.../btsvc/mrcu1.info`) for model,
//!   address and firmware; its `Battery = 52(M) 35(L)` is the model's thresholds, not a charge.
//!   The level comes from `com.webos.service.mrcu/getDeviceInfo` (`batteryLevel`).
//! - System: `/var/run/nyx/device_info.json` (never `nduid`), `/var/luna/preferences/
//!   environmentCondition`, `/etc/starfish-release`, `getSystemProperties`.
//! - Storage: `/proc/self/mounts` + `statvfs`; eMMC `life_time` and `pre_eol_info`.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Metrics {
    /// When it was read, on the TV's clock (seconds since 1970).
    pub read_at: u64,
    pub uptime_ms: Option<u64>,
    pub system: SystemInfo,
    pub screen: Screen,
    pub remote: Option<Remote>,
    /// One entry per HDMI input with something on its cable.
    pub hdmi: Vec<HdmiPort>,
    pub storage: Storage,
    pub network: Network,
    pub gpu_mhz: Option<u32>,
    /// The processes using most memory.
    pub processes: Vec<Process>,
    /// Watch time is being recorded (Settings › System › TV status).
    pub watch_time: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SystemInfo {
    pub model: Option<String>,
    pub firmware: Option<String>,
    pub webos: Option<String>,
    pub sdk: Option<String>,
    pub board: Option<String>,
    pub soc: Option<String>,
    pub ram: Option<String>,
    pub storage_size: Option<String>,
    pub hardware_revision: Option<String>,
    /// Shown only when asked for on the page.
    pub serial: Option<String>,
    pub kernel: Option<String>,
    pub hostname: Option<String>,
    /// Homebrew Channel version.
    pub homebrew: Option<String>,
    pub panel_hz: Option<u32>,
    pub oled_cell: Option<String>,
    /// Why the TV last switched on (`getPowerOnReason`).
    pub power_on_reason: Option<String>,
}

/// What is on screen.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Screen {
    pub app_id: Option<String>,
    /// HDMI n, when an HDMI input is in front.
    pub hdmi: Option<u8>,
    /// The input's name (LG's, or the device's over CEC).
    pub input_label: Option<String>,
    /// `videooutput/getStatus` `hdrType`: `none`, `HDR10`, `HLG`, `dolby`, `dolby_ll` ...
    pub hdr: Option<String>,
    pub game_mode: Option<bool>,
    pub freesync: Option<bool>,
    /// Mastering display and content light levels (cd/m²) where the source gives them.
    pub max_luminance: Option<f32>,
    pub max_cll: Option<f32>,
    pub max_fall: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Remote {
    pub model: Option<String>,
    pub address: Option<String>,
    pub firmware: Option<String>,
    pub battery_percent: Option<u32>,
    /// `high`, `mid` or `low` where the remote gives only a step.
    pub battery_step: Option<String>,
    pub weak_signal: Option<bool>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct HdmiPort {
    /// HDMI n on the TV's back, and the receiver its status file belongs to.
    pub input: u8,
    pub receiver: u8,
    pub label: Option<String>,
    /// The source powers the cable (5 V).
    pub powered: bool,
    /// The receiver is locked to a signal: without it, the timing below is absent.
    pub locked: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub hz: Option<u32>,
    pub pixel_mhz: Option<f32>,
    /// `R444`, `Y444`, `Y422` or `Y420`.
    pub chroma: Option<String>,
    pub bits: Option<u32>,
    /// `FRL 12G 4L`, `TMDS 6G` ...
    pub link: Option<String>,
    /// The link's rated speed and what this mode takes on it, coding included.
    pub link_gbps: Option<f32>,
    pub needed_gbps: Option<f32>,
    /// The deepest colour (8, 10 or 12 bits) this mode could have on this link.
    pub max_bits: Option<u32>,
    /// `2.3`, `1.4` ...
    pub hdcp: Option<String>,
    /// `FreeSync` or `HDMI VRR`, and its range.
    pub vrr: Option<String>,
    pub vrr_min: Option<u32>,
    pub vrr_max: Option<u32>,
    pub allm: bool,
    pub qms: bool,
    pub dsc: bool,
    pub dolby_vision: bool,
    /// Character errors the receiver counted in its last short interval.
    pub errors: Option<u64>,
    /// FRL only: errors the link corrected (Reed-Solomon).
    pub corrected: Option<u64>,
    pub mode_changes: Option<u32>,
    /// Milliseconds since boot when the cable was connected and the mode last settled.
    pub connected_ms: Option<u64>,
    pub stable_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Storage {
    pub partitions: Vec<Partition>,
    /// JEDEC wear bands of the two kinds of eMMC block (1 = up to 10 % used ... 11 = beyond).
    pub life_a: Option<u8>,
    pub life_b: Option<u8>,
    /// 1 normal, 2 warning (80 % of the reserve used), 3 urgent.
    pub pre_eol: Option<u8>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Partition {
    pub mount: String,
    pub device: String,
    pub total_mb: u64,
    pub free_mb: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Network {
    pub interface: Option<String>,
    pub mac: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Vec<String>,
    pub ssid: Option<String>,
    pub wifi_mac: Option<String>,
    pub wired_mac: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub memory_mb: f32,
}

/// Seconds watched per app (or input, or `screen-off`/`screen-saver`) in each hour (hours since
/// 1970, UTC), for the `watch-time` command. The page groups them by its own days.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WatchTime {
    pub on: bool,
    pub hours: BTreeMap<u64, BTreeMap<String, u32>>,
    /// App names by id, from each app's appinfo.json.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub titles: BTreeMap<String, String>,
}

/// Names that go to the page: printable, at most `max` characters.
pub fn clean(text: &str, max: usize) -> Option<String> {
    let text: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect();
    let text = text.trim();
    let blank = text.is_empty()
        || ["n/a", "na", "none", "unknown", "null", "-"]
            .iter()
            .any(|b| text.eq_ignore_ascii_case(b))
        || text
            .chars()
            .all(|c| matches!(c, '0' | ':' | '.' | '-' | ' '));
    (!blank).then(|| text.to_owned())
}

fn string(value: &Value, max: usize) -> Option<String> {
    match value {
        Value::String(s) => clean(s, max),
        Value::Number(n) => clean(&n.to_string(), max),
        _ => None,
    }
}

// ------------------------------------------------------------------------------------ system

/// The webOS version from `/etc/starfish-release` ("... release 10.3.1-1234 ...") or
/// `/etc/issue` ("webOS TV 9.2.0").
pub fn webos_version(text: &str) -> Option<String> {
    let after = |marker: &str| {
        let at = text.find(marker)? + marker.len();
        let version: String = text[at..]
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let version = version.trim_end_matches('.');
        (version.contains('.')).then(|| version.to_owned())
    };
    after("release ")
        .or_else(|| after("webOS TV "))
        .or_else(|| after("webOS "))
}

/// `/var/run/nyx/device_info.json`: board, hardware revision, storage and RAM size, serial and
/// MAC addresses. `nduid` (the TV's unique id) is never read.
pub fn device_info(json: &Value, system: &mut SystemInfo, network: &mut Network) {
    let field = |key: &str| string(&json[key], 64);
    system.board = system.board.take().or_else(|| field("board_type"));
    system.hardware_revision = field("hardware_revision");
    system.storage_size = field("storage_size");
    system.ram = system.ram.take().or_else(|| field("ram_size"));
    system.serial = field("serial_number");
    network.wifi_mac = field("wifi_addr").map(|m| m.to_ascii_lowercase());
    network.wired_mac = field("wired_addr").map(|m| m.to_ascii_lowercase());
}

/// `/var/luna/preferences/environmentCondition`: the SoC, RAM and the panel's refresh rate.
pub fn environment(json: &Value, system: &mut SystemInfo) {
    system.soc = string(&json["boardTypeStr"], 40).or_else(|| string(&json["socChip"], 40));
    if let Some(ram) = string(&json["ddrSize"], 16) {
        system.ram = Some(ram);
    }
    system.panel_hz = json["panelOutputFrameRate"]
        .as_u64()
        .or_else(|| json["panelOutputFrameRate"].as_str()?.trim().parse().ok())
        .filter(|hz| (24..=480).contains(hz))
        .map(|hz| hz as u32);
}

/// `getSystemProperties {"keys":["modelName","firmwareVersion","boardType","sdkVersion"]}`.
pub fn properties(reply: &Value, system: &mut SystemInfo) {
    let field = |key: &str| string(&reply[key], 64);
    system.model = field("modelName");
    system.firmware = field("firmwareVersion");
    system.board = field("boardType");
    system.sdk = field("sdkVersion");
}

/// `getOledCellInfo`'s `cellInfo`, unless it is a placeholder without a letter or a non-zero
/// digit.
pub fn oled_cell(reply: &Value) -> Option<String> {
    let cell = string(&reply["cellInfo"], 40)?;
    cell.chars()
        .any(|c| c.is_ascii_alphabetic() || matches!(c, '1'..='9'))
        .then_some(cell)
}

/// The GPU clock from `/proc/lg/sys/status` (`gpu pll out : <Hz>`).
pub fn gpu_mhz(text: &str) -> Option<u32> {
    let line = text
        .lines()
        .find(|l| l.to_ascii_lowercase().contains("gpu pll out"))?;
    let hz: u64 = line
        .split(':')
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let mhz = hz / 1_000_000;
    (50..=5000).contains(&mhz).then_some(mhz as u32)
}

// ------------------------------------------------------------------------------------ remote

/// The pairing file `mrcu1.info`: `Name = ...`, `BDAddr = ...`, `fwVer = ...`. Its
/// `Battery = 52(M) 35(L)` is the model's thresholds; only a plain `Battery = N` is a level.
pub fn remote_file(text: &str) -> Option<Remote> {
    let field = |key: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once('=')?;
            k.trim().eq_ignore_ascii_case(key).then(|| v.trim())
        })
    };
    let model = field("Name").and_then(|v| clean(v, 40));
    let battery = field("Battery").filter(|v| !v.contains('('));
    if model.is_none() && battery.is_none() {
        return None;
    }
    Some(Remote {
        model,
        address: field("BDAddr").and_then(|v| clean(v, 32)),
        firmware: field("fwVer").and_then(|v| clean(v, 32)),
        battery_percent: battery
            .and_then(|v| v.trim_end_matches('%').trim().parse().ok())
            .filter(|n| *n <= 100),
        ..Default::default()
    })
}

/// `mrcu/getDeviceInfo`: the battery as a level or a step, the signal and the firmware.
pub fn remote_device(reply: &Value, remote: &mut Remote) {
    if reply["returnValue"] != true {
        return;
    }
    let level = &reply["batteryLevel"];
    // A sleeping remote answers 0 with an empty address.
    let asleep = level == 0 && reply["bdAddress"] == "00:00:00:00:00:00";
    if !asleep {
        if let Some(n) = level.as_u64().filter(|n| *n <= 100) {
            remote.battery_percent = Some(n as u32);
            remote.battery_step = None;
        } else if let Some(step) = level.as_str() {
            let (percent, name) = match step.trim().to_ascii_uppercase().as_str() {
                "HIGH" => (Some(100), Some("high")),
                "MID" => (Some(50), Some("mid")),
                "LOW" => (Some(10), Some("low")),
                s => (
                    s.trim_end_matches('%').parse().ok().filter(|n| *n <= 100),
                    None,
                ),
            };
            if percent.is_some() {
                remote.battery_percent = percent;
                remote.battery_step = name.map(str::to_owned);
            }
        }
    }
    if let Some(weak) = reply["lowStrength"].as_bool() {
        remote.weak_signal = Some(weak);
    }
    if remote.firmware.is_none() {
        remote.firmware = string(&reply["fwVer"], 32);
    }
}

// ------------------------------------------------------------------------------------ screen

/// `videooutput/getStatus`: the first connected sink's HDR type, game mode and light levels.
pub fn video_status(reply: &Value, screen: &mut Screen) {
    let Some(info) = reply["video"].as_array().and_then(|sinks| {
        sinks
            .iter()
            .find(|s| s["connected"] == true && s["videoInfo"].is_object())
            .map(|s| &s["videoInfo"])
    }) else {
        return;
    };
    screen.hdr = string(&info["hdrType"], 24);
    let flag = |v: &Value| v.as_bool().or_else(|| v.as_u64().map(|n| n != 0));
    screen.game_mode = flag(&info["isGameMode"]);
    screen.freesync = flag(&info["freesyncEnabled"]);
    let meta = &info["HDMIHDRInfo"];
    let level = |key: &str, scale: f32| {
        meta[key]
            .as_f64()
            .map(|v| v as f32 / scale)
            .filter(|v| *v > 0.)
    };
    screen.max_luminance = level("maxDisplayMasteringLuminance", 1.);
    screen.max_cll = level("maximumContentLightLevel", 1.);
    screen.max_fall = level("maximumFrameAverageLightLevel", 1.);
}

/// HDMI n of an input app id (`com.webos.app.hdmi2`) or port id (`HDMI_2`).
pub fn hdmi_number(id: &str) -> Option<u8> {
    let lower = id.to_ascii_lowercase();
    let digit = lower
        .strip_prefix("com.webos.app.hdmi")
        .or_else(|| lower.strip_prefix("hdmi_"))
        .or_else(|| lower.strip_prefix("hdmi"))?;
    let n: u8 = digit.parse().ok()?;
    (1..=4).contains(&n).then_some(n)
}

/// `eim/getAllInputStatus`: HDMI n and its name, for each HDMI input.
pub fn input_names(reply: &Value) -> BTreeMap<u8, String> {
    reply["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            let n = d["id"].as_str().and_then(hdmi_number)?;
            let label = string(&d["deviceName"], 40)
                .filter(|name| hdmi_number(name).is_none())
                .or_else(|| string(&d["label"], 40))?;
            Some((n, label))
        })
        .collect()
}

/// Receiver for HDMI 1-4 from configd's `inputMap.videoInputMapIndexInfo0` (`getConfigs`),
/// by default 3, 2, 1, 0. `None` for an input the board does not have.
pub fn receivers(reply: Option<&Value>) -> [Option<u8>; 4] {
    const DEFAULT: [Option<u8>; 4] = [Some(3), Some(2), Some(1), Some(0)];
    let Some(assignment) = reply
        .and_then(|r| r["configs"]["inputMap.videoInputMapIndexInfo0"].get(0))
        .map(|t| &t["assignment"])
        .filter(|a| a.is_object())
    else {
        return DEFAULT;
    };
    let map = [1, 2, 3, 4].map(|n| {
        let v = &assignment[format!("hdmi{n}")];
        v.as_str()
            .and_then(|s| s.parse::<u8>().ok())
            .or_else(|| v.as_u64().map(|n| n as u8))
            .filter(|r| *r <= 3)
    });
    if map.iter().any(Option::is_some) {
        map
    } else {
        DEFAULT
    }
}

// ------------------------------------------------------------------------------------ HDMI

/// Active size of the progressive CTA-861 video codes (VICs).
fn vic_size(code: u32) -> Option<(u32, u32)> {
    Some(match code {
        1 => (640, 480),
        2 | 3 => (720, 480),
        17 | 18 => (720, 576),
        4 | 19 | 60 | 61 | 62 => (1280, 720),
        16 | 31 | 32 | 33 | 34 | 63 | 64 => (1920, 1080),
        93..=97 | 103..=107 | 117..=120 => (3840, 2160),
        98..=102 | 218 | 219 => (4096, 2160),
        _ => return None,
    })
}

/// The text inside `name[...]`, the first time it appears.
fn bracket<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let at = text.find(&format!("{name}["))? + name.len() + 1;
    let rest = &text[at..];
    Some(rest[..rest.find(']')?].trim())
}

fn number<T: std::str::FromStr>(text: &str, name: &str) -> Option<T> {
    let digits = bracket(text, name)?.trim_start_matches('0');
    if digits.is_empty() { "0" } else { digits }.parse().ok()
}

fn flag(text: &str, name: &str) -> bool {
    bracket(text, name) == Some("1")
}

/// `Sig:[W](Htotal)x[H](Vtotal)@[Hz]Hz`.
fn signal(text: &str) -> Option<[u32; 5]> {
    let line = &text[text.find("Sig:")? + 4..];
    let line = line.lines().next()?;
    let numbers: Vec<u32> = line
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .take(5)
        .filter_map(|s| s.parse().ok())
        .collect();
    numbers.try_into().ok()
}

/// The sum of a line of `[valid][0xcount]` lane counters, when any lane is valid.
fn counters(text: &str, label: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.contains(label))?;
    let line = &line[line.find(':')? + 1..];
    let mut parts = line.split('[').skip(1);
    let (mut total, mut valid) = (0u64, false);
    while let (Some(v), Some(count)) = (parts.next(), parts.next()) {
        valid |= v.starts_with('1');
        let hex = count.split(']').next().unwrap_or("").trim();
        total += u64::from_str_radix(hex.trim_start_matches("0x"), 16).unwrap_or(0);
    }
    valid.then_some(total)
}

/// Bits a pixel takes on the wire: 4:2:2 always in 24, 4:2:0 half the colour of 4:4:4.
fn bits_per_pixel(chroma: Option<&str>, bits: u32) -> f32 {
    match chroma {
        Some("Y422") => 24.,
        Some("Y420") => bits as f32 * 1.5,
        _ => bits as f32 * 3.,
    }
}

/// The link's rated speed in Gbps, and whether it is FRL (16b/18b coding; TMDS codes 8b/10b).
fn capacity(link: &str) -> Option<(f32, bool)> {
    let mut words = link.split_whitespace();
    let first = words.next()?;
    if first.eq_ignore_ascii_case("FRL") {
        let rate: f32 = words.next()?.trim_end_matches(['G', 'g']).parse().ok()?;
        let lanes: f32 = words.next()?.trim_end_matches(['L', 'l']).parse().ok()?;
        return Some((rate * lanes, true));
    }
    let tmds = if first.eq_ignore_ascii_case("TMDS") {
        words.next()?
    } else {
        first
    };
    match tmds.to_ascii_uppercase().as_str() {
        "6G" => Some((18., false)),
        "3G" => Some((10.2, false)),
        _ => None,
    }
}

/// What a mode takes on a link, coding included, in Gbps.
pub fn needed_gbps(pixel_mhz: f32, chroma: Option<&str>, bits: u32, frl: bool) -> f32 {
    let coding = if frl { 18. / 16. } else { 10. / 8. };
    pixel_mhz * bits_per_pixel(chroma, bits) * coding / 1000.
}

/// One receiver's status file (LG's HDMI 2.0/2.1 driver, or a Realtek board's), or `None` with
/// nothing on its cable. `input` and `receiver` are left for the caller.
pub fn hdmi_status(text: &str) -> Option<HdmiPort> {
    if text.contains("phy_lock_status") {
        return realtek_status(text);
    }
    let powered = flag(text, "is5Vconnected");
    let locked = text.contains("PHY Lock[1]");
    if !powered && !locked {
        return None;
    }
    let stable = text
        .split_once("[Stable Sync Info]")
        .map_or(text, |(_, s)| s);
    let link = bracket(text, "PHY Mode").map(|m| {
        // "FRL 12G 4L(R6)" -> "FRL 12G 4L"; "6G" -> "TMDS 6G".
        let m = m.split('(').next().unwrap_or(m).trim();
        if m.starts_with("FRL") || m.starts_with("TMDS") {
            m.to_owned()
        } else {
            format!("TMDS {m}")
        }
    });
    let cap = link.as_deref().and_then(capacity);
    let mut port = HdmiPort {
        powered,
        locked,
        link: link.clone(),
        link_gbps: cap.map(|(g, _)| g),
        hdcp: text
            .split_once("Current HDCP Auth Version =>")
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .and_then(|v| v.strip_prefix("HDCP"))
            .filter(|v| v.len() == 2 && v != &"00" && v.bytes().all(|b| b.is_ascii_digit()))
            .map(|v| format!("{}.{}", &v[..1], &v[1..])),
        allm: flag(text, "isAllm"),
        qms: flag(text, "QMSMode"),
        dsc: flag(text, "DSC"),
        dolby_vision: flag(text, "Dolby HDR Info"),
        mode_changes: number(text, "VideoChangeCount"),
        connected_ms: number(text, "Cable Connected Time").filter(|ms| *ms > 0),
        stable_ms: number(text, "Stable Time Updated").filter(|ms| *ms > 0),
        ..Default::default()
    };
    port.vrr = match number::<u32>(text, "isFreeSync") {
        Some(1) => Some("FreeSync".into()),
        Some(2) => Some("HDMI VRR".into()),
        _ => None,
    };
    if let Some(range) = text.split_once("VRR Min[") {
        let rest = range.1;
        port.vrr_min = rest
            .split(']')
            .next()
            .and_then(|v| v.parse().ok())
            .filter(|v| *v > 0);
        port.vrr_max = number(rest, "/Max").filter(|v| *v > 0);
    }
    let frl = cap.is_some_and(|(_, frl)| frl);
    port.errors = counters(
        text,
        if frl {
            "FRL CED Valid/Error"
        } else {
            "TMDS CED Valid/Error"
        },
    );
    if frl {
        port.corrected = counters(text, "Reed Solomon Corrections Valid/Count");
    }
    // A sleeping source's last timing stays in the file: without a lock there is no signal.
    let Some([w, h_total_w, h, v_total, hz]) = signal(stable).filter(|s| locked && s[0] > 0) else {
        return Some(port);
    };
    let (mut width, mut height) = (w, h);
    if let Some((vw, vh)) = number::<u32>(stable, "VIC Code").and_then(vic_size)
        && width.abs_diff(vw) <= 2
        && height.abs_diff(vh) <= 2
    {
        (width, height) = (vw, vh);
    }
    port.width = Some(width);
    port.height = Some(height);
    port.hz = (hz > 0).then_some(hz);
    // On FRL the Pixel Clk field is wrong (a 1188 MHz signal reads 40000): use the totals. On
    // TMDS deep colour inflates the totals: use the field (kHz).
    port.pixel_mhz = if frl {
        let clock = h_total_w as f32 * v_total as f32 * hz as f32 / 1e6;
        (clock > 0.).then_some(clock)
    } else {
        number::<f32>(stable, "Pixel Clk")
            .map(|khz| khz / 1000.)
            .filter(|mhz| *mhz > 0.)
    };
    port.chroma = bracket(stable, "Video Format").map(str::to_owned);
    port.bits = bracket(stable, "DeepColorMode")
        .map(|v| v.trim_start_matches(['.', ' ']))
        .and_then(|v| v.trim_end_matches("BIT").trim().parse().ok());
    fill_bandwidth(&mut port, cap);
    Some(port)
}

fn fill_bandwidth(port: &mut HdmiPort, cap: Option<(f32, bool)>) {
    let (Some(px), Some((rated, frl))) = (port.pixel_mhz, cap) else {
        return;
    };
    let chroma = port.chroma.as_deref();
    port.needed_gbps = Some(needed_gbps(px, chroma, port.bits.unwrap_or(8), frl));
    port.max_bits = [12, 10, 8]
        .into_iter()
        .find(|bits| needed_gbps(px, chroma, *bits, frl) <= rated * 1.005);
}

/// A Realtek board's `key : value` status: lock, power, ALLM, chroma, depth and timing only.
fn realtek_status(text: &str) -> Option<HdmiPort> {
    let field = |key: &str| {
        text.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            (k.trim() == key).then(|| v.trim())
        })
    };
    let int = |key: &str| field(key).and_then(|v| v.parse::<u32>().ok());
    let locked = field("phy_lock_status") == Some("1");
    let powered = field("link_hdmi_5v") == Some("1");
    if !locked && !powered {
        return None;
    }
    let mut port = HdmiPort {
        powered,
        locked,
        allm: field("allm_mode") == Some("1"),
        ..Default::default()
    };
    let width = int("timing_active_w").or_else(|| int("link_video_width"));
    let height = int("timing_active_h").or_else(|| int("link_video_height"));
    if let (true, Some(w), Some(h)) = (locked, width, height)
        && w > 0
        && h > 0
    {
        let (mut w, mut h) = (w, h);
        if let Some((vw, vh)) = int("avi_vic").and_then(vic_size)
            && w.abs_diff(vw) <= 2
            && h.abs_diff(vh) <= 2
        {
            (w, h) = (vw, vh);
        }
        port.width = Some(w);
        port.height = Some(h);
        port.hz = int("link_frame_rate_x100_hz")
            .filter(|v| *v > 0)
            .map(|v| (v + 50) / 100)
            .or_else(|| {
                int("timing_v_freq")
                    .filter(|v| *v > 0)
                    .map(|v| (v + 5) / 10)
            });
        port.pixel_mhz = int("pixel_clock_khz")
            .or_else(|| int("phy_tmds_clk_khz"))
            .filter(|v| *v > 0)
            .map(|khz| khz as f32 / 1000.);
        port.chroma = match field("avi_pixel_encoding") {
            Some("0") => Some("R444".into()),
            Some("1") => Some("Y422".into()),
            Some("2") => Some("Y444".into()),
            Some("3") => Some("Y420".into()),
            _ => None,
        };
        port.bits = int("link_color_depth").filter(|b| [8, 10, 12, 16].contains(b));
    }
    Some(port)
}

// ------------------------------------------------------------------------------------ storage

/// JEDEC `life_time` bands (type A, type B).
pub fn emmc_life(text: &str) -> (Option<u8>, Option<u8>) {
    let mut bands = text
        .split_whitespace()
        .map(|v| u8::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        .map(|v| v.filter(|b| (1..=0x0b).contains(b)));
    (bands.next().flatten(), bands.next().flatten())
}

/// `pre_eol_info`: 1 normal, 2 warning, 3 urgent.
pub fn pre_eol(text: &str) -> Option<u8> {
    u8::from_str_radix(text.trim().trim_start_matches("0x"), 16)
        .ok()
        .filter(|v| (1..=3).contains(v))
}

/// Writable storage from `/proc/self/mounts`: one entry per block device, at its shortest mount
/// point (LG mounts some partitions several times). Read-only images, memory filesystems and
/// loop devices are left out.
pub fn partitions(mounts: &str) -> Vec<(String, String)> {
    let mut best: BTreeMap<String, String> = BTreeMap::new();
    for line in mounts.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let [device, mount, kind, options, ..] = f[..] else {
            continue;
        };
        let writable = options.split(',').any(|o| o == "rw");
        let skip_kind = matches!(
            kind,
            "tmpfs"
                | "proc"
                | "sysfs"
                | "devtmpfs"
                | "devpts"
                | "squashfs"
                | "cgroup"
                | "cgroup2"
                | "debugfs"
                | "securityfs"
                | "pstore"
                | "configfs"
                | "overlay"
                | "ramfs"
                | "fusectl"
                | "tracefs"
                | "bpf"
                | "mqueue"
                | "hugetlbfs"
                | "autofs"
                | "rootfs"
        );
        if !writable || skip_kind || !device.starts_with("/dev/") || device.contains("loop") {
            continue;
        }
        let mount = mount.replace("\\040", " ");
        best.entry(device.to_owned())
            .and_modify(|m| {
                if mount.len() < m.len() {
                    *m = mount.clone();
                }
            })
            .or_insert(mount);
    }
    let mut list: Vec<(String, String)> = best.into_iter().collect();
    list.sort_by(|a, b| a.1.cmp(&b.1));
    list
}

// ------------------------------------------------------------------------------------ network

/// Addresses in `/proc/net/if_inet6` for `interface`, link-local ones left out.
pub fn ipv6(text: &str, interface: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            let (hex, scope, name) = (f.first()?, f.get(3)?, f.get(5)?);
            if *name != interface || *scope == "20" || hex.len() != 32 {
                return None;
            }
            let groups: Vec<u16> = (0..8)
                .map(|i| u16::from_str_radix(&hex[i * 4..i * 4 + 4], 16).ok())
                .collect::<Option<_>>()?;
            Some(std::net::Ipv6Addr::from(<[u16; 8]>::try_from(groups).ok()?).to_string())
        })
        .take(4)
        .collect()
}

/// `connectionmanager/getStatus`: the Wi-Fi network's name and the IPv4 address in use.
pub fn connection(reply: &Value, network: &mut Network) {
    let wifi = &reply["wifi"];
    let wired = &reply["wired"];
    if wifi["state"] == "connected" {
        network.ssid = string(&wifi["ssid"], 64);
    }
    network.ipv4 = [wired, wifi]
        .into_iter()
        .filter(|c| c["state"] == "connected")
        .find_map(|c| string(&c["ipAddress"], 40));
}

// ------------------------------------------------------------------------------------ processes

/// A process's name and resident memory from `/proc/<pid>/stat`'s `comm` and `statm` (pages).
pub fn process(pid: u32, comm: &str, statm: &str, page: u64) -> Option<Process> {
    let pages: u64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(Process {
        pid,
        name: clean(comm, 32)?,
        memory_mb: (pages * page) as f32 / 1024. / 1024.,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture(name: &str) -> String {
        let path = format!(
            "{}/tests/fixtures/hdmi20-c4/{name}.status",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).unwrap()
    }

    #[test]
    fn hdmi_frl_4k_120() {
        let p = hdmi_status(&fixture("port0")).unwrap();
        assert!(p.powered && p.locked);
        assert_eq!(
            (p.width, p.height, p.hz),
            (Some(3840), Some(2160), Some(120))
        );
        // 4400 x 2250 x 120: the Pixel Clk field (40000) is wrong on FRL.
        assert_eq!(p.pixel_mhz, Some(1188.));
        assert_eq!(p.link.as_deref(), Some("FRL 12G 4L"));
        assert_eq!(p.link_gbps, Some(48.));
        assert_eq!(p.chroma.as_deref(), Some("R444"));
        assert_eq!(p.bits, Some(10));
        // 1188 x 30 x 18/16 = 40.1 Gbps; 12 bits (48.1) fits within the 0.5 % margin.
        assert!((p.needed_gbps.unwrap() - 40.095).abs() < 0.01);
        assert_eq!(p.max_bits, Some(12));
        assert_eq!(p.vrr.as_deref(), Some("HDMI VRR"));
        assert!(p.allm && !p.qms && !p.dsc && !p.dolby_vision);
        assert_eq!(p.hdcp, None);
        assert_eq!(p.errors, Some(0x130d + 0x13a6 + 0x134c));
        assert_eq!(p.corrected, Some(0x7fff));
        assert_eq!(p.mode_changes, Some(1));
        assert_eq!(p.connected_ms, None);
    }

    #[test]
    fn hdmi_tmds_2160p_takes_the_video_codes_size() {
        let p = hdmi_status(&fixture("port3-2160p")).unwrap();
        // Measured 3840x2161: VIC 97 says 3840x2160.
        assert_eq!(
            (p.width, p.height, p.hz),
            (Some(3840), Some(2160), Some(60))
        );
        assert_eq!(p.pixel_mhz, Some(594.));
        assert_eq!(p.link.as_deref(), Some("TMDS 6G"));
        assert_eq!(p.link_gbps, Some(18.));
        assert_eq!(p.chroma.as_deref(), Some("Y422"));
        assert_eq!(p.bits, Some(8));
        // 594 x 24 x 10/8 = 17.82 Gbps of 18.
        assert!((p.needed_gbps.unwrap() - 17.82).abs() < 0.01);
        assert_eq!(p.max_bits, Some(12));
        assert_eq!(p.hdcp.as_deref(), Some("2.3"));
        assert_eq!(p.errors, Some(0));
        assert_eq!(p.corrected, None);
        assert_eq!(p.connected_ms, Some(60_484_748));
        assert_eq!(p.stable_ms, Some(61_406_168));
    }

    #[test]
    fn hdmi_deep_colour_1080p_uses_the_pixel_clock_field() {
        for (name, bits) in [
            ("port0-1080p-8bit", 8),
            ("port0-1080p-10bit", 10),
            ("port0-1080p-12bit", 12),
        ] {
            let p = hdmi_status(&fixture(name)).unwrap();
            assert_eq!((p.width, p.height), (Some(1920), Some(1080)), "{name}");
            // The totals count characters with deep colour (3300 at 12 bits): not the clock.
            let px = p.pixel_mhz.unwrap();
            assert!((px - 148.5).abs() < 0.01, "{name}: {px}");
            assert_eq!(p.bits, Some(bits), "{name}");
            assert_eq!(p.link.as_deref(), Some("TMDS 3G"), "{name}");
        }
    }

    #[test]
    fn hdmi_asleep_and_empty() {
        // Powered, with an old timing left behind, but no lock: no signal.
        let p = hdmi_status(&fixture("port3-asleep")).unwrap();
        assert!(p.powered && !p.locked);
        assert_eq!((p.width, p.pixel_mhz, p.needed_gbps), (None, None, None));
        assert_eq!(hdmi_status(&fixture("port1")), None);
        assert_eq!(hdmi_status(&fixture("port2")), None);
    }

    #[test]
    fn hdmi_realtek_boards_give_what_they_have() {
        let text = "===== HDMI STATUS =====\nhwport:4\nphy_lock_status:1\nlink_hdmi_5v:1\nallm_mode:1\ntiming_active_w:1920\ntiming_active_h:1081\navi_vic:16\nlink_frame_rate_x100_hz:5994\npixel_clock_khz:148352\navi_pixel_encoding:3\nlink_color_depth:10\n";
        let p = hdmi_status(text).unwrap();
        assert_eq!(
            (p.width, p.height, p.hz),
            (Some(1920), Some(1080), Some(60))
        );
        assert_eq!(p.chroma.as_deref(), Some("Y420"));
        assert_eq!(p.bits, Some(10));
        assert!(p.allm);
        assert_eq!(p.link, None);
        assert_eq!(hdmi_status("phy_lock_status:0\nlink_hdmi_5v:0\n"), None);
    }

    #[test]
    fn receivers_follow_configd_or_the_default() {
        assert_eq!(receivers(None), [Some(3), Some(2), Some(1), Some(0)]);
        let reply = json!({"configs": {"inputMap.videoInputMapIndexInfo0": [
            {"assignment": {"hdmi1": "0", "hdmi2": "1", "hdmi3": "2", "hdmi4": "none"}}
        ]}});
        assert_eq!(receivers(Some(&reply)), [Some(0), Some(1), Some(2), None]);
        assert_eq!(
            receivers(Some(&json!({"returnValue": false}))),
            [Some(3), Some(2), Some(1), Some(0)]
        );
    }

    #[test]
    fn inputs_and_their_names() {
        assert_eq!(hdmi_number("com.webos.app.hdmi2"), Some(2));
        assert_eq!(hdmi_number("HDMI_3"), Some(3));
        assert_eq!(hdmi_number("HDMI5"), None);
        assert_eq!(hdmi_number("com.netflix.app"), None);
        let reply = json!({"devices": [
            {"id": "HDMI_1", "label": "HDMI 1", "deviceName": "PS5"},
            {"id": "HDMI_2", "label": "HDMI 2", "deviceName": "HDMI2"},
            {"id": "AV_1", "label": "AV"}
        ]});
        let names = input_names(&reply);
        assert_eq!(names[&1], "PS5");
        assert_eq!(names[&2], "HDMI 2");
        assert_eq!(names.len(), 2);
    }

    #[test]
    fn remote_pairing_file_and_battery() {
        let file =
            "Name = MR24GN\nBDAddr = 00:00:5e:00:53:01\nfwVer = 1.2.3\nBattery = 52(M) 35(L)\n";
        let mut r = remote_file(file).unwrap();
        assert_eq!(r.model.as_deref(), Some("MR24GN"));
        assert_eq!(r.address.as_deref(), Some("00:00:5e:00:53:01"));
        assert_eq!(r.firmware.as_deref(), Some("1.2.3"));
        // The thresholds pair is not a charge.
        assert_eq!(r.battery_percent, None);
        assert_eq!(
            remote_file("Battery = 80\n").unwrap().battery_percent,
            Some(80)
        );
        assert_eq!(remote_file("other = 1\n"), None);

        remote_device(
            &json!({"returnValue": true, "batteryLevel": 64, "lowStrength": false}),
            &mut r,
        );
        assert_eq!(
            (r.battery_percent, r.battery_step.clone()),
            (Some(64), None)
        );
        assert_eq!(r.weak_signal, Some(false));
        remote_device(&json!({"returnValue": true, "batteryLevel": "MID"}), &mut r);
        assert_eq!(
            (r.battery_percent, r.battery_step.as_deref()),
            (Some(50), Some("mid"))
        );
        // Not available, or asleep: the last value stays.
        remote_device(&json!({"returnValue": true, "batteryLevel": "-"}), &mut r);
        remote_device(
            &json!({"returnValue": true, "batteryLevel": 0, "bdAddress": "00:00:00:00:00:00"}),
            &mut r,
        );
        assert_eq!(r.battery_percent, Some(50));
    }

    #[test]
    fn system_files() {
        assert_eq!(
            webos_version("Rockhopper release 10.3.1-1234 (kisscurl)").as_deref(),
            Some("10.3.1")
        );
        assert_eq!(webos_version("webOS TV 9.2.0\n").as_deref(), Some("9.2.0"));
        assert_eq!(webos_version("Linux"), None);
        let (mut system, mut network) = (SystemInfo::default(), Network::default());
        device_info(
            &json!({"board_type": "K24", "hardware_revision": "n/a", "storage_size": "32GB",
                    "ram_size": "3GB", "serial_number": "000000", "wifi_addr": "00:00:5E:00:53:02",
                    "wired_addr": "00:00:00:00:00:00", "nduid": "never-read"}),
            &mut system,
            &mut network,
        );
        assert_eq!(system.board.as_deref(), Some("K24"));
        assert_eq!(system.hardware_revision, None);
        assert_eq!(system.serial, None);
        assert_eq!(network.wifi_mac.as_deref(), Some("00:00:5e:00:53:02"));
        assert_eq!(network.wired_mac, None);
        assert!(
            !serde_json::to_string(&system)
                .unwrap()
                .contains("never-read")
        );
        environment(
            &json!({"boardTypeStr": "a9 Gen7", "ddrSize": "3G", "panelOutputFrameRate": 144}),
            &mut system,
        );
        assert_eq!(system.soc.as_deref(), Some("a9 Gen7"));
        assert_eq!(system.ram.as_deref(), Some("3G"));
        assert_eq!(system.panel_hz, Some(144));
        assert_eq!(oled_cell(&json!({"cellInfo": "000000"})), None);
        assert_eq!(
            oled_cell(&json!({"cellInfo": "LD48A"})).as_deref(),
            Some("LD48A")
        );
        assert_eq!(gpu_mhz("cpu pll : 1\ngpu pll out : 750000000\n"), Some(750));
    }

    #[test]
    fn screen_from_video_output() {
        let mut screen = Screen::default();
        video_status(
            &json!({"video": [
                {"connected": false},
                {"connected": true, "videoInfo": {"hdrType": "HDR10", "isGameMode": 1,
                  "freesyncEnabled": false, "HDMIHDRInfo": {"maxDisplayMasteringLuminance": 1000,
                  "maximumContentLightLevel": 0}}}
            ]}),
            &mut screen,
        );
        assert_eq!(screen.hdr.as_deref(), Some("HDR10"));
        assert_eq!(screen.game_mode, Some(true));
        assert_eq!(screen.freesync, Some(false));
        assert_eq!(screen.max_luminance, Some(1000.));
        assert_eq!(screen.max_cll, None);
    }

    #[test]
    fn storage_files() {
        assert_eq!(emmc_life("0x01 0x02\n"), (Some(1), Some(2)));
        assert_eq!(emmc_life("0x00 0x0b"), (None, Some(11)));
        assert_eq!(pre_eol("0x01"), Some(1));
        assert_eq!(pre_eol("0x00"), None);
        let mounts = "/dev/root / ext4 ro 0 0\ntmpfs /tmp tmpfs rw 0 0\n/dev/mmcblk0p30 /mnt/lg/appstore ext4 rw,noatime 0 0\n/dev/mmcblk0p30 /mnt/lg/appstore/x ext4 rw 0 0\n/dev/mmcblk0p31 /mnt/lg/cmn_data ext4 rw 0 0\n/dev/loop1 /mnt/x squashfs ro 0 0\n/dev/sda1 /tmp/usb/sda/sda1 vfat rw 0 0\n";
        assert_eq!(
            partitions(mounts),
            [
                ("/dev/mmcblk0p30".to_owned(), "/mnt/lg/appstore".to_owned()),
                ("/dev/mmcblk0p31".to_owned(), "/mnt/lg/cmn_data".to_owned()),
                ("/dev/sda1".to_owned(), "/tmp/usb/sda/sda1".to_owned()),
            ]
        );
    }

    #[test]
    fn network_files() {
        let inet6 = "fe800000000000000211223344556677 02 40 20 80 wlan0\nfd000000000000000211223344556677 02 40 00 00 wlan0\n20010db8000000000000000000000001 03 40 00 00 eth0\n";
        assert_eq!(ipv6(inet6, "wlan0"), ["fd00::211:2233:4455:6677"]);
        assert_eq!(ipv6(inet6, "eth0"), ["2001:db8::1"]);
        let mut network = Network::default();
        connection(
            &json!({"wired": {"state": "disconnected"},
                    "wifi": {"state": "connected", "ssid": "Home", "ipAddress": "192.0.2.10"}}),
            &mut network,
        );
        assert_eq!(network.ssid.as_deref(), Some("Home"));
        assert_eq!(network.ipv4.as_deref(), Some("192.0.2.10"));
    }

    #[test]
    fn processes_and_names() {
        let p = process(42, "surface-manager\n", "50000 2560 100 0 0 0 0", 4096).unwrap();
        assert_eq!(
            (p.pid, p.name.as_str(), p.memory_mb),
            (42, "surface-manager", 10.)
        );
        assert_eq!(clean("  \u{7}x ", 8).as_deref(), Some("x"));
        assert_eq!(clean("unknown", 8), None);
    }

    #[test]
    fn metrics_roundtrip_with_missing_parts() {
        let m: Metrics = serde_json::from_value(json!({"readAt": 5})).unwrap();
        assert_eq!(m.read_at, 5);
        assert!(m.hdmi.is_empty());
        let w = WatchTime {
            on: true,
            hours: BTreeMap::from([(491_000, BTreeMap::from([("com.netflix.app".into(), 60)]))]),
            titles: BTreeMap::from([("com.netflix.app".into(), "Netflix".into())]),
        };
        let back: WatchTime = serde_json::from_value(serde_json::to_value(&w).unwrap()).unwrap();
        assert_eq!(back, w);
    }
}
