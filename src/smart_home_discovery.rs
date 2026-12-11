//! Finding Home Assistant on the network, only while a page asks for it: the setup (from its
//! start until its Home Assistant step is passed) and Settings › Smart Home › Connect. The mDNS
//! daemon starts then and shuts down when the page goes, so nothing browses the network while the
//! TV sits idle.
//!
//! During the first seconds of a search the question is asked again every two seconds instead of
//! after mDNS's own backoff (1, 2, 4, 8, 16… s), so an answer lost on Wi-Fi costs a second or two
//! and not half a minute. The names Home Assistant OS answers to are also looked up directly,
//! over unicast, which multicast losses don't touch.
use crate::smart_home::{DiscoveredServer, Update, normalize_url};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

/// How long a search says "Searching…" and asks often.
pub const SEARCH: Duration = Duration::from_secs(10);
/// How often the question is asked again during a search.
const ASK_EVERY: Duration = Duration::from_secs(2);
const SERVICE: &str = "_home-assistant._tcp.local.";
/// Names Home Assistant OS answers to, looked up with the TV's own resolver.
const USUAL: [&str; 2] = ["homeassistant.local", "homeassistant"];
const PORT: u16 = 8123;

/// Where servers come from: mDNS and the direct look; a stand-in in tests.
pub(crate) trait Source {
    /// Asks the network again.
    fn ask(&mut self);
    /// A new search (the page opened again with nothing found): asks again from the start.
    fn again(&mut self) {
        self.ask();
    }
    /// A server found, waiting at most `wait` for one.
    fn next(&mut self, wait: Duration) -> Option<DiscoveredServer>;
    /// Stops asking and lets go of the network.
    fn stop(self);
}

/// The search, while one runs. Dropping it (or `set(false)`) ends it.
#[derive(Default)]
pub struct Discovery {
    control: Option<Sender<()>>,
}

impl Discovery {
    /// On: searches, or searches again when already running. Off: ends the search and shuts the
    /// mDNS daemon down.
    pub fn set(&mut self, on: bool, updates: &Sender<Update>) {
        self.set_with(on, updates, SEARCH, Mdns::start);
    }

    pub(crate) fn set_with<S, F>(
        &mut self,
        on: bool,
        updates: &Sender<Update>,
        window: Duration,
        start: F,
    ) where
        S: Source,
        F: FnOnce() -> S + Send + 'static,
    {
        if !on {
            self.control = None;
            return;
        }
        if let Some(control) = &self.control
            && control.send(()).is_ok()
        {
            return;
        }
        let (control, requests) = mpsc::channel();
        let updates = updates.clone();
        thread::spawn(move || {
            let _ = updates.send(Update::Searching(true));
            run(start(), &requests, &updates, window);
        });
        self.control = Some(control);
    }

    #[cfg(test)]
    pub fn running(&self) -> bool {
        self.control.is_some()
    }
}

fn run<S: Source>(
    mut source: S,
    control: &Receiver<()>,
    updates: &Sender<Update>,
    window: Duration,
) {
    let mut until = Instant::now() + window;
    let mut asked = Instant::now();
    let mut searching = true;
    loop {
        match control.try_recv() {
            Ok(()) => {
                while control.try_recv().is_ok() {}
                source.again();
                asked = Instant::now();
                until = asked + window;
                searching = true;
                let _ = updates.send(Update::Searching(true));
            }
            Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }
        // Once the search is over, answers still come in (mDNS keeps asking, more slowly), but
        // the controls are looked at less often.
        let wait = Duration::from_millis(if searching { 250 } else { 1000 });
        if let Some(server) = source.next(wait) {
            let _ = updates.send(Update::Discovered(server));
        }
        let now = Instant::now();
        if searching && now >= until {
            searching = false;
            let _ = updates.send(Update::Searching(false));
        }
        if searching && now >= asked + ASK_EVERY {
            source.ask();
            asked = now;
        }
    }
    source.stop();
}

/// mDNS (a daemon of its own for this search) and the direct look.
struct Mdns {
    daemon: Option<mdns_sd::ServiceDaemon>,
    events: Option<mdns_sd::Receiver<mdns_sd::ServiceEvent>>,
    direct: Receiver<DiscoveredServer>,
    direct_done: bool,
    local: Option<Ipv4Addr>,
    /// Whether the TV's resolver finds a name, asked once per search.
    names: HashMap<String, bool>,
    found: bool,
}

