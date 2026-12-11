//! Blocking platform work runs on one worker, never in the SDL/UI thread.
//! TV calls originate from this native executable's LS2 connection, not a CLI
//! process trying to impersonate its application identity.
use crate::{
    app_artwork,
    model::{App, Input, Inventory, demo_inventory, valid_app_id},
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::mpsc, thread};

pub const APP_ID: &str = "uk.scoty.splendid";
pub const HOME_ID: &str = "com.webos.app.home";

/// The staged Home's marker: the helper writes `splendid` (helper/src/home.rs), older notes
/// said the app id; either one means Splendid is Home now.
pub(crate) fn is_home_marker(marker: &str) -> bool {
    matches!(marker.trim(), "splendid" | APP_ID)
}

pub fn redirect_to_home() -> Result<bool, String> {
    // The root-only integration mounts this marker with its native Home
    // manifest. A normal tile launch then opens that same instance instead of
    // starting a second renderer writing the same preferences.
    if std::fs::read_to_string("/usr/palm/applications/com.webos.app.home/.splendid-home")
        .is_ok_and(|marker| is_home_marker(&marker))
    {
        thread::spawn(|| {
            call(
                "luna://com.webos.applicationManager/launch",
                json!({"id": HOME_ID}),
            )
        })
        .join()
        .map_err(|_| "Home launch worker failed".to_string())??;
        return Ok(true);
    }
    Ok(false)
}

