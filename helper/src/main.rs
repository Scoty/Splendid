#[cfg(all(feature = "webos", target_os = "linux", target_arch = "arm"))]
#[path = "../../src/webos-compat.rs"]
mod webos_compat;

use serde_json::{Value, json};
use splendid_helper::{
    APP, HELPER, ON_TV, Result, agent,
    home::{self, HOME, Home},
    pair, safety, supervise,
    system::{self, System, Tv},
    telemetry::Sampler,
};
use std::process::{Command, Stdio};

const USAGE: &str = "splendid-helper COMMAND

Home takeover (root):
  enable                 Make Splendid the TV's Home (installs the safety net and boot hook)
  disable                Give Home back to LG for good (removes the boot hook)
  status                 Safety-net state as JSON
  hand-over PID FOLDER   Before enable: copy the settings the Splendid opened as an app (PID)
                         saved in FOLDER, as it sees it, for Home to take as it starts

Recovery (root):
  lg-home                Open LG Home now; Splendid takes Home back when another app opens
  stock                  Give Home back to LG and enter safe mode
  resume                 Leave safe mode and take Home again
  restart                Restart the launcher
  rollback               Restore the last-known-good build
  uninstall [--purge]    Remove every trace of Splendid outside its package (--purge: also the
                         package itself and the players it installed)

Companion apps (root):
  package list           Splendid Player and the web player: this build's versions, installed ones
  package install ID     Download ID from Splendid's GitHub release, verify it and install it
  package remove ID      Uninstall ID
  package sync           Update installed players to this build's versions

Remote debugging (root):
  remote set URL TOKEN|- KEY  Connect this TV to a Splendid server (- reads the token from stdin)
  remote pair URL        Ask the server at URL to connect this TV; approve it on the server's page
                         (the code to compare is in /var/run/splendid/pairing.json)
  remote pair-cancel     Take that request back
  remote off             Disconnect it
  telemetry              One telemetry sample as JSON

Daemons (started by the boot hook):
  supervise [--boot] [--no-takeover]
  agent";

fn emit(value: Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(&value).unwrap_or_default()
    );
}

fn require_tv() -> Result<()> {
    if ON_TV {
        Ok(())
    } else {
        Err("This command changes the TV and needs the ARM webOS build".into())
    }
}

/// Starts a daemon outside the caller's cgroup. Hooks and Homebrew Channel `exec` calls run inside
/// an LG service's cgroup and would die with it (GlassHouse finding), so use a systemd scope.
fn spawn_detached(program: &str, args: &[&str]) -> Result<()> {
    let systemd = ["/usr/bin/systemd-run", "/bin/systemd-run"]
        .into_iter()
        .find(|p| std::path::Path::new(p).exists());
    let mut command = match systemd {
        Some(run) => {
            let mut c = Command::new(run);
            c.args([
                "--scope",
                &format!("--unit=splendid-{}-{}", args[0], std::process::id()),
                "--",
                program,
            ])
            .args(args);
            c
        }
        None => {
            let mut c = Command::new(program);
            c.args(args);
            c
        }
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{program}: {e}"))
}

fn ensure_supervisor(system: &impl System) -> Result<()> {
    if safety::supervisor_pid(system).is_some() {
        return Ok(());
    }
    spawn_detached(&format!("{}/{HELPER}", safety::BIN), &["supervise"])
}

/// Hands a request to the running supervisor, or performs it here when none runs.
fn request(system: &impl System, word: &str) -> Result<Value> {
    if safety::supervisor_pid(system).is_some() {
        system::write(
            system,
            safety::REQUEST,
            format!("{word}\n").as_bytes(),
            0o644,
        )?;
        for _ in 0..120 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if !system::exists(system, safety::REQUEST) {
                return Ok(safety::status(system));
            }
        }
        return Err("The supervisor did not answer".into());
    }
    let config = home::load(system)?;
    let home = Home::new(system);
    match word {
        "lg-home" | "stock" => {
            if let Some(config) = &config {
                home.restore(config)?;
            }
            let _ = home.launch(HOME);
            if word == "stock" {
                safety::enter_safe_mode(system, "requested")?;
            }
        }
        "resume" => {
            system::remove(system, safety::SAFE_MODE)?;
            if let Some(config) = &config
                && system::exists(system, safety::ENABLED)
            {
                home.apply(config, true)?;
            }
        }
        "rollback" => {
            let dir = config
                .map(|c| c.app_dir)
                .or_else(|| splendid_helper::app_dir(system))
                .ok_or("Splendid is not installed")?;
            safety::rollback(system, &dir)?;
        }
        "restart" => {
            let _ = home.launch(HOME);
        }
        _ => return Err("Unknown request".into()),
    }
    Ok(safety::status(system))
}

