//! The agent's `metrics` read for the server's Metrics screen (types and parsers in
//! `splendid_protocol::metrics`). Files are read each time; luna answers are kept for as long as
//! they stay true, so a page that refreshes every few seconds costs two luna calls a read (what
//! is on screen) and the rest only now and then.
use crate::system::{self, System};
use serde_json::{Value, json};
use splendid_protocol::{
    metrics::{self as parse, HdmiPort, Metrics, Network, Partition, Remote, Storage},
    telemetry,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, OnceLock},
};

/// Kept for the agent's whole life.
const ONCE: u64 = u64::MAX;
const MINUTE: u64 = 60_000;
/// A refused or failed call is asked again after this long at the most.
const RETRY: u64 = MINUTE;
/// Partitions smaller than this are not storage anyone manages.
const SMALLEST_MB: u64 = 16;
const PROCESSES: usize = 12;
const PAGE: u64 = 4096;

const REMOTE_FILES: [&str; 2] = [
    "/mnt/lg/cmn_data/mrcu/mrcu1.info",
    "/mnt/lg/cmn_data/btsvc/mrcu1.info",
];

#[derive(Default)]
pub struct Reader {
    /// Luna answers by name: when asked (uptime ms) and the answer, `None` when refused.
    cache: HashMap<&'static str, (u64, Option<Value>)>,
}

/// The agent's reader: commands run on their own threads, and one read at a time is enough.
pub fn shared() -> &'static Mutex<Reader> {
    static READER: OnceLock<Mutex<Reader>> = OnceLock::new();
    READER.get_or_init(Mutex::default)
}

impl Reader {
    fn luna(
        &mut self,
        system: &impl System,
        name: &'static str,
        (service, method): (&str, &str),
        payload: Value,
        keep: u64,
    ) -> Option<Value> {
        let now = system.uptime_ms();
        if let Some((at, answer)) = self.cache.get(name) {
            let keep = if answer.is_some() {
                keep
            } else {
                keep.min(RETRY)
            };
            if now.saturating_sub(*at) < keep {
                return answer.clone();
            }
        }
        let answer = system::luna(system, service, method, &payload)
            .ok()
            .filter(|r| r["returnValue"] == true);
        self.cache.insert(name, (now, answer.clone()));
        answer
    }

    pub fn read(&mut self, system: &impl System) -> Metrics {
        let mut m = Metrics {
            read_at: system.now_s(),
            uptime_ms: Some(system.uptime_ms()),
            watch_time: crate::watch::enabled(system),
            ..Default::default()
        };
        self.system_info(system, &mut m);
        self.screen(system, &mut m);
        m.remote = self.remote(system);
        let names = self
            .luna(
                system,
                "inputs",
                ("com.webos.service.eim", "getAllInputStatus"),
                json!({}),
                MINUTE,
            )
            .map(|r| parse::input_names(&r))
            .unwrap_or_default();
        if let Some(n) = m.screen.hdmi {
            m.screen.input_label = names.get(&n).cloned();
        }
        m.hdmi = self.hdmi(system, &names);
        m.storage = storage(system);
        self.network(system, &mut m.network);
        m.gpu_mhz = system::text(system, "/proc/lg/sys/status").and_then(|s| parse::gpu_mhz(&s));
        m.processes = processes(system);
        m
    }

    fn system_info(&mut self, system: &impl System, m: &mut Metrics) {
        let s = &mut m.system;
        if let Some(reply) = self.luna(
            system,
            "properties",
            ("com.webos.service.tv.systemproperty", "getSystemProperties"),
            json!({"keys": ["modelName", "firmwareVersion", "boardType", "sdkVersion"]}),
            ONCE,
        ) {
            parse::properties(&reply, s);
        }
        if let Ok(info) = system::json(system, "/var/run/nyx/device_info.json") {
            parse::device_info(&info, s, &mut m.network);
        }
        if let Ok(env) = system::json(system, "/var/luna/preferences/environmentCondition") {
            parse::environment(&env, s);
        }
        s.webos = ["/etc/starfish-release", "/etc/issue", "/etc/issue.net"]
            .iter()
            .find_map(|p| system::text(system, p).and_then(|t| parse::webos_version(&t)))
            .or_else(|| s.sdk.clone());
        s.kernel =
            system::text(system, "/proc/sys/kernel/osrelease").and_then(|t| parse::clean(&t, 64));
        s.hostname =
            system::text(system, "/proc/sys/kernel/hostname").and_then(|t| parse::clean(&t, 64));
        s.homebrew = system::json(
            system,
            "/media/developer/apps/usr/palm/applications/org.webosbrew.hbchannel/appinfo.json",
        )
        .ok()
        .and_then(|a| a["version"].as_str().and_then(|v| parse::clean(v, 24)));
        s.oled_cell = self
            .luna(
                system,
                "oled-cell",
                ("com.webos.service.panelcontroller", "getOledCellInfo"),
                json!({}),
                ONCE,
            )
            .and_then(|r| parse::oled_cell(&r));
        s.power_on_reason = self
            .luna(
                system,
                "power-on",
                ("com.webos.service.tvpower", "power/getPowerOnReason"),
                json!({}),
                10 * MINUTE,
            )
            .and_then(|r| r["reason"].as_str().and_then(|v| parse::clean(v, 40)));
    }