pub enum Request {
    Refresh,
    Launch(String),
    /// An app opened at a title: id and launch parameters (`contentTarget` and the like).
    LaunchWith(String, Value),
    /// Open Splendid's web player app with these launch parameters. They hold
    /// signed URLs and a token, so they are never logged.
    /// Open a title: Splendid Player (native) with `native` params when given, else, or when it
    /// is not installed and `require_native` is false, the web player with `web` params.
    Player {
        native: Option<Value>,
        web: Value,
        require_native: bool,
    },
    /// Read root features, after applying a change when one is given.
    Root(Option<RootSet>),
    /// Which HDMI ports carry a picture right now.
    Signals,
    /// Read the TV controls, after applying a change when one is given.
    Tv(Option<crate::tv_controls::Change>),
    /// Read PicCap and Hue Sync, after applying a change when one is given. On a worker of its
    /// own: starting Hue Sync can take ten seconds, and nothing else waits for it.
    Ambient(Option<crate::tv_controls::Change>),
    /// A safety-net command through splendidctl as root (enable, disable, lg-home, resume,
    /// rollback, stock).
    Safety(&'static str),
    /// Splendid as Home asked in a copy opened as an app: as root, this package's helper first
    /// hands over what this copy (`pid`) saved in its settings `folder`, as it sees it, for Home
    /// to take as it starts; then `enable`.
    HandOver {
        pid: u32,
        folder: String,
    },
    /// Read the player catalog, the installed players and the helper's progress.
    Packages,
    /// Install (in the background) or remove a player, as root.
    Package(PackageAction, String),
    /// Pair with a Splendid server, take the request back, or disconnect (as root).
    Remote(RemoteCall),
    /// How pairing stands (the helper's board).
    PairingBoard,
    /// The apps in memory, after closing these first when given.
    Running(Option<Vec<String>>),
    /// Remove an app.
    Uninstall(String),
    /// The remote's battery and the TV's screen-saver time.
    Glance,
    /// What the TV shows now (`tvpower`): LG's screen saver does not hide Splendid's window.
    PowerState,
    /// Idle for the chosen hours: turn the TV off if Splendid or a screen saver is in front.
    IdleOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteCall {
    Pair(String),
    Cancel,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageAction {
    Install,
    Remove,
}
pub enum Response {
    Inventory(Result<(Inventory, Option<String>), String>),
    Launched(Result<(), String>),
    /// `None` when Homebrew Channel has no root: Splendid runs as a plain app.
    Root(Result<Option<RootStatus>, String>),
    /// (HDMI port number, picture present).
    Signals(Vec<(u8, bool)>),
    /// TV controls after a read or change; the error of a refused change.
    Tv(crate::tv_controls::TvState, Option<String>),
    /// PicCap and Hue Sync after a read or change; the error of a refused change.
    Ambient(crate::tv_controls::TvState, Option<String>),
    Safety(&'static str, Result<String, String>),
    /// `enable` after the settings hand-over: done, or why not.
    HandedOver(Result<String, String>),
    Packages(crate::packages::Packages),
    Package(PackageAction, String, Result<(), String>),
    /// The helper's answer (its JSON) or why it failed.
    Remote(RemoteCall, Result<String, String>),
    PairingBoard(Option<crate::server_link::Board>),
    /// A title needs this player and it is not installed.
    PlayerMissing(&'static str),
    /// The apps in memory; the error of a refused close.
    Running(
        Result<Vec<crate::tv_apps::RunningApp>, String>,
        Option<String>,
    ),
    Uninstalled(String, Result<(), String>),
    Glance {
        battery: Option<crate::tv_apps::Battery>,
        saver_minutes: Option<u32>,
    },
    /// The TV's power state (`Active`, `Screen Saver`, `Screen Off` ...); `None` when unknown.
    PowerState(Option<String>),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RootStatus {
    /// Splendid opens when the TV turns on (boot and Quick Start+ wake).
    pub wake: bool,
    /// LG «Home Auto Launch»; `None` when the TV did not answer.
    pub home_auto_launch: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RootSet {
    Wake(bool),
    HomeAutoLaunch(bool),
}

pub struct Platform {
    sender: mpsc::Sender<Request>,
    ambient: mpsc::Sender<Option<crate::tv_controls::Change>>,
    pub receiver: mpsc::Receiver<Response>,
    pub webos: bool,
}

impl Platform {
    pub fn new(webos: bool) -> Self {
        let (sender, requests) = mpsc::channel();
        let (responses, receiver) = mpsc::channel();
        let (ambient, changes) = mpsc::channel();
        let to_ui = responses.clone();
        thread::spawn(move || {
            let mut demo = crate::tv_controls::demo_ambient();
            while let Ok(change) = changes.recv() {
                let (tv, error) = ambient_request(webos, change, &mut demo);
                if to_ui.send(Response::Ambient(tv, error)).is_err() {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut demo = crate::tv_controls::demo_ambient();
            while let Ok(request) = requests.recv() {
                let response = match request {
                    Request::Refresh => Response::Inventory(if webos {
                        inventory()
                    } else {
                        Ok((demo_inventory(), None))
                    }),
                    Request::Tv(change) => {
                        if webos {
                            let error = change
                                .as_ref()
                                .and_then(|c| crate::tv_controls::apply(&TvLuna, c).err());
                            Response::Tv(crate::tv_controls::read(&TvLuna), error)
                        } else {
                            Response::Tv(crate::tv_controls::demo(), None)
                        }
                    }
                    Request::Ambient(change) => {
                        let (tv, error) = ambient_request(webos, change, &mut demo);
                        Response::Ambient(tv, error)
                    }
                    Request::Safety(word) => Response::Safety(
                        word,
                        if webos {
                            safety_command(word, "")
                        } else {
                            Err("Desktop preview: the safety net runs on the TV".into())
                        },
                    ),
                    Request::HandOver { pid, folder } => Response::HandedOver(if webos {
                        hand_over_command(pid, &folder)
                    } else {
                        Err("Desktop preview: the safety net runs on the TV".into())
                    }),
                    Request::Signals => Response::Signals(if webos {
                        hdmi_signals().unwrap_or_default()
                    } else {
                        vec![]
                    }),
                    Request::Root(change) => Response::Root(if webos {
                        root_features(change)
                    } else {
                        Ok(
                            std::env::var_os("SPLENDID_ROOT_PREVIEW").map(|_| RootStatus {
                                wake: true,
                                home_auto_launch: Some(false),
                            }),
                        )
                    }),
                    Request::Player {
                        native,
                        web,
                        require_native,
                    } => match webos.then(|| launch_player(native, web, require_native)) {
                        Some(Err(PlayerError::Missing(id))) => Response::PlayerMissing(id),
                        Some(Err(PlayerError::Failed(error))) => Response::Launched(Err(error)),
                        _ => Response::Launched(Ok(())),
                    },
                    Request::Packages => {
                        // A desktop preview can stage a TV's files under another folder.
                        let root = std::env::var_os("SPLENDID_PACKAGES_ROOT")
                            .filter(|_| !webos)
                            .map_or_else(|| std::path::PathBuf::from("/"), Into::into);
                        Response::Packages(crate::packages::read(
                            crate::packages::load_catalog(app_dir().as_deref()),
                            &root,
                        ))
                    }
                    Request::Remote(call) => {
                        let result = if webos {
                            remote_command(&call)
                        } else {
                            Err("Desktop preview: pairing runs on the TV".into())
                        };
                        Response::Remote(call, result)
                    }
                    Request::PairingBoard => Response::PairingBoard(
                        crate::safety_link::run_dir(webos)
                            .and_then(|dir| crate::server_link::read_board(&dir)),
                    ),
                    Request::Package(action, id) => {
                        let result = if webos {
                            package_command(action, &id)
                        } else {
                            Err("Desktop preview: players install on the TV".into())
                        };
                        Response::Package(action, id, result)
                    }
                    Request::Running(close) => {
                        if webos {
                            let error = close.as_ref().and_then(|ids| {
                                crate::tv_apps::close(&TvLuna, ids, &|| {
                                    thread::sleep(std::time::Duration::from_millis(200))
                                })
                                .err()
                            });
                            let ready = crate::home_care::ready_now(
                                crate::safety_link::run_dir(true).as_deref(),
                            );
                            let running =
                                crate::tv_apps::running(&TvLuna, &|_| None).map(|mut apps| {
                                    for app in &mut apps {
                                        app.ready = ready.contains(&app.id);
                                    }
                                    apps
                                });
                            Response::Running(running, error)
                        } else {
                            let mut apps = crate::tv_apps::demo_running();
                            if let Some(ids) = &close {
                                apps.retain(|a| !ids.contains(&a.id));
                            }
                            Response::Running(Ok(apps), None)
                        }
                    }
                    Request::Uninstall(id) => {
                        let result = if webos {
                            crate::tv_apps::uninstall(&TvLuna, &id)
                        } else {
                            Err("Desktop preview: apps are removed on the TV".into())
                        };
                        Response::Uninstalled(id, result)
                    }
                    Request::Glance => {
                        if webos {
                            Response::Glance {
                                battery: crate::tv_apps::battery(&TvLuna),
                                saver_minutes: crate::tv_apps::screen_saver_minutes(&TvLuna),
                            }
                        } else {
                            Response::Glance {
                                battery: std::env::var("SPLENDID_REMOTE_BATTERY")
                                    .ok()
                                    .and_then(|v| v.parse().ok())
                                    .map(crate::tv_apps::Battery::Percent),
                                // With SPLENDID_TV_POWER, to try LG's saver coming over Splendid.
                                saver_minutes: std::env::var("SPLENDID_TV_SAVER_MINUTES")
                                    .ok()
                                    .and_then(|v| v.parse().ok())
                                    .filter(|m| *m > 0),
                            }
                        }
                    }
                    Request::PowerState => Response::PowerState(if webos {
                        crate::tv_apps::power_state(&TvLuna)
                    } else {
                        // Desktop preview: SPLENDID_TV_POWER="Screen Saver" plays LG's saver.
                        std::env::var("SPLENDID_TV_POWER").ok()
                    }),
                    Request::IdleOff => {
                        if webos {
                            match crate::tv_apps::idle_off(&TvLuna) {
                                Ok(true) => eprintln!("Splendid: idle time reached, TV off"),
                                Ok(false) => {
                                    eprintln!("Splendid: idle time reached, another app in front")
                                }
                                Err(e) => eprintln!("Splendid: idle power-off refused: {e}"),
                            }
                        }
                        continue;
                    }
                    Request::Launch(id) => Response::Launched(if webos {
                        if crate::scroll_preview::is_placeholder(&id) {
                            Err("Scroll preview cards cannot be launched".into())
                        } else if !valid_app_id(&id) {
                            Err("Invalid application identifier".into())
                        } else {
                            call(
                                "luna://com.webos.applicationManager/launch",
                                json!({"id": id}),
                            )
                            .map(|_| ())
                        }
                    } else {
                        Ok(())
                    }),
                    Request::LaunchWith(id, params) => Response::Launched(if webos {
                        if !valid_app_id(&id) || !params.is_object() {
                            Err("Invalid application identifier".into())
                        } else {
                            call(
                                "luna://com.webos.applicationManager/launch",
                                json!({"id": id, "params": params}),
                            )
                            .map(|_| ())
                        }
                    } else {
                        Ok(())
                    }),
                };
                if responses.send(response).is_err() {
                    break;
                }
            }
        });
        Self {
            sender,
            ambient,
            receiver,
            webos,
        }
    }

    pub fn send(&self, request: Request) {
        let _ = match request {
            Request::Ambient(change) => self.ambient.send(change).map_err(|_| ()),
            other => self.sender.send(other).map_err(|_| ()),
        };
    }
}

/// Applies an ambient-light change when given, then reads PicCap and Hue Sync. The desktop
/// preview keeps its own values.
fn ambient_request(
    webos: bool,
    change: Option<crate::tv_controls::Change>,
    demo: &mut crate::tv_controls::TvState,
) -> (crate::tv_controls::TvState, Option<String>) {
    if webos {
        let error = change
            .as_ref()
            .and_then(|c| crate::tv_controls::apply(&TvLuna, c).err());
        return (crate::tv_controls::read_ambient(&TvLuna), error);
    }
    if let Some(change) = change {
        demo.values.insert(change.id, change.value);
    }
    (demo.clone(), None)
}

/// The web player: a small web app around the TV's web video element (every webOS).
pub const WEB_PLAYER_ID: &str = "uk.scoty.splendid.webplayer";
/// Splendid Player: the native Jellyfin player (GPL-3.0 companion app, based on JellyRust).
pub const NATIVE_PLAYER_ID: &str = "uk.scoty.splendid.player";

/// Launches an app directly. A getAppInfo preflight may need extra permissions on some webOS
/// versions even when launching works, so a missing app is recognised from the launch error
/// (or, failing that, from getAppInfo afterwards).
fn launch_app(id: &str, params: Value) -> Result<(), Result<String, String>> {
    call(
        "luna://com.webos.applicationManager/launch",
        json!({"id": id, "params": params}),
    )
    .map(|_| ())
    .map_err(|launch_error| {
        if player_not_installed(&launch_error)
            || call(
                "luna://com.webos.applicationManager/getAppInfo",
                json!({"id": id}),
            )
            .err()
            .is_some_and(|error| player_not_installed(&error))
        {
            Ok(launch_error)
        } else {
            Err(launch_error)
        }
    })
}

enum PlayerError {
    /// The player this title needs is not installed (the better one when neither is).
    Missing(&'static str),
    Failed(String),
}

/// `Err(Ok(_))` from `launch_app`: the app is not installed.
fn launch_player(
    native: Option<Value>,
    web: Value,
    require_native: bool,
) -> Result<(), PlayerError> {
    let wanted_native = native.is_some();
    if let Some(params) = native {
        match launch_app(NATIVE_PLAYER_ID, params) {
            Ok(()) => return Ok(()),
            Err(Ok(_)) if require_native => return Err(PlayerError::Missing(NATIVE_PLAYER_ID)),
            Err(Ok(_)) => {}
            Err(Err(error)) => return Err(PlayerError::Failed(error)),
        }
    }
    launch_app(WEB_PLAYER_ID, web).map_err(|e| match e {
        // Neither is installed: offer the one made for this title.
        Ok(_) if wanted_native => PlayerError::Missing(NATIVE_PLAYER_ID),
        Ok(_) => PlayerError::Missing(WEB_PLAYER_ID),
        Err(error) => PlayerError::Failed(error),
    })
}

/// Splendid's app directory (where the executable is).
fn app_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
}

/// Installs (detached: the download takes a while; progress goes to the helper's board) or
/// removes a player, as root through the Homebrew Channel. Uses the helper from Splendid's own
/// package, which matches the catalog next to it.
fn package_command(action: PackageAction, id: &str) -> Result<(), String> {
    if id != NATIVE_PLAYER_ID && id != WEB_PLAYER_ID {
        return Err("Unknown player".into());
    }
    let app = app_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let helper = format!("'{}/splendid-helper'", app.replace('\'', "'\\''"));
    let root = "[ \"$(id -u)\" = 0 ] || { echo 'Installing players needs a rooted TV (Homebrew Channel)'; exit 1; }";
    let command = match action {
        PackageAction::Install => format!(
            "{root}; cd / && if command -v systemd-run >/dev/null 2>&1; then run=\"systemd-run --scope --quiet --\"; else run=nohup; fi; $run {helper} package install {id} </dev/null >/dev/null 2>&1 & echo started"
        ),
        PackageAction::Remove => format!("{root}; {helper} package remove {id} 2>&1"),
    };
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({ "command": command }),
    )
    .map_err(|_| "Installing players needs a rooted TV with the Homebrew Channel".to_owned())?;
    let out = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("");
    if envelope.get("returnValue").and_then(Value::as_bool) == Some(true)
        && !out.contains("splendid-helper:")
    {
        Ok(())
    } else {
        Err(out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("The TV refused")
            .trim_start_matches("splendid-helper: ")
            .chars()
            .take(200)
            .collect())
    }
}

/// Pairs with a Splendid server (the helper asks it, then waits detached), takes the request
/// back, or disconnects: as root through the Homebrew Channel, with the helper from Splendid's own
/// package.
fn remote_command(remote: &RemoteCall) -> Result<String, String> {
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let app = app_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let helper = quote(&format!("{app}/splendid-helper"));
    let args = match remote {
        RemoteCall::Pair(url) => {
            if crate::server_link::plain_url(url).is_none() {
                return Err("Invalid server address".into());
            }
            format!("remote pair {}", quote(url))
        }
        RemoteCall::Cancel => "remote pair-cancel".into(),
        RemoteCall::Off => "remote off".into(),
    };
    let command = format!(
        "[ \"$(id -u)\" = 0 ] || {{ echo 'splendid-helper: Connecting a server needs a rooted TV (Homebrew Channel)'; exit 1; }}; cd / && {helper} {args} 2>&1"
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({ "command": command }),
    )
    .map_err(|_| "Connecting a server needs a rooted TV with the Homebrew Channel".to_owned())?;
    let out = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if envelope.get("returnValue").and_then(Value::as_bool) == Some(true)
        && !out.contains("splendid-helper:")
    {
        Ok(out)
    } else {
        Err(out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("The TV refused")
            .trim_start_matches("splendid-helper: ")
            .chars()
            .take(200)
            .collect())
    }
}

// webOS versions use slightly different texts for unknown application IDs.
fn player_not_installed(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "not installed",
        "not found",
        "does not exist",
        "unknown application",
        "invalid appid",
    ]
    .iter()
    .any(|part| error.contains(part))
}

fn call(uri: &str, payload: Value) -> Result<Value, String> {
    #[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
    let response = crate::luna::call(uri, &payload);
    #[cfg(not(all(feature = "webos", target_os = "linux", target_arch = "arm")))]
    let response: Result<Value, String> = {
        let _ = payload;
        Err("Native Luna services are only available in an ARM webOS build".into())
    };
    response.and_then(checked_response).map_err(|error| {
        let error = format!("{uri}: {error}");
        eprintln!("Splendid TV service: {error}");
        error
    })
}

/// Luna for TV controls: as root through Homebrew Channel's exec when it has root, else as the app.
struct TvLuna;

impl crate::tv_controls::Luna for TvLuna {
    fn call(&self, uri: &str, payload: Value) -> Result<Value, String> {
        let quoted = format!("'{}'", payload.to_string().replace('\'', "'\\''"));
        let command = format!(
            "[ \"$(id -u)\" = 0 ] || exit 1; /usr/bin/luna-send -n 1 -w 4000 {uri} {quoted}"
        );
        if let Ok(out) = self.root_shell(&command)
            && let Some(start) = out.find('{')
            && let Ok(value) = serde_json::from_str::<Value>(out[start..].trim())
        {
            return Ok(value);
        }
        call(uri, payload)
    }
    fn root_shell(&self, command: &str) -> Result<String, String> {
        let envelope = call(
            "luna://org.webosbrew.hbchannel.service/exec",
            json!({ "command": command }),
        )?;
        if envelope.get("returnValue").and_then(Value::as_bool) != Some(true) {
            return Err("Homebrew Channel refused the command".into());
        }
        Ok(envelope
            .get("stdoutString")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned())
    }
}

/// Splendid as Home from a copy opened as an app: this package's helper (the same build as this
/// launcher, whatever recovery copy is installed) copies what this copy saved for Home, then
/// `enable` runs. How the hand-over went is in supervisor.log; it never stops the takeover.
fn hand_over_command(pid: u32, folder: &str) -> Result<String, String> {
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let app = app_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    let helper = quote(&format!("{app}/splendid-helper"));
    let folder = quote(folder);
    safety_command(
        "enable",
        &format!("{helper} hand-over {pid} {folder} >/dev/null 2>&1; "),
    )
}

/// Runs splendidctl as root: the recovery copy when installed, else the package's own. `before`
/// is shell run first, as root.
fn safety_command(word: &'static str, before: &str) -> Result<String, String> {
    if !matches!(
        word,
        "enable" | "disable" | "lg-home" | "resume" | "rollback" | "stock"
    ) {
        return Err("Unknown safety command".into());
    }
    let app = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let quoted = format!("'{}'", app.replace('\'', "'\\''"));
    let command = format!(
        "[ \"$(id -u)\" = 0 ] || {{ echo 'Splendid as Home needs a rooted TV (Homebrew Channel)' >&2; exit 1; }}; \
         {before}S=/var/lib/splendid/bin/splendidctl; [ -x \"$S\" ] || S={quoted}/tv/splendidctl; sh \"$S\" {word} 2>&1"
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({ "command": command }),
    )
    .map_err(|_| "Splendid as Home needs a rooted TV with the Homebrew Channel".to_owned())?;
    let out = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    if envelope.get("returnValue").and_then(Value::as_bool) == Some(true)
        && !out.contains("splendid-helper:")
    {
        Ok(out)
    } else {
        Err(out
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("The command failed")
            .trim_start_matches("splendid-helper: ")
            .chars()
            .take(200)
            .collect())
    }
}

fn checked_response(value: Value) -> Result<Value, String> {
    if value.get("returnValue").and_then(Value::as_bool) != Some(true) {
        return Err(value
            .get("errorText")
            .and_then(Value::as_str)
            .unwrap_or("The TV denied this action")
            .chars()
            .take(240)
            .collect());
    }
    Ok(value)
}

fn inventory_read(uri: &str, field: &str) -> Result<Value, String> {
    // Without root, ask the service as Splendid itself; keep the root error when
    // the TV refuses that too.
    root_inventory_read(uri, field).or_else(|root_error| {
        call(uri, json!({}))
            .ok()
            .and_then(|reply| reply.get(field).cloned())
            .ok_or(root_error)
    })
}

fn root_inventory_read(uri: &str, field: &str) -> Result<Value, String> {
    // Only these fixed inventory commands use Homebrew's elevated service.
    // Use the same one-reply invocation as the web launcher, without guessing
    // CLI behavior from a firmware-version string.
    let command = format!(
        "if [ \"$(id -u)\" = 0 ]; then /usr/bin/luna-send -n 1 -w 4000 {uri} '{{}}'; else printf '%s\\n' '{{\"returnValue\":false,\"errorText\":\"Homebrew Channel needs root access\"}}'; fi"
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    inventory_payload(&envelope, field).map_err(|error| {
        let error = format!("{uri}: {error}");
        eprintln!("Splendid TV inventory: {error}");
        error
    })
}

pub fn read_app_icons(source: &app_artwork::Source) -> Result<Vec<Vec<u8>>, String> {
    if !cfg!(feature = "webos") {
        return Err("Installed artwork is only read on TV builds".into());
    }
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    let command = format!(
        "/usr/bin/node -e {} {}",
        quote(include_str!("../tv/read-app-icon.cjs")),
        quote(&serde_json::to_string(source).map_err(|e| e.to_string())?)
    );
    let envelope = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )?;
    let icons = inventory_payload(&envelope, "icons")?;
    let mut remaining = app_artwork::MAX_FILE;
    icons
        .as_array()
        .ok_or("Invalid installed icon reply")?
        .iter()
        .map(|value| {
            let hex = value.as_str().ok_or("Invalid installed icon data")?;
            if hex.len() % 2 != 0 || hex.len() / 2 > remaining {
                return Err("Installed icon reply exceeds its size limit".into());
            }
            remaining -= hex.len() / 2;
            hex.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    let digit = |b: u8| {
                        (b as char)
                            .to_digit(16)
                            .ok_or("Invalid installed icon encoding")
                    };
                    Ok((digit(pair[0])? * 16 + digit(pair[1])?) as u8)
                })
                .collect()
        })
        .collect()
}

fn output_excerpt(output: &str) -> String {
    output
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control())
        .take(320)
        .collect()
}

fn inventory_payload(envelope: &Value, field: &str) -> Result<Value, String> {
    let stdout = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let stderr = envelope
        .get("stderrString")
        .and_then(Value::as_str)
        .unwrap_or("");
    let failure = |reason: &str| {
        format!(
            "{reason}; stdout: {}; stderr: {}",
            output_excerpt(stdout),
            output_excerpt(stderr),
        )
    };
    for key in ["returnCode", "exitCode"] {
        if let Some(code) = envelope.get(key)
            && code != 0
            && code != "0"
        {
            return Err(failure(&format!(
                "Homebrew inventory command failed ({key}={code})"
            )));
        }
    }
    if stdout.trim().is_empty() {
        return Err(failure("Homebrew returned no inventory"));
    }
    if stdout.len() > 2 * 1024 * 1024 {
        return Err("Homebrew inventory exceeds the 2 MiB limit".into());
    }
    // Parse an entire JSON object, including pretty-printed multi-line replies.
    // A stream parser permits CLI timing text after that object; a preamble can
    // precede its opening brace. Never mistake a nested one-line app for a reply.
    let start = stdout
        .find('{')
        .ok_or_else(|| failure("Homebrew inventory contains no JSON object"))?;
    let response = serde_json::Deserializer::from_str(&stdout[start..])
        .into_iter::<Value>()
        .next()
        .ok_or_else(|| failure("Homebrew inventory contains no JSON reply"))?
        .map_err(|error| {
            failure(&format!(
                "Homebrew inventory JSON could not be parsed: {error}"
            ))
        })?;
    if !response.is_object() || !response.get("returnValue").is_some_and(Value::is_boolean) {
        return Err(failure("Homebrew inventory JSON is not a Luna response"));
    }
    let response = checked_response(response)?;
    response
        .get(field)
        .cloned()
        .ok_or_else(|| format!("Missing TV inventory field: {field}"))
}

const WAKE_SCRIPT: &str = "/var/lib/webosbrew/init.d/71-splendid-wake";
const WAKE_OFF: &str = "/var/lib/webosbrew/splendid-autostart-disabled";

fn root_features(change: Option<RootSet>) -> Result<Option<RootStatus>, String> {
    let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
    // Stop the running watcher and its subscription before switching.
    // The pid file is root's (/var/run); the pid must be a number naming the watcher itself.
    let stop = "p=$(cat /var/run/splendid-wake.pid 2>/dev/null); case \"$p\" in ''|*[!0-9]*) ;; *) if grep -q splendid-wake /proc/$p/cmdline 2>/dev/null; then pkill -P \"$p\"; kill \"$p\"; fi;; esac; rm -f /var/run/splendid-wake.pid";
    let apply = match change {
        None => String::new(),
        Some(RootSet::Wake(true)) => format!(
            "{stop}; printf '%s' {} > {WAKE_SCRIPT} && chmod 755 {WAKE_SCRIPT} && rm -f {WAKE_OFF} && {WAKE_SCRIPT}; ",
            quote(include_str!("../tv/splendid-wake.sh"))
        ),
        Some(RootSet::Wake(false)) => format!("touch {WAKE_OFF}; {stop}; "),
        Some(RootSet::HomeAutoLaunch(on)) => format!(
            "/usr/bin/luna-send -n 1 -w 4000 luna://com.webos.settingsservice/setSystemSettings '{{\"category\":\"general\",\"settings\":{{\"homeAutoLaunch\":\"{}\"}}}}' >/dev/null; ",
            if on { "on" } else { "off" }
        ),
    };
    let command = format!(
        "if [ \"$(id -u)\" != 0 ]; then echo noroot; exit 0; fi; {apply}echo root; \
         if [ -f {WAKE_SCRIPT} ] && [ ! -e {WAKE_OFF} ]; then echo wake; fi; \
         /usr/bin/luna-send -n 1 -w 4000 luna://com.webos.settingsservice/getSystemSettings '{{\"category\":\"general\",\"keys\":[\"homeAutoLaunch\"]}}'"
    );
    // Without Homebrew Channel the exec service does not exist: no root.
    let Ok(envelope) = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    ) else {
        return Ok(None);
    };
    let stdout = envelope
        .get("stdoutString")
        .and_then(Value::as_str)
        .unwrap_or("");
    Ok(parse_root_status(stdout))
}

pub fn parse_root_status(stdout: &str) -> Option<RootStatus> {
    let lines: Vec<&str> = stdout.lines().map(str::trim).collect();
    if !lines.contains(&"root") {
        return None;
    }
    let compact: String = stdout.chars().filter(|c| !c.is_whitespace()).collect();
    Some(RootStatus {
        wake: lines.contains(&"wake"),
        home_auto_launch: if compact.contains("\"homeAutoLaunch\":\"on\"") {
            Some(true)
        } else if compact.contains("\"homeAutoLaunch\":\"off\"") {
            Some(false)
        } else {
            None
        },
    })
}

/// Picture present per HDMI port. The reply lists every port whatever id is
/// asked for. Root first (always allowed), then Splendid's own call.
fn hdmi_signals() -> Result<Vec<(u8, bool)>, String> {
    let uri = "luna://com.webos.service.eim/getHDMISignalInfo";
    let command = format!(
        "if [ \"$(id -u)\" = 0 ]; then /usr/bin/luna-send -n 1 -w 3000 {uri} '{{\"id\":\"HDMI_1\"}}'; fi"
    );
    let root = call(
        "luna://org.webosbrew.hbchannel.service/exec",
        json!({"command": command}),
    )
    .ok()
    .and_then(|envelope| {
        let stdout = envelope.get("stdoutString")?.as_str()?.to_owned();
        let start = stdout.find('{')?;
        serde_json::Deserializer::from_str(&stdout[start..])
            .into_iter::<Value>()
            .next()?
            .ok()
    });
    let reply = match root {
        Some(reply) => reply,
        None => call(uri, json!({"id": "HDMI_1"}))?,
    };
    Ok(parse_signals(&reply))
}

pub fn parse_signals(reply: &Value) -> Vec<(u8, bool)> {
    (1..=4u8)
        .filter_map(|n| {
            let signal = reply.get(format!("HDMI{n}"))?.get("signal")?.as_str()?;
            Some((n, signal.eq_ignore_ascii_case("true")))
        })
        .collect()
}

fn inventory() -> Result<(Inventory, Option<String>), String> {
    let apps = normalize_apps(&inventory_read(
        "luna://com.webos.applicationManager/listApps",
        "apps",
    )?)?;
    let inputs = inventory_read("luna://com.webos.service.eim/getAllInputStatus", "devices")
        .and_then(|raw| normalize_inputs(&raw));
    match inputs {
        Ok(mut inputs) => {
            crate::model::apply_signals(&mut inputs, &hdmi_signals().unwrap_or_default());
            eprintln!(
                "Splendid TV inventory: {} apps, {} inputs",
                apps.len(),
                inputs.len()
            );
            Ok((Inventory { apps, inputs }, None))
        }
        Err(error) => Ok((
            Inventory {
                apps,
                inputs: vec![],
            },
            Some(format!("Inputs could not be refreshed: {error}")),
        )),
    }
}

fn title(value: Option<&str>, fallback: &str) -> String {
    let clean: String = value
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(120)
        .collect();
    if clean.trim().is_empty() {
        fallback.into()
    } else {
        clean.trim().into()
    }
}

pub fn normalize_apps(raw: &Value) -> Result<Vec<App>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 1000)
        .ok_or("Invalid app inventory")?;
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for entry in entries {
        let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| valid_app_id(id))
        else {
            continue;
        };
        let live = id == "com.webos.app.livetv";
        let visible = entry.get("visible");
        if id == APP_ID
            || id == "uk.scoty.splendid"
            || id == "com.luma.native"
            || id == "com.luma.launcher"
            || id == "com.luma.launcher.native"
            || id == "com.webos.app.home"
            || id.starts_with("com.webos.app.hdmi")
            || id.starts_with("com.webos.app.externalinput.")
            || (!live && (visible == Some(&json!(false)) || visible == Some(&json!("false"))))
            || (!live
                && ["com.webos.", "com.palm.", "com.lge."]
                    .iter()
                    .any(|prefix| id.starts_with(prefix))
                && visible != Some(&json!(true)))
            || !seen.insert(id)
        {
            continue;
        }
        let mut app = App::with_hints(
            id,
            &title(entry.get("title").and_then(Value::as_str), id),
            crate::app_category::Hints::from_appinfo(entry),
        );
        app.icon = Some(app_artwork::Source::new(id, entry));
        apps.push(app);
    }
    apps.sort_by_key(|a| a.title.to_lowercase());
    Ok(apps)
}

