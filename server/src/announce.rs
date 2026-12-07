//! Announces the server on the local network over mDNS (`_splendid._tcp`), so Splendid on a TV
//! finds it by itself (Settings › System › Splendid as Home › Splendid server). The TXT record
//! names the address TVs should use: the first in `SPLENDID_PUBLIC_URL`.
use std::collections::HashMap;

/// Starts announcing; the returned daemon must be kept for as long as the announcement should
/// last. None (with a note in the log) when the network does not allow it: TVs then still find
/// the server by trying the default port on their own network.
pub fn start(port: u16, url: Option<&str>, server_key: &str) -> Option<mdns_sd::ServiceDaemon> {
    let daemon = mdns_sd::ServiceDaemon::new()
        .map_err(|e| eprintln!("splendid-server: not announced on the network (mDNS): {e}"))
        .ok()?;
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
    .map(mdns_sd::ServiceInfo::enable_addr_auto);
    match info.and_then(|info| daemon.register(info)) {
        Ok(()) => Some(daemon),
        Err(e) => {
            eprintln!("splendid-server: not announced on the network (mDNS): {e}");
            let _ = daemon.shutdown();
            None
        }
    }
}