/// Sets the agent up for a server and starts the supervisor, which runs it.
fn connect(system: &impl System, url: &str, token: &str, key: &str) -> Result<Value> {
    if let Some(dir) = splendid_helper::app_dir(system) {
        safety::install_tools(system, &dir)?;
    }
    let reply = agent::configure(system, url, token, key)?;
    ensure_supervisor(system)?;
    Ok(reply)
}

fn enable(system: &impl System) -> Result<Value> {
    let app_dir = splendid_helper::app_dir(system).ok_or("Splendid is not installed")?;
    let home = Home::new(system);
    let config = home.configure(&app_dir)?;
    safety::install_tools(system, &app_dir)?;
    safety::install_hook(system)?;
    system::write(system, safety::ENABLED, b"1\n", 0o644)?;
    system::remove(system, safety::SAFE_MODE)?;
    safety::write_u32(system, safety::TRIPS, 0)?;
    safety::write_u32(system, safety::BOOT_ATTEMPTS, 0)?;
    home.apply(&config, true)?;
    ensure_supervisor(system)?;
    safety::log(system, "takeover enabled");
    Ok(safety::status(system))
}

fn disable(system: &impl System) -> Result<Value> {
    system::remove(system, safety::ENABLED)?;
    if let Some(mut config) = home::load(system)? {
        Home::new(system).restore(&config)?;
        config.enabled = false;
        system::write_json(system, home::CONFIG, &config)?;
    }
    // The hook stays only while a remote server is configured (the agent needs the supervisor).
    if !system::exists(system, safety::AGENT_CONFIG) {
        safety::remove_hook(system)?;
        if let Some(pid) = safety::supervisor_pid(system) {
            let _ = system.signal(pid, false);
        }
    }
    let _ = Home::new(system).launch(HOME);
    safety::log(system, "takeover disabled: LG Home restored");
    Ok(safety::status(system))
}

fn uninstall(system: &impl System, package: bool) -> Result<Value> {
    if let Some(pid) = safety::supervisor_pid(system) {
        let _ = system.signal(pid, false);
    }
    if package {
        // The companion apps Splendid installed go with it (purge forgets which ones they were).
        splendid_helper::packages::remove_installed(system);
    }
    safety::purge(system)?;
    let _ = Home::new(system).launch(HOME);
    if package {
        // Removing the package last: everything above must work without it.
        let reply = system::luna(
            system,
            "com.webos.appInstallService",
            "dev/remove",
            &json!({"id": APP}),
        )?;
        splendid_helper::accepted(reply)?;
    }
    Ok(json!({"returnValue": true, "removed": package}))
}