/// The names HDMI-CEC devices on a port give themselves (eim's `subList`, GlassHouse): one
/// device by its name; behind a receiver, the devices behind it rather than the receiver.
pub fn cec_name(entry: &Value) -> Option<String> {
    let mut devices: Vec<(u64, String)> = vec![];
    for sub in entry.get("subList")?.as_array()?.iter().take(16) {
        if sub.get("id").and_then(Value::as_str) != Some("SIMPLINK") {
            continue;
        }
        let Some(name) = sub.get("osdName").and_then(Value::as_str) else {
            continue;
        };
        let name = title(
            Some(&name.split_whitespace().collect::<Vec<_>>().join(" ")),
            "",
        );
        if name.is_empty() || devices.iter().any(|(_, n)| *n == name) {
            continue;
        }
        let depth = sub.get("depth").and_then(Value::as_u64).unwrap_or(1);
        devices.push((depth, name));
    }
    let behind: Vec<&str> = devices
        .iter()
        .filter(|(d, _)| *d > 1)
        .map(|(_, n)| n.as_str())
        .collect();
    let names: Vec<&str> = if behind.is_empty() {
        devices.iter().map(|(_, n)| n.as_str()).collect()
    } else {
        behind
    };
    (!names.is_empty()).then(|| {
        let joined = names.join(", ");
        crate::model::clean_input_name(&joined)
    })
}