    fn screen(&mut self, system: &impl System, m: &mut Metrics) {
        let app = self
            .luna(
                system,
                "front",
                ("com.webos.applicationManager", "getForegroundAppInfo"),
                json!({}),
                0,
            )
            .and_then(|r| r["appId"].as_str().map(str::to_owned))
            .filter(|id| crate::valid_app_id(id));
        m.screen.hdmi = app.as_deref().and_then(parse::hdmi_number);
        m.screen.app_id = app;
        if let Some(reply) = self.luna(
            system,
            "video",
            ("com.webos.service.videooutput", "getStatus"),
            json!({}),
            0,
        ) {
            parse::video_status(&reply, &mut m.screen);
        }
    }

    fn remote(&mut self, system: &impl System) -> Option<Remote> {
        let file = REMOTE_FILES
            .iter()
            .find_map(|p| system::text(system, p))
            .and_then(|t| parse::remote_file(&t));
        let device = self.luna(
            system,
            "remote",
            ("com.webos.service.mrcu", "getDeviceInfo"),
            json!({"subscribe": false, "deviceName": "MagicRemote_1"}),
            MINUTE,
        );
        let mut remote = file.unwrap_or_default();
        if let Some(device) = &device {
            parse::remote_device(device, &mut remote);
        }
        (remote != Remote::default()).then_some(remote)
    }

    fn hdmi(
        &mut self,
        system: &impl System,
        names: &std::collections::BTreeMap<u8, String>,
    ) -> Vec<HdmiPort> {
        let map = self.luna(
            system,
            "input-map",
            ("com.webos.service.config", "getConfigs"),
            json!({"configNames": ["inputMap.videoInputMapIndexInfo0"]}),
            ONCE,
        );
        let receivers = parse::receivers(map.as_ref());
        (1..=4u8)
            .filter_map(|input| {
                let receiver = receivers[input as usize - 1]?;
                let text = system::text(system, format!("/proc/lg/hdmi20/port{receiver}/status"))
                    .or_else(|| {
                    system::text(
                        system,
                        format!("/proc/lgtv-driver/hdmi_status/hdmi.p{receiver}"),
                    )
                })?;
                let mut port = parse::hdmi_status(&text)?;
                port.input = input;
                port.receiver = receiver;
                port.label = names.get(&input).cloned();
                Some(port)
            })
            .collect()
    }

    /// The interface in use and its addresses (device_info's MACs come with the system details).
    fn network(&mut self, system: &impl System, network: &mut Network) {
        let interface = system::text(system, "/proc/net/dev").and_then(|dev| {
            telemetry::active_interface(telemetry::net_interfaces(&dev), |name| {
                system::text(system, format!("/sys/class/net/{name}/operstate"))
            })
        });
        if let Some((name, ..)) = interface {
            network.mac = system::text(system, format!("/sys/class/net/{name}/address"))
                .and_then(|m| parse::clean(&m, 32))
                .map(|m| m.to_ascii_lowercase());
            network.ipv6 = system::text(system, "/proc/net/if_inet6")
                .map(|t| parse::ipv6(&t, &name))
                .unwrap_or_default();
            network.interface = Some(name);
        }
        if let Some(reply) = self.luna(
            system,
            "connection",
            ("com.palm.connectionmanager", "getStatus"),
            json!({}),
            MINUTE,
        ) {
            parse::connection(&reply, network);
        }
    }
}

fn storage(system: &impl System) -> Storage {
    // /proc/mounts is a link to self/mounts, and system::read follows no links.
    let mounts = system::read(system, "/proc/self/mounts", 1024 * 1024)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let partitions = parse::partitions(&mounts)
        .into_iter()
        .filter_map(|(device, mount)| {
            let (total, free) = system::space(system, &mount)?;
            let total_mb = total / 1024 / 1024;
            (total_mb >= SMALLEST_MB).then_some(Partition {
                mount,
                device,
                total_mb,
                free_mb: free / 1024 / 1024,
            })
        })
        .take(16)
        .collect();
    let (life_a, life_b) = system::text(system, "/sys/block/mmcblk0/device/life_time")
        .map_or((None, None), |t| parse::emmc_life(&t));
    Storage {
        partitions,
        life_a,
        life_b,
        pre_eol: system::text(system, "/sys/block/mmcblk0/device/pre_eol_info")
            .and_then(|t| parse::pre_eol(&t)),
    }
}

/// The processes using most memory, from `/proc/<pid>/comm` and `statm`.
fn processes(system: &impl System) -> Vec<parse::Process> {
    let Ok(entries) = std::fs::read_dir(system.path(Path::new("/proc"))) else {
        return vec![];
    };
    let mut list: Vec<parse::Process> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
        .filter_map(|pid| {
            let comm = system::text(system, format!("/proc/{pid}/comm"))?;
            let statm = system::text(system, format!("/proc/{pid}/statm"))?;
            parse::process(pid, &comm, &statm, PAGE)
        })
        .collect();
    list.sort_by(|a, b| b.memory_mb.total_cmp(&a.memory_mb));
    list.truncate(PROCESSES);
    list
}
