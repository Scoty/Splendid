//! A small MQTT 3.1.1 client: what the Home Assistant bridge (`bridge.rs`) needs and no more.
//! Messages go out at QoS 0 (retained where they are state), subscriptions ask for QoS 0, the
//! connection keeps itself alive with PINGREQ and leaves a last will. Plain TCP, or TLS checked
//! against the public roots or a certificate authority of your own.
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, pem::PemObject};
use tokio_rustls::rustls::{self, ClientConfig, RootCertStore};

/// The writing half of a connection, plain or TLS.
pub type Writer = Box<dyn AsyncWrite + Send + Unpin>;
type ReadHalf = Box<dyn AsyncRead + Send + Unpin>;

/// The largest packet read from the broker: a command is a few bytes, and nothing the bridge
/// subscribes to is large.
pub const MAX_PACKET: usize = 256 * 1024;
pub const PINGREQ: [u8; 2] = [0xC0, 0];

pub struct Will<'a> {
    pub topic: &'a str,
    pub payload: &'a [u8],
    pub retain: bool,
}

pub struct Connect<'a> {
    pub client_id: &'a str,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    pub keep_alive: u16,
    pub will: Option<Will<'a>>,
}

#[derive(Debug, PartialEq)]
pub enum Packet {
    ConnAck {
        code: u8,
    },
    Publish {
        topic: String,
        payload: Vec<u8>,
        /// A QoS 1 message's id, to acknowledge.
        ack: Option<u16>,
    },
    SubAck {
        id: u16,
        ok: bool,
    },
    PingResp,
    /// Anything else, by its type.
    Other(u8),
}

fn remaining_length(mut len: usize, out: &mut Vec<u8>) {
    loop {
        let mut byte = (len % 128) as u8;
        len /= 128;
        if len > 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if len == 0 {
            break;
        }
    }
}

fn string(text: &[u8], out: &mut Vec<u8>) {
    let len = text.len().min(u16::MAX as usize);
    out.extend_from_slice(&(len as u16).to_be_bytes());
    out.extend_from_slice(&text[..len]);
}

fn packet(header: u8, body: Vec<u8>) -> Vec<u8> {
    let mut out = vec![header];
    remaining_length(body.len(), &mut out);
    out.extend(body);
    out
}

pub fn connect_packet(c: &Connect) -> Vec<u8> {
    let mut flags = 0x02; // clean session
    if let Some(will) = &c.will {
        flags |= 0x04;
        if will.retain {
            flags |= 0x20;
        }
    }
    if c.username.is_some() {
        flags |= 0x80;
    }
    if c.password.is_some() {
        flags |= 0x40;
    }
    let mut body = vec![];
    string(b"MQTT", &mut body);
    body.push(4); // 3.1.1
    body.push(flags);
    body.extend_from_slice(&c.keep_alive.to_be_bytes());
    string(c.client_id.as_bytes(), &mut body);
    if let Some(will) = &c.will {
        string(will.topic.as_bytes(), &mut body);
        string(will.payload, &mut body);
    }
    if let Some(user) = c.username {
        string(user.as_bytes(), &mut body);
    }
    if let Some(password) = c.password {
        string(password.as_bytes(), &mut body);
    }
    packet(0x10, body)
}

pub fn publish_packet(topic: &str, payload: &[u8], retain: bool) -> Vec<u8> {
    let mut body = vec![];
    string(topic.as_bytes(), &mut body);
    body.extend_from_slice(payload);
    packet(if retain { 0x31 } else { 0x30 }, body)
}

pub fn subscribe_packet(id: u16, filters: &[&str]) -> Vec<u8> {
    let mut body = id.to_be_bytes().to_vec();
    for filter in filters {
        string(filter.as_bytes(), &mut body);
        body.push(0); // QoS 0
    }
    packet(0x82, body)
}

pub fn puback_packet(id: u16) -> Vec<u8> {
    let mut out = vec![0x40, 2];
    out.extend_from_slice(&id.to_be_bytes());
    out
}

/// What a refused CONNECT means.
pub fn refusal(code: u8) -> &'static str {
    match code {
        1 => "the broker doesn't speak MQTT 3.1.1",
        2 => "the broker refused the client id",
        3 => "the broker is unavailable",
        4 => "bad user name or password",
        5 => "not authorised",
        _ => "the broker refused the connection",
    }
}

