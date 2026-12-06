//! Pairing a TV from the TV itself (Settings › System › Splendid as Home › Splendid server, which
//! runs `splendid-helper remote pair URL` as root): the TV asks the server to connect, the server's
//! page shows the request with a code, and an admin approves it there.
//!
//! - `GET /api/hello` → [`ServerHello`]: how the TV recognises a Splendid server it found.
//! - `POST /api/pair` [`PairRequest`] → [`PairOpened`]. No token: any device on the local network
//!   may ask, so the server keeps only a few requests, for [`TTL_SECS`].
//! - `GET /api/pair/{id}` with `Authorization: Bearer <secret>` → [`PairState`]. The token comes
//!   once, to the holder of the request's secret, after an admin approved it.
//!
//! Both sides show [`code`] for a request: the admin approves the request whose code the TV shows.
//! The code also covers the server key the TV received, so a key swapped on the way (by something
//! that cannot also choose the request id) shows a different code. Over plain HTTP, pairing trusts
//! the network as much as the admin token does; with an `https://` address the TV checks the
//! server's certificate.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The mDNS service the server announces and the TV looks for.
pub const SERVICE: &str = "_splendid._tcp.local.";
/// The server's default port (the TV also tries it on its own network).
pub const DEFAULT_PORT: u16 = 5299;
/// How long a request waits for an admin.
pub const TTL_SECS: u64 = 600;
/// What `/api/hello` names itself.
pub const SERVICE_NAME: &str = "splendid-server";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerHello {
    /// Always [`SERVICE_NAME`].
    pub service: String,
    pub version: String,
    /// The first address in the server's `SPLENDID_PUBLIC_URL`: the one TVs should use.
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PairRequest {
    /// What the page calls the TV until the admin names it.
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub webos: Option<String>,
    /// The TV's random part of the code (see [`code`]).
    pub nonce: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PairOpened {
    pub id: String,
    /// Shown only to the TV that asked: it picks the token up with it.
    pub secret: String,
    /// The server's public key, which the TV pins.
    pub key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum PairState {
    Pending,
    Approved { token: String },
    Denied,
}

/// The six digits both the TV and the page show for a request.
pub fn code(server_key: &str, id: &str, nonce: &str) -> String {
    let digest = Sha256::digest(format!(
        "splendid-pair\n{}\n{id}\n{nonce}",
        server_key.to_ascii_lowercase()
    ));
    let n = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) % 1_000_000;
    format!("{n:06}")
}

fn hex_of_len(text: &str, range: std::ops::RangeInclusive<usize>) -> bool {
    range.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A TV's nonce: 32 to 64 hex characters.
pub fn valid_nonce(nonce: &str) -> bool {
    hex_of_len(nonce, 32..=64)
}

/// A request id or secret as the server makes them: 32 or more hex characters.
pub fn valid_id(id: &str) -> bool {
    hex_of_len(id, 32..=64)
}

/// A name, model or version from a TV: trimmed, without control characters, at most `max`
/// characters. Empty when nothing is left.
pub fn clean_text(text: &str, max: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_six_digits_and_covers_key_id_and_nonce() {
        let key = "ab".repeat(32);
        let id = "0".repeat(32);
        let nonce = "1".repeat(32);
        let c = code(&key, &id, &nonce);
        assert_eq!(c.len(), 6);
        assert!(c.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(c, code(&key.to_uppercase(), &id, &nonce));
        assert_ne!(c, code(&"cd".repeat(32), &id, &nonce));
        assert_ne!(c, code(&key, &"2".repeat(32), &nonce));
        assert_ne!(c, code(&key, &id, &"3".repeat(32)));
    }

    #[test]
    fn states_travel_as_tagged_json() {
        let approved = PairState::Approved {
            token: "t".repeat(48),
        };
        let text = serde_json::to_string(&approved).unwrap();
        assert!(text.contains(r#""status":"approved""#));
        assert_eq!(serde_json::from_str::<PairState>(&text).unwrap(), approved);
        assert_eq!(
            serde_json::from_str::<PairState>(r#"{"status":"pending"}"#).unwrap(),
            PairState::Pending
        );
    }

    #[test]
    fn checks_ids_nonces_and_text() {
        assert!(valid_nonce(&"a".repeat(32)));
        assert!(!valid_nonce(&"a".repeat(31)));
        assert!(!valid_nonce(&"g".repeat(32)));
        assert!(valid_id(&"f".repeat(64)));
        assert!(!valid_id(&"f".repeat(65)));
        assert_eq!(clean_text("  OLED\u{7}65C4\n ", 64), "OLED65C4");
        assert_eq!(clean_text("abcdef", 3), "abc");
        assert_eq!(clean_text(" \t", 10), "");
    }
}
