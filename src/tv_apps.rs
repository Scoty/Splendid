//! Apps and the remote, as GlassHouse (MIT, Rory Gallagher) handles them: the apps webOS keeps
//! in memory (listed with their memory, closed one by one or all together), removing an app,
//! the Magic Remote's battery and the TV's own screen-saver time.
//!
//! Everything goes through `tv_controls::Luna`, so a rooted TV asks as root and the tests use a
//! scripted TV.
use crate::tv_controls::Luna;
use serde_json::{Value, json};

/// An app webOS keeps in memory.
#[derive(Clone, Debug, PartialEq)]
pub struct RunningApp {
    pub id: String,
    pub title: String,
    /// Resident memory in MB; `None` without root (another app's /proc is closed to us).
    pub mb: Option<u32>,
    /// In front right now (behind Splendid when Splendid shows the list).
    pub foreground: bool,
    /// Web apps are ended through WebAppMgr: closeByAppId only sends them to the background.
    pub web: bool,
    /// Kept ready by Splendid (Settings › System › TV controls › Keep apps ready).
    pub ready: bool,
}

/// Never listed or closed: Splendid itself, LG's Home, inputs, Live TV and the system's own
/// overlays (GlassHouse's `RUNNING_INTERNAL`).
pub fn internal(id: &str) -> bool {
    const IDS: [&str; 7] = [
        "container",
        "inputcommon",
        "firstuse",
        "eula",
        "webapphost",
        "airplay",
        "org.webosbrew.hbchannel",
    ];
    const WEBOS: [&str; 20] = [
        "home",
        "fullhome",
        "livetv",
        "livemenu",
        "miracast",
        "miracast-overlay",
        "voice",
        "container",
        "inputcommon",
        "screensaver",
        "firstuse",
        "eula",
        "webapphost",
        "notificationcenter",
        "starfish_flutter_systemui",
        "factorywin",
        "quicksettings",
        "quickinputpicker",
        "volume",
        "systemmusic",
    ];
    if IDS.contains(&id) || id.starts_with("uk.scoty.splendid") {
        return true;
    }
    let Some(rest) = id.strip_prefix("com.webos.app.") else {
        return false;
    };
    WEBOS.contains(&rest)
        || rest.starts_with("externalinput")
        || ["hdmi", "usbc"].iter().any(|p| {
            rest.strip_prefix(p)
                .is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
        })
}

fn ok(reply: &Value) -> Result<(), String> {
    if reply["returnValue"] == true {
        Ok(())
    } else {
        Err(reply["errorText"]
            .as_str()
            .unwrap_or("The TV refused")
            .chars()
            .take(160)
            .collect())
    }
}

fn pid_of(entry: &Value) -> Option<u32> {
    ["webprocessid", "processid"].iter().find_map(|key| {
        let raw = match &entry[*key] {
            Value::String(s) => s.trim().to_owned(),
            Value::Number(n) => n.to_string(),
            _ => return None,
        };
        raw.parse::<u32>().ok().filter(|p| *p > 1)
    })
}

/// Resident memory of each pid, read as root in one shell call.
fn memory(luna: &impl Luna, pids: &[u32]) -> Vec<(u32, u32)> {
    if pids.is_empty() {
        return vec![];
    }
    let list: Vec<String> = pids.iter().map(u32::to_string).collect();
    let command = format!(
        "[ \"$(id -u)\" = 0 ] || exit 1; for p in {}; do echo \"$p $(grep -m1 VmRSS /proc/$p/status 2>/dev/null)\"; done",
        list.join(" ")
    );
    luna.root_shell(&command)
        .map(|out| parse_memory(&out))
        .unwrap_or_default()
}

/// Lines `<pid> VmRSS:  123456 kB` → (pid, MB rounded, at least 1).
pub fn parse_memory(out: &str) -> Vec<(u32, u32)> {
    out.lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let pid = parts.next()?.parse().ok()?;
            (parts.next()? == "VmRSS:").then_some(())?;
            let kb: u32 = parts.next()?.parse().ok()?;
            (kb > 0).then_some((pid, kb.div_ceil(1024).max(1)))
        })
        .collect()
}

