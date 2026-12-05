//! Home Assistant panels for the Smart Home tab and the Home climate widget: rooms and their
//! heating, the boiler, air purifiers and air sensors, vacuums, washers and dryers, and the
//! internet connection.
//!
//! Built once per state update, never per frame, from the entities and (over the WebSocket) the
//! device registry: a panel takes the entities of one device. Over REST there is no registry, so
//! a device is approximated by entity ids that share a stem (`fan.air` and `sensor.air_pm2_5`).
//! The entities a panel shows leave the Devices grid of the recommended set.
use crate::smart_home::Entity;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    /// The climate entity.
    pub id: String,
    pub title: String,
    pub area: String,
    pub current: Option<f32>,
    pub target: Option<f32>,
    pub humidity: Option<f32>,
    /// Heating demand (Tado's heating power), percent.
    pub power: Option<f32>,
    pub heating: bool,
    /// climate state: auto (schedule), heat, off, cool…
    pub mode: String,
    pub window_open: bool,
    pub available: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boiler {
    /// An entity of the boiler (focus target).
    pub id: String,
    pub title: String,
    pub flow: Option<f32>,
    pub burner: Option<bool>,
    pub burner_power: Option<f32>,
    pub hot_water: Option<f32>,
    pub heating: Option<bool>,
    pub tap_water: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Air {
    /// The purifier's fan when there is one (OK switches it), else a sensor.
    pub id: String,
    pub title: String,
    pub area: String,
    pub on: Option<bool>,
    pub preset: Option<String>,
    pub pm25: Option<f32>,
    pub co2: Option<f32>,
    pub humidity: Option<f32>,
    pub temperature: Option<f32>,
    pub allergen: Option<f32>,
    pub humidifying: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplianceKind {
    Vacuum,
    Laundry,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Appliance {
    pub id: String,
    pub kind: ApplianceKind,
    pub title: String,
    /// "Docked", "Running", "Off"…
    pub status: String,
    pub busy: bool,
    pub battery: Option<u8>,
    pub progress: Option<u8>,
    /// When a running program ends (Unix seconds).
    pub finish: Option<i64>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub id: String,
    pub title: String,
    pub down_mbit: Option<f32>,
    pub up_mbit: Option<f32>,
    pub online: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panels {
    pub rooms: Vec<Room>,
    /// Buttons of the heating's integration (Boost, Resume schedules…): id and short label.
    pub actions: Vec<(String, String)>,
    pub boiler: Option<Boiler>,
    pub air: Vec<Air>,
    pub appliances: Vec<Appliance>,
    pub network: Option<Network>,
    /// Entities shown by a panel.
    pub consumed: HashSet<String>,
}

impl Panels {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.rooms.is_empty()
            && self.boiler.is_none()
            && self.air.is_empty()
            && self.appliances.is_empty()
            && self.network.is_none()
    }
    pub fn heating_rooms(&self) -> usize {
        self.rooms.iter().filter(|r| r.heating).count()
    }
}

fn object_id(e: &Entity) -> &str {
    e.id.split_once('.').map_or("", |(_, o)| o)
}

fn dead(e: &Entity) -> bool {
    matches!(e.state.as_str(), "unavailable" | "unknown")
}

fn number(e: &Entity) -> Option<f32> {
    e.state.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn on(e: &Entity) -> Option<bool> {
    match e.state.as_str() {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// The entities of one device: by registry device, else by the id stem.
fn members<'a>(all: &'a [Entity], anchor: &Entity, stem: &str) -> Vec<&'a Entity> {
    all.iter()
        .filter(|e| {
            if !anchor.device.is_empty() {
                e.device == anchor.device
            } else {
                let o = object_id(e);
                !stem.is_empty() && (o == stem || o.starts_with(&format!("{stem}_")))
            }
        })
        .collect()
}

fn ends(e: &Entity, suffix: &str) -> bool {
    e.key == suffix.trim_start_matches('_') || object_id(e).ends_with(suffix)
}

fn find<'a>(group: &[&'a Entity], test: impl Fn(&Entity) -> bool) -> Option<&'a Entity> {
    group.iter().copied().find(|e| test(e))
}

fn sensor(e: &Entity) -> bool {
    e.domain == "sensor"
}

fn air_quality(e: &Entity) -> bool {
    sensor(e)
        && (matches!(
            e.device_class.as_str(),
            "pm25"
                | "pm10"
                | "pm1"
                | "aqi"
                | "carbon_dioxide"
                | "volatile_organic_compounds"
                | "volatile_organic_compounds_parts"
        ) || object_id(e).contains("pm2_5"))
}

fn title_case(stem: &str) -> String {
    stem.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A transfer rate in Mbit/s.
fn mbit(e: &Entity) -> Option<f32> {
    let v = number(e)?;
    Some(match e.unit.as_str() {
        "MB/s" | "MiB/s" => v * 8.,
        "kB/s" | "KiB/s" | "KB/s" => v * 0.008,
        "kbit/s" | "Kbit/s" => v / 1000.,
        "Gbit/s" => v * 1000.,
        _ => v,
    })
}

/// "BSH.Common.EnumType.OperationState.Run" or "run" → ("Running", busy).
fn laundry_status(state: &str) -> (String, bool) {
    let word = state
        .rsplit('.')
        .next()
        .unwrap_or(state)
        .to_ascii_lowercase();
    match word.as_str() {
        "run" | "running" => ("Running".into(), true),
        "pause" | "paused" => ("Paused".into(), true),
        "delayedstart" => ("Starts later".into(), true),
        "actionrequired" => ("Needs you".into(), true),
        "finished" => ("Finished".into(), false),
        "error" => ("Error".into(), false),
        "aborting" => ("Stopping".into(), true),
        "ready" => ("Ready".into(), false),
        _ => ("Off".into(), false),
    }
}

fn vacuum_status(state: &str) -> (String, bool) {
    match state {
        "cleaning" => ("Cleaning".into(), true),
        "returning" => ("Going home".into(), true),
        "paused" => ("Paused".into(), false),
        "docked" => ("Docked".into(), false),
        "idle" => ("Idle".into(), false),
        "error" => ("Error".into(), false),
        _ => ("Unavailable".into(), false),
    }
}

fn timestamp(value: &str) -> Option<i64> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|t| t.unix_timestamp())
}

