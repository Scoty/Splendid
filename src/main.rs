mod addons;
mod aerial_video;
mod ambient;
mod app_artwork;
mod app_category;
mod branding;
mod continue_watching;
mod diagnostics;
mod font;
mod game;
mod home_care;
#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
mod hw_wallpaper;
mod i18n;
mod jellyfin;
mod library;
mod lifecycle;
#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
mod luna;
mod media;
mod model;
mod motion;
mod music;
mod packages;
mod phone_link;
mod platform;
mod playback;
mod player;
mod player_backend;
mod plex;
mod privacy;
mod raster;
mod ratings;
mod remote_buttons;
mod renderer;
mod safety_link;
mod saver;
mod screen_time;
mod screensaver;
#[path = "scroll-preview.rs"]
mod scroll_preview;
mod server_link;
mod service_menu;
mod settings_hub;
mod setup;
mod shared_settings;
mod smart_home;
mod smart_home_discovery;
mod smart_home_pairing;
mod smart_home_ws;
mod smart_panels;
mod stacks;
mod state;
mod storage;
mod tv_apps;
mod tv_controls;
mod tv_status;
mod typography;
mod ui_sound;
mod unwanted;
mod vector;
mod video_catalog;
#[cfg(any(test, all(feature = "webos", target_os = "linux", target_arch = "arm")))]
mod video_watch;
mod view;
mod weather;
mod weather_phrases;
#[path = "weather-service.rs"]
mod weather_service;
mod weather_sky;
#[cfg(all(feature = "webos", any(target_os = "linux", test)))]
#[path = "webos-compat.rs"]
mod webos_compat;
mod widgets;
mod widgets_state;
mod youtube_account;

#[cfg(test)]
mod tests;

use platform::{Platform, Request, Response};
use raster::Size;
use sdl2::{
    event::{Event, WindowEvent},
    keyboard::Keycode,
    mouse::MouseButton,
    video::GLProfile,
};
use state::{Direction, Effect, Overlay, State, Target};
use std::{
    collections::VecDeque,
    path::PathBuf,
    time::{Duration, Instant},
};
use time::OffsetDateTime;

#[derive(Default)]
struct Options {
    webos_home: bool,
    /// The registration SAM names in the launch data (`interfaceMethod`), if any.
    webos_lifecycle: Option<String>,
    assets: Option<PathBuf>,
    preferences: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    dump: Option<PathBuf>,
    frames: Option<u64>,
    script: VecDeque<String>,
    fullscreen: bool,
    time: Option<OffsetDateTime>,
    resolution: Option<Size>,
    capture_size: Option<Size>,
    diagnostics: Option<PathBuf>,
    profile_frames: Option<usize>,
    weather_test_server: Option<String>,
    test_extra_apps: usize,
}

impl Options {
    fn parse() -> Result<Self, String> {
        let mut result = Self::default();
        let mut args = std::env::args().skip(1).peekable();
        // SAM/jailer puts native launch metadata (e.g. @system_native_app and
        // nid) in argv[1]. It is not a Splendid CLI option. Keep the original argv
        // intact for SDL/libhelpers, which also read the process launch data.
        if cfg!(feature = "webos")
            && args.peek().is_some_and(|argument| {
                serde_json::from_str::<serde_json::Value>(argument)
                    .is_ok_and(|value| value.is_object())
            })
        {
            if let Some(argument) = args.next() {
                let metadata: serde_json::Value =
                    serde_json::from_str(&argument).map_err(|error| error.to_string())?;
                result.webos_home = metadata.get("nid").and_then(serde_json::Value::as_str)
                    == Some(platform::HOME_ID);
                result.webos_lifecycle = metadata
                    .get("interfaceMethod")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
            }
            eprintln!("Splendid webOS launch parameters accepted");
        }
        while let Some(arg) = args.next() {
            if arg == "--help" {
                println!(
                    "Splendid native\n\n  --assets PATH       Generated artwork directory\n  --preferences PATH  Isolated preferences file\n  --fullscreen        Fullscreen desktop preview\n  --resolution SIZE   Request 1080p, 4k, or WIDTHxHEIGHT; verify actual drawable\n  --frames N          Exit after N event-loop frames\n  --profile-frames N  Force N presentations (20+) and report pacing after warmup\n  --script ACTIONS    Comma-separated home/apps/settings/up/down/left/right/enter/back/menu/hold/type:TEXT/click:X:Y/wait\n  --time RFC3339      Fix the preview's clock and date\n  --screenshot PATH   Save an offscreen PNG\n  --capture-scale N   Capture at 1x/1080p (default) or 2x/4k\n  --diagnostics PATH  Save actual drawable, GPU, font-cache and timing information\n  --dump-state PATH   Save final UI state as JSON\n\nCompile with --features webos for the TV backend. Desktop builds never call TV services."
                );
                println!(
                    "\n  --test-extra-apps N  Explicit scroll preview with up to 300 non-launchable extra cards; separate preferences"
                );
                std::process::exit(0);
            }
            if arg == "--fullscreen" {
                result.fullscreen = true;
                continue;
            }
            let value = args
                .next()
                .ok_or_else(|| format!("Missing value for {arg}"))?;
            match arg.as_str() {
                "--assets" => result.assets = Some(value.into()),
                "--preferences" => result.preferences = Some(value.into()),
                "--screenshot" => result.screenshot = Some(value.into()),
                "--dump-state" => result.dump = Some(value.into()),
                "--resolution" => result.resolution = Some(value.parse()?),
                "--capture-scale" => {
                    result.capture_size = Some(match value.as_str() {
                        "1" => Size::HD,
                        "2" => Size::UHD,
                        _ => return Err("--capture-scale must be 1 or 2".into()),
                    })
                }
                "--diagnostics" => result.diagnostics = Some(value.into()),
                "--weather-test-server" => result.weather_test_server = Some(value),
                "--test-extra-apps" => {
                    result.test_extra_apps = value
                        .parse::<usize>()
                        .ok()
                        .filter(|count| *count <= 300)
                        .ok_or("--test-extra-apps must be between 0 and 300")?;
                }
                "--profile-frames" => {
                    result.profile_frames = Some(
                        value
                            .parse::<usize>()
                            .ok()
                            .filter(|n| (20..=1000000).contains(n))
                            .ok_or("--profile-frames must be between 20 and 1000000")?,
                    )
                }
                "--time" => {
                    result.time = Some(
                        OffsetDateTime::parse(
                            &value,
                            &time::format_description::well_known::Rfc3339,
                        )
                        .map_err(|e| e.to_string())?,
                    )
                }
                "--frames" => {
                    result.frames = Some(
                        value
                            .parse::<u64>()
                            .ok()
                            .filter(|n| *n > 0)
                            .ok_or("--frames must be positive")?,
                    )
                }
                "--script" => result.script = value.split(',').map(str::to_owned).collect(),
                _ => return Err(format!("Unknown option: {arg}")),
            }
        }
        if result.screenshot.is_some() && result.frames.is_none() && result.profile_frames.is_none()
        {
            result.frames = Some(90);
        }
        Ok(result)
    }
}

struct Press {
    target: Target,
    start: Instant,
    held: bool,
    pointer: bool,
}

/// What a pointer gesture on the title card moves: the side panel list when
/// it is open, else "More like this" sideways or the page up and down.
fn movie_scroll(state: &state::State, sideways: bool) -> state::movie::Scroll {
    use state::movie::Scroll;
    if state.movie.as_ref().is_some_and(|m| m.panel.is_some()) {
        Scroll::Panel
    } else if sideways {
        Scroll::Similar
    } else {
        Scroll::Page
    }
}

struct Drag {
    previous: (f32, f32),
    started: (f32, f32),
    previous_at: Instant,
    velocity: f32,
    moved: bool,
    horizontal: bool,
    /// What a sideways drag moves: Favorites, a stack row, or nothing (page only).
    lane: Option<Lane>,
}
#[derive(Clone, Copy, PartialEq)]
enum Lane {
    Favorites,
    Stack(usize),
    /// "More like this" on the title card.
    Similar,
}
const SCRIPT_POINTER: u32 = u32::MAX - 1;
// SDL-webOS's Back scancode is outside rust-sdl2's standard Scancode enum.
// Keycode retains the raw value: SDL_SCANCODE_TO_KEYCODE(SDL_SCANCODE_WEBOS_BACK).
const WEBOS_BACK_KEYCODE: i32 = (1 << 30) | 482;
// TV network-input/sendSpecialKey("BACK") emits this verified native keycode,
// with scancode=None. Proven on LG C1 on 2026-10-24 in settings-v240-key-diagnostic.log.
const WEBOS_NATIVE_BACK_KEYCODE: i32 = 2_097_155;
fn is_back_keycode(code: i32, webos: bool) -> bool {
    code == 461 || (webos && matches!(code, WEBOS_BACK_KEYCODE | WEBOS_NATIVE_BACK_KEYCODE))
}

/// Work on the UI thread at least this long in one go is logged: the screen did not move.
const UI_STALL: Duration = Duration::from_millis(250);

/// Logs `what` if it held the UI thread long enough to be seen (see `UI_STALL`).
fn log_slow(what: &str, started: Instant) {
    let took = started.elapsed();
    if took >= UI_STALL / 2 {
        eprintln!("Splendid UI thread: {what} took {} ms", took.as_millis());
    }
}

fn effects(
    effects: Vec<Effect>,
    state: &mut State,
    platform: &Platform,
    preferences: &std::path::Path,
    weather: &weather_service::Service,
    home: &smart_home::Service,
) -> bool {
    for effect in effects {
        match effect {
            Effect::Save => {
                let started = Instant::now();
                if let Err(error) = storage::save(preferences, &state.preferences) {
                    eprintln!("{error}");
                    state.notify(state.preferences.language.t("savedError"));
                }
                log_slow("saving the preferences", started);
                ready_flag(state);
            }
            Effect::Root(change) => platform.send(Request::Root(change)),
            Effect::Tv(change) => platform.send(Request::Tv(change)),
            Effect::Ambient(change) => platform.send(Request::Ambient(change)),
            Effect::Running(close) => platform.send(Request::Running(close)),
            Effect::Uninstall(id) => platform.send(Request::Uninstall(id)),
            Effect::Unwanted(request) => {
                // Without a running helper there is nothing to ask: the check says so itself.
                let run = safety_link::run_dir(platform.webos);
                unwanted::send(run.as_deref(), &request);
            }
            Effect::IdleOff => platform.send(Request::IdleOff),
            Effect::Addon(addon, on) => {
                state.preferences.addons.insert(addon.id().into(), on);
                match addon {
                    addons::Addon::SmartHome => home.send(smart_home::Command::Pause(!on)),
                    addons::Addon::Jellyfin | addons::Addon::Plex if on => stacks_refresh(state),
                    // Off: the row goes and the helper stops noting apps; on: both come back.
                    addons::Addon::ContinueWatching => {
                        continue_flag(state);
                        continue_refresh(state);
                    }
                    addons::Addon::Jellyfin | addons::Addon::Plex => {
                        continue_watching::rebuild(state)
                    }
                    _ => {}
                }
                state.dirty = true;
                if let Err(error) = storage::save(preferences, &state.preferences) {
                    eprintln!("Splendid preferences: {error}");
                }
            }
            Effect::HomeHandOver => {
                let folder = preferences
                    .parent()
                    .map(|folder| folder.to_string_lossy().into_owned())
                    .unwrap_or_default();
                eprintln!(
                    "Splendid as Home from this copy opened as an app: handing {folder} over"
                );
                platform.send(Request::HandOver {
                    pid: std::process::id(),
                    folder,
                });
            }
            Effect::Safety(word) => {
                // A running supervisor takes "open LG Home" through its request file (no root
                // shell needed); everything else goes through splendidctl as root.
                let run = safety_link::run_dir(platform.webos);
                if !(word == "lg-home" && safety_link::request(run.as_deref(), word)) {
                    platform.send(Request::Safety(word));
                }
            }
            effect @ (Effect::Refresh | Effect::Reload) => {
                state.reload_artwork |= effect == Effect::Reload;
                if !state.loading {
                    state.loading = true;
                    state.dirty = true;
                    platform.send(Request::Refresh);
                }
            }
            Effect::Launch(id) => {
                if scroll_preview::is_placeholder(&id) {
                    state.notify(state.preferences.language.t("scrollTestOnly"));
                    continue;
                }
                if !state.launching {
                    if platform.webos {
                        state.launching = true;
                        platform.send(Request::Launch(id));
                    } else {
                        let title = state
                            .inventory
                            .apps
                            .iter()
                            .find(|a| a.id == id)
                            .map_or(id.as_str(), |app| app.title.as_str());
                        state.notify(
                            state
                                .preferences
                                .language
                                .format("desktopPreview", &[("app", title)]),
                        );
                    }
                }
            }
            Effect::LaunchWith(id, params) => {
                if !state.launching {
                    if platform.webos {
                        state.launching = true;
                        platform.send(Request::LaunchWith(id, params));
                    } else {
                        state.notify(format!("Desktop preview: would open {id} with {params}"));
                    }
                }
            }
            Effect::YouTubeLink => youtube_account_service().send(youtube_account::Command::Link),
            Effect::YouTubeCancel => {
                youtube_account_service().send(youtube_account::Command::Cancel)
            }
            Effect::YouTubeTvCode(code) => {
                // The root helper links the TV's YouTube app with it the next time it runs.
                let inbox = safety_link::run_dir(platform.webos).map(|d| d.join("inbox"));
                match inbox.filter(|d| d.is_dir()) {
                    Some(inbox)
                        if safety_link::write_inbox(&inbox.join("youtube-code"), &code).is_ok() =>
                    {
                        state.notify("Code saved. Open YouTube on the TV to link it".to_owned());
                    }
                    _ => state.notify("Linking the TV's YouTube app needs root".to_owned()),
                }
            }
            Effect::Package(action, id) => {
                if action == platform::PackageAction::Install {
                    state.package_started = Some((id.clone(), Instant::now()));
                }
                platform.send(Request::Package(action, id));
            }
            Effect::ForgetPlayed => {
                state.continue_sources.youtube_local.clear();
                safety_link::request(
                    safety_link::run_dir(platform.webos).as_deref(),
                    "forget-played",
                );
                continue_watching::rebuild(state);
                state.notify("Forgot what was watched".to_owned());
            }
            Effect::Quit => return false,
            Effect::Weather(command) => weather.send(command),
            Effect::HomeAssistant(command) => home.send(command),
            Effect::StacksRefresh => stacks_refresh(state),
            effect @ (Effect::ServerFind
            | Effect::ServerPair(_)
            | Effect::ServerCancel
            | Effect::ServerOff) => server_effect(effect, platform),
            Effect::JellyfinDiscover => {
                let saved = state.preferences.jellyfin.server.clone();
                jellyfin_service().send(jellyfin::Command::Discover(
                    (!saved.is_empty()).then_some(saved),
                ));
            }
            Effect::JellyfinConnect(address) => {
                if state.preferences.jellyfin.device_id.is_empty() {
                    state.preferences.jellyfin.device_id =
                        phone_link::random_hex()[..32].to_owned();
                }
                jellyfin_service().send(jellyfin::Command::Connect {
                    address,
                    device_id: state.preferences.jellyfin.device_id.clone(),
                });
            }
            Effect::JellyfinCancel => {
                jellyfin_service().send(jellyfin::Command::Cancel);
                jellyfin_form_stop();
            }
            Effect::JellyfinAddress => jellyfin_form_start(),
            Effect::PlexLink => {
                if state.preferences.plex.client_id.is_empty() {
                    state.preferences.plex.client_id = phone_link::random_hex()[..32].to_owned();
                }
                plex_service().send(plex::Command::Link {
                    client_id: state.preferences.plex.client_id.clone(),
                });
            }
            Effect::PlexCancel => plex_service().send(plex::Command::Cancel),
            Effect::PlexViews => {
                if state.preferences.plex.linked() {
                    plex_service().send(plex::Command::Views(state.preferences.plex.clone()));
                }
            }
            Effect::JellyfinViews => {
                if state.preferences.jellyfin.linked() {
                    jellyfin_service()
                        .send(jellyfin::Command::Views(state.preferences.jellyfin.clone()));
                }
            }
            Effect::MediaPlay(request) if plex::owns(request.id) => {
                if !state.launching {
                    state.launching = true;
                    plex_service()
                        .send(plex::Command::Play(state.preferences.plex.clone(), request));
                }
            }
            Effect::MediaPlay(request) if jellyfin::owns(request.id) => {
                if !state.launching {
                    state.launching = true;
                    jellyfin_service().send(jellyfin::Command::Play(
                        state.preferences.jellyfin.clone(),
                        request,
                    ));
                }
            }
            Effect::MediaPlay(_) => state.notify("Unknown media source"),
            Effect::Player(player::Command::Episode(id, season, number)) if plex::owns(id) => {
                state.launching = true;
                plex_service().send(plex::Command::Play(
                    state.preferences.plex.clone(),
                    media::PlayRequest {
                        id,
                        episode: Some((season, number)),
                        quality: None,
                        subtitle: None,
                    },
                ));
            }
            Effect::Player(player::Command::Episode(id, season, number)) if jellyfin::owns(id) => {
                state.launching = true;
                jellyfin_service().send(jellyfin::Command::Play(
                    state.preferences.jellyfin.clone(),
                    media::PlayRequest {
                        id,
                        episode: Some((season, number)),
                        quality: None,
                        subtitle: None,
                    },
                ));
            }
            Effect::Player(command) => player_backend::send(command),
            Effect::MediaDetails(id) if plex::owns(id) => {
                plex_service().send(plex::Command::Details(state.preferences.plex.clone(), id));
            }
            Effect::MediaDetails(id) if jellyfin::owns(id) => {
                jellyfin_service().send(jellyfin::Command::Details(
                    state.preferences.jellyfin.clone(),
                    id,
                    state.preferences.playback.ratings,
                ));
            }
            Effect::MediaDetails(_) => state.notify("Unknown media source"),
            Effect::AlbumDetails(id) => {
                jellyfin_service().send(jellyfin::Command::Album(
                    state.preferences.jellyfin.clone(),
                    id,
                ));
            }
            Effect::AlbumPlay(id, start, shuffle) => {
                state.launching = true;
                jellyfin_service().send(jellyfin::Command::PlayAlbum(
                    state.preferences.jellyfin.clone(),
                    id,
                    start,
                    shuffle,
                ));
            }
            Effect::MediaThumbs(id, list) => media::thumbs_request(id, list),
            // Trailers play in Splendid's own player too, never the TV's.
            Effect::PlayUrl(url, title) => {
                let request = player::OpenRequest {
                    url,
                    title,
                    source: player::Source::Movie,
                    resume_ms: 0,
                    duration_ms: 0,
                    poster: None,
                    audio: vec![],
                    subtitles: vec![],
                    qualities: vec![],
                    chapters: vec![],
                    item_id: None,
                    episode_line: None,
                    prev_episode: None,
                    next_episode: None,
                    selected_subtitle: None,
                    report: None,
                    music: None,
                };
                match request.sanitize() {
                    Ok(request) => open_player(state, platform, request),
                    Err(error) => state.notify(error),
                }
            }
        }
    }
    true
}