/// The apps in memory that can be closed: the one in front first, then by memory, then by name.
pub fn running(
    luna: &impl Luna,
    titles: &dyn Fn(&str) -> Option<String>,
) -> Result<Vec<RunningApp>, String> {
    let reply = luna.call("luna://com.webos.applicationManager/running", json!({}))?;
    let list = reply["running"]
        .as_array()
        .ok_or("The TV did not list its running apps")?;
    let foreground = luna
        .call(
            "luna://com.webos.applicationManager/getForegroundAppInfo",
            json!({}),
        )
        .ok()
        .and_then(|r| r["appId"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let mut apps: Vec<(RunningApp, Option<u32>)> = vec![];
    for entry in list.iter().take(64) {
        let Some(id) = entry["id"]
            .as_str()
            .filter(|id| crate::model::valid_app_id(id) && !internal(id))
        else {
            continue;
        };
        // Overlays (volume, input bars, notifications) are not apps one closes.
        if entry["defaultWindowType"]
            .as_str()
            .is_some_and(|t| t != "card")
            || apps.iter().any(|(a, _)| a.id == id)
        {
            continue;
        }
        let title = titles(id)
            .or_else(|| entry["title"].as_str().map(str::to_owned))
            .unwrap_or_else(|| id.to_owned());
        apps.push((
            RunningApp {
                id: id.to_owned(),
                title,
                mb: None,
                foreground: id == foreground,
                web: entry["appType"] == "web",
                ready: false,
            },
            pid_of(entry),
        ));
    }
    let pids: Vec<u32> = apps.iter().filter_map(|(_, p)| *p).collect();
    let mb = memory(luna, &pids);
    let mut apps: Vec<RunningApp> = apps
        .into_iter()
        .map(|(mut app, pid)| {
            app.mb = pid.and_then(|p| mb.iter().find(|(q, _)| *q == p).map(|(_, m)| *m));
            app
        })
        .collect();
    apps.sort_by(|a, b| {
        b.foreground
            .cmp(&a.foreground)
            .then(b.mb.unwrap_or(0).cmp(&a.mb.unwrap_or(0)))
            .then(a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    Ok(apps)
}

/// Closes the given apps (only ones running now and not internal), then waits up to 2 s for
/// webOS to let them go. Their cards in LG's recent list go with them.
pub fn close(luna: &impl Luna, ids: &[String], wait: &dyn Fn()) -> Result<(), String> {
    let reply = luna.call("luna://com.webos.applicationManager/running", json!({}))?;
    let list = reply["running"].as_array().cloned().unwrap_or_default();
    let targets: Vec<(&str, bool)> = list
        .iter()
        .filter_map(|e| {
            let id = e["id"].as_str()?;
            (ids.iter().any(|i| i == id) && !internal(id)).then_some((id, e["appType"] == "web"))
        })
        .collect();
    let mut refused = None;
    for (id, web) in &targets {
        let result = if *web {
            luna.call(
                "luna://com.palm.webappmanager/killApp",
                json!({"appId": id}),
            )
        } else {
            luna.call(
                "luna://com.webos.applicationManager/closeByAppId",
                json!({"id": id}),
            )
        };
        if let Err(e) = result.and_then(|r| ok(&r)) {
            refused.get_or_insert(e);
        }
    }
    for _ in 0..10 {
        let still = luna
            .call("luna://com.webos.applicationManager/running", json!({}))
            .ok()
            .and_then(|r| r["running"].as_array().cloned())
            .is_some_and(|l| {
                l.iter()
                    .any(|e| targets.iter().any(|(id, _)| e["id"] == *id))
            });
        if !still {
            break;
        }
        wait();
    }
    // Netflix and others leave a card in LG's recent list; take ours off it too.
    for (id, _) in &targets {
        let _ = luna.call(
            "luna://com.webos.service.recent/removeRecent",
            json!({"appId": id}),
        );
    }
    match refused {
        Some(e) if targets.len() == 1 => Err(e),
        _ => Ok(()),
    }
}

/// Apps that are never removed from Splendid: itself, its players, the Homebrew Channel (root
/// and the safety net depend on it) and LG's system apps.
pub fn removable(id: &str) -> bool {
    crate::model::valid_app_id(id)
        && !internal(id)
        && !["com.webos.", "com.palm.", "com.lge.", "org.webosbrew."]
            .iter()
            .any(|p| id.starts_with(p))
}

/// Removes an app: the store's remove first, the developer remove for side-loaded apps.
pub fn uninstall(luna: &impl Luna, id: &str) -> Result<(), String> {
    if !removable(id) {
        return Err("This app can't be removed".into());
    }
    let store = luna
        .call(
            "luna://com.webos.appInstallService/remove",
            json!({"id": id}),
        )
        .and_then(|r| ok(&r));
    if store.is_ok() {
        return Ok(());
    }
    luna.call(
        "luna://com.webos.appInstallService/dev/remove",
        json!({"id": id}),
    )
    .and_then(|r| ok(&r))
    .map_err(|e| store.err().unwrap_or(e))
}

/// The Magic Remote's battery as LG's remote service reports it. Some remotes give only a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Battery {
    Percent(u8),
    High,
    Mid,
    Low,
}

impl Battery {
    pub fn low(self) -> bool {
        match self {
            Battery::Percent(p) => p <= 20,
            Battery::Low => true,
            Battery::High | Battery::Mid => false,
        }
    }
    pub fn label(self) -> String {
        match self {
            Battery::Percent(p) => format!("{p}%"),
            Battery::High => "Full".into(),
            Battery::Mid => "Half".into(),
            Battery::Low => "Low".into(),
        }
    }
}

/// `getDeviceInfo`'s `batteryLevel`. Read from LG's own service only: GlassHouse found that a
/// Bluetooth read of its own can upset the remote on some TVs.
pub fn parse_battery(info: &Value) -> Option<Battery> {
    if info["returnValue"] != true {
        return None;
    }
    let level = &info["batteryLevel"];
    // A sleeping remote answers 0 with an empty address (webOS 4).
    if level == 0 && info["bdAddress"] == "00:00:00:00:00:00" {
        return None;
    }
    if let Some(n) = level.as_u64() {
        return (n <= 100).then_some(Battery::Percent(n as u8));
    }
    match level.as_str()?.to_ascii_uppercase().as_str() {
        "HIGH" => Some(Battery::High),
        "MID" => Some(Battery::Mid),
        "LOW" => Some(Battery::Low),
        s => s
            .trim_end_matches('%')
            .parse::<u8>()
            .ok()
            .filter(|n| *n <= 100)
            .map(Battery::Percent),
    }
}

pub fn battery(luna: &impl Luna) -> Option<Battery> {
    luna.call(
        "luna://com.webos.service.mrcu/getDeviceInfo",
        json!({"subscribe": false, "deviceName": "MagicRemote_1"}),
    )
    .ok()
    .as_ref()
    .and_then(parse_battery)
}

/// LG's screen-saver time in minutes (`option.screenSaverTimer`, "2", "5min"...); `None` when
/// the TV's saver is off or the TV did not say.
pub fn screen_saver_minutes(luna: &impl Luna) -> Option<u32> {
    let settings =
        splendid_protocol::settings::tv::settings_get(luna, "option", &["screenSaverTimer"])?;
    let raw = match &settings["screenSaverTimer"] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let digits: String = raw.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|m| *m > 0)
}

/// The TV's power state: `Active`, `Screen Saver`, `Screen Off`, `Active Standby`...
pub fn power_state(luna: &impl Luna) -> Option<String> {
    luna.call(
        "luna://com.webos.service.tvpower/power/getPowerState",
        json!({}),
    )
    .ok()?["state"]
        .as_str()
        .map(str::to_owned)
}

/// What may be in front for the idle power-off: Splendid (or LG's Home slot it holds), a
/// screen saver, or nothing.
pub fn idle_front(id: &str) -> bool {
    id.is_empty()
        || id.starts_with("uk.scoty.splendid")
        || matches!(
            id,
            "com.webos.app.home" | "com.webos.app.screensaver" | "com.webos.app.tvsimpleviewer"
        )
        || id.contains("screensaver")
}

/// Turns the TV off after the idle time, unless something else came to the front meanwhile.
pub fn idle_off(luna: &impl Luna) -> Result<bool, String> {
    let front = luna
        .call(
            "luna://com.webos.applicationManager/getForegroundAppInfo",
            json!({}),
        )
        .ok()
        .and_then(|r| r["appId"].as_str().map(str::to_owned))
        .unwrap_or_default();
    if !idle_front(&front) {
        return Ok(false);
    }
    crate::tv_controls::apply(luna, &crate::tv_controls::Change::power_off()).map(|_| true)
}

/// Desktop preview: a few apps in memory.
pub fn demo_running() -> Vec<RunningApp> {
    [
        ("netflix", "Netflix", 233, true, false),
        ("youtube.leanback.v4", "YouTube", 187, false, true),
        ("org.litefin.app", "Litefin", 96, false, true),
        ("amazon", "Prime Video", 64, false, false),
    ]
    .into_iter()
    .map(|(id, title, mb, foreground, web)| RunningApp {
        id: id.into(),
        title: title.into(),
        mb: Some(mb),
        foreground,
        web,
        ready: id == "youtube.leanback.v4",
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Tv {
        running: RefCell<Vec<Value>>,
        calls: RefCell<Vec<(String, Value)>>,
        root: bool,
    }

    impl Luna for Tv {
        fn call(&self, uri: &str, payload: Value) -> Result<Value, String> {
            self.calls.borrow_mut().push((uri.into(), payload.clone()));
            Ok(match uri.rsplit('/').next().unwrap() {
                "running" => json!({"returnValue": true, "running": *self.running.borrow()}),
                "getForegroundAppInfo" => json!({"returnValue": true, "appId": "netflix"}),
                "closeByAppId" | "killApp" => {
                    let id = payload["id"]
                        .as_str()
                        .or(payload["appId"].as_str())
                        .unwrap()
                        .to_owned();
                    self.running.borrow_mut().retain(|e| e["id"] != id.as_str());
                    json!({"returnValue": true})
                }
                "remove" if uri.contains("/dev/") => json!({"returnValue": true}),
                "remove" => json!({"returnValue": false, "errorText": "not a store app"}),
                _ => json!({"returnValue": true}),
            })
        }
        fn root_shell(&self, command: &str) -> Result<String, String> {
            if !self.root {
                return Err("no root".into());
            }
            assert!(command.contains("for p in 4200 4100;"), "{command}");
            Ok("4100 VmRSS:\t  238592 kB\n4200 VmRSS:  51200 kB\n".into())
        }
    }

    fn tv(root: bool) -> Tv {
        Tv {
            running: RefCell::new(vec![
                json!({"id": "youtube.leanback.v4", "appType": "web", "webprocessid": "4200", "defaultWindowType": "card"}),
                json!({"id": "netflix", "appType": "native", "processid": "4100"}),
                json!({"id": "uk.scoty.splendid", "processid": "900"}),
                json!({"id": "com.webos.app.hdmi1", "processid": "901"}),
                json!({"id": "com.webos.app.volume", "defaultWindowType": "overlay"}),
                json!({"id": "some.overlay", "defaultWindowType": "overlay"}),
            ]),
            calls: RefCell::new(vec![]),
            root,
        }
    }

    #[test]
    fn running_lists_closable_apps_with_memory_front_first() {
        let tv = tv(true);
        let apps = running(&tv, &|id| (id == "netflix").then(|| "Netflix".into())).unwrap();
        assert_eq!(
            apps.iter()
                .map(|a| (a.id.as_str(), a.mb))
                .collect::<Vec<_>>(),
            [("netflix", Some(233)), ("youtube.leanback.v4", Some(50))]
        );
        assert!(apps[0].foreground && !apps[0].web && apps[1].web);
        assert_eq!(apps[0].title, "Netflix");
        assert_eq!(apps[1].title, "youtube.leanback.v4");
    }

    #[test]
    fn without_root_memory_is_unknown() {
        let apps = running(&tv(false), &|_| None).unwrap();
        assert!(apps.iter().all(|a| a.mb.is_none()));
        assert_eq!(apps.len(), 2);
    }

    #[test]
    fn close_ends_web_apps_through_webappmgr_and_skips_internal_ones() {
        let tv = tv(true);
        close(
            &tv,
            &[
                "youtube.leanback.v4".into(),
                "netflix".into(),
                "uk.scoty.splendid".into(),
            ],
            &|| {},
        )
        .unwrap();
        let calls = tv.calls.borrow();
        let uris: Vec<&str> = calls.iter().map(|(u, _)| u.as_str()).collect();
        assert!(uris.contains(&"luna://com.palm.webappmanager/killApp"));
        assert!(uris.contains(&"luna://com.webos.applicationManager/closeByAppId"));
        assert!(
            !calls
                .iter()
                .any(|(_, p)| p["id"] == "uk.scoty.splendid" || p["appId"] == "uk.scoty.splendid")
        );
        assert_eq!(
            calls
                .iter()
                .filter(|(u, _)| u.ends_with("removeRecent"))
                .count(),
            2
        );
        assert!(
            tv.running
                .borrow()
                .iter()
                .all(|e| e["id"] != "netflix" && e["id"] != "youtube.leanback.v4")
        );
    }

    #[test]
    fn internal_ids() {
        for id in [
            "uk.scoty.splendid",
            "uk.scoty.splendid.player",
            "com.webos.app.hdmi3",
            "com.webos.app.externalinput.av1",
            "com.webos.app.home",
            "org.webosbrew.hbchannel",
        ] {
            assert!(internal(id), "{id}");
        }
        for id in ["netflix", "com.webos.app.hdmifoo", "org.litefin.app"] {
            assert!(!internal(id), "{id}");
        }
    }

    #[test]
    fn uninstall_falls_back_to_the_developer_remove_and_protects_system_apps() {
        let tv = tv(true);
        uninstall(&tv, "org.litefin.app").unwrap();
        assert!(
            tv.calls
                .borrow()
                .iter()
                .any(|(u, _)| u == "luna://com.webos.appInstallService/dev/remove")
        );
        for id in [
            "uk.scoty.splendid",
            "org.webosbrew.hbchannel",
            "com.webos.app.browser",
            "com.palm.app.settings",
        ] {
            assert!(uninstall(&tv, id).is_err(), "{id}");
        }
    }

    #[test]
    fn battery_levels_and_steps() {
        let p = |v: Value| parse_battery(&v);
        assert_eq!(
            p(json!({"returnValue": true, "batteryLevel": 64})),
            Some(Battery::Percent(64))
        );
        assert_eq!(
            p(json!({"returnValue": true, "batteryLevel": "MID"})),
            Some(Battery::Mid)
        );
        assert_eq!(
            p(json!({"returnValue": true, "batteryLevel": 0, "bdAddress": "00:00:00:00:00:00"})),
            None
        );
        assert_eq!(p(json!({"returnValue": false})), None);
        assert!(Battery::Percent(20).low() && !Battery::Percent(21).low() && Battery::Low.low());
    }

    #[test]
    fn idle_off_only_over_splendid_or_a_saver() {
        assert!(
            idle_front("")
                && idle_front("uk.scoty.splendid")
                && idle_front("com.webos.app.screensaver")
        );
        assert!(
            !idle_front("netflix")
                && !idle_front("com.webos.app.hdmi1")
                && !idle_front("com.webos.app.livetv")
        );
        let tv = tv(true);
        assert_eq!(idle_off(&tv), Ok(false));
    }

    #[test]
    fn memory_lines() {
        assert_eq!(
            parse_memory("12 VmRSS:   1 kB\n13 \n14 VmRSS: 2049 kB\nx VmRSS: 5 kB"),
            [(12, 1), (14, 3)]
        );
    }
}