pub fn build(entities: &[Entity]) -> Panels {
    let all: Vec<Entity> = entities.iter().filter(|e| !e.hidden).cloned().collect();
    let mut p = Panels::default();
    let mut used: HashSet<String> = HashSet::new();
    let take = |used: &mut HashSet<String>, group: &[&Entity]| {
        for e in group {
            used.insert(e.id.clone());
        }
    };

    // Air: a device with an air-quality sensor (a purifier, or a sensor on its own).
    let mut seen_groups: BTreeSet<String> = BTreeSet::new();
    for anchor in all.iter().filter(|e| air_quality(e)) {
        let stem = all
            .iter()
            .filter(|e| matches!(e.domain.as_str(), "fan" | "humidifier"))
            .map(object_id)
            .find(|s| object_id(anchor).starts_with(&format!("{s}_")))
            .unwrap_or("");
        let group = members(&all, anchor, stem);
        let key = if anchor.device.is_empty() {
            format!(
                "stem:{stem}:{}",
                if stem.is_empty() { &anchor.id } else { "" }
            )
        } else {
            anchor.device.clone()
        };
        if !seen_groups.insert(key) {
            continue;
        }
        let fan = find(&group, |e| e.domain == "fan");
        let humidifier = find(&group, |e| e.domain == "humidifier");
        let by_class = |class: &str| {
            find(&group, |e| sensor(e) && e.device_class == class && !dead(e)).and_then(number)
        };
        let air = Air {
            id: fan
                .or(humidifier)
                .map_or_else(|| anchor.id.clone(), |e| e.id.clone()),
            title: if !anchor.device_name.is_empty() {
                anchor.device_name.clone()
            } else if let Some(f) = fan.or(humidifier) {
                f.name.clone()
            } else if !anchor.area.is_empty() {
                anchor.area.clone()
            } else {
                "Air".into()
            },
            area: anchor.area.clone(),
            on: fan.and_then(on),
            preset: fan.and_then(|f| f.attrs.preset.clone()),
            pm25: by_class("pm25").or_else(|| {
                find(&group, |e| object_id(e).contains("pm2_5") && !dead(e)).and_then(number)
            }),
            co2: by_class("carbon_dioxide"),
            humidity: by_class("humidity")
                .or_else(|| humidifier.and_then(|h| h.attrs.current_humidity)),
            temperature: by_class("temperature"),
            allergen: find(&group, |e| object_id(e).contains("allergen") && !dead(e))
                .and_then(number),
            humidifying: humidifier.and_then(on),
        };
        take(&mut used, &group);
        p.air.push(air);
    }

    // Rooms: one per climate entity, with its device's humidity, heating power and window.
    let climates: Vec<&Entity> = all.iter().filter(|e| e.domain == "climate").collect();
    for c in &climates {
        let group: Vec<&Entity> = members(&all, c, object_id(c))
            .into_iter()
            .filter(|e| e.domain != "climate" || e.id == c.id)
            .filter(|e| !used.contains(&e.id) || e.id == c.id)
            .collect();
        let same_area = climates.iter().filter(|o| o.area == c.area).count();
        let title = if !c.area.is_empty() && same_area == 1 {
            c.area.clone()
        } else if !c.device_name.is_empty() {
            c.device_name.clone()
        } else {
            c.name.clone()
        };
        let window_open = group
            .iter()
            .any(|e| e.domain == "binary_sensor" && e.device_class == "window" && e.on());
        let heating_flag = find(&group, |e| {
            e.domain == "binary_sensor" && ends(e, "_heating")
        });
        let room = Room {
            id: c.id.clone(),
            title,
            area: c.area.clone(),
            current: c.attrs.current_temperature.or_else(|| {
                find(&group, |e| sensor(e) && e.device_class == "temperature").and_then(number)
            }),
            target: c.attrs.target,
            humidity: c.attrs.current_humidity.or_else(|| {
                find(&group, |e| sensor(e) && e.device_class == "humidity").and_then(number)
            }),
            power: find(&group, |e| sensor(e) && ends(e, "_heating_power")).and_then(number),
            heating: c.attrs.action.as_deref() == Some("heating")
                || heating_flag.and_then(on) == Some(true),
            mode: c.state.clone(),
            window_open,
            available: !dead(c),
        };
        // The room's readings (and its valves' batteries, maintenance) live on its card.
        take(&mut used, &group);
        p.rooms.push(room);
    }
    p.rooms.sort_by(|a, b| {
        (a.area.is_empty(), &a.area, &a.title).cmp(&(b.area.is_empty(), &b.area, &b.title))
    });

    // Buttons of the heating's integration: Boost, Resume schedules, Turn off all.
    let platforms: HashSet<&str> = climates
        .iter()
        .filter(|c| !c.platform.is_empty())
        .map(|c| c.platform.as_str())
        .collect();
    for b in all.iter().filter(|e| e.domain == "button") {
        let words = b.name.to_lowercase();
        let heating = if b.platform.is_empty() {
            !climates.is_empty()
                && ["boost", "resume schedule", "off all", "turn off all"]
                    .iter()
                    .any(|w| words.contains(w))
        } else {
            platforms.contains(b.platform.as_str())
        };
        if !heating {
            continue;
        }
        let label = b
            .name
            .strip_prefix(&format!("{} ", b.device_name))
            .filter(|_| !b.device_name.is_empty())
            .unwrap_or(&b.name)
            .to_owned();
        used.insert(b.id.clone());
        p.actions.push((b.id.clone(), label));
    }

    // Boiler (EMS-ESP names: boiler_curflowtemp, boiler_burngas…).
    if let Some(anchor) = all
        .iter()
        .find(|e| object_id(e).starts_with("boiler_") && !e.domain.is_empty())
    {
        let group = members(&all, anchor, "boiler");
        let by = |suffix: &str| find(&group, |e| object_id(e).ends_with(suffix) && !dead(e));
        let boiler = Boiler {
            id: by("curflowtemp").unwrap_or(anchor).id.clone(),
            title: if anchor.device_name.is_empty() {
                "Boiler".into()
            } else {
                anchor.device_name.clone()
            },
            flow: by("curflowtemp").and_then(number),
            burner: by("burngas").and_then(on),
            burner_power: by("curburnpow").and_then(number),
            hot_water: by("wwcurtemp").and_then(number),
            heating: by("heatingactive").and_then(on),
            tap_water: by("tapwateractive").and_then(on),
        };
        if boiler.flow.is_some() || boiler.burner.is_some() || boiler.hot_water.is_some() {
            take(&mut used, &group);
            p.boiler = Some(boiler);
        }
    }

    // Vacuums.
    for v in all.iter().filter(|e| e.domain == "vacuum") {
        let group = members(&all, v, object_id(v));
        let (status, busy) = vacuum_status(&v.state);
        let error = find(&group, |e| sensor(e) && ends(e, "_vacuum_error"))
            .map(|e| e.state.clone())
            .filter(|s| !matches!(s.as_str(), "none" | "unavailable" | "unknown" | ""));
        p.appliances.push(Appliance {
            id: v.id.clone(),
            kind: ApplianceKind::Vacuum,
            title: v.name.clone(),
            status,
            busy,
            battery: v.attrs.battery.or_else(|| {
                find(&group, |e| {
                    sensor(e) && (e.device_class == "battery" || ends(e, "_battery"))
                })
                .and_then(number)
                .map(|b| b.clamp(0., 100.) as u8)
            }),
            progress: None,
            finish: None,
            error,
        });
        take(&mut used, &group);
    }

    // Washers, dryers, dishwashers (Home Connect: *_operation_state).
    for anchor in all
        .iter()
        .filter(|e| sensor(e) && ends(e, "_operation_state"))
    {
        let stem = object_id(anchor)
            .trim_end_matches("_operation_state")
            .to_owned();
        let group = members(&all, anchor, &stem);
        let (status, busy) = if dead(anchor) {
            ("Off".to_owned(), false)
        } else {
            laundry_status(&anchor.state)
        };
        p.appliances.push(Appliance {
            id: anchor.id.clone(),
            kind: ApplianceKind::Laundry,
            title: if anchor.device_name.is_empty() {
                title_case(&stem)
            } else {
                anchor.device_name.clone()
            },
            status,
            busy,
            battery: None,
            progress: find(&group, |e| sensor(e) && ends(e, "_program_progress"))
                .and_then(number)
                .map(|v| v.clamp(0., 100.) as u8)
                .filter(|_| busy),
            finish: find(&group, |e| sensor(e) && ends(e, "_program_finish_time"))
                .and_then(|e| timestamp(&e.state))
                .filter(|_| busy),
            error: None,
        });
        take(&mut used, &group);
    }

    // The internet connection, from a router integration's speed sensors.
    if let Some(down) = all.iter().find(|e| sensor(e) && ends(e, "_download_speed")) {
        let stem = object_id(down)
            .trim_end_matches("_download_speed")
            .to_owned();
        let group = members(&all, down, &stem);
        p.network = Some(Network {
            id: down.id.clone(),
            title: "Internet".into(),
            down_mbit: mbit(down),
            up_mbit: find(&group, |e| sensor(e) && ends(e, "_upload_speed")).and_then(mbit),
            online: find(&group, |e| {
                e.domain == "binary_sensor" && e.device_class == "connectivity"
            })
            .and_then(on),
        });
        take(&mut used, &group);
    }

    p.consumed = used;
    p
}