fn script(
    action: &str,
    state: &mut State,
    controls: &[state::Control],
) -> Result<Vec<Effect>, String> {
    Ok(match action {
        // The Diorama-style house: heating, a purifier, a vacuum, laundry and the router.
        "smart-house" | "smart-heating" => {
            state.preferences.smart_home.server_url = "http://demo.homeassistant.local:8123".into();
            state.preferences.smart_home.show_tab = true;
            let mut house = smart_panels::demo_house();
            for (id, name, status) in [
                ("scene.movie_night", "Movie Night", "scening"),
                ("scene.good_night", "Good Night", "scening"),
                ("light.ceiling", "Ceiling", "on"),
                ("light.desk", "Desk Lamp", "off"),
                ("light.kids_ceiling", "Kids Ceiling", "on"),
                ("switch.coffee", "Coffee Machine", "off"),
            ] {
                house.push(smart_home::Entity {
                    id: id.into(),
                    name: name.into(),
                    state: status.into(),
                    domain: id.split_once('.').unwrap().0.into(),
                    area: "Living Room".into(),
                    brightness: (status == "on" && id.starts_with("light.")).then_some(70),
                    ..Default::default()
                });
            }
            state.accept_ha(smart_home::Update::States(house));
            state.ha_online = true;
            state.open(2);
            if action == "smart-heating" {
                state.ha_detail = Some("climate.livingroom".into());
                state.focus = Target::SmartBrightness(0);
            }
            vec![]
        }
        "smart-demo" | "smart-detail" | "smart-camera" | "smart-settings" | "smart-connect"
        | "smart-devices" | "smart-signin" | "smart-hide" => {
            state.preferences.smart_home.server_url = "http://demo.homeassistant.local:8123".into();
            state.preferences.smart_home.show_tab = true;
            let names = [
                ("camera.front_door", "Front Door", "idle", None),
                ("camera.backyard", "Backyard", "unavailable", None),
                ("scene.movie_night", "Movie Night", "scening", None),
                ("scene.good_morning", "Good Morning", "scening", None),
                ("scene.arrive_home", "Arrive Home", "scening", None),
                ("scene.all_off", "All Off", "scening", None),
                ("light.ceiling", "Ceiling Light", "on", Some(80)),
                ("light.floor", "Floor Lamp", "on", Some(40)),
                ("light.kitchen", "Kitchen Strip", "off", None),
                ("light.tv", "TV Backlight", "on", Some(60)),
                ("lock.front", "Front Door", "locked", None),
                ("alarm_control_panel.alarmo", "Alarmo", "armed_home", None),
                ("sensor.temperature", "Temperature", "22.5", None),
                ("binary_sensor.motion", "Hallway Motion", "off", None),
                ("fan.air", "Air Purifier", "off", None),
                ("switch.soundbar", "Sony Soundbar", "on", None),
                (
                    "switch.led_indicator",
                    "Mini Switch LED Indicator",
                    "on",
                    None,
                ),
                (
                    "sensor.mini_switch_battery",
                    "Mini Switch Battery",
                    "88",
                    None,
                ),
                ("binary_sensor.config_dirty", "Config Dirty", "off", None),
                ("light.garden", "Garden Lights", "unavailable", None),
                (
                    "sensor.outdoor_camera_signal",
                    "Outdoor Camera Signal",
                    "-61",
                    None,
                ),
            ];
            state.ha_entities = names
                .into_iter()
                .map(|(id, name, status, brightness)| smart_home::Entity {
                    id: id.into(),
                    name: name.into(),
                    state: status.into(),
                    domain: id.split_once('.').unwrap().0.into(),
                    area: "Living Room".into(),
                    unit: if id == "sensor.temperature" {
                        "°C"
                    } else {
                        ""
                    }
                    .into(),
                    brightness,
                    ..Default::default()
                })
                .collect();
            state.ha_online = true;
            match action {
                "smart-demo" => {
                    state.open(2);
                    state.focus = Target::SmartCamera("camera.front_door".into());
                }
                "smart-hide" => {
                    state.open(2);
                    state.preferences.smart_home.hidden_cameras = vec!["camera.front_door".into()];
                    state.ha_camera_menu = Some("camera.front_door".into());
                    state.focus = Target::SmartCameraHide;
                }
                "smart-detail" => {
                    state.open(2);
                    state.ha_detail = Some("light.ceiling".into());
                    state.focus = Target::SmartBrightness(0);
                }
                "smart-camera" => {
                    state.open(2);
                    state.ha_camera = Some("camera.front_door".into());
                    state.focus = Target::SmartClose;
                }
                "smart-settings" => {
                    state.open_settings();
                    state.settings_level = state::SettingsLevel::Section;
                    state.section = state::SMARTHOME_SECTION;
                    state.focus = Target::SmartShowTab;
                }
                "smart-devices" => {
                    state.open_settings();
                    state.settings_level = state::SettingsLevel::Section;
                    state.section = state::SMARTHOME_SECTION;
                    state.subpage = Some(state::Subpage::SmartSelect(0));
                    state.focus = Target::SmartBulk(0, 0);
                }
                "smart-signin" => {
                    state.preferences.smart_home.server_url.clear();
                    state.open_settings();
                    state.settings_level = state::SettingsLevel::Section;
                    state.section = state::SMARTHOME_SECTION;
                    state.subpage = Some(state::Subpage::SmartConnect);
                    state.ha_address_draft = "http://homeassistant.local:8123".into();
                    state.ha_servers = vec![smart_home::DiscoveredServer {
                        name: "Home".into(),
                        url: "http://homeassistant.local:8123".into(),
                        version: "2026.10.2".into(),
                        ..Default::default()
                    }];
                    state.ha_qr = smart_home::qr_matrix(
                        "http://homeassistant.local:8123/auth/authorize?demo",
                    );
                    state.ha_fallback_qr =
                        smart_home::qr_matrix("http://192.168.1.206:47821/token?n=demo");
                    state.ha_auth_status = "Waiting for sign-in…".into();
                    state.focus = Target::SmartServer(0);
                }
                "smart-connect" => {
                    state.open_settings();
                    state.settings_level = state::SettingsLevel::Section;
                    state.section = state::SMARTHOME_SECTION;
                    state.subpage = Some(state::Subpage::SmartConnect);
                    state.ha_address_draft = "http://homeassistant.local:8123".into();
                    state.focus = Target::SmartAddress;
                }
                _ => {}
            }
            state.dirty = true;
            vec![]
        }
        "home" => {
            state.open(0);
            vec![]
        }
        "apps" => {
            state.open(1);
            vec![]
        }
        "smart" => {
            state.open(2);
            vec![]
        }
        "settings" => {
            state.open_settings();
            vec![]
        }
        "setup" => {
            state.open_setup(false);
            vec![]
        }
        "up" => state.direction(Direction::Up, controls),
        "down" => state.direction(Direction::Down, controls),
        "left" => state.direction(Direction::Left, controls),
        "right" => state.direction(Direction::Right, controls),
        "enter" => state.activate(),
        "back" => state.back(),
        "menu" => {
            state.options();
            vec![]
        }
        "hold" => state.hold(),
        "wait" => vec![],
        // Real time for time-based transitions in scripted captures: sleep:MILLISECONDS.
        action if action.starts_with("sleep:") => {
            let ms = action["sleep:".len()..]
                .parse::<u64>()
                .unwrap_or(0)
                .min(10_000);
            std::thread::sleep(Duration::from_millis(ms));
            vec![]
        }
        // What playing a title does when its player is not installed.
        action if action.starts_with("player-missing:") => {
            state.show_package(&action["player-missing:".len()..]);
            vec![]
        }
        action if action.starts_with("notice:") => {
            state.notify(&action["notice:".len()..]);
            vec![]
        }
        "error" => {
            state.error = Some("luna://org.webosbrew.hbchannel.service/exec failed".into());
            state.inventory.apps.clear();
            vec![]
        }
        action if action.starts_with("type:") => {
            let field = if state.text_input_active() {
                state.keyboard_field
            } else {
                match state.subpage {
                    _ if state.setup.is_some() => match state.focus {
                        Target::SetupName => state::TextField::Name,
                        _ => state::TextField::Location,
                    },
                    Some(state::Subpage::Greeting) => state::TextField::Name,
                    Some(state::Subpage::WeatherLocation) => state::TextField::Location,
                    Some(state::Subpage::Input(_)) => state::TextField::InputName,
                    _ if state.library.is_some() => state::TextField::Library,
                    _ => state::TextField::Apps,
                }
            };
            if !state.text_input_active() {
                state.open_keyboard(field);
            }
            state.text(&action[5..]);
            vec![]
        }
        "await-search" => vec![],
        "await-weather" => vec![],
        _ => return Err(format!("Unknown scripted action: {action}")),
    })
}

fn bitcoin_worker() -> std::sync::mpsc::Receiver<Option<String>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        loop {
            // The actual spot rate, never a synthetic placeholder.
            let response = (|| {
                let raw: String = ureq::get("https://api.coinbase.com/v2/prices/BTC-USD/spot")
                    .header("Accept", "application/json")
                    .call()
                    .ok()?
                    .body_mut()
                    .read_to_string()
                    .ok()?;
                let data: serde_json::Value = serde_json::from_str(&raw).ok()?;
                let price = data
                    .get("data")?
                    .get("amount")?
                    .as_str()?
                    .parse::<f64>()
                    .ok()?;
                if !price.is_finite() || price <= 0. {
                    return None;
                }
                let value = format!("{:.0}", price);
                let grouped = value
                    .as_bytes()
                    .rchunks(3)
                    .rev()
                    .map(|chunk| std::str::from_utf8(chunk).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(",");
                Some(grouped)
            })();
            if sender.send(response).is_err() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(300));
        }
    });
    receiver
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Splendid native: {error}");
        std::process::exit(1);
    }
}

fn compose(
    state: &mut State,
    assets: &view::Assets,
    pill: f32,
    width: f32,
    now: OffsetDateTime,
) -> view::Scene {
    let current_page = state.page;
    if current_page != state.rendered_page {
        let direction = if state.page_index()
            > match state.rendered_page {
                state::Page::Home => 0,
                state::Page::Apps => 1,
                state::Page::SmartHome => 2,
                state::Page::Settings => state.settings_nav_index(),
            } {
            1.
        } else {
            -1.
        };
        if !state.last_body.is_empty() {
            state.previous_page_layer = Some((
                std::mem::take(&mut state.last_body),
                Instant::now(),
                direction,
            ));
        }
        state.rendered_page = current_page;
        state.previous_panel_layer = None;
        state.previous_sidebar_layer = None;
        state.last_panel.clear();
        state.last_sidebar.clear();
    } else if current_page == state::Page::Settings
        && ((state.rendered_section != state.section
            && state.settings_level != state::SettingsLevel::Root)
            || state.rendered_subpage != state.subpage
            || state.rendered_settings_level != state.settings_level)
    {
        state.previous_panel_layer = None;
        state.previous_sidebar_layer = None;
        if !state.last_panel.is_empty() {
            state.previous_panel_layer = Some((
                std::mem::take(&mut state.last_panel),
                Instant::now(),
                (state.rendered_subpage != state.subpage
                    || state.rendered_settings_level != state.settings_level)
                    && state.settings_forward,
            ));
        }
        // Outgoing panel already contains its preview. No second exit animation.
        state.panel_started = Some(Instant::now());
    }
    // Preview contents alone crossfade on row focus; panel geometry never animates.
    if current_page == state::Page::Settings
        && state.rendered_settings_level == state.settings_level
        && state.rendered_subpage == state.subpage
        && state.rendered_preview_focus != state.focus
        && !matches!(state.focus, Target::Nav(_) | Target::SettingsBack)
        && !state.last_sidebar.is_empty()
    {
        state.previous_sidebar_layer =
            Some((std::mem::take(&mut state.last_sidebar), Instant::now()));
        state.previous_sidebar_key = state.last_sidebar_key;
    }
    state.rendered_preview_focus = state.focus.clone();
    state.rendered_settings_level = state.settings_level;
    state.rendered_section = state.section;
    state.rendered_subpage = state.subpage.clone();
    let overlay_open = matches!(
        state.overlay,
        Some(
            state::Overlay::Keyboard
                | state::Overlay::Options { .. }
                | state::Overlay::Running { .. }
        )
    );
    if !overlay_open && !state.last_overlay.is_empty() {
        state.previous_overlay_layer =
            Some((std::mem::take(&mut state.last_overlay), Instant::now()));
    }
    let mut scene = view::scene_with_pill(state, assets, pill, width, now);
    if !state.pointer && state.overlay.is_none() && state.reveal_focus(&scene.controls) {
        scene = view::scene_with_pill(state, assets, pill, width, now);
    }
    let (dx, dy) = state.pixel_offset(now.unix_timestamp());
    if dx != 0. || dy != 0. {
        home_care::shift_scene(&mut scene, dx, dy);
    }
    state.last_body = scene.draw[scene.body_range.clone()].to_vec();
    state.last_panel = scene.draw[scene.settings_panel_range.clone()].to_vec();
    state.last_sidebar = scene.draw[scene.settings_sidebar_range.clone()].to_vec();
    state.last_sidebar_key = scene.settings_sidebar_key;
    state.settings_art_live = scene.settings_sidebar_key != 0;
    state.last_overlay = scene.draw[scene.overlay_range.clone()].to_vec();
    scene
}

static SERVER_LINK: std::sync::OnceLock<server_link::Service> = std::sync::OnceLock::new();

/// Settings › System › Splendid as Home › Splendid server: finding runs on its own thread, the
/// root calls on the platform's.
fn server_effect(effect: Effect, platform: &Platform) {
    use platform::RemoteCall;
    match effect {
        Effect::ServerFind => SERVER_LINK.get_or_init(server_link::Service::new).find(),
        Effect::ServerPair(url) => platform.send(Request::Remote(RemoteCall::Pair(url))),
        Effect::ServerCancel => platform.send(Request::Remote(RemoteCall::Cancel)),
        Effect::ServerOff => platform.send(Request::Remote(RemoteCall::Off)),
        _ => {}
    }
}

fn server_link_tick(state: &mut State, platform: &Platform) {
    let Some(service) = SERVER_LINK.get() else {
        return;
    };
    let found: Vec<_> = service.receiver.lock().unwrap().try_iter().collect();
    for servers in found {
        for effect in state.server_found(servers) {
            server_effect(effect, platform);
        }
    }
}

/// The helper's answer to a Splendid server call.
fn server_remote(
    state: &mut State,
    platform: &Platform,
    call: platform::RemoteCall,
    result: Result<String, String>,
) {
    use platform::RemoteCall;
    match (call, result) {
        (RemoteCall::Pair(_), Ok(out)) => {
            let board = out.find('{').and_then(|start| {
                serde_json::from_str::<server_link::Board>(out[start..].trim()).ok()
            });
            match board {
                Some(board) => state.server_board(board),
                None => state.server_failed("The helper sent an unknown answer".into()),
            }
        }
        (RemoteCall::Pair(_), Err(error)) => {
            eprintln!("Splendid server pairing: {error}");
            state.server_failed(error);
        }
        (RemoteCall::Cancel, result) => {
            if let Err(error) = result {
                eprintln!("Splendid server pairing (cancel): {error}");
            }
        }
        (RemoteCall::Off, Ok(_)) => {
            if let Some(safety) = state.safety.as_mut() {
                safety.remote = Some(false);
                safety.remote_server = None;
            }
            state.notify("Disconnected. Remove this TV on the server's page too");
            if state.settings_level == state::SettingsLevel::ServerLink {
                for effect in state.server_restart() {
                    server_effect(effect, platform);
                }
            }
        }
        (RemoteCall::Off, Err(error)) => {
            eprintln!("Splendid server (off): {error}");
            state.notify(error);
        }
    }
    state.dirty = true;
}

fn jellyfin_service() -> &'static jellyfin::Service {
    static SERVICE: std::sync::OnceLock<jellyfin::Service> = std::sync::OnceLock::new();
    SERVICE.get_or_init(|| {
        let cache = if std::path::Path::new("/media/developer/uk.scoty.splendid").exists() {
            std::path::PathBuf::from("/media/developer/uk.scoty.splendid/posters")
        } else {
            std::env::temp_dir().join("splendid-posters")
        };
        jellyfin::Service::new(cache)
    })
}

