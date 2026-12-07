//! Finds LG TVs on the local network for the page's "TVs on your network" list, the way LG Dev
//! Manager does: an SSDP search for webOS's second-screen and DIAL services, then each answering
//! TV's description (friendly name, model). Only outgoing packets; nothing new listens.
use serde::Serialize;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
    time::{Instant, timeout},
};

const SSDP: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
const TARGETS: [&str; 2] = [
    "urn:lge-com:service:webos-second-screen:1",
    "urn:dial-multiscreen-org:service:dial:1",
];
/// A description larger than this is not read further.
const DESCRIPTION_BYTES: usize = 64 * 1024;
/// At most this many TVs are described.
const MAX_TVS: usize = 64;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct FoundTv {
    pub address: String,
    pub name: Option<String>,
    pub model: Option<String>,
}

/// One SSDP answer from a webOS TV: its description address, if any. None for anything that is
/// not a webOS TV's answer.
pub fn parse_answer(message: &str) -> Option<Option<String>> {
    let mut lines = message.lines();
    let first = lines.next()?.trim();
    if !(first.starts_with("HTTP/1.1 200") || first.starts_with("HTTP/1.0 200")) {
        return None;
    }
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let server = headers.get("server").map_or("", String::as_str);
    let target = headers.get("st").map_or("", String::as_str);
    let webos = server.to_ascii_lowercase().contains("webos")
        || target.to_ascii_lowercase().contains("lge-com");
    webos.then(|| headers.get("location").cloned())
}

fn tag(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    let value = xml[start..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let value = splendid_protocol::pairing::clean_text(&value, 80);
    (!value.is_empty()).then_some(value)
}

/// friendlyName and modelName from a UPnP device description.
pub fn parse_description(xml: &str) -> (Option<String>, Option<String>) {
    (tag(xml, "friendlyName"), tag(xml, "modelName"))
}

/// The description's path, when `location` is a plain http:// address on the TV that answered
/// (never another host: the answer must not make the server fetch arbitrary addresses).
pub fn description_path(location: &str, from: IpAddr) -> Option<(SocketAddr, String)> {
    let rest = location.strip_prefix("http://")?;
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().ok()?),
        None => (authority, 80),
    };
    let ip: IpAddr = host.parse().ok()?;
    (ip == from && path.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| (SocketAddr::new(ip, port), path.to_owned()))
}

async fn describe(location: Option<String>, from: IpAddr) -> (Option<String>, Option<String>) {
    let Some((addr, path)) = location.and_then(|l| description_path(&l, from)) else {
        return (None, None);
    };
    let fetch = async {
        let mut stream = TcpStream::connect(addr).await.ok()?;
        let request = format!(
            "GET {path} HTTP/1.0\r\nHost: {addr}\r\nUser-Agent: splendid-server\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut body = Vec::new();
        let mut chunk = [0u8; 8192];
        while body.len() < DESCRIPTION_BYTES {
            let n = stream.read(&mut chunk).await.ok()?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..n]);
        }
        Some(String::from_utf8_lossy(&body).into_owned())
    };
    match timeout(Duration::from_secs(2), fetch).await {
        Ok(Some(text)) => parse_description(&text),
        _ => (None, None),
    }
}

/// Searches for `wait` and describes each TV that answered, sorted by address.
pub async fn find_tvs(wait: Duration) -> Vec<FoundTv> {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await else {
        return Vec::new();
    };
    for target in TARGETS {
        let search = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {target}\r\n\r\n"
        );
        let _ = socket.send_to(search.as_bytes(), SSDP).await;
    }
    let mut answers: HashMap<IpAddr, Option<String>> = HashMap::new();
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 2048];
    while let Ok(Ok((n, from))) =
        tokio::time::timeout_at(deadline, socket.recv_from(&mut buf)).await
    {
        if answers.len() >= MAX_TVS {
            break;
        }
        if let Some(location) = parse_answer(&String::from_utf8_lossy(&buf[..n])) {
            let entry = answers.entry(from.ip()).or_default();
            if entry.is_none() {
                *entry = location;
            }
        }
    }
    let described = answers.into_iter().map(|(ip, location)| async move {
        let (name, model) = describe(location, ip).await;
        FoundTv {
            address: ip.to_string(),
            name,
            model,
        }
    });
    let mut tvs = futures_util::future::join_all(described).await;
    tvs.sort_by_key(|tv| tv.address.parse::<IpAddr>().ok());
    tvs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_webos_answers() {
        let lg = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nLOCATION: http://192.0.2.30:1789/\r\nSERVER: WebOS/4.1.0 UPnP/1.0\r\nST: urn:lge-com:service:webos-second-screen:1\r\n\r\n";
        assert_eq!(
            parse_answer(lg),
            Some(Some("http://192.0.2.30:1789/".into()))
        );
        let other = "HTTP/1.1 200 OK\r\nLOCATION: http://192.0.2.31/\r\nSERVER: Linux UPnP/1.0 Sonos\r\nST: urn:dial-multiscreen-org:service:dial:1\r\n\r\n";
        assert_eq!(parse_answer(other), None);
        assert_eq!(parse_answer("NOTIFY * HTTP/1.1\r\n\r\n"), None);
    }

    #[test]
    fn describes_only_from_the_tv_that_answered() {
        let tv: IpAddr = "192.0.2.30".parse().unwrap();
        assert_eq!(
            description_path("http://192.0.2.30:1789/desc.xml", tv),
            Some(("192.0.2.30:1789".parse().unwrap(), "/desc.xml".into()))
        );
        assert_eq!(description_path("http://192.0.2.99:1789/", tv), None);
        assert_eq!(description_path("https://192.0.2.30/", tv), None);
        assert_eq!(description_path("http://tv.example/", tv), None);
        let xml = "<root><device><friendlyName>[LG] webOS TV OLED65C4</friendlyName><modelName>OLED65C4PUA</modelName></device></root>";
        assert_eq!(
            parse_description(xml),
            (
                Some("[LG] webOS TV OLED65C4".into()),
                Some("OLED65C4PUA".into())
            )
        );
        assert_eq!(parse_description("<x/>"), (None, None));
        assert_eq!(
            parse_description("<friendlyName>Tom &amp; Jerry</friendlyName>").0,
            Some("Tom & Jerry".into())
        );
    }
}