impl Mdns {
    fn start() -> Self {
        let daemon = mdns_sd::ServiceDaemon::new()
            .map_err(|error| eprintln!("Home Assistant discovery: no mDNS: {error}"))
            .ok();
        let events = daemon.as_ref().and_then(|d| d.browse(SERVICE).ok());
        Self {
            daemon,
            events,
            direct: look_directly(),
            direct_done: false,
            local: crate::phone_link::lan_ip().and_then(|ip| ip.parse().ok()),
            names: HashMap::new(),
            found: false,
        }
    }

    fn server(&mut self, info: &mdns_sd::ResolvedService) -> Option<DiscoveredServer> {
        let name = info
            .get_property_val_str("location_name")
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(info.get_fullname());
        let preferred = info
            .get_property_val_str("internal_url")
            .filter(|url| !url.is_empty())
            .or_else(|| info.get_property_val_str("base_url"));
        let mut addresses: Vec<Ipv4Addr> = info.get_addresses_v4().into_iter().collect();
        addresses.sort();
        let port = info.get_port();
        let host = info.get_hostname().trim_end_matches('.').to_owned();
        let names = &mut self.names;
        let url = reachable_url(preferred, &addresses, port, self.local, |host, port| {
            *names.entry(host.to_owned()).or_insert_with(|| {
                crate::smart_home::resolves(host, port, Duration::from_millis(1500)) == Some(true)
            })
        })
        .or_else(|| normalize_url(&format!("http://{host}:{port}")))?;
        if preferred.and_then(normalize_url).is_some_and(|p| p != url) {
            eprintln!(
                "Home Assistant discovery: the TV cannot resolve {}; using {url}",
                preferred.unwrap_or_default()
            );
        }
        Some(DiscoveredServer {
            name: name.into(),
            url,
            version: info.get_property_val_str("version").unwrap_or("").into(),
            addresses: addresses.iter().map(|ip| format!("{ip}:{port}")).collect(),
        })
    }
}

impl Source for Mdns {
    fn ask(&mut self) {
        // Asking again once something answered would only repeat what is known.
        if self.found {
            return;
        }
        if let Some(daemon) = &self.daemon
            && let Ok(events) = daemon.browse(SERVICE)
        {
            self.events = Some(events);
        }
    }

    fn again(&mut self) {
        self.found = false;
        self.ask();
        if self.direct_done {
            self.direct = look_directly();
            self.direct_done = false;
        }
    }

    fn next(&mut self, wait: Duration) -> Option<DiscoveredServer> {
        match self.direct.try_recv() {
            Ok(server) => return Some(server),
            Err(TryRecvError::Disconnected) => self.direct_done = true,
            Err(TryRecvError::Empty) => {}
        }
        let Some(events) = &self.events else {
            thread::sleep(wait);
            return None;
        };
        match events.recv_timeout(wait) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                let server = self.server(&info);
                self.found |= server.is_some();
                server
            }
            Ok(_) | Err(mdns_sd::RecvTimeoutError::Timeout) => None,
            Err(mdns_sd::RecvTimeoutError::Disconnected) => {
                self.events = None;
                None
            }
        }
    }

    fn stop(self) {
        if let Some(daemon) = self.daemon {
            let _ = daemon.stop_browse(SERVICE);
            let _ = daemon.shutdown();
        }
    }
}

/// The address the TV uses for a server mDNS found: the URL Home Assistant gives as its own
/// (`internal_url`) when the TV can resolve its name, else the server's IPv4 address on the TV's
/// network. A `.local` name resolves on a phone, but only on a TV whose system resolver speaks
/// mDNS; signing in needs the TV to reach the server too.
pub(crate) fn reachable_url(
    preferred: Option<&str>,
    addresses: &[Ipv4Addr],
    port: u16,
    local: Option<Ipv4Addr>,
    mut resolves: impl FnMut(&str, u16) -> bool,
) -> Option<String> {
    let address = best_address(addresses, local);
    if let Some(url) = preferred.and_then(normalize_url) {
        let named = crate::smart_home::host_port(&url)
            .filter(|(host, _)| host.trim_matches(['[', ']']).parse::<IpAddr>().is_err());
        match named {
            Some((host, port)) if address.is_some() && !resolves(&host, port) => {}
            _ => return Some(url),
        }
    }
    normalize_url(&format!("http://{}:{port}", address?))
}