/// The phone form that takes a Jellyfin server address (nothing is typed
/// with the remote): link to show as QR, checked servers, form errors.
struct JellyfinForm {
    ready: std::sync::mpsc::Receiver<Result<String, String>>,
    servers: std::sync::mpsc::Receiver<jellyfin::Server>,
    errors: std::sync::mpsc::Receiver<String>,
    canceled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
static JELLYFIN_FORM: std::sync::Mutex<Option<JellyfinForm>> = std::sync::Mutex::new(None);

fn jellyfin_form_stop() {
    if let Some(form) = JELLYFIN_FORM.lock().unwrap().take() {
        form.canceled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

fn jellyfin_form_start() {
    jellyfin_form_stop();
    let form = phone_link::Form {
        title: "Jellyfin server".into(),
        hint: "Type the address you open Jellyfin with, for example 192.168.1.20:8096".into(),
        help: None,
        fields: vec![phone_link::Field {
            label: "Server address".into(),
            name: "address".into(),
            kind: phone_link::FieldType::Text,
            max_len: 200,
            placeholder: "http://192.168.1.20:8096".into(),
        }],
        submit_label: "Connect".into(),
        success_title: "Server found".into(),
        success_message: "Look at your TV: Splendid shows a Quick Connect code.".into(),
        route: "/jellyfin".into(),
    };
    let (server_tx, servers) = std::sync::mpsc::channel();
    let (error_tx, errors) = std::sync::mpsc::channel();
    let canceled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let ready = phone_link::spawn_form(
        form,
        |fields| jellyfin::check(fields.get("address").map(String::as_str).unwrap_or("")),
        server_tx,
        error_tx,
        canceled.clone(),
    );
    *JELLYFIN_FORM.lock().unwrap() = Some(JellyfinForm {
        ready,
        servers,
        errors,
        canceled,
    });
}

/// Apply Jellyfin replies; stacks refresh with the media ones (30 min).
/// YouTube titles and thumbnails, the sign-in and the account's history as they arrive.
fn continue_tick(state: &mut State, preferences_path: &std::path::Path) {
    if !state.addon_on(addons::Addon::ContinueWatching) {
        return;
    }
    let mut changed = false;
    if state.settings_level == state::SettingsLevel::YouTubeLink
        || state.preferences.youtube.linked()
    {
        while let Ok(response) = youtube_account_service()
            .receiver
            .lock()
            .unwrap()
            .try_recv()
        {
            state.dirty = true;
            match response {
                youtube_account::Response::Code { code, url } => {
                    state.youtube_qr = phone_link::qr_matrix(&format!("{url}?user_code={code}"));
                    state.youtube_code = Some(code);
                    state.youtube_url = url;
                    state.youtube_status = Some("Waiting for you to allow it…".into());
                    state.youtube_error = false;
                }
                youtube_account::Response::Linked(account) => {
                    state.preferences.youtube = account;
                    let _ = storage::save(preferences_path, &state.preferences);
                    state.youtube_code = None;
                    state.youtube_qr.clear();
                    state.youtube_status = None;
                    if state.settings_level == state::SettingsLevel::YouTubeLink {
                        state.settings_pop(
                            state::SettingsLevel::Watching,
                            Target::WatchingRow(continue_watching::row::YOUTUBE_ACCOUNT),
                        );
                    }
                    state.notify("Signed in to YouTube".to_owned());
                    youtube_account_service().send(youtube_account::Command::History(
                        state.preferences.youtube.clone(),
                    ));
                }
                youtube_account::Response::Failed(why) => {
                    if state.settings_level == state::SettingsLevel::YouTubeLink {
                        state.youtube_status = Some(why);
                        state.youtube_error = true;
                    } else {
                        eprintln!("youtube: {why}");
                    }
                }
                youtube_account::Response::History(videos, account) => {
                    state.preferences.youtube.access_token = account.access_token;
                    state.preferences.youtube.expires = account.expires;
                    let known: Vec<(String, Option<continue_watching::VideoInfo>)> = videos
                        .iter()
                        .filter(|(v, _)| v.unfinished())
                        .take(continue_watching::PER_APP * 2)
                        .map(|(v, info)| (v.id.clone(), Some(info.clone())))
                        .collect();
                    state.continue_sources.youtube_account =
                        videos.into_iter().map(|(v, _)| v).collect();
                    youtube_info_service().send(known);
                    changed = true;
                }
            }
        }
    }
    while let Ok((id, info)) = youtube_info_service().receiver.lock().unwrap().try_recv() {
        state.continue_sources.youtube_info.insert(id, info);
        changed = true;
    }
    if changed {
        continue_watching::rebuild(state);
    }
}

fn jellyfin_tick(state: &mut State, preferences_path: &std::path::Path, platform: &Platform) {
    let mut found = vec![];
    if let Some(form) = JELLYFIN_FORM.lock().unwrap().as_ref() {
        while let Ok(ready) = form.ready.try_recv() {
            state.dirty = true;
            match ready {
                Ok(link) => {
                    state.jellyfin_qr = phone_link::qr_matrix(&link);
                    state.jellyfin_qr_caption = (
                        "Scan with your phone".into(),
                        "Type your Jellyfin server address there".into(),
                    );
                }
                Err(error) => {
                    state.jellyfin_error = true;
                    state.jellyfin_status = Some(error);
                }
            }
        }
        while let Ok(error) = form.errors.try_recv() {
            state.jellyfin_status = Some(error);
            state.dirty = true;
        }
        while let Ok(server) = form.servers.try_recv() {
            found.push(server);
        }
    }
    for server in found {
        jellyfin_form_stop();
        let address = server.address.clone();
        if !state.jellyfin_servers.iter().any(|s| s.address == address) {
            state.jellyfin_servers.insert(0, server);
        }
        if state.settings_level == state::SettingsLevel::JellyfinLink {
            let effects = state.jellyfin_connect(address);
            for effect in effects {
                if let Effect::JellyfinConnect(address) = effect {
                    jellyfin_service().send(jellyfin::Command::Connect {
                        address,
                        device_id: jellyfin_device_id(state),
                    });
                }
            }
            state.focus = Target::JellyfinServer(0);
        }
    }
    while let Ok(response) = jellyfin_service().receiver.lock().unwrap().try_recv() {
        state.dirty = true;
        let linking = state.settings_level == state::SettingsLevel::JellyfinLink;
        match response {
            jellyfin::Response::Servers(list) => {
                for server in list {
                    if !state
                        .jellyfin_servers
                        .iter()
                        .any(|s| s.address == server.address)
                    {
                        state.jellyfin_servers.push(server);
                    }
                }
                if !linking || state.jellyfin_phone || state.jellyfin_selected.is_some() {
                    continue;
                }
                if let Some(first) = state.jellyfin_servers.first() {
                    let address = first.address.clone();
                    state.jellyfin_connect(address.clone());
                    jellyfin_service().send(jellyfin::Command::Connect {
                        address,
                        device_id: jellyfin_device_id(state),
                    });
                } else {
                    // Nothing answered: the phone form opens by itself.
                    state.jellyfin_phone = true;
                    state.jellyfin_status =
                        Some("No server found. Scan the QR and type its address".into());
                    jellyfin_form_start();
                }
            }
            jellyfin::Response::Code { code, address } => {
                if state.jellyfin_selected.as_deref() == Some(address.as_str()) {
                    state.jellyfin_code = Some(code);
                    state.jellyfin_error = false;
                    state.jellyfin_status = Some("Waiting for approval…".into());
                }
            }
            jellyfin::Response::PlayFailed(message) => {
                state.launching = false;
                state.notify(message);
            }
            // Linking, title pages and albums; a Play waiting meanwhile is left alone.
            jellyfin::Response::Failed(message) => {
                if state.movie.as_ref().is_some_and(|m| m.detail.is_none()) {
                    state.notify(message.clone());
                }
                if linking {
                    state.jellyfin_error = true;
                    state.jellyfin_code = None;
                    state.jellyfin_status = Some(message);
                }
            }
            jellyfin::Response::Linked(link) => {
                state.jellyfin_linked(link);
                let _ = storage::save(preferences_path, &state.preferences);
                state.notify(format!(
                    "Jellyfin connected as {}",
                    state.preferences.jellyfin.user_name
                ));
                stacks_refresh(state);
                jellyfin_service()
                    .send(jellyfin::Command::Views(state.preferences.jellyfin.clone()));
            }
            jellyfin::Response::Items(index, collection, items) => {
                // A late reply for a row that has since moved, changed or signed out is dropped.
                if state.preferences.jellyfin.linked()
                    && stacks::row_is(state, index, "jellyfin", &collection)
                {
                    state.sync_stack_items();
                    state.stack_items[index] = items;
                }
            }
            jellyfin::Response::Views(views) => state.jellyfin_views = views,
            jellyfin::Response::Details(detail) => state.media_detail(*detail),
            jellyfin::Response::Album(album) => state.album_details(*album),
            jellyfin::Response::Continue(items) => {
                state.continue_sources.jellyfin = items;
                continue_watching::rebuild(state);
            }
            jellyfin::Response::Play(mut request) => {
                state.launching = false;
                // Albums play in the background; the album card stays open.
                if let Some(music) = request.music.take() {
                    let id = request.item_id.unwrap_or(0);
                    let cover = state.album.as_ref().filter(|c| c.id == id).and_then(|c| {
                        c.album
                            .as_ref()
                            .and_then(|a| a.cover.clone())
                            .or_else(|| c.poster.clone())
                    });
                    state.music.start(id, music, cover);
                    state.dirty = true;
                    continue;
                }
                if let Some(card) = state.movie.as_ref() {
                    request.poster = card
                        .detail
                        .as_ref()
                        .and_then(|d| d.backdrop.clone())
                        .or_else(|| card.poster.clone());
                }
                match request.sanitize() {
                    Ok(request) => open_player(state, platform, request),
                    Err(error) => state.notify(error),
                }
            }
        }
    }
}

fn plex_service() -> &'static plex::Service {
    static SERVICE: std::sync::OnceLock<plex::Service> = std::sync::OnceLock::new();
    SERVICE.get_or_init(|| {
        let cache = if std::path::Path::new("/media/developer/uk.scoty.splendid").exists() {
            std::path::PathBuf::from("/media/developer/uk.scoty.splendid/posters")
        } else {
            std::env::temp_dir().join("splendid-posters")
        };
        plex::Service::new(cache)
    })
}

/// Apply Plex replies; stacks refresh with the media ones (30 min).
fn plex_tick(state: &mut State, preferences_path: &std::path::Path, platform: &Platform) {
    while let Ok(response) = plex_service().receiver.lock().unwrap().try_recv() {
        state.dirty = true;
        let linking = state.settings_level == state::SettingsLevel::PlexLink;
        match response {
            plex::Response::Code { code, qr } => {
                state.plex_code = Some(code);
                state.plex_qr = phone_link::qr_matrix(&qr);
                state.plex_error = false;
                state.plex_status = Some("Waiting for sign-in…".into());
            }
            plex::Response::PlayFailed(message) => {
                state.launching = false;
                state.notify(message);
            }
            // Linking, title pages and albums; a Play waiting meanwhile is left alone.
            plex::Response::Failed(message) => {
                if state.movie.as_ref().is_some_and(|m| m.detail.is_none()) {
                    state.notify(message.clone());
                }
                if linking {
                    state.plex_error = true;
                    state.plex_code = None;
                    state.plex_status = Some(message);
                }
            }
            plex::Response::Linked(link) => {
                state.preferences.plex = link;
                state.plex_code = None;
                state.plex_status = None;
                state.plex_qr.clear();
                for collection in ["ondeck", "recent"] {
                    let mut stack = stacks::StackConfig {
                        source: "plex".into(),
                        collection: collection.into(),
                        ..Default::default()
                    };
                    stack.name = stacks::row_title(&stack);
                    state.preferences.stacks.push(stack);
                    state.sync_stack_items();
                }
                let _ = storage::save(preferences_path, &state.preferences);
                if linking {
                    let i = state.preferences.stacks.len() - 2;
                    state.server_linked(i);
                }
                state.notify(format!(
                    "Plex connected: {}",
                    state.preferences.plex.server_name
                ));
                stacks_refresh(state);
                plex_service().send(plex::Command::Views(state.preferences.plex.clone()));
            }
            plex::Response::Items(index, collection, items) => {
                // A late reply for a row that has since moved, changed or signed out is dropped.
                if state.preferences.plex.linked()
                    && stacks::row_is(state, index, "plex", &collection)
                {
                    state.sync_stack_items();
                    state.stack_items[index] = items;
                }
            }
            plex::Response::Views(views) => state.plex_views = views,
            plex::Response::Details(detail) => state.media_detail(*detail),
            plex::Response::Continue(items) => {
                state.continue_sources.plex = items;
                continue_watching::rebuild(state);
            }
            plex::Response::Play(mut request) => {
                state.launching = false;
                if let Some(card) = state.movie.as_ref() {
                    request.poster = card
                        .detail
                        .as_ref()
                        .and_then(|d| d.backdrop.clone())
                        .or_else(|| card.poster.clone());
                }
                match request.sanitize() {
                    Ok(request) => open_player(state, platform, request),
                    Err(error) => state.notify(error),
                }
            }
        }
    }
}

fn jellyfin_device_id(state: &mut State) -> String {
    if state.preferences.jellyfin.device_id.is_empty() {
        state.preferences.jellyfin.device_id = phone_link::random_hex()[..32].to_owned();
    }
    state.preferences.jellyfin.device_id.clone()
}

/// The open Library page: apply its replies, ask for the next page and for
/// the posters around the screen.
fn library_tick(state: &mut State, preferences_path: &std::path::Path) {
    if state.library.is_none() {
        return;
    }
    for reply in library::poll() {
        if state.library_reply(reply) {
            let _ = storage::save(preferences_path, &state.preferences);
        }
    }
    for command in state.library_requests() {
        library::send(command);
    }
    state.library_posters();
}

/// A fresh read of the players: says when an install finished or failed.
fn packages_updated(state: &mut State, mut packages: packages::Packages) {
    // Until the helper's first report, keep showing the install as started.
    if let Some((id, at)) = &state.package_started {
        if packages.progress.contains_key(id) || at.elapsed() >= Duration::from_secs(20) {
            state.package_started = None;
        } else {
            packages.started(id);
        }
    }
    for package in &packages.catalog {
        let before = state.packages.progress.get(&package.id);
        let after = packages.progress.get(&package.id);
        let was_busy =
            before.is_some_and(|p| matches!(p.state.as_str(), "downloading" | "installing"));
        match after.map(|p| (p.state.as_str(), p)) {
            Some(("installed", _)) if was_busy => {
                state.notify(format!("{} is installed", package.title));
            }
            Some(("error", p)) if was_busy => {
                state.notify(format!(
                    "{}: {}",
                    package.title,
                    p.error.as_deref().unwrap_or("the install failed")
                ));
            }
            _ => {}
        }
    }
    if packages != state.packages {
        state.packages = packages;
        state.dirty = true;
    }
}

/// Plays a request: on the TV in the web player app (the TV's own web video
/// element, as media X uses), elsewhere in the built-in preview.
fn open_player(state: &mut State, platform: &Platform, request: player::OpenRequest) {
    if platform.webos {
        state.launching = true;
        state.web_player_item = request.item_id;
        let choice = state.preferences.playback.player;
        let native = (choice != playback::PlayerChoice::Web)
            .then(|| native_player_params(state, &request))
            .flatten();
        platform.send(Request::Player {
            native,
            web: web_player_params(state, &request),
            require_native: choice == playback::PlayerChoice::Native,
        });
        return;
    }
    state.playback = Some(player::Session::new(request.clone()));
    state.focus = Target::PlayerToggle;
    player_backend::send(player::Command::Open(Box::new(request)));
    state.dirty = true;
}

/// The accent as the players take it: two colours, the kind, and ink that reads on it.
fn player_accent(state: &State) -> serde_json::Value {
    let (a, b) = state.accent_colors();
    let gradient = state.preferences.accent.kind == "gradient";
    let ink = view::contrast_text_for_accent(a, if gradient { b } else { a });
    serde_json::json!({
        "a": format!("#{a:06x}"),
        "b": format!("#{:06x}", if gradient { b } else { a }),
        "kind": if gradient { "gradient" } else { "solid" },
        "ink": if ink[0] > 0.5 { "#ffffff" } else { "#121519" },
    })
}

/// Launch parameters for Splendid Player (uk.scoty.splendid.player): the Jellyfin item, the
/// signed-in server and user, where to start, the accent and the skip choices. Only Jellyfin
/// video goes there; everything else (Plex, music, YouTube) stays with the web player. Holds the
/// token; never logged.
fn native_player_params(state: &State, request: &player::OpenRequest) -> Option<serde_json::Value> {
    let report = request.report.as_ref()?;
    if report.service != "jellyfin" || request.music.is_some() || report.user_id.is_empty() {
        return None;
    }
    Some(serde_json::json!({
        "splendid": 1,
        "server": report.base,
        "userId": report.user_id,
        "token": report.token,
        "deviceId": report.device_id,
        "itemId": report.item,
        "mediaSourceId": report.source,
        "positionMs": request.resume_ms,
        "accent": player_accent(state),
        "skip": state.preferences.playback.skip_params(),
        "returnTo": "uk.scoty.splendid",
    }))
}

/// Launch parameters for uk.scoty.splendid.webplayer. Holds signed URLs and the token;
/// never logged.
fn web_player_params(state: &State, request: &player::OpenRequest) -> serde_json::Value {
    let (a, b) = state.accent_colors();
    let gradient = state.preferences.accent.kind == "gradient";
    let ink = view::contrast_text_for_accent(a, if gradient { b } else { a });
    let hex = |v: u32| format!("#{v:06x}");
    let ink = if ink[0] > 0.5 { "#ffffff" } else { "#121519" };
    let episode = |e: Option<(i64, i64)>| {
        e.map(|(season, number)| serde_json::json!({"season": season, "number": number}))
    };
    let tracks: Vec<_> = request
        .subtitles
        .iter()
        .map(|t| serde_json::json!({"name": t.name, "url": t.url}))
        .collect();
    let qualities: Vec<_> = request
        .qualities
        .iter()
        .map(|q| serde_json::json!({"name": q.name, "url": q.url}))
        .collect();
    let quality = request
        .qualities
        .iter()
        .position(|q| q.url.as_deref() == Some(request.url.as_str()))
        .unwrap_or(0);
    // Series titles carry " · S1E2"; the player shows the episode line instead.
    let title = request.title.split(" · S").next().unwrap_or(&request.title);
    serde_json::json!({
        "url": request.url,
        "title": title,
        "source": match request.source {
            player::Source::Series => "series",
            player::Source::Movie => "movie",
            player::Source::Youtube => "youtube",
            player::Source::Local => "local",
        },
        "episodeLine": request.episode_line,
        "resumeMs": request.resume_ms,
        "durationMs": request.duration_ms,
        "audio": request.audio.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
        "subtitles": tracks,
        "subtitle": request.selected_subtitle.map_or(-1, |i| i as i64),
        "qualities": qualities,
        "quality": quality,
        "id": request.item_id,
        "prev": episode(request.prev_episode),
        "next": episode(request.next_episode),
        "report": request.report.as_ref().map(|r| serde_json::json!({
            "service": r.service,
            "base": r.base,
            "token": r.token,
            "deviceId": r.device_id,
            "userId": r.user_id,
            "version": env!("CARGO_PKG_VERSION"),
            "item": r.item,
            "source": r.source,
            "session": r.session,
            "episodes": r.episodes.iter().map(|e| serde_json::json!({
                "season": e.season,
                "number": e.number,
                "item": e.item,
                "url": e.url,
                "line": e.line,
            })).collect::<Vec<_>>(),
        })),
        "music": request.music.as_ref().map(|m| serde_json::json!({
            "album": m.album,
            "artist": m.artist,
            "year": m.year,
            "cover": m.cover,
            "start": m.start,
            "shuffle": m.shuffle,
            "songs": m.songs.iter().map(|s| serde_json::json!({
                "title": s.title,
                "artist": s.artist,
                "url": s.url,
                "item": s.item,
                "ms": s.ms,
            })).collect::<Vec<_>>(),
        })),
        "skip": state.preferences.playback.skip_params(),
        "accentA": hex(a),
        "accentB": hex(if gradient { b } else { a }),
        "accentKind": if gradient { "gradient" } else { "solid" },
        "accentInk": ink,
    })
}

fn youtube_account_service() -> &'static youtube_account::Service {
    static SERVICE: std::sync::OnceLock<youtube_account::Service> = std::sync::OnceLock::new();
    SERVICE.get_or_init(youtube_account::Service::new)
}

fn youtube_info_service() -> &'static continue_watching::InfoService {
    static SERVICE: std::sync::OnceLock<continue_watching::InfoService> =
        std::sync::OnceLock::new();
    SERVICE.get_or_init(|| {
        let cache = if std::path::Path::new("/media/developer/uk.scoty.splendid").exists() {
            std::path::PathBuf::from("/media/developer/uk.scoty.splendid/posters")
        } else {
            std::env::temp_dir().join("splendid-posters")
        };
        continue_watching::InfoService::new(cache)
    })
}

/// Continue watching: the helper's YouTube record is read again when it changed, looked at every
/// few seconds while Splendid is on screen (a look is one `stat`).
fn continue_recheck(state: &mut State, at: &mut Option<Instant>, visible: bool) {
    if !visible
        || !state.addon_on(addons::Addon::ContinueWatching)
        || at.is_some_and(|t| t.elapsed() < continue_watching::RECHECK)
    {
        return;
    }
    *at = Some(Instant::now());
    let dir = continue_watching::state_dir(cfg!(feature = "webos"));
    if continue_watching::recheck(state, dir.as_deref()) {
        let videos = &state.continue_sources.youtube_local;
        eprintln!(
            "Continue watching: the helper's YouTube record changed ({} videos, {} unfinished)",
            videos.len(),
            videos.iter().filter(|v| v.unfinished()).count()
        );
        youtube_info_service().send(continue_watching::missing_info(state));
    }
}

/// Continue watching: the YouTube videos the root helper recorded, the servers' unfinished
/// titles and YouTube titles still unknown; the row is rebuilt as each arrives.
fn continue_refresh(state: &mut State) {
    let dir = continue_watching::state_dir(cfg!(feature = "webos"));
    if !state.addon_on(addons::Addon::ContinueWatching) {
        state.continue_items.clear();
        state.continue_meta.clear();
        return;
    }
    continue_watching::load_youtube(&mut state.continue_sources, dir.as_deref());
    if state.preferences.jellyfin.linked() && state.addon_on(addons::Addon::Jellyfin) {
        jellyfin_service().send(jellyfin::Command::Continue(
            state.preferences.jellyfin.clone(),
        ));
    }
    if state.preferences.plex.linked() && state.addon_on(addons::Addon::Plex) {
        plex_service().send(plex::Command::Continue(state.preferences.plex.clone()));
    }
    if state.preferences.youtube.linked() {
        youtube_account_service().send(youtube_account::Command::History(
            state.preferences.youtube.clone(),
        ));
    }
    youtube_info_service().send(continue_watching::missing_info(state));
    continue_watching::rebuild(state);
}

/// The root helper records the app in front only while Continue watching is on: off leaves a
/// flag in its inbox.
fn continue_flag(state: &State) {
    let Some(inbox) = safety_link::run_dir(cfg!(feature = "webos")).map(|d| d.join("inbox")) else {
        return;
    };
    let flag = inbox.join("played-off");
    if state.addon_on(addons::Addon::ContinueWatching) {
        let _ = std::fs::remove_file(flag);
    } else if inbox.is_dir() {
        let _ = safety_link::write_inbox(&flag, "");
    }
}

/// Ready apps: the root helper keeps the last apps used loaded (helper/src/warmup.rs) as the
/// launcher asks in its inbox. Written when it changes: a choice, the favourites, the app list.
fn ready_flag(state: &State) {
    let Some(inbox) = safety_link::run_dir(cfg!(feature = "webos")).map(|d| d.join("inbox")) else {
        return;
    };
    let plan = home_care::ready_plan(state);
    let path = inbox.join("warmup");
    if inbox.is_dir() && std::fs::read(&path).ok().as_deref() != Some(plan.as_bytes()) {
        let _ = safety_link::write_inbox(&path, &plan);
    }
}

fn stacks_refresh(state: &mut State) {
    continue_refresh(state);
    if state.preferences.plex.linked() && state.addon_on(addons::Addon::Plex) {
        let wanted = state
            .preferences
            .stacks
            .iter()
            .enumerate()
            .filter(|(_, s)| s.source == "plex")
            .map(|(i, s)| (i, s.collection.clone()))
            .collect::<Vec<_>>();
        if !wanted.is_empty() {
            plex_service().send(plex::Command::Fetch(state.preferences.plex.clone(), wanted));
        }
    }
    if state.preferences.jellyfin.linked() && state.addon_on(addons::Addon::Jellyfin) {
        let wanted = state
            .preferences
            .stacks
            .iter()
            .enumerate()
            .filter(|(_, s)| s.source == "jellyfin")
            .map(|(i, s)| (i, s.collection.clone()))
            .collect::<Vec<_>>();
        if !wanted.is_empty() {
            jellyfin_service().send(jellyfin::Command::Fetch(
                state.preferences.jellyfin.clone(),
                wanted,
            ));
        }
    }
}

/// TV status every 5 s while a TV status widget is on Home or Settings › System is open.
fn telemetry_tick(
    state: &mut State,
    reader: &mut safety_link::TelemetryReader,
    at: &mut Option<Instant>,
    visible: bool,
) {
    let wanted = visible
        && state.addon_on(addons::Addon::Telemetry)
        && ((state.page == state::Page::Home
            && state.preferences.widgets.uses(widgets::Kind::Telemetry))
            || (state.page == state::Page::Settings && state.section == state::SYSTEM_SECTION));
    if !wanted || at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
        return;
    }
    *at = Some(Instant::now());
    let run = safety_link::run_dir(cfg!(feature = "webos"));
    if let Some(t) = reader.read(run.as_deref()) {
        if let Some(cpu) = t.cpu_percent {
            state.telemetry_cpu.push_back(cpu as f64);
            while state.telemetry_cpu.len() > 60 {
                state.telemetry_cpu.pop_front();
            }
        }
        state.telemetry = Some(t);
        state.dirty = true;
    }
}