/// LG's own name for what is on an HDMI port (eim's `label`, else its `deviceName`): set when
/// LG recognises the device or the person names it in LG's input settings, and kept while the
/// device is off. None while it is only the port's name ("HDMI 4", "HDMI4").
pub fn lg_label(entry: &Value, number: u8) -> Option<String> {
    ["label", "deviceName"].into_iter().find_map(|key| {
        let name =
            crate::model::clean_input_name(&title(entry.get(key).and_then(Value::as_str), ""));
        let bare: String = name
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        (!name.is_empty() && bare != format!("hdmi{number}")).then_some(name)
    })
}

pub fn normalize_inputs(raw: &Value) -> Result<Vec<Input>, String> {
    let entries = raw
        .as_array()
        .filter(|a| a.len() <= 128)
        .ok_or("Invalid input inventory")?;
    let mut inputs = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("appId").and_then(Value::as_str) else {
            continue;
        };
        let Some(number) = id
            .strip_prefix("com.webos.app.hdmi")
            .and_then(|s| s.parse::<u8>().ok())
            .filter(|n| *n > 0 && *n < 100)
        else {
            continue;
        };
        if id != format!("com.webos.app.hdmi{number}")
            || entries
                .iter()
                .filter(|e| e.get("appId").and_then(Value::as_str) == Some(id))
                .count()
                != 1
        {
            continue;
        }
        if entry
            .get("id")
            .is_some_and(|v| v != &format!("HDMI_{number}"))
        {
            continue;
        }
        if entry
            .get("port")
            .is_some_and(|v| v != &json!(number) && v != &number.to_string())
        {
            continue;
        }
        let port = format!("HDMI {number}");
        let cec = cec_name(entry);
        inputs.push(Input {
            id: id.into(),
            cec: cec.is_some(),
            // What answers over HDMI-CEC (SIMPLINK) names the input better than LG's label; with
            // neither, the port.
            title: cec
                .or_else(|| lg_label(entry, number))
                .unwrap_or_else(|| port.clone()),
            port,
            // Some firmware reports `connected: true` for every existing port;
            // `hdmiPlugIn` is the actual cable state where it is provided.
            connected: entry
                .get("hdmiPlugIn")
                .and_then(Value::as_bool)
                .or_else(|| entry.get("connected").and_then(Value::as_bool)),
            signal: None,
        });
    }
    // eim lists the ports in its own order; Splendid shows them HDMI 1, HDMI 2, …
    inputs.sort_by_key(|input| input.port_number());
    Ok(inputs)
}