/// The address on the TV's own network first (Home Assistant in Docker also lists the host's
/// bridges), then any private one.
fn best_address(addresses: &[Ipv4Addr], local: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    let same = |ip: &Ipv4Addr| local.is_some_and(|l| l.octets()[..3] == ip.octets()[..3]);
    addresses
        .iter()
        .find(|ip| same(ip))
        .or_else(|| addresses.iter().find(|ip| ip.is_private()))
        .or_else(|| addresses.first())
        .copied()
}

/// Home Assistant's web app manifest names it.
fn is_home_assistant(manifest: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(manifest)
        .ok()
        .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(str::to_owned))
        .is_some_and(|name| name == "Home Assistant")
}

/// Looks up the names Home Assistant OS answers to with the TV's own resolver (unicast DNS, and
/// mDNS where the TV's resolver speaks it), and asks each one found on the local network whether
/// it is Home Assistant.
fn look_directly() -> Receiver<DiscoveredServer> {
    let (found, receiver) = mpsc::channel();
    thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(3)))
            .build()
            .into();
        for name in USUAL {
            let addresses = local_addresses(name, PORT);
            if addresses.is_empty() {
                continue;
            }
            let url = format!("http://{name}:{PORT}");
            let answered = agent
                .get(&format!("{url}/manifest.json"))
                .call()
                .ok()
                .and_then(|response| response.into_body().read_to_string().ok())
                .is_some_and(|body| is_home_assistant(&body));
            if answered {
                let _ = found.send(DiscoveredServer {
                    name: "Home Assistant".into(),
                    url,
                    version: String::new(),
                    addresses,
                });
            }
        }
    });
    receiver
}