fn weather_tick(
    state: &mut State,
    service: &weather_service::Service,
    visible: bool,
    preferences_path: &std::path::Path,
) {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let weather_on = state.addon_on(addons::Addon::Weather);
    let (command, changed) = state.weather.sync(
        &state.preferences,
        weather_on && visible && state.page == state::Page::Home,
        now,
    );
    state.dirty |= changed;
    service.generations(state.weather.generations());
    if let Some(command) = command {
        service.send(command);
    }
    while let Ok(response) = service.receiver.try_recv() {
        match response {
            weather_service::Response::Search { id, result } => {
                state.dirty |= state.weather.accept_search(id, result)
            }
            weather_service::Response::Forecast { id, key, result } => {
                let (changed, command) = state.weather.accept_forecast(id, &key, result, now);
                state.dirty |= changed;
                if let Some(command) = command {
                    service.send(command);
                }
            }
        }
    }
    let weather = if state.preferences.show_weather {
        state
            .preferences
            .weather_location
            .as_ref()
            .and_then(|place| {
                state
                    .weather
                    .cache
                    .as_ref()
                    .filter(|cache| cache.key == place.key())
                    .map(|cache| (cache.reading, cache.updated_at))
            })
    } else {
        None
    };
    let local =
        time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let previous_phrase = state.rude_weather.current.clone();
    let saved = state.rude_weather.sync(
        &mut state.preferences,
        weather,
        now,
        local.date().to_julian_day(),
        local.hour(),
    );
    state.dirty |= previous_phrase != state.rude_weather.current;
    if saved {
        let _ = storage::save(preferences_path, &state.preferences);
        state.dirty = true;
    }
}

