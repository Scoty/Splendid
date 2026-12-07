//! The contract between Splendid's TV agent (`splendid-helper agent`) and the Splendid server.
//! **Change it here first, then both sides.**
//!
//! Transport: the TV opens an outbound WebSocket to `<server>/api/agent` (the server never needs
//! to reach the TV, so it works across NAT and from a Docker host), authenticated with the
//! device token in `Authorization: Bearer`. Every frame is one JSON [`AgentMessage`] or
//! [`ServerMessage`]. Requests carry an id; replies echo it.
pub mod build;
pub mod metrics;
pub mod pairing;
pub mod settings;
pub mod telemetry;
pub mod unwanted;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use telemetry::Telemetry;

/// Bumped on incompatible changes. The server refuses agents with another major.
pub const PROTOCOL: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AgentMessage {
    /// First frame after connecting.
    Hello(Hello),
    /// Safety-net and takeover state (see `splendid-helper status`).
    Status {
        status: Value,
    },
    Telemetry {
        telemetry: Telemetry,
    },
    /// New lines of a followed log.
    Log {
        source: LogSource,
        lines: Vec<String>,
    },
    Reply(Reply),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub device_id: String,
    /// Fresh random hex for this connection: every request the server sends on it is signed over
    /// it, so a request cannot be replayed on another connection (see [`request_message`]).
    #[serde(default)]
    pub nonce: String,
    pub model: Option<String>,
    pub webos: Option<String>,
    pub app_version: Option<String>,
    pub helper_version: String,
    pub commands: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub result: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerMessage {
    Request {
        id: u64,
        command: Command,
        /// Ed25519 signature (hex) of [`request_message`] by the server's key, which the TV
        /// pinned when it was paired. The TV ignores a request without a valid one.
        #[serde(default)]
        signature: String,
    },
    /// Keep-alive; the agent answers nothing.
    Ping,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum LogSource {
    /// The launcher's own log.
    Launcher,
    /// The safety-net supervisor log.
    Supervisor,
    /// The Homebrew Channel boot hook log.
    Boot,
    /// The TV's system log (`/var/log/messages`).
    System,
}

/// Remote keys that may be injected (luna `networkinput/test/sendKeyCode` codes).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Settings,
    Play,
    Pause,
    Stop,
    Rewind,
    FastForward,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl Key {
    /// Linux key codes accepted by `com.webos.service.networkinput/test/sendKeyCode`
    /// (verified by GlassHouse on webOS 4-11).
    pub fn code(self) -> u32 {
        match self {
            Key::Up => 103,
            Key::Down => 108,
            Key::Left => 105,
            Key::Right => 106,
            Key::Ok => 28,
            Key::Back => 412,
            Key::Home => 102,
            Key::Settings => 139,
            Key::Play => 207,
            Key::Pause => 119,
            Key::Stop => 128,
            Key::Rewind => 168,
            Key::FastForward => 208,
            Key::VolumeUp => 115,
            Key::VolumeDown => 114,
            Key::Mute => 113,
        }
    }
}

/// Everything the server may ask. There is deliberately no "run a shell command" and no
/// arbitrary luna call: each command maps to one bounded operation on the TV.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum Command {
    Status,
    Telemetry,
    /// The last `lines` lines of a log.
    Logs {
        source: LogSource,
        lines: usize,
    },
    /// Stream new lines of a log until `false`.
    Follow {
        source: LogSource,
        on: bool,
    },
    /// Restart the launcher (SAM relaunches Home).
    Restart,
    /// Open LG Home now; Splendid takes the slot back when another app opens.
    LgHome,
    /// Give Home back to LG and enter safe mode.
    Stock,
    /// Leave safe mode and take Home again.
    Resume,
    /// Restore the last-known-good build.
    Rollback,
    Key {
        key: Key,
    },
    /// PNG of the screen, base64 in the reply's `result.png`.
    Screenshot,
    /// Download an .ipk from the server (path under `/api/builds/`), check its SHA-256 and
    /// install it. The safety net then runs it as a trial build.
    Install {
        path: String,
        sha256: String,
    },
    GetPreferences,
    /// Replace the launcher's preferences.json (validated as a JSON object, max 1 MiB) and
    /// restart the launcher.
    SetPreferences {
        preferences: Value,
    },
    Launch {
        app_id: String,
    },
    Reboot,
    /// The settings schema ([`settings::schema`]) with every value the TV has.
    GetSettings,
    /// Changes settings by schema id (at most [`settings::MAX_CHANGES`]). Preferences go to the
    /// running launcher, which applies them at once; LG's settings and TV actions are done by
    /// the agent.
    SetSettings {
        /// A sorted map, so the signed text is the same whichever map type serde_json uses.
        changes: std::collections::BTreeMap<String, Value>,
    },
    /// The Metrics screen's read ([`metrics::Metrics`]): HDMI links, the remote, what is on
    /// screen, storage, network and system details.
    Metrics,
    /// Recorded watch time ([`metrics::WatchTime`]).
    WatchTime,
}

impl Command {
    /// Names as listed in [`Hello::commands`].
    pub const ALL: [&'static str; 20] = [
        "status",
        "telemetry",
        "logs",
        "follow",
        "restart",
        "lg-home",
        "stock",
        "resume",
        "rollback",
        "key",
        "screenshot",
        "install",
        "get-preferences",
        "set-preferences",
        "launch",
        "reboot",
        "get-settings",
        "set-settings",
        "metrics",
        "watch-time",
    ];

    /// Commands that change the TV. The server asks for confirmation before sending them.
    pub fn destructive(&self) -> bool {
        match self {
            Command::Stock
            | Command::Rollback
            | Command::Install { .. }
            | Command::SetPreferences { .. }
            | Command::Reboot => true,
            // An action that asks first, or a setting this build doesn't know (a newer TV's).
            Command::SetSettings { changes } => changes
                .keys()
                .any(|id| settings::find(id).is_none_or(settings::Setting::destructive)),
            _ => false,
        }
    }
}

/// webOS app ids accepted by `launch` (and anywhere an id crosses the wire).
pub fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .split(['.', '_', '-'])
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Build paths the agent may download: `/api/builds/<name>.ipk` with a plain file name.
pub fn valid_build_path(path: &str) -> bool {
    path.strip_prefix("/api/builds/").is_some_and(|name| {
        name.ends_with(".ipk")
            && name.len() <= 128
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
    })
}

pub fn valid_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_round_trip_with_stable_tags() {
        let request = ServerMessage::Request {
            id: 7,
            command: Command::Key { key: Key::Back },
            signature: "ab".into(),
        };
        let text = serde_json::to_string(&request).unwrap();
        assert_eq!(
            text,
            r#"{"type":"request","id":7,"command":{"name":"key","key":"back"},"signature":"ab"}"#
        );
        assert_eq!(
            serde_json::from_str::<ServerMessage>(&text).unwrap(),
            request
        );
        let reply = AgentMessage::Reply(Reply {
            id: 7,
            ok: true,
            result: json!({"sent": 412}),
            error: None,
        });
        let text = serde_json::to_string(&reply).unwrap();
        assert_eq!(
            text,
            r#"{"type":"reply","id":7,"ok":true,"result":{"sent":412}}"#
        );
        assert_eq!(serde_json::from_str::<AgentMessage>(&text).unwrap(), reply);
    }

    #[test]
    fn unknown_commands_are_rejected_not_guessed() {
        assert!(
            serde_json::from_str::<ServerMessage>(
                r#"{"type":"request","id":1,"command":{"name":"shell","cmd":"rm -rf /"}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn build_paths_cannot_escape_the_builds_directory() {
        assert!(valid_build_path(
            "/api/builds/uk.scoty.splendid_0.2.0_arm.ipk"
        ));
        assert!(!valid_build_path("/api/builds/../secrets.ipk"));
        assert!(!valid_build_path("/api/builds/a/b.ipk"));
        assert!(!valid_build_path("https://example.com/x.ipk"));
        assert!(!valid_build_path("/api/builds/.hidden.ipk"));
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256("zz"));
    }

    #[test]
    fn destructive_commands_are_flagged() {
        assert!(Command::Reboot.destructive());
        assert!(Command::Rollback.destructive());
        assert!(!Command::Status.destructive());
        assert!(!Command::Key { key: Key::Ok }.destructive());
        let changes = |id: &str| Command::SetSettings {
            changes: [(id.to_owned(), json!(null))].into(),
        };
        assert!(!changes("tv.screen_off").destructive());
        assert!(changes("tv.restart").destructive());
        // A newer TV's setting the server doesn't know asks first.
        assert!(changes("future.thing").destructive());
        assert_eq!(Command::ALL.len(), 20);
        for name in ["get-settings", "metrics", "watch-time"] {
            let command: Command = serde_json::from_value(json!({"name": name})).unwrap();
            assert!(!command.destructive());
        }
    }
}

/// What the server signs for a request: the TV's id and this connection's nonce (from `Hello`),
/// the request id (strictly increasing on a connection) and the command as JSON. Both sides build
/// it from the parsed values, so it does not depend on how the frame was written.
pub fn request_message(device_id: &str, nonce: &str, id: u64, command: &Command) -> Vec<u8> {
    let command = serde_json::to_string(command).unwrap_or_default();
    format!("splendid-request/1\n{device_id}\n{nonce}\n{id}\n{command}").into_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The server's signing key, from its 32-byte secret seed.
pub struct SigningKey(ed25519_dalek::SigningKey);

impl SigningKey {
    pub fn from_seed(seed: [u8; 32]) -> Self {
        Self(ed25519_dalek::SigningKey::from_bytes(&seed))
    }
    /// The public key (hex) a TV pins at pairing.
    pub fn public_hex(&self) -> String {
        hex(self.0.verifying_key().as_bytes())
    }
    pub fn sign_hex(&self, message: &[u8]) -> String {
        use ed25519_dalek::Signer;
        hex(&self.0.sign(message).to_bytes())
    }
}

/// A public key as `remote set` takes it: 64 hex characters.
pub fn valid_public_key(text: &str) -> bool {
    unhex::<32>(text).is_some_and(|k| ed25519_dalek::VerifyingKey::from_bytes(&k).is_ok())
}

/// Checks a request signature against the pinned public key.
pub fn verify_hex(public_key: &str, message: &[u8], signature: &str) -> bool {
    let (Some(key), Some(signature)) = (unhex::<32>(public_key), unhex::<64>(signature)) else {
        return false;
    };
    let Ok(key) = ed25519_dalek::VerifyingKey::from_bytes(&key) else {
        return false;
    };
    key.verify_strict(message, &ed25519_dalek::Signature::from_bytes(&signature))
        .is_ok()
}

#[cfg(test)]
mod signing_tests {
    use super::*;

    #[test]
    fn requests_verify_only_as_signed() {
        let key = SigningKey::from_seed([7; 32]);
        let public = key.public_hex();
        assert!(valid_public_key(&public));
        assert!(!valid_public_key("00"));
        let command = Command::Launch {
            app_id: "com.webos.app.browser".into(),
        };
        let message = request_message("tv-1", "n1", 5, &command);
        let signature = key.sign_hex(&message);
        assert!(verify_hex(&public, &message, &signature));
        // Another connection, id, TV or command: refused.
        for other in [
            request_message("tv-1", "n2", 5, &command),
            request_message("tv-1", "n1", 6, &command),
            request_message("tv-2", "n1", 5, &command),
            request_message("tv-1", "n1", 5, &Command::Reboot),
        ] {
            assert!(!verify_hex(&public, &other, &signature));
        }
        let stranger = SigningKey::from_seed([8; 32]).public_hex();
        assert!(!verify_hex(&stranger, &message, &signature));
        assert!(!verify_hex(&public, &message, ""));
        // The message is the same after a round trip through JSON.
        let wire = serde_json::to_string(&ServerMessage::Request {
            id: 5,
            command: command.clone(),
            signature: signature.clone(),
        })
        .unwrap();
        let ServerMessage::Request {
            id,
            command: parsed,
            signature: sig,
        } = serde_json::from_str(&wire).unwrap()
        else {
            panic!()
        };
        assert!(verify_hex(
            &public,
            &request_message("tv-1", "n1", id, &parsed),
            &sig
        ));
    }
}