fn run() -> Result<Option<Value>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    let system = Tv;
    match arg(0) {
        None | Some("--help" | "help") => {
            println!("{USAGE}");
            Ok(None)
        }
        Some("version") => Ok(Some(json!({"version": env!("CARGO_PKG_VERSION")}))),
        Some("status") => Ok(Some(safety::status(&system))),
        Some("telemetry") => {
            let mut sampler = Sampler::default();
            sampler.sample(&system);
            std::thread::sleep(std::time::Duration::from_millis(500));
            Ok(Some(
                serde_json::to_value(sampler.sample(&system)).unwrap_or_default(),
            ))
        }
        Some(command) => {
            require_tv()?;
            system::root(&system)?;
            match command {
                "enable" => enable(&system).map(Some),
                "hand-over" => {
                    let pid = arg(1).and_then(|pid| pid.parse().ok());
                    let folder = arg(2).ok_or("Missing settings folder")?;
                    splendid_helper::hand_over::run(&system, pid, folder).map(Some)
                }
                "disable" => disable(&system).map(Some),
                "lg-home" | "stock" | "resume" | "restart" | "rollback" => {
                    request(&system, command).map(Some)
                }
                "uninstall" => uninstall(&system, arg(1) == Some("--purge")).map(Some),
                "supervise" => {
                    let boot = args.iter().any(|a| a == "--boot");
                    let takeover = !args.iter().any(|a| a == "--no-takeover");
                    supervise::run(&system, boot, takeover).map(|_| None)
                }
                "agent" => agent::run(&system).map(|_| None),
                "package" => {
                    use splendid_helper::packages;
                    let id = || arg(2).ok_or("Missing app id");
                    match arg(1) {
                        Some("list") => packages::list(&system).map(Some),
                        Some("install") => {
                            packages::install(&system, id()?, &mut packages::download).map(Some)
                        }
                        Some("remove") => packages::remove(&system, id()?).map(Some),
                        Some("sync") => packages::sync(&system, &mut packages::download).map(Some),
                        _ => Err("Usage: package list | install ID | remove ID | sync".into()),
                    }
                }
                "youtube" => splendid_helper::youtube::run(&system).map(|disconnected| {
                    if disconnected {
                        std::process::exit(splendid_helper::youtube::DISCONNECTED);
                    }
                    None
                }),
                "remote" => match arg(1) {
                    Some("set") => {
                        let (url, token, key) = (
                            arg(2).ok_or("Missing server address")?,
                            arg(3).ok_or("Missing device token")?,
                            arg(4).ok_or("Missing server key")?,
                        );
                        // "-": the token comes on standard input, so it never shows in the
                        // process list.
                        let token = if token == "-" {
                            let mut line = String::new();
                            std::io::stdin()
                                .read_line(&mut line)
                                .map_err(|e| e.to_string())?;
                            line.trim().to_owned()
                        } else {
                            token.to_owned()
                        };
                        connect(&system, url, &token, key).map(Some)
                    }
                    Some("pair") => {
                        let url = arg(2).ok_or("Missing server address")?;
                        let network = pair::Network::default();
                        let board = pair::start(&system, &network, url)?;
                        // Waiting takes up to ten minutes: outside the caller (Settings runs
                        // this through the Homebrew Channel, which waits for it to end).
                        let me = std::env::current_exe().map_err(|e| e.to_string())?;
                        if let Err(e) = spawn_detached(&me.to_string_lossy(), &["remote", "pair-wait"]) {
                            pair::cancel(&system, &network);
                            return Err(e);
                        }
                        Ok(Some(serde_json::to_value(board).unwrap_or_default()))
                    }
                    Some("pair-wait") => {
                        let board = pair::wait(&system, &pair::Network::default(), |url, token, key| {
                            connect(&system, url, token, key).map(|_| ())
                        })?;
                        Ok(Some(serde_json::to_value(board).unwrap_or_default()))
                    }
                    Some("pair-cancel") => Ok(Some(pair::cancel(&system, &pair::Network::default()))),
                    Some("off") => {
                        system::remove(&system, safety::AGENT_CONFIG)?;
                        if !system::exists(&system, safety::ENABLED) {
                            safety::remove_hook(&system)?;
                        }
                        Ok(Some(json!({"remote": false})))
                    }
                    _ => Err(
                        "Usage: remote set URL TOKEN|- KEY | remote pair URL | remote pair-cancel | remote off"
                            .into(),
                    ),
                },
                _ => Err(format!("Unknown command {command:?}\n\n{USAGE}")),
            }
        }
    }
}

fn main() {
    match run() {
        Ok(Some(reply)) => emit(reply),
        Ok(None) => {}
        Err(error) => {
            eprintln!("splendid-helper: {error}");
            std::process::exit(1);
        }
    }
}