/// Scripted pointer drag steps: mdown:x:y, mmove:x:y, mup:x:y.
fn scripted_pointer(
    sdl: &sdl2::Sdl,
    window: &sdl2::video::Window,
    kind: &str,
    position: &str,
) -> Result<(), String> {
    let coordinates: Vec<f32> = position
        .split(':')
        .map(|value| value.parse::<f32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let [x, y] = coordinates.as_slice() else {
        return Err("pointer: expects logical x:y coordinates".into());
    };
    let (w, h) = window.size();
    let scale = (w as f32 / 1920.).min(h as f32 / 1080.);
    let x = (x * scale + (w as f32 - 1920. * scale) / 2.).round() as i32;
    let y = (y * scale + (h as f32 - 1080. * scale) / 2.).round() as i32;
    let window_id = window.id();
    let event = match kind {
        "mdown" => Event::MouseButtonDown {
            timestamp: 0,
            window_id,
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
        "mup" => Event::MouseButtonUp {
            timestamp: 0,
            window_id,
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
        _ => Event::MouseMotion {
            timestamp: 0,
            window_id,
            which: SCRIPT_POINTER,
            mousestate: sdl2::mouse::MouseState::from_sdl_state(1),
            x,
            y,
            xrel: 0,
            yrel: 0,
        },
    };
    sdl.event()?.push_event(event)?;
    Ok(())
}

/// How far the page scrolls: to the lowest control, or to the real end of
/// the content when rows below the screen register no controls yet.
fn page_scroll_max(scene: &view::Scene, state: &state::State) -> f32 {
    let controls = scene
        .controls
        .iter()
        .filter(|c| c.scrollable)
        .map(|c| c.rect.y + c.rect.h + state.scroll - state.focus_bottom())
        .fold(0., f32::max);
    let content = if scene.page_bottom > 0. {
        scene.page_bottom + state.scroll - state.focus_bottom()
    } else {
        0.
    };
    controls.max(content)
}

fn scripted_click(
    sdl: &sdl2::Sdl,
    window: &sdl2::video::Window,
    position: &str,
) -> Result<(), String> {
    let coordinates: Vec<f32> = position
        .split(':')
        .map(|value| value.parse::<f32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let [x, y] = coordinates.as_slice() else {
        return Err("click: expects logical x:y coordinates".into());
    };
    if !x.is_finite() || !y.is_finite() {
        return Err("Pointer coordinates must be finite".into());
    }
    let (w, h) = window.size();
    let scale = (w as f32 / 1920.).min(h as f32 / 1080.);
    let x = (x * scale + (w as f32 - 1920. * scale) / 2.).round() as i32;
    let y = (y * scale + (h as f32 - 1080. * scale) / 2.).round() as i32;
    let events = sdl.event()?;
    for event in [
        Event::MouseButtonDown {
            timestamp: 0,
            window_id: window.id(),
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
        Event::MouseButtonUp {
            timestamp: 0,
            window_id: window.id(),
            which: SCRIPT_POINTER,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x,
            y,
        },
    ] {
        events.push_event(event)?;
    }
    Ok(())
}

/// (visible, fullscreen camera, live cameras, hidden cameras) last sent to Smart Home.
type HaView = (bool, Option<String>, Vec<String>, Vec<String>, bool);

/// Test switch for timing Home at another edge smoothing (MSAA) level, never set in a normal
/// run: `SPLENDID_MSAA=4|2|0`, or on the TV the first line of `msaa-test` in the app's developer
/// folder. Anything else is noted and ignored.
fn smoothing_test(webos: bool) -> Option<u8> {
    let text = match std::env::var_os("SPLENDID_MSAA") {
        Some(value) => value.to_string_lossy().into_owned(),
        None if webos => {
            std::fs::read_to_string("/media/developer/uk.scoty.splendid/msaa-test").ok()?
        }
        None => return None,
    };
    let text = text.lines().next().unwrap_or_default().trim();
    match text.parse() {
        Ok(samples @ (4 | 2 | 0)) => Some(samples),
        _ => {
            eprintln!("Splendid smoothing test: {text:?} ignored, use 4, 2 or 0");
            None
        }
    }
}

/// Test switch for timing icons without their one-pixel soft rim, never set in a normal run:
/// `SPLENDID_ICON_RIM=off`, or on the TV the first line of `icon-rim-test` in the app's developer
/// folder. Anything else is noted and ignored. With MSAA, icons then draw only their fill, as
/// text does; without it the rim is their only smoothing and stays.
fn icon_rim_test(webos: bool) -> bool {
    let text = match std::env::var_os("SPLENDID_ICON_RIM") {
        Some(value) => value.to_string_lossy().into_owned(),
        None if webos => {
            match std::fs::read_to_string("/media/developer/uk.scoty.splendid/icon-rim-test") {
                Ok(text) => text,
                Err(_) => return false,
            }
        }
        None => return false,
    };
    let text = text.lines().next().unwrap_or_default().trim();
    if text == "off" {
        return true;
    }
    eprintln!("Splendid icon rim test: {text:?} ignored, use off");
    false
}

/// The MSAA sample counts to try, best first. `asked` is the test switch above.
fn smoothing_order(four_k_on_tv: bool, asked: Option<u8>) -> &'static [u8] {
    // Prefer true sample coverage of intact glyph outlines. Some TV EGL stacks
    // have fewer configurations, so retain a usable non-MSAA fallback.
    // A 4K 4x-MSAA color buffer is too expensive on C1/Mali-G51.
    // Glyphs still use native vector outlines and shader fringe AA at 1:1 resolution.
    if four_k_on_tv {
        return &[0];
    }
    match asked {
        Some(2) => &[2, 0],
        Some(0) => &[0],
        _ => &[4, 2, 0],
    }
}

fn run() -> Result<(), String> {
    let startup = Instant::now();
    let mut options = Options::parse()?;
    let webos = cfg!(feature = "webos");
    // On the TV, and on a desktop with SPLENDID_STARTUP_LOG set (to compare starts).
    let startup_log = webos || std::env::var_os("SPLENDID_STARTUP_LOG").is_some();
    let startup_stage = |stage: &str| {
        if startup_log {
            eprintln!(
                "Splendid startup: {stage} after {} ms",
                startup.elapsed().as_millis()
            );
        }
    };
    if !webos && std::path::Path::new("/etc/starfish-release").exists() {
        return Err("This desktop build cannot run on a TV. Build with --features webos.".into());
    }
    if webos {
        if options.webos_home {
            lifecycle::catch_relaunch();
        }
        // Before any thread starts, so every thread inherits it.
        lifecycle::raise_priority();
        if !options.webos_home && platform::redirect_to_home()? {
            return Ok(());
        }
        // stderr goes to the launcher log from here on, so the log also has what happens before
        // the safety net starts: which settings folder was chosen ("Splendid persistent
        // storage:"), settings that had to be recovered, asset problems.
        safety_link::capture_log(safety_link::run_dir(webos).as_deref());
        let surface_id = if options.webos_home {
            platform::HOME_ID
        } else {
            platform::APP_ID
        };
        // SDL-webOS reads APPID for its shell surface and getenv (not a hint)
        // for WMCLASS. Set these before video init and before starting workers.
        // SAFETY: startup is still single-threaded here.
        unsafe {
            std::env::set_var("APPID", surface_id);
            std::env::set_var("SDL_VIDEO_WAYLAND_WMCLASS", surface_id);
        }
        eprintln!("Splendid webOS surface: {surface_id}");
        sdl2::hint::set("SDL_WEBOS_ACCESS_POLICY_KEYS_BACK", "true");
        // Splendid registers with SAM itself (lifecycle.rs): SDL's own registration needs
        // getAppInfo, which webOS 11 refuses to Homebrew-installed apps.
        sdl2::hint::set("SDL_WEBOS_REGISTER_APP", "false");
    }
    // Resolve the local offset before artwork, HTTP or platform workers start.
    let local_offset = OffsetDateTime::now_local()
        .map(|now| now.offset())
        .unwrap_or(time::UtcOffset::UTC);
    let root = options.assets.clone().unwrap_or_else(|| {
        if webos {
            std::env::current_exe()
                .unwrap_or_default()
                .with_file_name("assets")
        } else {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".build/assets")
        }
    });
    let assets = view::Assets::load(root, webos)?;
    startup_stage("asset metadata");
    let default_preferences = options
        .preferences
        .clone()
        .map(Ok)
        .unwrap_or_else(|| storage::default_path(webos))?;
    let preferences_path = if options.test_extra_apps > 0 && options.preferences.is_none() {
        default_preferences.with_file_name("scroll-preview-preferences.json")
    } else {
        default_preferences.clone()
    };
    // Started as Home just after Splendid was made Home in a copy opened as an app: what that
    // copy saved, handed over by the root helper (it may have saved where this one can't see).
    if webos
        && options.webos_home
        && let Some(run) = safety_link::run_dir(webos)
        && let Some(outcome) = storage::take_hand_over(&run.join("hand-over"), &preferences_path)
    {
        eprintln!("Splendid settings hand-over: {outcome}");
    }
    // Start the preview with the user's current choices, but keep test favorites
    // and hidden placeholders out of their normal preferences file.
    let (initial_preferences, preferences_note) = if options.test_extra_apps > 0
        && options.preferences.is_none()
        && !preferences_path.exists()
    {
        storage::load_or_recover(&default_preferences)
    } else {
        storage::load_or_recover(&preferences_path)
    };
    let mut state = State::new(initial_preferences);
    state.as_home = webos && options.webos_home;
    if let Some(note) = preferences_note {
        state.notify(note);
    }
    // The safety net: run directory and safe start after repeated crashes (the log is captured
    // at the start of run).
    let run_dir = safety_link::run_dir(webos);
    if webos && options.webos_home {
        safety_link::announce_relaunch_signal(run_dir.as_deref());
    }
    state.safe_start = safety_link::degraded(run_dir.as_deref());
    if state.safe_start {
        state.notify(
            "Safe start after repeated crashes: add-ons are paused. Settings › System › Splendid as Home",
        );
    }
    // What the root helper says, before the setup decides which steps it has (Splendid as Home
    // and privacy need the helper); the loop reads it again every 2 s.
    state.safety = safety_link::read_status(run_dir.as_deref());
    // First start (no settings file yet): the setup opens over Home, where it was left when it
    // was left unfinished (Splendid as Home chosen in a copy opened as an app: here, after that
    // step). Not in a safe start, so a setup that crashed can't keep Home away. A scripted run
    // starts from a known Home instead; its `setup` action opens it.
    let mut setup_effects = vec![];
    if state.preferences.setup_pending && options.script.is_empty() && !state.safe_start {
        setup_effects = state.resume_setup();
        eprintln!(
            "Splendid setup: {}",
            match (&state.setup, state.preferences.setup_pending) {
                (Some(setup), _) => format!("opens at {}", setup.step.key()),
                (None, false) => "every step was answered: done".into(),
                (None, true) => "not opened".into(),
            }
        );
    }
    let mut heartbeat = safety_link::Heartbeat::new(run_dir.clone());
    // A first beat before the window and GL context: a launcher that dies while they start is
    // still named, though it may come and go between two of the supervisor's process scans.
    heartbeat.tick(0, true);
    let mut telemetry_reader = safety_link::TelemetryReader::default();
    let mut remote_at: Option<Instant> = None;
    let mut privacy_at: Option<Instant> = None;
    let mut unwanted_at: Option<Instant> = None;
    let mut game_at: Option<Instant> = None;
    let mut screen_time_at: Option<Instant> = None;
    let mut telemetry_at: Option<Instant> = None;
    let mut safety_at: Option<Instant> = None;
    let mut youtube_at: Option<Instant> = None;
    let mut remote_settings = shared_settings::Remote::default();
    #[cfg(debug_assertions)]
    if std::env::var_os("SPLENDID_STACK_PREVIEW").is_some() && state.preferences.stacks.is_empty() {
        state.preferences.stacks.push(stacks::StackConfig {
            name: "Continue Watching".into(),
            source: "jellyfin".into(),
            ..Default::default()
        });
        state.stack_items.push(vec![
            stacks::StackItem {
                title: "Sample film".into(),
                id: 1,
                poster: None,
            },
            stacks::StackItem {
                title: "Sample series".into(),
                id: 2,
                poster: None,
            },
        ]);
    }
    // Desktop QA of the Plex sign-in: SPLENDID_PLEX_PREVIEW=code|error.
    #[cfg(debug_assertions)]
    if let Ok(stage) = std::env::var("SPLENDID_PLEX_PREVIEW") {
        state.page = state::Page::Settings;
        state.section = state::STACKS_SECTION;
        state.settings_level = state::SettingsLevel::PlexLink;
        state.focus = Target::PlexCancel;
        state.plex_qr = phone_link::qr_matrix("https://app.plex.tv/auth#?clientID=0&code=QDS3");
        if stage == "error" {
            state.plex_error = true;
            state.plex_status =
                Some("Signed in, but no Plex Media Server answered. Is it on?".into());
        } else {
            state.plex_code = Some("QDS3".into());
            state.plex_status = Some("Waiting for sign-in…".into());
        }
    }
    // Desktop QA of the Home mini-player: SPLENDID_MINI_PREVIEW=<cover path>[:focused button 0-5].
    #[cfg(debug_assertions)]
    if let Ok(spec) = std::env::var("SPLENDID_MINI_PREVIEW") {
        let mut parts = spec.split(':');
        let cover = parts.next().filter(|p| !p.is_empty()).map(str::to_owned);
        let focus = parts.next().and_then(|v| v.parse::<usize>().ok());
        let songs: Vec<player::MusicSong> = [
            "Ambulance (Version With Rhodes Piano And Extended Outro)",
            "Homespin Rerun",
        ]
        .iter()
        .map(|t| player::MusicSong {
            title: (*t).to_owned(),
            artist: "Luke Vibert".into(),
            url: String::new(),
            item: String::new(),
            ms: 240_000,
        })
        .collect();
        state.music.now = Some(music::NowPlaying {
            album_id: 1,
            album: "Lover's Acid".into(),
            artist: "Luke Vibert".into(),
            cover,
            order: (0..songs.len()).collect(),
            songs,
            at: 0,
            shuffle: true,
            repeat: false,
            status: music::Status::Playing,
            position: 150.,
            duration: 240.,
            error: None,
        });
        if let Some(i) = focus {
            state.focus = state::mini::ROW[i.min(5)].clone();
            state.pointer = false;
        }
    }
    // Desktop QA of the album card: SPLENDID_ALBUM_PREVIEW=<cover image path>[:focused song].
    #[cfg(debug_assertions)]
    if let Ok(spec) = std::env::var("SPLENDID_ALBUM_PREVIEW") {
        let (cover, focus) = spec.rsplit_once(':').unwrap_or((spec.as_str(), ""));
        let item = stacks::StackItem {
            id: 7,
            title: "Claro".into(),
            poster: Some(cover.to_owned()),
        };
        state.open_album(item, Target::Nav(0));
        let mut album = state::album::Album {
            id: 7,
            title: "Claro".into(),
            artist: "Brothomstates".into(),
            year: 2001,
            songs: (1..=12)
                .map(|n| state::album::Song {
                    number: n,
                    title: if n == 5 {
                        "Brothomstates Ipxen (a much longer song title than usual)".into()
                    } else {
                        format!("Song number {n}")
                    },
                    artist: "Brothomstates".into(),
                    ms: 180_000 + n as u64 * 9_000,
                })
                .collect(),
            cover: Some(cover.to_owned()),
            backdrop: None,
        };
        if std::env::var("SPLENDID_ALBUM_NOBG").is_err() {
            album.backdrop = media::poster_backdrop(
                std::path::Path::new("/tmp"),
                "splendid-album-preview-pb",
                cover,
            );
        }
        state.album_details(album);
        if let Ok(n) = focus.parse::<usize>() {
            state.focus = Target::AlbumSong(n);
            if let Some(card) = state.album.as_mut() {
                card.keep_visible(n);
            }
        }
    }
    // Desktop QA of Settings › System › Splendid as Home › Splendid server:
    // SPLENDID_SERVER_PREVIEW=search|choose|code|error|connected (connected: with SPLENDID_RUN
    // naming a folder whose status.json has "remoteServer").
    #[cfg(debug_assertions)]
    if let Ok(stage) = std::env::var("SPLENDID_SERVER_PREVIEW") {
        state.page = state::Page::Settings;
        state.settings_level = state::SettingsLevel::ServerLink;
        state.focus = Target::ServerRow(0);
        let server = |url: &str| server_link::Found {
            url: url.into(),
            version: "0.1.0".into(),
        };
        match stage.as_str() {
            "connected" => {}
            "search" => {
                state.server_link.searching = true;
                state.server_link.status = Some("Looking for your Splendid server…".into());
            }
            "choose" => {
                state.server_found(vec![
                    server("http://192.0.2.10:5299"),
                    server("http://192.0.2.11:5299"),
                ]);
            }
            "error" => {
                state.server_found(vec![]);
            }
            _ => {
                state.server_found(vec![server("http://192.0.2.10:5299")]);
                state.server_board(server_link::Board {
                    state: "waiting".into(),
                    url: "http://192.0.2.10:5299".into(),
                    code: Some("482917".into()),
                    error: None,
                    expires: 0,
                });
            }
        }
    }
    // Desktop QA of the Jellyfin sign-in: SPLENDID_JELLYFIN_PREVIEW=code|search|error|phone.
    #[cfg(debug_assertions)]
    if let Ok(stage) = std::env::var("SPLENDID_JELLYFIN_PREVIEW") {
        state.page = state::Page::Settings;
        state.section = state::STACKS_SECTION;
        state.settings_level = state::SettingsLevel::JellyfinLink;
        state.focus = Target::JellyfinServer(0);
        if stage != "search" {
            state.jellyfin_servers.push(jellyfin::Server {
                name: "Living Room".into(),
                address: "http://192.168.1.50:8096".into(),
                version: "10.11.2".into(),
            });
            state.jellyfin_connect("http://192.168.1.50:8096".into());
        }
        match stage.as_str() {
            "search" => state.jellyfin_status = Some("Searching for servers…".into()),
            "error" => {
                state.jellyfin_error = true;
                state.jellyfin_status = Some(
                    "Quick Connect is off. Turn it on in Jellyfin: Dashboard › General".into(),
                );
            }
            "phone" => {
                state.jellyfin_phone = true;
                state.jellyfin_selected = None;
                state.jellyfin_qr =
                    phone_link::qr_matrix("http://192.168.1.206:47900/jellyfin?n=0");
                state.jellyfin_qr_caption = (
                    "Scan with your phone".into(),
                    "Type your Jellyfin server address there".into(),
                );
                state.jellyfin_status = Some("Scan the QR and type the server address".into());
                state.focus = Target::JellyfinServer(1);
            }
            _ => {
                state.jellyfin_code = Some("482917".into());
                state.jellyfin_status = Some("Waiting for approval…".into());
            }
        }
    }
    // Desktop QA of the Library page    // Desktop QA of the Library page: SPLENDID_LIBRARY_PREVIEW=movies|games|albums[:focused card[:scroll]].
    #[cfg(debug_assertions)]
    if let Ok(spec) = std::env::var("SPLENDID_LIBRARY_PREVIEW") {
        let mut parts = spec.split(':');
        let kind = parts.next().unwrap_or_default();
        let games = false;
        let albums = kind == "albums";
        let focus: usize = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let scroll: f32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.);
        let images = [
            "forest.jpg",
            "dunes.jpg",
            "midnight.jpg",
            "prism.jpg",
            "northern-lights.jpg",
        ];
        let poster = |i: usize| {
            Some(
                assets
                    .root
                    .join("wallpapers")
                    .join(images[i % 5])
                    .to_string_lossy()
                    .into_owned(),
            )
        };
        state.preferences.stacks = vec![crate::stacks::StackConfig {
            name: if games { "Games" } else { "Popular Movies" }.into(),
            source: if games { "moonlight" } else { "jellyfin" }.into(),
            collection: if games {
                "all"
            } else if albums {
                "albums"
            } else {
                "popular"
            }
            .into(),
            ..Default::default()
        }];
        state.stack_items = vec![
            (0..30)
                .map(|i| crate::stacks::StackItem {
                    title: format!("Title {i}"),
                    poster: poster(i),
                    id: i as i64 + 1,
                })
                .collect(),
        ];
        state.open_library(0, crate::stacks::HOME_ROW_MAX);
        if let Some(library) = state.library.as_mut() {
            library.items = (0..if games { 40 } else { 144 })
                .map(|i| library::LibItem {
                    id: i as i64 + 1,
                    title: format!("Title {i}"),
                    poster_url: String::new(),
                    poster: poster(i),
                })
                .collect();
            library.loaded = 3;
            library.pages = 3;
            library.total = if games { 40 } else { 4812 };
            library.opened = Instant::now() - std::time::Duration::from_secs(2);
            library.changed = library.opened;
            library.grid_focus = focus;
            library.reveal(focus);
            library.scroll_goal = library.scroll_goal.max(scroll);
            library.scroll = library.scroll_goal;
        }
        state.focus = match std::env::var("SPLENDID_LIBRARY_FOCUS").as_deref() {
            Ok("back") => Target::LibBack,
            Ok("search") => Target::LibSearch,
            Ok(tab) if tab.starts_with("tab") => Target::LibTab(tab[3..].parse().unwrap_or(0)),
            _ => Target::LibCard(focus),
        };
        state.dirty = true;
    }
    #[cfg(debug_assertions)]
    if std::env::var("SPLENDID_STACKS_PREVIEW").is_ok() {
        let images = [
            "forest.jpg",
            "dunes.jpg",
            "midnight.jpg",
            "prism.jpg",
            "northern-lights.jpg",
        ];
        state.preferences.stacks = vec![crate::stacks::StackConfig::default(); 3];
        state.stack_items = (0..3)
            .map(|row| {
                (0..12)
                    .map(|i| crate::stacks::StackItem {
                        title: format!("Film {row}.{i}"),
                        poster: Some(
                            assets
                                .root
                                .join("wallpapers")
                                .join(images[(i + row) % 5])
                                .to_string_lossy()
                                .into_owned(),
                        ),
                        id: (row * 100 + i) as i64,
                    })
                    .collect()
            })
            .collect();
        state.dirty = true;
    }
    // Desktop design QA of the title card: SPLENDID_MOVIE_PREVIEW=movie|series[:panel].
    #[cfg(debug_assertions)]
    if let Ok(kind) = std::env::var("SPLENDID_MOVIE_PREVIEW") {
        state.movie_preview(&kind, &assets.root);
    }
    // Shuffle means a new order on every start, beginning with a random clip;
    // the saved seed alone replayed the same sequence each time.
    if !webos && let Ok(kind) = std::env::var("SPLENDID_PLAYER_PREVIEW") {
        let source = match kind.as_str() {
            "series" => player::Source::Series,
            "youtube" => player::Source::Youtube,
            "local" => player::Source::Local,
            _ => player::Source::Movie,
        };
        let mut session = player::Session::new(player::OpenRequest::preview(source));
        session.ready = std::env::var_os("SPLENDID_PLAYER_LOADING").is_none();
        session.paused = true;
        session.buffered_ms = session.position_ms + 600_000;
        state.playback = Some(session);
        state.focus = state::Target::PlayerToggle;
    }
    // TV diagnosis without the remote: a URL dropped into this file opens
    // the Splendid player once at start (the file is consumed).
    if webos {
        let path = "/media/developer/uk.scoty.splendid/cinema-test-url";
        if let Ok(url) = std::fs::read_to_string(path) {
            let _ = std::fs::remove_file(path);
            let mut request = player::OpenRequest::preview(player::Source::Movie);
            request.url = url.trim().to_owned();
            request.title = "Cinema test".into();
            request.resume_ms = 0;
            request.duration_ms = 0;
            request.audio.clear();
            request.subtitles.clear();
            request.qualities.clear();
            request.selected_subtitle = None;
            if let Ok(request) = request.sanitize() {
                state.playback = Some(player::Session::new(request.clone()));
                state.focus = state::Target::PlayerToggle;
                player_backend::send(player::Command::Open(Box::new(request)));
            }
        }
    }
    if webos && state.preferences.video_shuffle {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        state.preferences.video_shuffle_seed = seed;
        if let Some(&first) =
            video_catalog::playlist(&state.preferences.video_excluded, true, seed).first()
        {
            state.preferences.video_index = first;
        }
    }
    if options.test_extra_apps > 0 {
        eprintln!(
            "Splendid scroll preview: explicit {}-app expansion; preferences {}",
            options.test_extra_apps,
            preferences_path.display()
        );
    }
    if webos && options.weather_test_server.is_some() {
        return Err("Weather test servers are only available in desktop builds".into());
    }
    let weather_cache = weather_service::cache_path(&preferences_path);
    state.weather.cache = weather_service::load_cache(&weather_cache);
    let weather_service = weather_service::Service::new(
        weather_service::Client::new(options.weather_test_server.as_deref())?,
        weather_cache,
    );
    let home_service = smart_home::Service::new(
        smart_home::auth_path(&preferences_path),
        state.preferences.smart_home.server_url.clone(),
        state.addon_on(addons::Addon::SmartHome),
    );
    let bitcoin_updates = (webos && state.addon_on(addons::Addon::Crypto)).then(bitcoin_worker);
    let platform = Platform::new(webos);
    // Home's Jellyfin/Plex rows load at start too, not only after linking or editing a row.
    let mut startup = vec![Effect::Refresh, Effect::Root(None), Effect::StacksRefresh];
    startup.extend(setup_effects);
    effects(
        startup,
        &mut state,
        &platform,
        &preferences_path,
        &weather_service,
        &home_service,
    );
    continue_flag(&state);
    ready_flag(&state);
    // The first frame's wallpaper and its frost decode from now on, on a thread of their own,
    // while SDL opens the window and the GL context: the first frame only uploads them. Drawn
    // inline, the picture was decoded twice there (once for itself, once for the frost).
    let mut stills = renderer::StillLoader::new();
    if let Some(path) = view::first_background(&state, &assets) {
        stills.prefetch(path);
    }
    startup_stage("preferences and workers");

    if webos {
        // Ask EGL and Wayland compositor to preserve per-pixel alpha.
        sdl2::hint::set("SDL_VIDEO_EGL_ALLOW_TRANSPARENCY", "1");
    }
    let sdl = sdl2::init()?;
    let drivers: Vec<_> = sdl2::video::drivers().collect();
    if webos && !drivers.contains(&"wayland") {
        return Err(format!(
            "SDL has no Wayland backend (drivers: {}). Rebuild the package with the SDL-webOS runtime.",
            drivers.join(", ")
        ));
    }
    // UI sound opens after the first frame, and only while UI sounds are on or the setup's sounds
    // step is showing (for its sample click): Home needs no audio to appear, and opening
    // PulseAudio takes its time (longest at boot). It closes while Home is hidden, as an open
    // device streams silence (three busy threads behind every app).
    let mut ui_sound = ui_sound::Lazy::default();
    let video = sdl.video().map_err(|error| {
        format!(
            "SDL video initialization: {error}; drivers: {}; XDG_RUNTIME_DIR={:?}; WAYLAND_DISPLAY={:?}",
            drivers.join(", "),
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::var_os("WAYLAND_DISPLAY"),
        )
    })?;
    eprintln!(
        "Splendid SDL video driver: {}",
        video.current_video_driver()
    );
    startup_stage("SDL video");
    let attributes = video.gl_attr();
    if webos {
        attributes.set_context_profile(GLProfile::GLES);
        attributes.set_context_version(2, 0);
    } else {
        attributes.set_context_profile(GLProfile::Core);
        attributes.set_context_version(3, 2);
    }
    attributes.set_double_buffer(true);
    attributes.set_alpha_size(8);
    attributes.set_depth_size(0);
    attributes.set_stencil_size(0);
    let requested = options.resolution.unwrap_or(if webos {
        state.preferences.resolved_ui_size()
    } else {
        Size::new(1280, 720)
    });
    let create_window = || {
        let mut builder = video.window("Splendid", requested.width, requested.height);
        builder.opengl().allow_highdpi().position_centered();
        if options.fullscreen || (webos && options.resolution.is_none() && !requested.is_4k()) {
            builder.fullscreen_desktop();
        } else if webos {
            builder.borderless();
        } else {
            builder.resizable();
        }
        let window = builder.build().map_err(|e| e.to_string())?;
        let context = window.gl_create_context()?;
        Ok::<_, String>((window, context))
    };
    let mut opened = None;
    let mut failures = Vec::new();
    let smoothing_asked = smoothing_test(webos);
    for &samples in smoothing_order(webos && requested.is_4k(), smoothing_asked) {
        attributes.set_multisample_buffers(u8::from(samples > 0));
        attributes.set_multisample_samples(samples);
        match create_window() {
            Ok(window) => {
                opened = Some(window);
                break;
            }
            Err(error) => failures.push(format!("{samples}x MSAA: {error}")),
        }
    }
    let (mut window, _context) = opened.ok_or_else(|| failures.join("; "))?;
    let lifecycle = if webos && options.webos_home {
        lifecycle::Lifecycle::by_supervisor()
    } else if webos {
        lifecycle::Lifecycle::start(platform::APP_ID, options.webos_lifecycle.as_deref())
    } else {
        lifecycle::Lifecycle::none()
    };
    gl::load_with(|name| video.gl_get_proc_address(name) as *const _);
    if !webos {
        unsafe { gl::Enable(gl::MULTISAMPLE) };
    }
    let mut samples = 0;
    let mut alpha_bits = 0;
    unsafe {
        gl::GetIntegerv(gl::SAMPLES, &mut samples);
        gl::GetIntegerv(0x0D55, &mut alpha_bits);
    }
    eprintln!("Splendid GL: {samples} samples, {alpha_bits} alpha bits");
    if let Some(asked) = smoothing_asked {
        eprintln!("Splendid smoothing test: asked for {asked}x, got {samples}x");
    }
    let icon_rims = !icon_rim_test(webos);
    if !icon_rims {
        // The renderer asks the target every frame: a capture's single-sample target keeps rims.
        if samples > 1 {
            eprintln!("Splendid icon rim test: off, applies with {samples}x smoothing");
        } else {
            eprintln!("Splendid icon rim test: off, no effect without smoothing");
        }
    }
    if webos {
        // `window` is the size asked for and `drawable` the size the compositor gave, which can
        // differ (a fullscreen window got 1920x1080 for 2560x1440 on a C4).
        let (drawable_width, drawable_height) = window.drawable_size();
        let _ = storage::write_file(
            std::path::Path::new("/media/developer/uk.scoty.splendid/splendid-egl.txt"),
            format!(
                "window={}x{} drawable={}x{} samples={} alpha_bits={}\n",
                requested.width,
                requested.height,
                drawable_width,
                drawable_height,
                samples,
                alpha_bits
            ),
        );
    }
    startup_stage("window and GL context");
    if let Err(error) = video.gl_set_swap_interval(1) {
        eprintln!("VSync: {error}");
    }
    let mut renderer = renderer::Renderer::new(
        &assets.root.join("font.ttf"),
        webos,
        stills,
        preferences_path.parent(),
    )?;
    renderer.set_fonts(
        state.preferences.heading_font,
        state.preferences.text_font,
        state.preferences.heading_size_pct,
        state.preferences.text_size_pct,
    );
    renderer.set_icon_rims(icon_rims);
    startup_stage(&format!(
        "renderer ({} of 3 shaders from the cache, {:.0} ms)",
        renderer.info.programs_cached, renderer.info.programs_ms
    ));
    // SDL window resizing preserves the context and focus. The logical canvas
    // stays fixed at 1920x1080, regardless of EGL surface resolution.
    let mut applied_surface = requested;
    let mut last_working_choice = state.preferences.ui_resolution;
    let mut last_working_auto = state.preferences.auto_ui_cap;
    let mut animation_pacing: VecDeque<(Instant, f64)> = VecDeque::with_capacity(320);
    let mut prior_present: Option<Instant> = None;
    let mut auto_downshifts = 0usize;
    let mut resolution_change_count = 0usize;
    let mut observed_resolutions: Vec<(Size, f64)> = Vec::new();
    let mut profile = diagnostics::Profile::default();
    let mut presented = 0usize;
    // SPLENDID_PROF_SLOW=<ms>: log every presented frame slower than that.
    let prof_slow: Option<f64> = std::env::var("SPLENDID_PROF_SLOW")
        .ok()
        .and_then(|v| v.parse().ok());
    let mut slow_at: Option<Instant> = None;
    // Tabs whose text and icons were built ahead of the first switch to them,
    // for the fonts and drawable size in `warm_key`.
    let mut warmed: Vec<state::Page> = Vec::new();
    let mut warm_key = String::new();
    let mut captured = None;
    let mut last_drawable = None;
    let mut events = sdl.event_pump()?;
    let mut press: Option<Press> = None;
    // When Up/Down started being held, to speed up long Settings lists.
    let mut vertical_held: Option<std::time::Instant> = None;
    let mut drag: Option<Drag> = None;
    let mut cinema_scrub = false;
    // Last cursor position (1920x1080 space) for edge auto-scroll of rows.
    let mut hover: Option<(f32, f32)> = None;
    let mut edge_lane_active: Option<Lane> = None;
    let mut edge_armed = true;
    let mut edge_at = Instant::now();
    // HDMI pictures are polled while Home shows, so Auto inputs follow a
    // device being switched on or put to sleep.
    let mut signals_at = Instant::now();
    let mut retry_at = Instant::now();
    let mut signals_pending = false;
    // The remote's battery and the TV's screen-saver time: at start, then every 10 minutes.
    let mut glance_at: Option<Instant> = None;
    // The TV's power state: every 30 s while Splendid draws past LG's screen-saver time.
    let mut power_at: Option<Instant> = None;
    let mut removed_refresh: Option<Instant> = None;
    let mut shift_slot = None;
    // Players: read on Settings › System › Add-ons and every second while one installs.
    let mut packages_at = Instant::now();
    let mut packages_pending = true;
    // Splendid server pairing: the helper's board, every second while a request waits.
    let mut board_at = Instant::now();
    let mut board_pending = false;
    platform.send(Request::Packages);
    let initial_nav =
        view::navigation_for(&assets, state.preferences.language, state.show_smart_tab());
    let mut pill = initial_nav.items[0].x;
    let mut pill_width = initial_nav.items[0].w;
    let mut last_frame = Instant::now();
    let mut last_sky_frame = Instant::now();
    let mut last_art_frame = Instant::now();
    // The caret of a field being typed in, as last drawn: on, off, or no field.
    let mut last_caret: Option<bool> = None;
    let mut last_saver_frame = Instant::now();
    let mut last_minute = None;
    let mut frame = 0u64;
    let mut visible = true;
    // A relaunch that found the window hidden, until it shows again (for the launcher log).
    let mut relaunched_hidden: Option<Instant> = None;
    let mut last_ha_view: Option<HaView> = None;
    // The Smart Home tab's cameras, for its snapshots, and when they were looked up.
    let mut ha_cameras: (Vec<String>, Option<Instant>) = (Vec::new(), None);
    let mut last_ha_connect = false;
    // Starfish requires a fully displayed/foreground native Wayland window.
    // Starting its Load() before our first GL frame can stall the lifecycle.
    let video_init_after = Instant::now() + Duration::from_secs(2);
    let mut video_diag_count = 0usize;
    let mut still_preload_key = None;
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let mut aerial_player = if webos {
        match hw_wallpaper::Player::new() {
            Ok(player) => Some(player),
            Err(error) => {
                eprintln!("Hardware wallpaper unavailable: {error}");
                None
            }
        }
    } else {
        None
    };
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let mut aerial_player = webos.then(aerial_video::Player::new);
    let mut running = true;
    let mut queued_event = None;
    let mut text_active = false;
    let mut initial_focus = options.script.is_empty();
    let scripted_input = !options.script.is_empty();
    let mut scene = compose(
        &mut state,
        &assets,
        pill,
        pill_width,
        options.time.unwrap_or_else(OffsetDateTime::now_utc),
    );
    // The monotonic clock stops while the TV sleeps (Quick Start+); the wall clock does not.
    let mut clocks = (Instant::now(), std::time::SystemTime::now());
    while running {
        // Waking the TV counts as use: the idle power-off starts counting again, rather than
        // going on from before standby.
        let now = (Instant::now(), std::time::SystemTime::now());
        let woke = now.0;
        let slept = now
            .1
            .duration_since(clocks.1)
            .unwrap_or_default()
            .saturating_sub(now.0.duration_since(clocks.0));
        if slept > Duration::from_secs(10) {
            state.input_seen();
        }
        clocks = now;
        while let Some(event) = lifecycle.poll() {
            match event {
                // Home pressed while Splendid is in front: that is use too.
                lifecycle::Event::Relaunch => {
                    // Raising is what brings a minimized window back (webOS minimizes it at
                    // standby). A request made while the TV is still switching on can be
                    // dropped: the supervisor then asks again while the beat says hidden.
                    if !visible {
                        eprintln!("Splendid relaunched while its window is hidden: raising it");
                        relaunched_hidden.get_or_insert_with(Instant::now);
                    }
                    window.raise();
                    state.input_seen();
                    state.dirty = true;
                }
                lifecycle::Event::Close => running = false,
            }
        }
        if let Some(on) = state.ha_discovery_change() {
            home_service.send(smart_home::Command::Discover(on));
        }
        let on_ha_connect = state.page == state::Page::Settings
            && state.subpage == Some(state::Subpage::SmartConnect);
        if last_ha_connect && !on_ha_connect {
            home_service.send(smart_home::Command::EndPairing);
        }
        last_ha_connect = on_ha_connect;
        let ha_shown = visible
            && (state.page == state::Page::SmartHome
                || state.ha_camera.is_some()
                // Smart Home widgets show live states and snapshots on Home.
                || (state.page == state::Page::Home
                    && state.preferences.widgets.uses(widgets::Kind::Smart)));
        // Picking the cameras filters and sorts every entity (half a millisecond on a TV core for
        // a big house): once a second while something shows them is enough for the snapshots,
        // instead of on every pass of this loop (up to 30 a second) and while hidden.
        if ha_shown
            && ha_cameras
                .1
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(1))
        {
            ha_cameras = (
                state.ha_tab(1).iter().map(|e| e.id.clone()).collect(),
                Some(Instant::now()),
            );
        }
        let ha_view = (
            ha_shown,
            state.ha_camera.clone(),
            ha_cameras.0.clone(),
            state.preferences.smart_home.hidden_cameras.clone(),
            state.ha_states_shown(visible),
        );
        if last_ha_view.as_ref() != Some(&ha_view) {
            home_service.send(smart_home::Command::View {
                visible: ha_view.0,
                live: ha_view.4,
                fullscreen: ha_view.1.clone(),
                cameras: ha_view.2.clone(),
                hidden: ha_view.3.clone(),
            });
            last_ha_view = Some(ha_view);
        }
        while let Some(update) = home_service.try_recv() {
            let should_save = matches!(&update, smart_home::Update::Authorized { .. });
            state.accept_ha(update);
            if should_save {
                let _ = storage::save(&preferences_path, &state.preferences);
            }
        }
        // The offset is looked up for this moment, not once at start: as Home the launcher runs
        // for weeks, across summer-time changes.
        let now = options.time.unwrap_or_else(|| {
            let utc = OffsetDateTime::now_utc();
            utc.to_offset(time::UtcOffset::local_offset_at(utc).unwrap_or(local_offset))
        });
        // Redraw once per minute, or once per second while seconds are shown.
        let clock_slot = if state.preferences.show_seconds {
            now.unix_timestamp()
        } else {
            now.unix_timestamp() / 60
        };
        if last_minute != Some(clock_slot) {
            last_minute = Some(clock_slot);
            state.dirty = true;
        }
        #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
        if let Some(start) = state.video_transition_started
            && start.elapsed() >= state::VIDEO_HANDOFF
        {
            hw_wallpaper::log_transition_event(state.preferences.video_index, "crossfade_end");
        }
        state.tick();
        // One call per frame: it marks the id as fetched, so a second call
        // for another service would never see it.
        if let Some(id) = state.movie_prefetch() {
            if plex::owns(id) {
                plex_service().send(plex::Command::Details(state.preferences.plex.clone(), id));
            } else if jellyfin::owns(id) {
                jellyfin_service().send(jellyfin::Command::Details(
                    state.preferences.jellyfin.clone(),
                    id,
                    state.preferences.playback.ratings,
                ));
            }
        }
        if webos && video_diag_count < 16 && frame.is_multiple_of(30) {
            let line = format!(
                "frame={} visible={} mode={} player={} playlist={}\n",
                frame,
                visible,
                state.preferences.background,
                aerial_player.as_ref().is_some_and(|player| player.active()),
                aerial_player.as_ref().map_or(0, |player| player.len())
            );
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open("/media/developer/uk.scoty.splendid/splendid-video-state.txt")
            {
                let _ = f.write_all(line.as_bytes());
            }
            video_diag_count += 1;
        }
        if aerial_player.is_none() {
            player_backend::set_video_plane_free(state.playback.is_some());
        }
        // A pending clip swap is timed in tens of milliseconds; wake for it.
        #[cfg_attr(
            not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
            allow(unused_mut)
        )]
        let mut video_swap_pending = false;
        if let Some(player) = aerial_player.as_mut() {
            let enabled = visible
                && presented > 0
                && Instant::now() >= video_init_after
                && state.effective_background() == "video"
                && state.playback.is_none()
                // Handed over to the TV's screen saver until the next key.
                && !state.rested
                // LG's screen saver came over it on its own: nothing of it shows.
                && !state.tv_covered
                // Under a drawn screensaver nothing of it would show.
                && !state.saver.as_ref().is_some_and(saver::Showing::covers);
            let requested = enabled.then_some(state.preferences.video_index);
            if !enabled {
                state.video_frame_ready = false;
                state.video_transition_started = None;
            }
            #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
            player.set_eager_next(
                state.page == state::Page::Home && state.focus == state::Target::VideoTitle,
            );
            if let Some(next) = player.tick(
                requested,
                &state.preferences.video_excluded,
                state.preferences.video_shuffle,
                state.preferences.video_shuffle_seed,
            ) {
                if let Some((chosen, next_seed)) = video_catalog::next_choice(
                    state.preferences.video_index,
                    &state.preferences.video_excluded,
                    state.preferences.video_shuffle,
                    state.preferences.video_shuffle_seed,
                ) && chosen == next
                {
                    state.preferences.video_shuffle_seed = next_seed;
                }
                state.preferences.video_index = next;
                let _ = storage::save(&preferences_path, &state.preferences);
                state.dirty = true;
            }
            #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
            {
                // tick(None) above closes the NDL session synchronously; only then
                // may uMediaServer claim the main scaler for the movie.
                player_backend::set_video_plane_free(state.playback.is_some() && !player.active());
                // The still stays over the plane until the clip really plays, and is back
                // at once when it stops or a swap is about to close it: never black.
                video_swap_pending = player.swap_pending();
                if state.video_plane(player.showing_clip()) {
                    let active = state.video_frame_ready;
                    hw_wallpaper::log_transition_event(
                        state.preferences.video_index,
                        if active { "active" } else { "inactive" },
                    );
                    if active {
                        hw_wallpaper::log_transition_event(
                            state.preferences.video_index,
                            "crossfade_start",
                        );
                    }
                }
            }
            #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
            if let Some(frame) = player.take_frame() {
                renderer.upload_aerial(&frame);
                if !state.video_frame_ready {
                    state.video_transition_started = Some(Instant::now());
                }
                state.video_frame_ready = true;
                // Each new video frame is a legitimate repaint, not an animation timer.
                state.dirty = true;
                if player.frame_count() <= 3 || player.frame_count() % 300 == 0 {
                    eprintln!(
                        "Splendid video GPU frame #{} uploaded",
                        player.frame_count()
                    );
                    let path = "/media/developer/uk.scoty.splendid/splendid-gpu-frames.txt";
                    use std::io::Write;
                    if let Ok(mut file) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                    {
                        let _ = writeln!(
                            file,
                            "video_index={} frame={} bytes={} rgb_start={:?} rgb_middle={:?}",
                            state.preferences.video_index,
                            player.frame_count(),
                            frame.len(),
                            &frame[0..3],
                            &frame[frame.len() / 2..frame.len() / 2 + 3]
                        );
                    }
                }
            }
            if state.video_active != player.active() {
                state.video_active = player.active();
                state.dirty = true;
            }
            let title = if state.effective_background() == "video" {
                Some(player.name(state.preferences.video_index))
            } else {
                None
            };
            if state.video_title.as_deref() != title {
                state.video_title = title.map(str::to_owned);
                state.dirty = true;
            }
        }
        // Decode the stills a swap can show next ahead of time, off the GL
        // thread, so Next Video and the automatic swap never stall a frame.
        if state.effective_background() == "video" {
            let prefs = &state.preferences;
            let key = (
                prefs.video_index,
                prefs.video_shuffle,
                prefs.video_shuffle_seed,
                prefs.video_excluded.len(),
            );
            if still_preload_key != Some(key) {
                still_preload_key = Some(key);
                let current = prefs.video_index;
                let excluded = &prefs.video_excluded;
                let (shuffle, seed) = (prefs.video_shuffle, prefs.video_shuffle_seed);
                let mut indices = vec![current];
                indices.extend(video_catalog::next_index(current, excluded, shuffle, seed));
                indices.extend(video_catalog::prev_index(current, excluded, shuffle, seed));
                indices.dedup();
                let paths: Vec<String> = indices
                    .into_iter()
                    .map(|index| view::video_still_path(&assets, index))
                    .collect();
                renderer.preload_stills(&paths);
            }
        }
        if let Some(receiver) = &bitcoin_updates {
            while let Ok(next) = receiver.try_recv() {
                if state.bitcoin_usd != next {
                    state.bitcoin_usd = next;
                    state.dirty = true;
                }
            }
        }
        state.dirty |= assets.artwork.poll();
        // Decode every app icon ahead of time: cards that enter before their
        // icon arrive grey and turn colored a moment later.
        for app in &state.inventory.apps {
            if crate::branding::for_key(&app.brand).is_none()
                && let Some(source) = app.icon.as_ref()
            {
                assets.artwork.get(source);
            }
        }
        while let Ok(response) = platform.receiver.try_recv() {
            match response {
                Response::Inventory(Ok((mut inventory, warning))) => {
                    if std::mem::take(&mut state.reload_artwork) {
                        assets.artwork.reset();
                    } else {
                        assets.artwork.refresh();
                    }
                    scroll_preview::append(
                        &mut inventory,
                        options.test_extra_apps,
                        state.preferences.language,
                    );
                    if state.set_inventory(inventory, warning)
                        && let Err(error) = storage::save(&preferences_path, &state.preferences)
                    {
                        eprintln!("Splendid preferences: {error}");
                    }
                    ready_flag(&state);
                    if initial_focus
                        && state.focus == Target::Nav(0)
                        && state.page == state::Page::Home
                    {
                        state.focus = state.first_content();
                    }
                    initial_focus = false;
                }
                Response::Inventory(Err(error)) => {
                    state.loading = false;
                    state.error = Some(error);
                    state.dirty = true;
                    if initial_focus {
                        state.focus = state.first_content();
                        initial_focus = false;
                    }
                }
                Response::Signals(signals) => {
                    signals_pending = false;
                    if model::apply_signals(&mut state.inventory.inputs, &signals) {
                        state.dirty = true;
                    }
                }
                Response::Tv(tv, error) => {
                    if let Some(error) = error {
                        eprintln!("Splendid TV controls: {error}");
                        state.notify(format!("The TV refused: {error}"));
                    }
                    state.tv = Some(tv);
                    state.dirty = true;
                }
                Response::Ambient(tv, error) => {
                    if let Some(error) = error {
                        eprintln!("Splendid ambient light: {error}");
                        state.notify(error);
                    }
                    state.ambient_light = Some(tv);
                    state.ambient_light_busy = None;
                    state.dirty = true;
                }
                Response::Safety(word, result) => {
                    match result {
                        Ok(_) => state.notify(match word {
                            "enable" => {
                                "Splendid is your Home now. Hold Home for 1.5 s to reach LG Home."
                            }
                            "disable" => "LG Home is back. Splendid stays installed as an app.",
                            "lg-home" => "Opening LG Home",
                            "resume" => "Safe mode is off",
                            "rollback" => "Restoring the last build that worked",
                            "stock" => "Splendid is paused: LG Home is active",
                            _ => "Done",
                        }),
                        Err(error) => {
                            eprintln!("Splendid safety net ({word}): {error}");
                            state.notify(error);
                        }
                    }
                    state.safety = safety_link::read_status(run_dir.as_deref());
                    state.dirty = true;
                }
                Response::HandedOver(Ok(_)) => {
                    // Home took over and was handed what this copy saved: it carries on from
                    // here, the setup too. This copy would only hold memory behind it and could
                    // save over Home's settings, so it ends (the supervisor would end it soon).
                    eprintln!("Splendid: Home took over from this copy opened as an app; it ends");
                    running = false;
                }
                Response::HandedOver(Err(error)) => {
                    eprintln!("Splendid safety net (enable): {error}");
                    state.notify(error);
                    state.safety = safety_link::read_status(run_dir.as_deref());
                    state.dirty = true;
                }
                Response::Root(result) => {
                    match result {
                        Ok(status) => state.root = status,
                        Err(error) => {
                            eprintln!("Splendid root features: {error}");
                            state.notify("Root features could not be changed");
                        }
                    }
                    state.dirty = true;
                }
                Response::Running(result, error) => state.accept_running(result, error),
                Response::Uninstalled(id, result) => {
                    let title = state
                        .inventory
                        .apps
                        .iter()
                        .find(|a| a.id == id)
                        .map_or(id.clone(), |a| a.title.clone());
                    match result {
                        Ok(()) => {
                            state.notify(format!("{title} was removed"));
                            // The TV removes it in the background: read the apps once it has.
                            removed_refresh = Some(Instant::now() + Duration::from_secs(3));
                        }
                        Err(error) => {
                            eprintln!("Splendid: removing {id} refused: {error}");
                            state.notify(format!("The TV would not remove {title}: {error}"));
                        }
                    }
                }
                Response::Glance {
                    battery,
                    saver_minutes,
                } => {
                    if state.remote != battery || state.saver_minutes != saver_minutes {
                        state.remote = battery;
                        state.saver_minutes = saver_minutes;
                        state.dirty = true;
                    }
                }
                Response::PowerState(power) => state.tv_power(power.as_deref()),
                Response::PlayerMissing(id) => {
                    state.launching = false;
                    if state.packages.get(id).is_some() {
                        state.show_package(id);
                    } else {
                        state.notify(if id == platform::NATIVE_PLAYER_ID {
                            "Install Splendid Player from the Homebrew Channel, or choose the web player in Settings › Media › Playback"
                        } else {
                            "Install Splendid's web player from the Homebrew Channel"
                        });
                    }
                    state.dirty = true;
                }
                Response::Remote(call, result) => {
                    server_remote(&mut state, &platform, call, result);
                }
                Response::PairingBoard(board) => {
                    board_pending = false;
                    if let Some(board) = board {
                        state.server_board(board);
                    }
                }
                Response::Packages(packages) => {
                    packages_pending = false;
                    packages_updated(&mut state, packages);
                }
                Response::Package(action, id, result) => {
                    let title = state
                        .packages
                        .get(&id)
                        .map_or_else(|| id.clone(), |p| p.title.clone());
                    match (action, result) {
                        (_, Err(error)) => {
                            eprintln!("Splendid players ({id}): {error}");
                            state.packages.progress.remove(&id);
                            state.package_started = None;
                            state.notify(error);
                        }
                        (platform::PackageAction::Remove, Ok(())) => {
                            state.notify(format!("{title} is removed"));
                        }
                        (platform::PackageAction::Install, Ok(())) => {}
                    }
                    packages_at = Instant::now() - Duration::from_secs(2);
                    state.dirty = true;
                }
                Response::Launched(result) => {
                    state.launching = false;
                    match result {
                        Err(error) => {
                            eprintln!("{error}");
                            state.notify(state.preferences.language.t("appOpenError"));
                        }
                        Ok(()) => {
                            state.notice = None;
                            state.dirty = true;
                        }
                    }
                }
            }
        }
        if webos
            && visible
            && !signals_pending
            && state
                .signals_every()
                .is_some_and(|every| signals_at.elapsed() >= every)
        {
            signals_at = Instant::now();
            signals_pending = true;
            platform.send(Request::Signals);
        }
        if visible
            && !packages_pending
            && packages_at.elapsed() >= Duration::from_secs(1)
            && (state.packages.busy()
                || (state.page == state::Page::Settings
                    && state.settings_level == state::SettingsLevel::Addons))
        {
            packages_at = Instant::now();
            packages_pending = true;
            platform.send(Request::Packages);
        }
        if visible
            && !board_pending
            && board_at.elapsed() >= Duration::from_secs(1)
            && state.page == state::Page::Settings
            && state.settings_level == state::SettingsLevel::ServerLink
            && state.server_link.waiting()
        {
            board_at = Instant::now();
            board_pending = true;
            platform.send(Request::PairingBoard);
        }
        if visible && glance_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(600)) {
            glance_at = Some(Instant::now());
            platform.send(Request::Glance);
        }
        if removed_refresh.is_some_and(|t| Instant::now() >= t) && !state.loading {
            removed_refresh = None;
            state.loading = true;
            platform.send(Request::Refresh);
        }
        let care = state.idle_tick(visible);
        if !care.is_empty() {
            running &= effects(
                care,
                &mut state,
                &platform,
                &preferences_path,
                &weather_service,
                &home_service,
            );
        }
        // Settings changed on the server page, through the root agent: applied and saved before
        // the answer, so the page reads the new values back.
        if let Some(request) = remote_settings.poll(run_dir.as_deref()) {
            let (results, changes) = shared_settings::apply(&mut state, &request);
            running &= effects(
                changes,
                &mut state,
                &platform,
                &preferences_path,
                &weather_service,
                &home_service,
            );
            shared_settings::answer(run_dir.as_deref(), &request.seq, results);
        }
        // Pixel shift: one redraw when Home moves to its next spot.
        let slot = state.pixel_offset(now.unix_timestamp());
        if shift_slot != Some(slot) {
            shift_slot = Some(slot);
            state.dirty = true;
        }
        // A failed app list retries by itself: there is no error card to press.
        if state.error.is_some() && !state.loading && retry_at.elapsed() >= Duration::from_secs(10)
        {
            retry_at = Instant::now();
            state.loading = true;
            platform.send(Request::Refresh);
        }
        weather_tick(&mut state, &weather_service, visible, &preferences_path);
        telemetry_tick(
            &mut state,
            &mut telemetry_reader,
            &mut telemetry_at,
            visible,
        );
        remote_buttons::tick(&mut state, run_dir.as_deref(), &mut remote_at);
        privacy::tick(&mut state, run_dir.as_deref(), &mut privacy_at);
        // An app removed from the check leaves Home's lists too, once the TV has let it go.
        if unwanted::tick(&mut state, run_dir.as_deref(), &mut unwanted_at) {
            removed_refresh = Some(Instant::now() + Duration::from_secs(1));
        }
        game::tick(&mut state, run_dir.as_deref(), &mut game_at);
        screen_time::tick(&mut state, run_dir.as_deref(), &mut screen_time_at);
        if safety_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(2)) {
            safety_at = Some(Instant::now());
            let status = safety_link::read_status(run_dir.as_deref());
            if status != state.safety {
                state.safety = status;
                state.dirty = true;
            }
        }
        let widget_addons = (
            state.addon_on(addons::Addon::Crypto),
            state.addon_on(addons::Addon::Weather),
        );
        state.dirty |= widgets::tick(
            &mut state.widget_data,
            &state.preferences.widgets,
            state.preferences.weather_location.as_ref(),
            visible && state.page == state::Page::Home,
            state.widget_detail.is_some(),
            widget_addons,
        );
        for (id, images) in media::thumbs_poll() {
            state.movie_thumbs(id, images);
        }
        jellyfin_tick(&mut state, &preferences_path, &platform);
        plex_tick(&mut state, &preferences_path, &platform);
        continue_tick(&mut state, &preferences_path);
        continue_recheck(&mut state, &mut youtube_at, visible);
        server_link_tick(&mut state, &platform);
        // Poll a native worker rather than doing any media I/O in the render loop.
        while let Some(update) = player_backend::poll() {
            if let Some(session) = state.playback.as_mut() {
                let previous = (session.ready, session.position_ms, session.duration_ms);
                session.ready = update.first_frame_ms.is_some() || update.status == 2;
                session.first_frame_ms = update.first_frame_ms;
                if update.position_ms > 0 {
                    session.position_ms = update.position_ms;
                }
                if update.duration_ms > 0 {
                    session.duration_ms = update.duration_ms;
                }
                session.paused = update.status == 3;
                if let Some(cues) = update.cues {
                    session.cues = cues;
                    state.dirty = true;
                }
                if update.status == -1 {
                    session.error = update
                        .error
                        .or_else(|| Some("Video playback failed".into()));
                }
                state.dirty |=
                    previous != (session.ready, session.position_ms, session.duration_ms);
            }
        }

        // A cursor resting near the left/right edge of a Home row scrolls it,
        // faster the closer it is to the screen edge (like the stock LG home).
        let edge_dt = edge_at.elapsed().as_secs_f32().min(0.05);
        edge_at = Instant::now();
        let edge = hover
            .filter(|_| drag.is_none())
            .and_then(|pos| edge_lane(&state, &scene.controls, pos));
        if edge.is_none() {
            edge_armed = true;
        }
        let edge = edge.filter(|_| edge_armed);
        let mut edge_moving = false;
        if let Some((lane, push)) = edge {
            let step = push.signum() * push.abs().powf(1.5) * 1500. * edge_dt;
            match lane {
                Lane::Favorites => {
                    let max = state.home_scroll_max();
                    let next = (state.home_scroll + step).clamp(0., max);
                    if next != state.home_scroll {
                        state.home_scroll = next;
                        state.home_scroll_goal = next;
                        state.dirty = true;
                        edge_moving = true;
                    }
                }
                Lane::Stack(row) => edge_moving = state.nudge_stack_row(row, step),
                Lane::Similar => {}
            }
        }
        if edge_lane_active != edge.map(|e| e.0) {
            match edge_lane_active {
                Some(Lane::Stack(row)) => state.release_stack_row(row, 0.),
                // Favorites settle on a whole card too, like after a drag.
                Some(Lane::Favorites) => state.release_favorites(),
                _ => {}
            }
            edge_lane_active = edge.map(|e| e.0);
        }
        // Rebuild hit regions before input whenever inventory/layout changed.
        if state.dirty {
            scene = compose(&mut state, &assets, pill, pill_width, now);
        }
        for event in queued_event.take().into_iter().chain(events.poll_iter()) {
            // tvOS interruption contract: the next real input snaps the previous
            // view transition to its destination BEFORE hit-testing. This also
            // keeps the Magic Remote Back button clickable during entry motion.
            let new_navigation = matches!(
                &event,
                Event::MouseButtonDown { .. } | Event::KeyDown { repeat: false, .. }
            );
            if new_navigation
                && (state.panel_started.is_some()
                    || state.previous_panel_layer.is_some()
                    || state.previous_sidebar_layer.is_some())
            {
                state.panel_started = None;
                state.previous_panel_layer = None;
                state.previous_sidebar_layer = None;
                state.focus_tweens.clear();
                state.dirty = true;
                scene = compose(&mut state, &assets, pill, pill_width, now);
            }
            // Window-entry pointer events can arrive after a slow first upload.
            // Bounded scripted captures own input until their final frame; only
            // their explicitly injected SDL clicks may alter pointer focus.
            let script_owns_input = scripted_input
                && (options.frames.is_some()
                    || options.profile_frames.is_some()
                    || !options.script.is_empty());
            let external_input = match &event {
                Event::MouseButtonDown { which, .. } | Event::MouseButtonUp { which, .. } => {
                    *which != SCRIPT_POINTER
                }
                Event::MouseMotion { which, .. } => *which != SCRIPT_POINTER,
                Event::MouseWheel { .. }
                | Event::KeyDown { .. }
                | Event::KeyUp { .. }
                | Event::TextEditing { .. }
                | Event::TextInput { .. } => true,
                _ => false,
            };
            if script_owns_input && external_input {
                continue;
            }
            if external_input {
                state.input_seen();
            }
            // Clean wallpaper mode: the first key, click or wheel only brings
            // the interface back. Its release is swallowed with it, since the
            // press that would pair with it never reached the handlers.
            if state.ambient_on() {
                let wake = match &event {
                    // Left and Right reach direction(), which flips the clip (not under a
                    // drawn screensaver, which any key ends).
                    Event::KeyDown {
                        keycode: Some(Keycode::Left | Keycode::Right),
                        ..
                    } => state.saver.is_some(),
                    Event::KeyDown { .. }
                    | Event::MouseButtonDown { .. }
                    | Event::MouseWheel { .. }
                    | Event::ControllerButtonDown { .. } => true,
                    Event::MouseMotion { xrel, yrel, .. } => xrel.abs() + yrel.abs() > 8,
                    _ => false,
                };
                if wake {
                    state.leave_ambient();
                    continue;
                }
            }
            let mut pending = vec![];
            match event {
                Event::MouseMotion { x, y, .. } if state.playback.is_some() => {
                    if let Some((px, py)) = pointer_position(&window, x, y) {
                        if let Some(playback) = state.playback.as_mut() {
                            playback.reveal();
                            playback.hover_seek_ms =
                                if (816. ..=886.).contains(&py) && playback.panel.is_none() {
                                    Some(
                                        ((px - 88.) / 1744.)
                                            .clamp(0., 1.)
                                            .mul_add(playback.duration_ms as f32, 0.)
                                            as u64,
                                    )
                                } else {
                                    None
                                };
                            if cinema_scrub {
                                playback.position_ms = (((px - 88.) / 1744.).clamp(0., 1.)
                                    * (playback.duration_ms as f32))
                                    as u64;
                                playback.hover_seek_ms = Some(playback.position_ms);
                            }
                        }
                        state.dirty = true;
                        if !cinema_scrub
                            && let Some(target) = hit(&scene.controls, &window, x, y, &state)
                        {
                            state.pointer_focus(target);
                        }
                    }
                    continue;
                }
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } if state.playback.is_some() => {
                    press = None;
                    drag = None;
                    if let Some((px, py)) = pointer_position(&window, x, y) {
                        if (816. ..=886.).contains(&py)
                            && state.playback.as_ref().is_some_and(|p| p.panel.is_none())
                        {
                            cinema_scrub = true;
                            if let Some(p) = state.playback.as_mut() {
                                p.position_ms = (((px - 88.) / 1744.).clamp(0., 1.)
                                    * (p.duration_ms as f32))
                                    as u64;
                                p.hover_seek_ms = Some(p.position_ms);
                                p.reveal();
                            }
                            state.dirty = true;
                        } else if let Some(target) = hit(&scene.controls, &window, x, y, &state) {
                            state.pointer_focus(target);
                        }
                    }
                    continue;
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } if state.playback.is_some() => {
                    if cinema_scrub {
                        cinema_scrub = false;
                        if let Some(session) = state.playback.as_mut() {
                            session.hover_seek_ms = None;
                            pending
                                .push(Effect::Player(player::Command::Seek(session.position_ms)));
                        }
                        state.dirty = true;
                    } else if let Some((px, py)) = pointer_position(&window, x, y) {
                        if state.playback.as_ref().and_then(|p| p.panel).is_some()
                            && scene.modal.is_some_and(|r| !r.contains(px, py))
                        {
                            pending = state.back();
                        } else if let Some(target) = hit(&scene.controls, &window, x, y, &state) {
                            state.pointer_focus(target);
                            pending = state.activate();
                        }
                    }
                }
                Event::MouseWheel { x, y, .. } if state.playback.is_some() => {
                    let d = if y > 0 {
                        state::Direction::Up
                    } else {
                        state::Direction::Down
                    };
                    if state.playback.as_ref().is_some_and(|p| p.panel.is_some()) {
                        pending = state.direction(d, &scene.controls);
                    } else if let Some(p) = state.playback.as_mut() {
                        let delta = if y > 0 { 10_000 } else { -10_000 };
                        pending.push(Effect::Player(p.seek_by(delta)));
                    }
                    state.dirty = true;
                    let _ = x;
                }
                Event::Quit { .. } => running = false,
                Event::Window {
                    window_id,
                    win_event,
                    ..
                } if window_id == window.id() => match win_event {
                    WindowEvent::Hidden | WindowEvent::Minimized => {
                        visible = false;
                        state.on_screen = false;
                        // Behind an app or LG's screen saver: nothing of Splendid's shows.
                        state.saver = None;
                        ui_sound.close();
                        press = None;
                        drag = None;
                        if matches!(state.overlay, Some(Overlay::SystemKeyboard)) {
                            pending = state.finish_text_input();
                        }
                        profile.pause();
                    }
                    WindowEvent::FocusLost => {
                        press = None;
                        state.focused = false;
                    }
                    WindowEvent::Shown | WindowEvent::Restored | WindowEvent::FocusGained => {
                        let was_hidden = !visible;
                        let was_away = was_hidden || !state.focused;
                        visible = true;
                        if let Some(at) = relaunched_hidden.take() {
                            eprintln!(
                                "Splendid window shown {} ms after the relaunch",
                                at.elapsed().as_millis()
                            );
                        }
                        state.on_screen = true;
                        // Back in front (from an app or the TV's screen saver) counts as use,
                        // and Home comes back as it was: never a screensaver on the way back.
                        if was_away {
                            state.back_in_front();
                        } else {
                            state.input_seen();
                        }
                        state.dirty = true;
                        if webos {
                            pending.push(Effect::Refresh);
                        }
                        // Back from an app: Continue watching and Recently added may have moved.
                        if was_hidden {
                            pending.push(Effect::StacksRefresh);
                        }
                        // Back from the web player: media has the new watch time.
                        if let Some(id) = state.web_player_item.take()
                            && state.movie.as_ref().is_some_and(|m| m.id == id)
                        {
                            pending.push(Effect::MediaDetails(id));
                        }
                    }
                    WindowEvent::Resized(..)
                    | WindowEvent::SizeChanged(..)
                    | WindowEvent::Exposed => state.dirty = true,
                    _ => {}
                },
                Event::TextInput { text, .. } => state.text(&text),
                Event::TextEditing {
                    text,
                    start,
                    length,
                    ..
                } if text.is_empty() && matches!(state.overlay, Some(Overlay::SystemKeyboard)) => {
                    state.delete_surrounding_text(start, length);
                }
                Event::KeyDown {
                    keycode: Some(key),
                    repeat,
                    ..
                } => {
                    let focus_before = state.focus.clone();
                    let page_before = state.page;
                    hover = None;
                    // Holding Left/Right keeps moving along a row; the top
                    // navigation still needs one press per page.
                    let sideways = !repeat || !matches!(state.focus, state::Target::Nav(_));
                    // Holding Up/Down runs through long lists (Settings, Smart
                    // Home): one row per repeat, then two, then four.
                    let listing =
                        matches!(state.page, state::Page::Settings | state::Page::SmartHome)
                            && !matches!(state.focus, state::Target::Nav(_));
                    let vertical = !repeat || listing;
                    if matches!(key, Keycode::Up | Keycode::Down) && !repeat {
                        vertical_held = Some(std::time::Instant::now());
                    }
                    let steps = match vertical_held.map(|t| t.elapsed().as_secs_f32()) {
                        Some(s) if repeat && s > 2.5 => 4,
                        Some(s) if repeat && s > 1.2 => 2,
                        _ => 1,
                    };
                    match key {
                        Keycode::Up | Keycode::Down if vertical => {
                            let direction = if key == Keycode::Up {
                                Direction::Up
                            } else {
                                Direction::Down
                            };
                            for step in 0..steps {
                                if step > 0 {
                                    scene = compose(&mut state, &assets, pill, pill_width, now);
                                }
                                pending.extend(state.direction(direction, &scene.controls));
                            }
                        }
                        Keycode::Left if sideways => {
                            pending = state.direction(Direction::Left, &scene.controls)
                        }
                        Keycode::Right if sideways => {
                            pending = state.direction(Direction::Right, &scene.controls)
                        }
                        Keycode::Return | Keycode::KpEnter
                            if matches!(state.overlay, Some(Overlay::SystemKeyboard)) =>
                        {
                            press = None;
                            pending = state.finish_text_input();
                        }
                        Keycode::Return | Keycode::KpEnter if !repeat => {
                            press = Some(Press {
                                target: state.focus.clone(),
                                start: Instant::now(),
                                held: false,
                                pointer: false,
                            });
                        }
                        Keycode::Escape | Keycode::AcBack if !repeat => {
                            press = None;
                            pending = state.back();
                        }
                        Keycode::Backspace if state.text_input_active() => state.delete(),
                        Keycode::Backspace if !repeat => {
                            press = None;
                            pending = state.back();
                        }
                        Keycode::Clear
                            if matches!(state.overlay, Some(Overlay::SystemKeyboard)) =>
                        {
                            let length = state.editing_text().len() as i32;
                            state.delete_surrounding_text(-length, length);
                        }
                        Keycode::M | Keycode::Menu if !repeat && state.overlay.is_none() => {
                            press = None;
                            state.options();
                        }
                        Keycode::F5 if !repeat => pending.push(Effect::Reload),
                        key if !repeat && is_back_keycode(i32::from(key), webos) => {
                            press = None;
                            pending = state.back();
                        }
                        _ => {}
                    }
                    if state.ui_sounds_heard()
                        && (state.focus != focus_before || state.page != page_before)
                        && let Some(sound) = ui_sound.get()
                    {
                        sound.tick();
                    }
                }
                Event::KeyUp {
                    keycode: Some(Keycode::Return | Keycode::KpEnter),
                    ..
                } => {
                    if let Some(held) = press.take()
                        && !held.pointer
                        && !held.held
                        && held.target == state.focus
                    {
                        pending = state.activate();
                        if state.ui_sounds_heard()
                            && let Some(sound) = ui_sound.get()
                        {
                            sound.select();
                        }
                    }
                }
                Event::MouseMotion { x, y, .. }
                    if state.moving.is_none()
                        && !matches!(state.overlay, Some(Overlay::SystemKeyboard)) =>
                {
                    let position = pointer_position(&window, x, y);
                    hover = position;
                    // Edit mode: a drag that starts on a widget carries it.
                    if state.widget_edit.is_some()
                        && let (Some(d), Some((px, py))) = (drag.as_mut(), position)
                    {
                        let distance =
                            ((px - d.started.0).powi(2) + (py - d.started.1).powi(2)).sqrt();
                        if !state.widget_grabbed()
                            && distance > 12.
                            && let Some((index, rect)) = scene.controls.iter().find_map(|c| match c
                                .target
                            {
                                Target::Widget(i)
                                    if (c.rect.x..c.rect.x + c.rect.w).contains(&d.started.0)
                                        && (c.rect.y..c.rect.y + c.rect.h)
                                            .contains(&d.started.1) =>
                                {
                                    Some((i, c.rect))
                                }
                                _ => None,
                            })
                        {
                            state.widget_grab(index, rect, d.started.0, d.started.1);
                        }
                        if state.widget_grabbed() {
                            d.moved = true;
                            state.widget_drag_to(px, py, &scene.controls);
                            press = None;
                            continue;
                        }
                    }
                    if let (Some(d), Some((px, py))) = (drag.as_mut(), position) {
                        let distance =
                            ((px - d.started.0).powi(2) + (py - d.started.1).powi(2)).sqrt();
                        if distance > 12. && !d.moved {
                            d.moved = true;
                            d.horizontal = d.lane.is_some()
                                && (px - d.started.0).abs() > (py - d.started.1).abs();
                        }
                        if d.moved && state.overlay.is_none() {
                            let movement = if d.horizontal {
                                d.previous.0 - px
                            } else {
                                d.previous.1 - py
                            };
                            if state.setup.is_some() {
                                // Setup: a drag moves the app grid, never Home under it.
                                state.setup_wheel(d.previous.1 - py);
                                d.previous = (px, py);
                                press = None;
                                continue;
                            }
                            if state.library.is_some() && state.movie.is_none() {
                                state.library_drag(d.previous.1 - py);
                                let seconds = d.previous_at.elapsed().as_secs_f32().max(0.006);
                                d.velocity = ((d.previous.1 - py) / seconds).clamp(-3500., 3500.);
                                d.previous = (px, py);
                                d.previous_at = Instant::now();
                                press = None;
                                continue;
                            }
                            if state.movie.is_some() {
                                state.movie_drag(movie_scroll(&state, d.horizontal), movement);
                                let seconds = d.previous_at.elapsed().as_secs_f32().max(0.006);
                                d.velocity = (movement / seconds).clamp(-3500., 3500.);
                                d.previous = (px, py);
                                d.previous_at = Instant::now();
                                press = None;
                                continue;
                            }
                            let max = if d.horizontal {
                                state.home_scroll_max()
                            } else {
                                page_scroll_max(&scene, &state).max(0.)
                            };
                            match (d.horizontal, d.lane) {
                                (true, Some(Lane::Stack(row))) => {
                                    state.drag_stack_row(row, movement)
                                }
                                (true, _) => {
                                    state.home_scroll =
                                        state.rubber(state.home_scroll, movement, max);
                                    state.home_scroll_goal = state.home_scroll;
                                }
                                _ => {
                                    state.scroll = state.rubber(state.scroll, movement, max);
                                    state.scroll_goal = state.scroll;
                                }
                            }
                            let seconds = d.previous_at.elapsed().as_secs_f32().max(0.006);
                            d.velocity = (movement / seconds).clamp(-3500., 3500.);
                            d.previous = (px, py);
                            d.previous_at = Instant::now();
                            state.dirty = true;
                            press = None;
                            continue;
                        }
                    }
                    let hovered = hit(&scene.controls, &window, x, y, &state);
                    if let Some(target) = hovered.clone() {
                        state.pointer_focus(target);
                    }
                    if press
                        .as_ref()
                        .is_some_and(|p| p.pointer && hovered.as_ref() != Some(&p.target))
                    {
                        press = None;
                    }
                }
                Event::MouseButtonDown {
                    mouse_btn, x, y, ..
                } => {
                    if mouse_btn == MouseButton::Left
                        && state.overlay.is_none()
                        && let Some(pos) = pointer_position(&window, x, y)
                    {
                        // The row under the pointer decides what a sideways drag moves;
                        // the direction of the first movement decides the axis.
                        let lane = if state.movie.is_some() {
                            matches!(
                                hit(&scene.controls, &window, x, y, &state),
                                Some(Target::MovieSimilar(_))
                            )
                            .then_some(Lane::Similar)
                        } else if state.page == state::Page::Home {
                            match hit(&scene.controls, &window, x, y, &state) {
                                Some(Target::App(_)) => Some(Lane::Favorites),
                                Some(Target::StackCard(row, _)) => Some(Lane::Stack(row)),
                                _ => None,
                            }
                        } else {
                            None
                        };
                        state.pointer = true;
                        drag = Some(Drag {
                            previous: pos,
                            started: pos,
                            previous_at: Instant::now(),
                            velocity: 0.,
                            moved: false,
                            horizontal: false,
                            lane,
                        });
                        state.stop_kinetic();
                    }
                    if let Some(target) = hit(&scene.controls, &window, x, y, &state)
                        && state.moving.is_none()
                    {
                        if matches!(state.overlay, Some(Overlay::SystemKeyboard)) {
                            pending = state.finish_text_input();
                        }
                        state.pointer_focus(target);
                        if mouse_btn == MouseButton::Right {
                            state.options();
                            press = None;
                        } else if mouse_btn == MouseButton::Left {
                            press = Some(Press {
                                target: state.focus.clone(),
                                start: Instant::now(),
                                held: false,
                                pointer: true,
                            });
                        }
                    } else if mouse_btn == MouseButton::Left {
                        press = None;
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } => {
                    if state.widget_grabbed() {
                        drag = None;
                        press = None;
                        let pending = state.widget_drop();
                        running &= effects(
                            pending,
                            &mut state,
                            &platform,
                            &preferences_path,
                            &weather_service,
                            &home_service,
                        );
                    } else if state.movie.is_some()
                        && let Some(d) = drag.take_if(|d| d.moved)
                    {
                        state.movie_release(movie_scroll(&state, d.horizontal), d.velocity);
                        press = None;
                    } else if state.library.is_some()
                        && let Some(d) = drag.take_if(|d| d.moved)
                    {
                        state.library_release(d.velocity);
                        press = None;
                    } else if state.setup.is_some() && drag.take_if(|d| d.moved).is_some() {
                        press = None;
                    } else if let Some(d) = drag.take()
                        && d.moved
                    {
                        let max = if d.horizontal {
                            state.home_scroll_max()
                        } else {
                            page_scroll_max(&scene, &state).max(0.)
                        };
                        // The edge auto-scroll waits until the pointer has left the edge.
                        edge_armed = false;
                        if let (true, Some(Lane::Stack(row))) = (d.horizontal, d.lane) {
                            state.release_stack_row(row, d.velocity);
                        } else if d.horizontal && !(0. ..=max).contains(&state.home_scroll) {
                            // Pulled past an end: spring back instead of coasting.
                            state.home_scroll_goal = state.home_scroll.clamp(0., max);
                        } else if !d.horizontal && !(0. ..=max).contains(&state.scroll) {
                            state.scroll_goal = state.scroll.clamp(0., max);
                        } else if !state.preferences.reduced_motion {
                            state.start_kinetic(d.velocity, d.horizontal, max);
                        }
                        state.dirty = true;
                        press = None;
                    } else {
                        match press.take() {
                            Some(held)
                                if held.pointer
                                    && !held.held
                                    && hit(&scene.controls, &window, x, y, &state).as_ref()
                                        == Some(&held.target) =>
                            {
                                // The video caption has no OK action: its halves are ‹ and ›.
                                if held.target == state::Target::VideoTitle {
                                    let rect = scene
                                        .controls
                                        .iter()
                                        .find(|c| c.target == state::Target::VideoTitle)
                                        .map(|c| c.rect);
                                    if let (Some(rect), Some((px, _))) =
                                        (rect, pointer_position(&window, x, y))
                                    {
                                        let direction = if px < rect.x + rect.w / 2. {
                                            state::Direction::Left
                                        } else {
                                            state::Direction::Right
                                        };
                                        pending = state.direction(direction, &scene.controls);
                                    }
                                } else {
                                    pending = state.activate()
                                }
                            }
                            None if scene.modal.is_some_and(|rect| {
                                pointer_position(&window, x, y)
                                    .is_some_and(|(x, y)| !rect.contains(x, y))
                            }) =>
                            {
                                pending = state.back()
                            }
                            _ => {}
                        }
                    }
                }
                Event::MouseWheel {
                    x,
                    y,
                    mouse_x,
                    mouse_y,
                    ..
                } if state.overlay.is_none() && state.movie.is_some() => {
                    // Title card: the row under the pointer slides sideways,
                    // the side panel list or the page moves up and down.
                    let over_similar =
                        pointer_position(&window, mouse_x, mouse_y).is_some_and(|(px, py)| {
                            scene.controls.iter().any(|control| {
                                matches!(control.target, Target::MovieSimilar(_))
                                    && control.rect.contains(px, py)
                            })
                        });
                    let steps = (if x != 0 { x } else { -y }) as f32;
                    state.movie_wheel(movie_scroll(&state, over_similar || x != 0), steps);
                    press = None;
                    state.pointer = true;
                }
                Event::MouseWheel { y, .. } if state.overlay.is_none() && state.setup.is_some() => {
                    // Setup: the wheel moves the app grid; focus stays put.
                    state.setup_wheel(-y as f32 * 150.);
                    press = None;
                    state.pointer = true;
                }
                Event::MouseWheel { y, .. }
                    if state.overlay.is_none()
                        && state.movie.is_none()
                        && state.library.is_some() =>
                {
                    // Library: the wheel moves the grid; focus stays put.
                    state.library_wheel(-y as f32 * 150.);
                    press = None;
                    state.pointer = true;
                }
                Event::MouseWheel {
                    x,
                    y,
                    mouse_x,
                    mouse_y,
                    ..
                } if state.overlay.is_none() && state.movie.is_none() => {
                    let over_stack = if state.page == state::Page::Home {
                        pointer_position(&window, mouse_x, mouse_y).and_then(|(px, py)| {
                            scene
                                .controls
                                .iter()
                                .find_map(|control| match control.target {
                                    Target::StackCard(row, _) if control.rect.contains(px, py) => {
                                        Some(row)
                                    }
                                    _ => None,
                                })
                        })
                    } else {
                        None
                    };
                    // The vertical wheel always moves the whole page: a row
                    // under the pointer must not swallow it. Only a sideways wheel
                    // slides the row under the pointer.
                    if let Some(row) = over_stack.filter(|_| x != 0) {
                        state.scroll_stack_row(row, x as f32);
                        press = None;
                    } else if state.page == state::Page::Home && x != 0 {
                        state.scroll_favorites(x as f32 * state::HOME_TILE_PITCH);
                        press = None;
                    } else {
                        let max = page_scroll_max(&scene, &state);
                        let wanted = state.scroll - y as f32 * 90.;
                        let max = max.max(0.);
                        if wanted < 0. && state.scroll <= 0.5 {
                            state.bounce(state::BounceAxis::Page, -60.);
                        } else if wanted > max && state.scroll >= max - 0.5 {
                            state.bounce(state::BounceAxis::Page, 60.);
                        }
                        state.scroll = wanted.clamp(0., max);
                        state.scroll_goal = state.scroll;
                    }
                    state.pointer = true;
                    state.dirty = true;
                }
                _ => {}
            }
            running &= effects(
                pending,
                &mut state,
                &platform,
                &preferences_path,
                &weather_service,
                &home_service,
            );
            if press
                .as_ref()
                .is_some_and(|p| !p.held && p.target != state.focus)
            {
                press = None;
            }
            let pressed = press.as_ref().filter(|p| !p.held).map(|p| p.target.clone());
            if state.pressed != pressed {
                state.pressed = pressed;
                state.dirty = true;
            }
            // SDL may deliver several navigation events in a single poll.
            if state.dirty {
                scene = compose(&mut state, &assets, pill, pill_width, now);
            }
        }
        if let Some(held) = &mut press
            && !held.held
            && held.start.elapsed() >= Duration::from_millis(600)
        {
            held.held = true;
            state.pressed = None;
            let pending = state.hold();
            running &= effects(
                pending,
                &mut state,
                &platform,
                &preferences_path,
                &weather_service,
                &home_service,
            );
        }
        let script_waiting = options.script.front().is_some_and(|action| {
            (action == "await-search" && state.weather.searching)
                || (action == "await-weather" && state.weather.fetching())
        });
        // Scripted async waits should consume wall-clock time, not thousands
        // of unthrottled render frames before a mock HTTP reply can arrive.
        if script_waiting {
            std::thread::sleep(Duration::from_millis(10));
        }
        if !state.loading
            && frame.is_multiple_of(3)
            && !script_waiting
            && let Some(action) = options.script.pop_front()
        {
            if let Some(position) = action.strip_prefix("click:") {
                scripted_click(&sdl, &window, position)?;
            } else if let Some((kind, position)) = action
                .split_once(':')
                .filter(|(k, _)| matches!(*k, "mdown" | "mmove" | "mup"))
            {
                scripted_pointer(&sdl, &window, kind, position)?;
            } else if action == "dump" {
                eprintln!(
                    "DUMP scroll={:.1} goal={:.1} home={:.1}/{:.1} focus={:?} pointer={}",
                    state.scroll,
                    state.scroll_goal,
                    state.home_scroll,
                    state.home_scroll_goal,
                    state.focus,
                    state.pointer
                );
            } else {
                let pending = script(&action, &mut state, &scene.controls)?;
                running &= effects(
                    pending,
                    &mut state,
                    &platform,
                    &preferences_path,
                    &weather_service,
                    &home_service,
                );
            }
        }
        weather_tick(&mut state, &weather_service, visible, &preferences_path);
        let widget_addons = (
            state.addon_on(addons::Addon::Crypto),
            state.addon_on(addons::Addon::Weather),
        );
        state.dirty |= widgets::tick(
            &mut state.widget_data,
            &state.preferences.widgets,
            state.preferences.weather_location.as_ref(),
            visible && state.page == state::Page::Home,
            state.widget_detail.is_some(),
            widget_addons,
        );
        for (id, images) in media::thumbs_poll() {
            state.movie_thumbs(id, images);
        }
        jellyfin_tick(&mut state, &preferences_path, &platform);
        plex_tick(&mut state, &preferences_path, &platform);
        continue_tick(&mut state, &preferences_path);
        library_tick(&mut state, &preferences_path);
        if state.music.tick() {
            state.music_changed();
        }
        // The pill's title scrolls while it has focus.
        if state.music.now.is_some() && state::mini::ROW.contains(&state.focus) {
            state.dirty = true;
        }
        // SDL-webOS disables text input when its own panel is dismissed, even
        // if it did not forward a Back/Return key to the application.
        if text_active
            && matches!(state.overlay, Some(Overlay::SystemKeyboard))
            && !video.text_input().is_active()
        {
            press = None;
            let pending = state.finish_text_input();
            running &= effects(
                pending,
                &mut state,
                &platform,
                &preferences_path,
                &weather_service,
                &home_service,
            );
        }
        let keyboard = state.text_input_active();
        if keyboard != text_active {
            if keyboard {
                video.text_input().start();
            } else {
                video.text_input().stop();
            }
            text_active = keyboard;
        }
        // NOPE sky animates at up to 30fps, only on a visible Home.
        // Prefer video decoding and remote navigation over decorative weather.
        // It rests a minute after the last key: its clock stops with it, so it stays still.
        let sky_running = visible && state.page == state::Page::Home && state.weather_sky_moving();
        state.sky_clock.set(sky_running);
        // Settings illustrations redraw at display rate (VSync paces them).
        // They never count as transient animation, so they cannot trigger
        // the Auto resolution downgrade.
        let art_running = visible
            && state.page == state::Page::Settings
            && state.settings_art_live
            && !state.preferences.reduced_motion
            && state.saver.is_none()
            && !state.tv_covered;
        // A drawn screensaver: 30 frames a second is enough (GlassHouse measured more costing
        // more CPU than the motion gained).
        let saver_running = visible && state.saver.is_some();
        if saver_running && last_saver_frame.elapsed() >= Duration::from_millis(33) {
            last_saver_frame = Instant::now();
            state.dirty = true;
        }
        if art_running && last_art_frame.elapsed() >= Duration::from_millis(15) {
            last_art_frame = Instant::now();
            state.dirty = true;
        }
        if sky_running && last_sky_frame.elapsed() >= Duration::from_millis(33) {
            last_sky_frame = Instant::now();
            state.dirty = true;
        }
        // LG's screen saver comes over Splendid without hiding its window, so Splendid would go
        // on drawing under it. Once LG's time has passed with Splendid still drawing on its own,
        // ask the TV every 30 s; `tv_power` stops it until the next key.
        let video_running = state.effective_background() == "video"
            && state.playback.is_none()
            && !state.rested
            && !state.tv_covered;
        if visible
            && (saver_running || art_running || video_running)
            && state.past_tv_saver_time()
            && power_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            power_at = Some(Instant::now());
            platform.send(Request::PowerState);
        }
        // A typed-in field's caret blinks: one redraw when it turns on or off, none between.
        let caret = state.caret_shown().filter(|_| visible);
        if caret != last_caret {
            last_caret = caret;
            state.dirty = true;
        }
        // Apply explicit Settings › Appearance › UI resolution immediately.
        // Resizing the same borderless SDL window avoids tearing down the GL context.
        // Desktop diagnostic --resolution owns its surface, so it cannot be overridden.
        if webos && options.resolution.is_none() {
            let target = state.preferences.resolved_ui_size();
            if target != applied_surface {
                // Do not request a second resize while the previous SDL event is queued.
                animation_pacing.clear();
                prior_present = None;
                match window.set_size(target.width, target.height) {
                    Ok(()) => {
                        eprintln!(
                            "Splendid resolution change {}x{} -> {}x{} (same EGL context)",
                            applied_surface.width,
                            applied_surface.height,
                            target.width,
                            target.height
                        );
                        applied_surface = target;
                        last_working_choice = state.preferences.ui_resolution;
                        last_working_auto = state.preferences.auto_ui_cap;
                        resolution_change_count += 1;
                        state.dirty = true;
                    }
                    Err(error) => {
                        eprintln!(
                            "Splendid live resolution change rejected: {error}; restoring previous preference"
                        );
                        state.preferences.ui_resolution = last_working_choice;
                        state.preferences.auto_ui_cap = last_working_auto;
                        let _ = storage::save(&preferences_path, &state.preferences);
                        state.dirty = true;
                    }
                }
            }
        }
        let dt = last_frame.elapsed().as_secs_f32().min(0.1);
        last_frame = Instant::now();
        assets.active_heading.set(state.preferences.heading_font);
        assets.active_text.set(state.preferences.text_font);
        assets.heading_pct.set(state.preferences.heading_size_pct);
        assets.text_pct.set(state.preferences.text_size_pct);
        let navigation =
            view::navigation_for(&assets, state.preferences.language, state.show_smart_tab());
        let target = navigation.items[state.page_index()].x;
        let target_width = navigation.items[state.page_index()].w;
        if state.preferences.reduced_motion
            || ((pill - target).abs() < 0.2 && (pill_width - target_width).abs() < 0.2)
        {
            pill = target;
            pill_width = target_width;
        } else {
            pill += (target - pill) * (1. - (-20. * dt).exp());
            pill_width += (target_width - pill_width) * (1. - (-20. * dt).exp());
            state.dirty = true;
        }
        if renderer.take_fresh() {
            state.dirty = true;
        }
        // While a tab sits still, build the other tabs' text runs and icons one
        // per idle frame: otherwise the first switch to a tab tessellates and
        // decodes all of it inside the transition and the animation stutters.
        if visible
            && !state.animating()
            && state.overlay.is_none()
            && state.page_started.elapsed() > Duration::from_millis(1500)
        {
            let key = format!(
                "{:?} {:?} {} {} {:?}",
                state.preferences.heading_font,
                state.preferences.text_font,
                state.preferences.heading_size_pct,
                state.preferences.text_size_pct,
                window.drawable_size(),
            );
            if key != warm_key {
                warmed.clear();
                warm_key = key;
            }
            let next = [
                state::Page::Home,
                state::Page::Apps,
                state::Page::SmartHome,
                state::Page::Settings,
            ]
            .into_iter()
            .find(|page| {
                *page != state.page
                    && !warmed.contains(page)
                    && (*page != state::Page::SmartHome || state.show_smart_tab())
            });
            if let Some(page) = next {
                warmed.push(page);
                let shown = (state.page, state.scroll);
                state.page = page;
                state.scroll = 0.;
                let ahead = view::scene_with_pill(&state, &assets, pill, pill_width, now);
                (state.page, state.scroll) = shown;
                renderer.prepare(&ahead.draw);
                if prof_slow.is_some() {
                    eprintln!("SPLENDID_WARM {page:?}");
                }
            }
        }
        let final_frame = options.frames.is_some_and(|limit| frame + 1 >= limit)
            || (visible
                && options
                    .profile_frames
                    .is_some_and(|limit| presented + 1 >= limit));
        if ((state.dirty || options.profile_frames.is_some()) && visible) || final_frame {
            renderer.set_fonts(
                state.preferences.heading_font,
                state.preferences.text_font,
                state.preferences.heading_size_pct,
                state.preferences.text_size_pct,
            );
            assets.active_heading.set(state.preferences.heading_font);
            assets.active_text.set(state.preferences.text_font);
            assets.heading_pct.set(state.preferences.heading_size_pct);
            assets.text_pct.set(state.preferences.text_size_pct);
            scene = compose(&mut state, &assets, pill, pill_width, now);
            let (width, height) = window.drawable_size();
            if width > 0 && height > 0 {
                if final_frame && let Some(path) = &options.screenshot {
                    captured = Some(renderer.capture(
                        &scene.draw,
                        path,
                        options.capture_size.unwrap_or(Size::HD),
                    )?);
                }
                renderer.render(
                    &scene.draw,
                    width,
                    height,
                    webos
                        && (state.playback.is_some()
                            || (state.effective_background() == "video"
                                && state.video_frame_ready)),
                );
                window.gl_swap_window();
                if renderer.decoding() {
                    state.dirty = true;
                }
                // Auto profile is a moving three-second window of actual display
                // presentation intervals, not CPU-only submission time or idle waits.
                // Only animated frames count. Never increase resolution automatically:
                // repeated oscillation creates a worse experience than a lower tier.
                let present_at = Instant::now();
                let animated = state.animating()
                    || (pill - target).abs() > 0.2
                    || (pill_width - target_width).abs() > 0.2;
                if webos
                    && options.resolution.is_none()
                    && state.preferences.ui_resolution == model::UiResolution::Auto
                    && state.preferences.resolved_ui_resolution() != model::UiResolution::Hd
                    && options.profile_frames.is_none()
                {
                    if let Some(previous) = prior_present {
                        let delta = present_at.duration_since(previous).as_secs_f64() * 1000.;
                        if animated && (0.0..250.0).contains(&delta) {
                            animation_pacing.push_back((present_at, delta));
                            while animation_pacing.front().is_some_and(|(t, _)| {
                                present_at.duration_since(*t) > Duration::from_secs(5)
                            }) {
                                animation_pacing.pop_front();
                            }
                        } else if !animated {
                            animation_pacing.clear();
                        }
                    }
                    if animation_pacing.len() >= 55
                        && animation_pacing.front().is_some_and(|(t, _)| {
                            present_at.duration_since(*t) >= Duration::from_secs(3)
                        })
                    {
                        let mut sorted = animation_pacing
                            .iter()
                            .map(|(_, dt)| *dt)
                            .collect::<Vec<_>>();
                        sorted.sort_by(f64::total_cmp);
                        let p95 = sorted[(sorted.len() * 95).div_ceil(100) - 1];
                        let mean = sorted.iter().sum::<f64>() / sorted.len() as f64;
                        observed_resolutions.push((applied_surface, p95));
                        if p95 > 18.5 && mean > 17.5 {
                            let new_cap = state.preferences.resolved_ui_resolution().lower();
                            eprintln!(
                                "SPLENDID_AUTO_RESOLUTION_DOWNGRADE {} -> {} p95_ms={p95:.2} mean_ms={mean:.2} samples={}",
                                state.preferences.resolved_ui_resolution().short(),
                                new_cap.short(),
                                sorted.len()
                            );
                            state.preferences.auto_ui_cap = new_cap;
                            auto_downshifts += 1;
                            state.dirty = true;
                            let _ = storage::save(&preferences_path, &state.preferences);
                            animation_pacing.clear();
                        } else {
                            // Stable Auto tier. Recheck only if a new animation window begins.
                            animation_pacing.clear();
                        }
                    }
                }
                prior_present = Some(present_at);
                if presented == 0 {
                    startup_stage("first frame");
                    if webos {
                        let stats = renderer.stats();
                        eprintln!(
                            "Splendid vector text: {} glyphs, {} text runs, {} KiB glyph geometry, {} KiB GPU text",
                            stats.cached_glyphs,
                            stats.cached_text_runs,
                            stats.glyph_geometry_bytes / 1024,
                            stats.text_geometry_bytes / 1024,
                        );
                    }
                }
                presented += 1;
                // After a frame is up, never before: see `ui_sound` above.
                ui_sound.open_if(&sdl, state.ui_sounds_wanted());
                if let Some(limit) = prof_slow {
                    let now = Instant::now();
                    if let Some(previous) = slow_at {
                        let delta = now.duration_since(previous).as_secs_f64() * 1000.;
                        if delta > limit {
                            let stats = renderer.stats();
                            eprintln!(
                                "SPLENDID_SLOW frame={presented} dt={delta:.1} cpu={:.1} build={:.1} tess={} page={:?} focus={:?}",
                                stats.cpu_submission_ms,
                                stats.build_ms,
                                stats.glyph_tessellations,
                                state.page,
                                state.focus,
                            );
                        }
                    }
                    slow_at = Some(now);
                }
                if options.profile_frames.is_some() {
                    profile.record(
                        Instant::now(),
                        renderer.stats().cpu_submission_ms,
                        final_frame && options.screenshot.is_some(),
                    );
                }
                let drawable = Size::new(width, height);
                if last_drawable != Some(drawable) {
                    // Always on the TV: its log then shows the size really drawn at.
                    if webos || options.diagnostics.is_some() || options.resolution.is_some() {
                        eprintln!(
                            "Splendid drawable: {}x{}, density {:.3}x, 4K buffer: {}",
                            width,
                            height,
                            drawable.scale(),
                            drawable.is_4k()
                        );
                    }
                    last_drawable = Some(drawable);
                }
            }
            state.dirty = false;
        }
        frame += 1;
        if final_frame {
            running = false;
        }
        // Block until input instead of polling at frame rate on idle screens.
        // VSync paces animation; holds, scripted checks and icons still being
        // decoded need short timed wakes.
        let timeout = if !visible {
            250
        } else if pill != target
            || pill_width != target_width
            || state.animating()
            || edge_moving
            || options.profile_frames.is_some()
        {
            0
        } else if saver_running {
            33
        } else if art_running {
            15
        } else if sky_running {
            33
        } else if press.is_some()
            || options.frames.is_some()
            || assets.artwork.pending()
            || renderer.decoding()
            || video_swap_pending
        {
            8
        } else if let Some(flip) = state.caret_wake().filter(|_| visible) {
            // Wake when the caret next turns on or off, and no sooner.
            (flip.as_millis() as u32 + 1).min(100)
        } else {
            100
        };
        // A screen that stops answering says so in the launcher log, with where it was.
        let busy = woke.elapsed();
        if busy >= UI_STALL && presented > 0 {
            eprintln!(
                "Splendid UI thread: busy {} ms in one go (page {:?}, settings {:?}, section {}, focus {:?}, last frame {:.0} ms)",
                busy.as_millis(),
                state.page,
                state.settings_level,
                state.section,
                state.focus,
                renderer.stats().cpu_submission_ms,
            );
        }
        heartbeat.tick(frame, visible);
        queued_event = events.wait_event_timeout(timeout);
    }
    if text_active {
        video.text_input().stop();
    }
    if !options.script.is_empty() {
        return Err("Frame budget ended before the input script completed".into());
    }
    // A normal end (closed by SAM, the user or a signal): tell the supervisor it was no crash.
    safety_link::goodbye(run_dir.as_deref());
    if let Some(path) = options.dump {
        let state = serde_json::json!({ "page": state.page, "focus": state.focus, "query": state.query,
            "filter": state.filter, "preferences": state.preferences, "apps": state.apps().iter().map(|a| &a.id).collect::<Vec<_>>(),
            "error": state.error, "scroll": state.scroll, "home_scroll": state.home_scroll, "subpage": state.subpage, "modal": state.overlay.is_some(), "weather": state.weather,
            "inventory": state.inventory.apps,
            "ui_text": scene.draw.iter().filter_map(|draw| match draw { renderer::Draw::Text(value, ..) => Some(value), _ => None }).collect::<Vec<_>>() });
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&state).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(path) = options.diagnostics {
        let (width, height) = window.size();
        let (dw, dh) = window.drawable_size();
        let display_mode = window.display_index().ok().and_then(|index| video.current_display_mode(index).ok())
            .map(|mode| serde_json::json!({ "width": mode.w, "height": mode.h, "refresh_hz": mode.refresh_rate }));
        let report = serde_json::json!({
            "logical_layout": Size::HD, "requested_window": requested,
            "window": Size::new(width, height), "drawable": Size::new(dw, dh),
            "display_mode": display_mode,
            "drawable_is_4k": Size::new(dw, dh).is_4k(), "presented_frames": presented,
            "graphics": renderer.info, "last_presented": renderer.stats(), "capture": captured,
            "profile": options.profile_frames.map(|_| profile.summary()),
            "ui_resolution": state.preferences.ui_resolution,
            "ui_auto_cap":state.preferences.auto_ui_cap,
            "ui_applied_surface":applied_surface,
            "ui_resolution_changes":resolution_change_count,
            "ui_auto_downshifts":auto_downshifts,
            "ui_animation_p95_windows":observed_resolutions,
        });
        std::fs::write(
            path,
            serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn pointer_position(window: &sdl2::video::Window, x: i32, y: i32) -> Option<(f32, f32)> {
    let (width, height) = window.size();
    let scale = (width as f32 / 1920.).min(height as f32 / 1080.);
    if scale <= 0. {
        return None;
    }
    Some((
        (x as f32 - (width as f32 - 1920. * scale) / 2.) / scale,
        (y as f32 - (height as f32 - 1080. * scale) / 2.) / scale,
    ))
}

/// Cursor resting near the left/right screen edge over a Home row: which row,
/// and a signed push (−1…1) that grows towards the edge.
fn edge_lane(
    state: &State,
    controls: &[state::Control],
    (px, py): (f32, f32),
) -> Option<(Lane, f32)> {
    const ZONE: f32 = 140.;
    if state.page != state::Page::Home
        || !state.pointer
        || state.overlay.is_some()
        || state.moving.is_some()
    {
        return None;
    }
    let push = if px > 1920. - ZONE {
        (px - (1920. - ZONE)) / ZONE
    } else if px < ZONE {
        -(ZONE - px) / ZONE
    } else {
        return None;
    };
    controls.iter().find_map(|c| {
        let inside = py >= c.rect.y && py <= c.rect.y + c.rect.h;
        match &c.target {
            state::Target::App(_) if inside => Some((Lane::Favorites, push)),
            state::Target::StackCard(row, _) if inside => Some((Lane::Stack(*row), push)),
            _ => None,
        }
    })
}

fn hit(
    controls: &[state::Control],
    window: &sdl2::video::Window,
    x: i32,
    y: i32,
    state: &State,
) -> Option<Target> {
    let (x, y) = pointer_position(window, x, y)?;
    controls
        .iter()
        .rev()
        .find(|control| {
            control.rect.contains(x, y)
                && (!control.scrollable
                    || ((state::HOME_VIEWPORT_LEFT..state::HOME_VIEWPORT_RIGHT).contains(&x)
                        && y >= 108.8
                        && y < state.main_bottom()))
        })
        .map(|control| control.target.clone())
}