/// PM2.5 in µg/m³ as a word (WHO 2021 guideline steps).
pub fn pm25_word(value: f32) -> &'static str {
    match value {
        v if v <= 5. => "Excellent",
        v if v <= 15. => "Good",
        v if v <= 25. => "Fair",
        v if v <= 50. => "Poor",
        _ => "Bad",
    }
}

/// "23.9°".
pub fn degrees(value: f32) -> String {
    format!("{value:.1}°")
}

/// "32 min left", "1 h 5 min left".
pub fn left(finish: i64, now: i64) -> Option<String> {
    let minutes = (finish - now).max(0) / 60;
    (finish > now).then(|| {
        if minutes >= 60 {
            format!("{} h {} min left", minutes / 60, minutes % 60)
        } else {
            format!("{} min left", minutes.max(1))
        }
    })
}

/// A house with heating, a purifier, a vacuum, a washer, a dryer and a router, for the desktop
/// preview and the tests (made-up names and values).
pub fn demo_house() -> Vec<Entity> {
    use crate::smart_home::Attrs;
    fn e(id: &str, name: &str, state: &str) -> Entity {
        Entity {
            id: id.into(),
            name: name.into(),
            state: state.into(),
            domain: id.split_once('.').map_or("", |(d, _)| d).into(),
            ..Default::default()
        }
    }
    fn on_device(
        mut x: Entity,
        device: &str,
        device_name: &str,
        area: &str,
        platform: &str,
    ) -> Entity {
        x.device = device.into();
        x.device_name = device_name.into();
        x.area = area.into();
        x.platform = platform.into();
        x
    }
    fn unit(mut x: Entity, unit: &str, class: &str) -> Entity {
        x.unit = unit.into();
        x.device_class = class.into();
        x
    }
    let room = |id: &str, name: &str, area: &str, cur: f32, target: f32, hum: f32, action: &str| {
        let mut c = e(&format!("climate.{id}"), name, "auto");
        c.attrs = Attrs {
            current_temperature: Some(cur),
            target: Some(target),
            min: Some(5.),
            max: Some(30.),
            step: Some(0.5),
            current_humidity: Some(hum),
            action: Some(action.into()),
            modes: vec!["heat".into(), "off".into(), "auto".into()],
            ..Default::default()
        };
        on_device(c, &format!("d_{id}"), name, area, "tado_x")
    };
    let mut out = vec![
        room(
            "livingroom",
            "Tado Living Room",
            "Living Room",
            21.4,
            21.5,
            48.,
            "heating",
        ),
        room("bedroom", "Bedroom", "Bedroom", 19.6, 19.0, 52., "idle"),
        room(
            "kidsroom",
            "Tado Kids Room",
            "Kids Room",
            20.2,
            21.0,
            51.,
            "heating",
        ),
    ];
    for (id, power, window) in [
        ("livingroom", "49", "off"),
        ("bedroom", "0", "on"),
        ("kidsroom", "100", "off"),
    ] {
        let device = format!("d_{id}");
        out.push(on_device(
            unit(
                e(
                    &format!("sensor.{id}_heating_power"),
                    "Heating power",
                    power,
                ),
                "%",
                "",
            ),
            &device,
            "",
            "",
            "tado_x",
        ));
        out.push(on_device(
            unit(
                e(&format!("binary_sensor.{id}_window_open"), "Window", window),
                "",
                "window",
            ),
            &device,
            "",
            "",
            "tado_x",
        ));
    }
    for (id, name) in [
        ("button.tado_home_boost_all", "Tado Home Boost All"),
        (
            "button.tado_home_resume_schedules",
            "Tado Home Resume Schedules",
        ),
        ("button.tado_home_disable_all", "Tado Home Turn Off All"),
    ] {
        out.push(on_device(
            e(id, name, "unknown"),
            "d_tado",
            "Tado Home",
            "",
            "tado_x",
        ));
    }
    for (id, state, u) in [
        ("sensor.boiler_curflowtemp", "52.5", "°C"),
        ("binary_sensor.boiler_burngas", "on", ""),
        ("sensor.boiler_curburnpow", "38", "%"),
        ("sensor.boiler_wwcurtemp", "47.1", "°C"),
        ("binary_sensor.boiler_heatingactive", "on", ""),
        ("binary_sensor.boiler_tapwateractive", "off", ""),
    ] {
        out.push(on_device(
            unit(e(id, id, state), u, ""),
            "d_boiler",
            "Boiler",
            "Hall",
            "mqtt",
        ));
    }
    let mut fan = e("fan.air_2in1", "Air 2in1", "on");
    fan.attrs.preset = Some("auto".into());
    fan.attrs.presets = vec!["auto".into(), "sleep".into(), "turbo".into()];
    out.push(on_device(
        fan,
        "d_air",
        "Air 2in1",
        "Living Room",
        "philips_airpurifier_coap",
    ));
    let mut humidifier = e("humidifier.air_2in1", "Air 2in1", "on");
    humidifier.attrs.current_humidity = Some(57.);
    out.push(on_device(
        humidifier,
        "d_air",
        "Air 2in1",
        "Living Room",
        "philips_airpurifier_coap",
    ));
    for (id, state, u, class) in [
        ("sensor.air_2in1_pm2_5", "4", "µg/m³", "pm25"),
        ("sensor.air_2in1_humidity", "57", "%", "humidity"),
        ("sensor.air_2in1_temperature", "21.8", "°C", "temperature"),
        ("sensor.air_2in1_indoor_allergen_index", "1", "", ""),
    ] {
        out.push(on_device(
            unit(e(id, id, state), u, class),
            "d_air",
            "Air 2in1",
            "Living Room",
            "philips_airpurifier_coap",
        ));
    }
    let mut vacuum = e("vacuum.roborock_s5_max", "Roborock S5 Max", "docked");
    vacuum.attrs.battery = Some(100);
    out.push(on_device(
        vacuum,
        "d_vac",
        "Roborock S5 Max",
        "Living Room",
        "roborock",
    ));
    out.push(on_device(
        e(
            "sensor.roborock_s5_max_vacuum_error",
            "Vacuum error",
            "none",
        ),
        "d_vac",
        "Roborock S5 Max",
        "Living Room",
        "roborock",
    ));
    let finish = time::OffsetDateTime::now_utc() + time::Duration::minutes(42);
    let finish = finish
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    for (id, state, device, name) in [
        (
            "sensor.washer_operation_state",
            "BSH.Common.EnumType.OperationState.Run",
            "d_washer",
            "Washer",
        ),
        ("sensor.washer_program_progress", "64", "d_washer", "Washer"),
        (
            "sensor.washer_program_finish_time",
            finish.as_str(),
            "d_washer",
            "Washer",
        ),
        (
            "sensor.dryer_operation_state",
            "unavailable",
            "d_dryer",
            "Dryer",
        ),
    ] {
        let mut x = on_device(e(id, id, state), device, name, "Hall", "home_connect");
        if id.ends_with("_operation_state") {
            x.key = "operation_state".into();
        }
        out.push(x);
    }
    for (id, state, u, class) in [
        ("sensor.router_download_speed", "11.6", "MB/s", "data_rate"),
        ("sensor.router_upload_speed", "2.4", "MB/s", "data_rate"),
        ("binary_sensor.router_wan_status", "on", "", "connectivity"),
    ] {
        out.push(on_device(
            unit(e(id, id, state), u, class),
            "d_router",
            "Router",
            "",
            "asuswrt",
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_house_becomes_rooms_boiler_air_appliances_and_internet() {
        let p = build(&demo_house());
        let rooms: Vec<_> = p.rooms.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(rooms, ["Bedroom", "Kids Room", "Living Room"]);
        let living = &p.rooms[2];
        assert_eq!(living.current, Some(21.4));
        assert_eq!(living.target, Some(21.5));
        assert_eq!(living.humidity, Some(48.));
        assert_eq!(living.power, Some(49.));
        assert!(living.heating && !living.window_open);
        assert!(p.rooms[0].window_open, "the bedroom window is open");
        assert_eq!(p.heating_rooms(), 2);
        let labels: Vec<_> = p.actions.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(labels, ["Boost All", "Resume Schedules", "Turn Off All"]);
        let boiler = p.boiler.as_ref().unwrap();
        assert_eq!(boiler.flow, Some(52.5));
        assert_eq!(boiler.burner, Some(true));
        assert_eq!(boiler.hot_water, Some(47.1));
        let air = &p.air[0];
        assert_eq!(air.id, "fan.air_2in1");
        assert_eq!(air.title, "Air 2in1");
        assert_eq!(air.pm25, Some(4.));
        assert_eq!(pm25_word(4.), "Excellent");
        assert_eq!(air.allergen, Some(1.));
        assert_eq!(air.humidifying, Some(true));
        let kinds: Vec<_> = p
            .appliances
            .iter()
            .map(|a| (a.title.as_str(), a.status.as_str(), a.busy))
            .collect();
        assert_eq!(
            kinds,
            [
                ("Roborock S5 Max", "Docked", false),
                ("Washer", "Running", true),
                ("Dryer", "Off", false)
            ]
        );
        assert_eq!(p.appliances[0].battery, Some(100));
        assert_eq!(p.appliances[1].progress, Some(64));
        assert!(p.appliances[1].finish.is_some());
        let net = p.network.as_ref().unwrap();
        assert_eq!(net.down_mbit, Some(92.8));
        assert_eq!(net.online, Some(true));
        // What the panels show leaves the Devices grid.
        for id in [
            "climate.livingroom",
            "sensor.livingroom_heating_power",
            "fan.air_2in1",
            "sensor.air_2in1_pm2_5",
            "sensor.boiler_wwcurtemp",
            "button.tado_home_boost_all",
            "vacuum.roborock_s5_max",
            "sensor.router_upload_speed",
        ] {
            assert!(p.consumed.contains(id), "{id}");
        }
    }

    #[test]
    fn without_the_registry_devices_are_found_by_their_id_stem() {
        let mut house = demo_house();
        for e in &mut house {
            e.device.clear();
            e.device_name.clear();
            e.platform.clear();
            e.key.clear();
            e.area.clear();
        }
        let p = build(&house);
        assert_eq!(p.rooms.len(), 3);
        assert!(p.rooms[0].power.is_some());
        assert_eq!(p.air.len(), 1);
        assert_eq!(p.air[0].pm25, Some(4.));
        assert_eq!(p.actions.len(), 3, "heating buttons by name");
        assert_eq!(p.appliances[1].title, "Washer");
        assert!(p.network.is_some());
        assert!(p.boiler.is_some());
    }

    #[test]
    fn an_empty_or_plain_home_has_no_panels() {
        assert!(build(&[]).is_empty());
        let lights = vec![Entity {
            id: "light.desk".into(),
            domain: "light".into(),
            state: "on".into(),
            ..Default::default()
        }];
        assert!(build(&lights).is_empty());
    }

    #[test]
    fn time_left_reads_plainly() {
        assert_eq!(left(1000 + 32 * 60, 1000).as_deref(), Some("32 min left"));
        assert_eq!(
            left(1000 + 65 * 60, 1000).as_deref(),
            Some("1 h 5 min left")
        );
        assert_eq!(left(900, 1000), None);
    }
}