/// The local-network addresses a name resolves to with the TV's resolver, as `ip:port`. A name
/// that resolves outside the local network (a search domain, a DNS that answers everything) is
/// not looked at.
fn local_addresses(name: &str, port: u16) -> Vec<String> {
    use std::net::ToSocketAddrs;
    let (sender, receiver) = mpsc::channel();
    let target = format!("{name}:{port}");
    thread::spawn(move || {
        let _ = sender.send(target.to_socket_addrs().map(Iterator::collect::<Vec<_>>));
    });
    let Ok(Ok(found)) = receiver.recv_timeout(Duration::from_secs(2)) else {
        return vec![];
    };
    let mut addresses: Vec<String> = found
        .iter()
        .filter_map(|address| match address.ip() {
            IpAddr::V4(ip) if ip.is_private() || ip.is_link_local() => Some(address.to_string()),
            _ => None,
        })
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<&'static str>>>);
    impl Log {
        fn has(&self, what: &str) -> bool {
            self.0.lock().unwrap().contains(&what)
        }
        fn count(&self, what: &str) -> usize {
            self.0
                .lock()
                .unwrap()
                .iter()
                .filter(|w| **w == what)
                .count()
        }
    }
    struct Fake {
        log: Log,
        found: Vec<DiscoveredServer>,
    }
    impl Source for Fake {
        fn ask(&mut self) {
            self.log.0.lock().unwrap().push("ask");
        }
        fn again(&mut self) {
            self.log.0.lock().unwrap().push("again");
        }
        fn next(&mut self, wait: Duration) -> Option<DiscoveredServer> {
            thread::sleep(wait.min(Duration::from_millis(20)));
            self.found.pop()
        }
        fn stop(self) {
            self.log.0.lock().unwrap().push("stop");
        }
    }
    fn server(url: &str) -> DiscoveredServer {
        DiscoveredServer {
            name: "Home".into(),
            url: url.into(),
            version: "2026.12.0".into(),
            addresses: vec!["192.0.2.10:8123".into()],
        }
    }
    fn wait_for(updates: &Receiver<Update>, what: impl Fn(&Update) -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok(update) = updates.recv_timeout(Duration::from_millis(50))
                && what(&update)
            {
                return true;
            }
        }
        false
    }
    fn until(check: impl Fn() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if check() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn discovery_runs_only_while_asked_and_lets_go_of_the_network_after() {
        let (updates, receiver) = mpsc::channel();
        let log = Log::default();
        let mut discovery = Discovery::default();
        assert!(!discovery.running());
        let fake = Fake {
            log: log.clone(),
            found: vec![server("http://192.0.2.10:8123")],
        };
        discovery.set_with(true, &updates, Duration::from_millis(300), move || fake);
        assert!(discovery.running());
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(true)
        )));
        assert!(wait_for(
            &receiver,
            |u| matches!(u, Update::Discovered(s) if s.url == "http://192.0.2.10:8123")
        ));
        // The search says when it is over; the source is still open until the page goes.
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(false)
        )));
        assert!(!log.has("stop"));
        // Asked again (the step opened with nothing found): a new search on the same source.
        let started = Instant::now();
        discovery.set_with(true, &updates, Duration::from_millis(300), || -> Fake {
            panic!("a running search is asked again, not started twice")
        });
        assert!(until(|| log.has("again")));
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(true)
        )));
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(false)
        )));
        assert!(started.elapsed() >= Duration::from_millis(250));
        // Off: the source stops (the mDNS daemon shuts down) and nothing else is sent.
        discovery.set(false, &updates);
        assert!(!discovery.running());
        assert!(until(|| log.has("stop")));
        assert_eq!(log.count("stop"), 1);
        while receiver.try_recv().is_ok() {}
        thread::sleep(Duration::from_millis(100));
        assert!(receiver.try_recv().is_err());
        // On again later: a fresh source, as when the Connect page opens again.
        let fresh = Log::default();
        let fake = Fake {
            log: fresh.clone(),
            found: vec![],
        };
        discovery.set_with(true, &updates, Duration::from_millis(300), move || fake);
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(true)
        )));
        drop(discovery);
        assert!(until(|| fresh.has("stop")));
    }

    #[test]
    fn a_search_asks_often_only_while_it_lasts() {
        let (updates, receiver) = mpsc::channel();
        let log = Log::default();
        let fake = Fake {
            log: log.clone(),
            found: vec![],
        };
        let mut discovery = Discovery::default();
        discovery.set_with(true, &updates, Duration::from_millis(4500), move || fake);
        assert!(wait_for(&receiver, |u| matches!(
            u,
            Update::Searching(false)
        )));
        // Every two seconds during the search: at 2 s and 4 s.
        assert_eq!(log.count("ask"), 2);
        thread::sleep(Duration::from_millis(2200));
        assert_eq!(log.count("ask"), 2);
    }

    #[test]
    fn the_tv_uses_an_address_it_can_reach() {
        let tv = Some(Ipv4Addr::new(192, 0, 2, 92));
        let found = [Ipv4Addr::new(172, 17, 0, 1), Ipv4Addr::new(192, 0, 2, 10)];
        let resolvable = |_: &str, _: u16| true;
        let unresolvable = |_: &str, _: u16| false;
        // Home Assistant's own URL when the TV resolves its name.
        assert_eq!(
            reachable_url(Some("http://nas.local:8123/"), &found, 8123, tv, resolvable).as_deref(),
            Some("http://nas.local:8123")
        );
        // A name the TV cannot resolve: the address on the TV's network, not Docker's bridge.
        assert_eq!(
            reachable_url(
                Some("http://nas.local:8123"),
                &found,
                8123,
                tv,
                unresolvable
            )
            .as_deref(),
            Some("http://192.0.2.10:8123")
        );
        // An address is used as given, without a lookup.
        assert_eq!(
            reachable_url(
                Some("http://192.0.2.10:8123"),
                &found,
                8123,
                tv,
                |_: &str, _: u16| -> bool { panic!("no lookup for an address") }
            )
            .as_deref(),
            Some("http://192.0.2.10:8123")
        );
        // No URL in the record (or an empty one): the address.
        assert_eq!(
            reachable_url(None, &found, 8123, tv, resolvable).as_deref(),
            Some("http://192.0.2.10:8123")
        );
        // No address known: the name, whatever the lookup says.
        assert_eq!(
            reachable_url(Some("http://nas.local:8123"), &[], 8123, tv, unresolvable).as_deref(),
            Some("http://nas.local:8123")
        );
        assert!(reachable_url(None, &[], 8123, tv, resolvable).is_none());
        assert!(is_home_assistant(
            r#"{"name":"Home Assistant","short_name":"Home Assistant"}"#
        ));
        assert!(!is_home_assistant(r#"{"name":"Some router"}"#));
        assert!(!is_home_assistant("<html>"));
    }
}