fn read_u16(bytes: &[u8], at: usize) -> Result<u16, String> {
    bytes
        .get(at..at + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| "short packet".to_owned())
}

/// Takes one whole packet off the front of `buf`, when there is one.
pub fn take(buf: &mut Vec<u8>) -> Result<Option<Packet>, String> {
    let Some(&header) = buf.first() else {
        return Ok(None);
    };
    let mut len = 0usize;
    let mut at = 1;
    loop {
        let Some(&byte) = buf.get(at) else {
            return Ok(None);
        };
        len |= usize::from(byte & 0x7f) << (7 * (at - 1));
        at += 1;
        if byte & 0x80 == 0 {
            break;
        }
        if at > 4 {
            return Err("malformed packet length".into());
        }
    }
    if len > MAX_PACKET {
        return Err("packet too large".into());
    }
    if buf.len() < at + len {
        return Ok(None);
    }
    let body: Vec<u8> = buf.drain(..at + len).skip(at).collect();
    let packet = match header >> 4 {
        2 => Packet::ConnAck {
            code: *body.get(1).ok_or("short CONNACK")?,
        },
        3 => {
            let topic_len = usize::from(read_u16(&body, 0)?);
            let topic = body
                .get(2..2 + topic_len)
                .ok_or("short PUBLISH")
                .map(|t| String::from_utf8_lossy(t).into_owned())?;
            let mut from = 2 + topic_len;
            let qos = (header >> 1) & 3;
            let ack = if qos > 0 {
                let id = read_u16(&body, from)?;
                from += 2;
                (qos == 1).then_some(id)
            } else {
                None
            };
            Packet::Publish {
                topic,
                payload: body.get(from..).unwrap_or_default().to_vec(),
                ack,
            }
        }
        9 => Packet::SubAck {
            id: read_u16(&body, 0)?,
            ok: body
                .get(2..)
                .is_some_and(|codes| codes.iter().all(|c| *c < 0x80)),
        },
        13 => Packet::PingResp,
        other => Packet::Other(other),
    };
    Ok(Some(packet))
}

/// A connection to the broker: the reading half and the buffer it fills, and the writing half.
pub struct Session {
    pub reader: Reader,
    pub writer: Writer,
}

pub struct Reader {
    half: ReadHalf,
    buf: Vec<u8>,
}

