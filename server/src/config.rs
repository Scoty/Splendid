//! Configuration from the environment (Docker) or flags.
//!
//! - `SPLENDID_PORT` (5299), `SPLENDID_LISTEN` (0.0.0.0 in the image, 127.0.0.1 otherwise)
//! - `SPLENDID_DATA` (/data): devices, builds and the admin token
//! - `SPLENDID_PUBLIC_URL`: the addresses browsers open the server at, comma-separated
//!   (e.g. `http://nas.local:5299,http://192.0.2.10:5299`). Requests for other hosts are refused
//!   (DNS rebinding), and state-changing browser requests must come from one of these origins.
//! - `SPLENDID_TOKEN`: the admin token (16+ characters); unset = a random one kept in /data
//! - `SPLENDID_ALLOWED_NETWORKS`: extra CIDRs allowed besides loopback and private ranges
//! - `SPLENDID_ALLOW_ANY_NETWORK=1`: accept clients from any address (behind your own
//!   authenticating reverse proxy only)
//! - `SPLENDID_MQTT_*`: the Home Assistant bridge (see `bridge.rs`), off unless
//!   `SPLENDID_MQTT_HOST` is set
use std::{net::IpAddr, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Config {
    pub listen: IpAddr,
    pub port: u16,
    pub data: PathBuf,
    pub public_urls: Vec<String>,
    pub token: Option<String>,
    pub networks: Vec<(IpAddr, u8)>,
    pub any_network: bool,
    pub mqtt: Option<crate::bridge::MqttConfig>,
}

pub fn parse_cidr(text: &str) -> Option<(IpAddr, u8)> {
    let (ip, bits) = text.trim().split_once('/')?;
    let ip: IpAddr = ip.parse().ok()?;
    let bits: u8 = bits.parse().ok()?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    (bits <= max).then_some((ip, bits))
}

pub fn in_cidr(ip: IpAddr, (net, bits): (IpAddr, u8)) -> bool {
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            let mask = if bits == 0 {
                0
            } else {
                u32::MAX << (32 - bits)
            };
            u32::from(a) & mask == u32::from(b) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let mask = if bits == 0 {
                0
            } else {
                u128::MAX << (128 - bits)
            };
            u128::from(a) & mask == u128::from(b) & mask
        }
        _ => false,
    }
}

/// Loopback, RFC 1918, link-local, CGNAT (Tailscale) and IPv6 ULA/link-local.
pub fn private(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || in_cidr(ip, (IpAddr::V4([100, 64, 0, 0].into()), 10))
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || (v6.segments()[0] & 0xfe00) == 0xfc00
                || (v6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
        let docker = var("SPLENDID_DISTRIBUTION").as_deref() == Some("docker");
        let listen = var("SPLENDID_LISTEN")
            .unwrap_or_else(|| if docker { "0.0.0.0" } else { "127.0.0.1" }.into())
            .parse()
            .map_err(|_| "SPLENDID_LISTEN must be an IP address")?;
        let port = var("SPLENDID_PORT")
            .unwrap_or_else(|| "5299".into())
            .parse()
            .map_err(|_| "SPLENDID_PORT must be a port number")?;
        let data = PathBuf::from(var("SPLENDID_DATA").unwrap_or_else(|| {
            if docker {
                "/data".into()
            } else {
                "./splendid-data".into()
            }
        }));
        let public_urls: Vec<String> = var("SPLENDID_PUBLIC_URL")
            .map(|v| {
                v.split(',')
                    .map(|u| u.trim().trim_end_matches('/').to_owned())
                    .filter(|u| !u.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        for url in &public_urls {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(format!(
                    "SPLENDID_PUBLIC_URL entry {url:?} must start with http:// or https://"
                ));
            }
        }
        let token = var("SPLENDID_TOKEN");
        // Browsers send it as a WebSocket subprotocol, so it must be a plain token.
        if token.as_ref().is_some_and(|t| {
            t.len() < 16
                || !t
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
        }) {
            return Err(
                "SPLENDID_TOKEN must be 16+ characters of letters, digits and - _ . ~".into(),
            );
        }
        let networks = var("SPLENDID_ALLOWED_NETWORKS")
            .map(|v| v.split(',').filter_map(parse_cidr).collect())
            .unwrap_or_default();
        Ok(Self {
            listen,
            port,
            data,
            public_urls,
            token,
            networks,
            any_network: var("SPLENDID_ALLOW_ANY_NETWORK").as_deref() == Some("1"),
            mqtt: crate::bridge::MqttConfig::from_env(&var)?,
        })
    }

    /// Host names (with port) browsers may use: the public URLs, and localhost.
    pub fn allowed_hosts(&self) -> Vec<String> {
        let mut hosts: Vec<String> = self
            .public_urls
            .iter()
            .filter_map(|u| {
                u.split_once("://")
                    .map(|(_, rest)| rest.split('/').next().unwrap_or("").to_ascii_lowercase())
            })
            .collect();
        for local in ["localhost", "127.0.0.1", "[::1]"] {
            hosts.push(format!("{local}:{}", self.port));
        }
        hosts
    }

    pub fn client_allowed(&self, ip: IpAddr) -> bool {
        self.any_network || private(ip) || self.networks.iter().any(|n| in_cidr(ip, *n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_ranges_and_cidrs() {
        for ok in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.20",
            "172.16.0.1",
            "100.100.1.1",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.1.2",
        ] {
            assert!(private(ok.parse().unwrap()), "{ok}");
        }
        for no in ["8.8.8.8", "192.0.2.10", "2001:db8::1", "100.128.0.1"] {
            assert!(!private(no.parse().unwrap()), "{no}");
        }
        let net = parse_cidr("192.0.2.0/24").unwrap();
        assert!(in_cidr("192.0.2.10".parse().unwrap(), net));
        assert!(!in_cidr("192.0.3.10".parse().unwrap(), net));
        assert!(parse_cidr("192.0.2.0/33").is_none());
        let v6 = parse_cidr("2001:db8::/56").unwrap();
        assert!(in_cidr("2001:db8::1".parse().unwrap(), v6));
    }
}
