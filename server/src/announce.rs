//! Announces the server on the local network over mDNS (`_splendid._tcp`), so Splendid on a TV
//! finds it by itself (Settings › System › Splendid as Home › Splendid server). The TXT record
//! names the address TVs should use: the first in `SPLENDID_PUBLIC_URL`.
//!
//! The server runs with the host's network on a NAS, which has Docker's bridges besides its LAN
//! port and several IPv6 addresses on that port. The announcement stays on the IPv4 LAN, the one
//! TVs look on, and skips probing: its host name carries the server key, so no other device has
//! it, and with mdns-sd 0.21 the probe could see the server's own answers as another device's
//! and rename it again and again, holding a CPU core (as seen on a NAS at 99 %).
use mdns_sd::{IfKind, IfPredicate};
use std::collections::HashMap;

/// Interfaces of containers and virtual machines, never where TVs are.
fn virtual_interface(name: &str) -> bool {
    [
        "docker", "br-", "veth", "virbr", "vnet", "cni", "flannel", "podman", "lxc",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// Starts announcing; the returned daemon must be kept for as long as the announcement should
/// last. None (with a note in the log) when the network does not allow it: TVs then still find
/// the server by trying the default port on their own network.
pub fn start(port: u16, url: Option<&str>, server_key: &str) -> Option<mdns_sd::ServiceDaemon> {
    let daemon = mdns_sd::ServiceDaemon::new()
        .map_err(|e| eprintln!("splendid-server: not announced on the network (mDNS): {e}"))
        .ok()?;
    // TVs only use the IPv4 address they find (Splendid's `server_link::browse`).
    let skipped = daemon
        .disable_interface(vec![
            IfKind::IPv6,
            IfKind::Predicate(IfPredicate::new(|intf| virtual_interface(&intf.name))),
        ])
        .err();
    if let Some(e) = skipped {
        eprintln!("splendid-server: mDNS announces on every interface: {e}");
    }
    // A host name of its own: announcing the NAS's own name would clash with the NAS.
    let host = format!("splendid-{}.local.", &server_key[..8.min(server_key.len())]);
    let mut txt = HashMap::from([("version".to_owned(), env!("CARGO_PKG_VERSION").to_owned())]);
    if let Some(url) = url {
        txt.insert("url".into(), url.to_owned());
    }
    let info = mdns_sd::ServiceInfo::new(
        splendid_protocol::pairing::SERVICE,
        "Splendid server",
        &host,
        (),
        port,
        txt,
    )
    .map(|info| {
        let mut info = info.enable_addr_auto();
        info.set_requires_probe(false);
        info
    });
    match info.and_then(|info| daemon.register(info)) {
        Ok(()) => Some(daemon),
        Err(e) => {
            eprintln!("splendid-server: not announced on the network (mDNS): {e}");
            let _ = daemon.shutdown();
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::virtual_interface;

    #[test]
    fn container_bridges_are_skipped_and_lan_ports_kept() {
        for name in [
            "docker0",
            "br-3f2a1c9e7b10",
            "veth12ab34c",
            "virbr0",
            "cni0",
        ] {
            assert!(virtual_interface(name), "{name}");
        }
        for name in ["eth0", "eth1", "enp1s0", "bond0", "ovs_eth0", "wlan0"] {
            assert!(!virtual_interface(name), "{name}");
        }
    }
}