/// TLS for a broker: its certificate checked against `ca_pem` (a certificate authority of your
/// own, PEM) or else the public roots.
pub fn tls_config(ca_pem: Option<&[u8]>) -> Result<Arc<ClientConfig>, String> {
    let mut roots = RootCertStore::empty();
    match ca_pem {
        Some(pem) => {
            for cert in CertificateDer::pem_slice_iter(pem) {
                let cert = cert.map_err(|e| format!("not a PEM certificate: {e}"))?;
                roots.add(cert).map_err(|e| e.to_string())?;
            }
            if roots.is_empty() {
                return Err("no certificate in it".into());
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

impl Reader {
    /// The next packet; an error when the broker closed the connection or sent nonsense.
    pub async fn next(&mut self) -> Result<Packet, String> {
        loop {
            if let Some(packet) = take(&mut self.buf)? {
                return Ok(packet);
            }
            let mut chunk = [0u8; 4096];
            let n = self
                .half
                .read(&mut chunk)
                .await
                .map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("the broker closed the connection".into());
            }
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }
}

/// Connects (over TLS with `tls`) and waits for the broker's answer.
pub async fn connect(
    host: &str,
    port: u16,
    tls: Option<&Arc<ClientConfig>>,
    c: &Connect<'_>,
) -> Result<Session, String> {
    const WAIT: Duration = Duration::from_secs(10);
    let stream = tokio::time::timeout(WAIT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| format!("{host}:{port} did not answer"))?
        .map_err(|e| format!("{host}:{port}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let (half, mut writer): (ReadHalf, Writer) = match tls {
        None => {
            let (read, write) = stream.into_split();
            (Box::new(read), Box::new(write))
        }
        Some(config) => {
            let name = ServerName::try_from(host.to_owned())
                .map_err(|_| format!("{host} can't be checked over TLS"))?;
            let connector = tokio_rustls::TlsConnector::from(config.clone());
            let stream = tokio::time::timeout(WAIT, connector.connect(name, stream))
                .await
                .map_err(|_| format!("{host}:{port} did not finish the TLS handshake"))?
                .map_err(|e| format!("TLS with {host}:{port}: {e}"))?;
            let (read, write) = tokio::io::split(stream);
            (Box::new(read), Box::new(write))
        }
    };
    writer
        .write_all(&connect_packet(c))
        .await
        .map_err(|e| e.to_string())?;
    writer.flush().await.map_err(|e| e.to_string())?;
    let mut reader = Reader { half, buf: vec![] };
    match tokio::time::timeout(WAIT, reader.next()).await {
        Err(_) => Err("the broker did not answer".into()),
        Ok(Err(e)) => Err(e),
        Ok(Ok(Packet::ConnAck { code: 0 })) => Ok(Session { reader, writer }),
        Ok(Ok(Packet::ConnAck { code })) => Err(refusal(code).into()),
        Ok(Ok(_)) => Err("the broker answered something else".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_carries_the_will_and_credentials() {
        let bytes = connect_packet(&Connect {
            client_id: "splendid",
            username: Some("ha"),
            password: Some("pw"),
            keep_alive: 60,
            will: Some(Will {
                topic: "s/bridge",
                payload: b"offline",
                retain: true,
            }),
        });
        assert_eq!(bytes[0], 0x10);
        assert_eq!(usize::from(bytes[1]), bytes.len() - 2);
        assert_eq!(&bytes[2..8], b"\0\x04MQTT");
        assert_eq!(bytes[8], 4);
        // user, password, will retain, will, clean session
        assert_eq!(bytes[9], 0x80 | 0x40 | 0x20 | 0x04 | 0x02);
        assert_eq!(&bytes[10..12], &[0, 60]);
        let text = String::from_utf8_lossy(&bytes);
        for part in ["splendid", "s/bridge", "offline", "ha", "pw"] {
            assert!(text.contains(part), "{part}");
        }
    }

    #[test]
    fn packets_round_trip_and_wait_for_their_last_byte() {
        let payload = vec![b'x'; 300];
        let mut bytes = publish_packet("splendid/tv/set/tv.backlight", &payload, true);
        assert_eq!(bytes[0], 0x31);
        // 300 + 2 + 28 bytes: a two-byte length.
        assert_eq!(&bytes[1..3], &[(330 % 128) as u8 | 0x80, (330 / 128) as u8]);
        bytes.extend_from_slice(&[0xD0, 0]);
        let mut partial = bytes[..10].to_vec();
        assert_eq!(take(&mut partial), Ok(None));
        assert_eq!(partial.len(), 10, "nothing taken from a partial packet");
        assert_eq!(
            take(&mut bytes),
            Ok(Some(Packet::Publish {
                topic: "splendid/tv/set/tv.backlight".into(),
                payload,
                ack: None
            }))
        );
        assert_eq!(take(&mut bytes), Ok(Some(Packet::PingResp)));
        assert!(bytes.is_empty());
    }

    #[test]
    fn qos1_publishes_are_acknowledged_and_huge_ones_refused() {
        let mut bytes = vec![0x32, 9, 0, 3, b'a', b'/', b'b', 0, 7, b'O', b'N'];
        assert_eq!(
            take(&mut bytes),
            Ok(Some(Packet::Publish {
                topic: "a/b".into(),
                payload: b"ON".to_vec(),
                ack: Some(7)
            }))
        );
        assert_eq!(puback_packet(7), vec![0x40, 2, 0, 7]);
        let mut huge = vec![0x30, 0xff, 0xff, 0xff, 0x7f];
        assert!(take(&mut huge).is_err());
        let mut suback = vec![0x90, 4, 0, 1, 0, 0x80];
        assert_eq!(
            take(&mut suback),
            Ok(Some(Packet::SubAck { id: 1, ok: false }))
        );
        let sub = subscribe_packet(1, &["a/+/set/+", "homeassistant/status"]);
        assert_eq!(sub[0], 0x82);
        assert_eq!(usize::from(sub[1]), sub.len() - 2);
    }
}
