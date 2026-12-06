//! Requests from TVs that asked to connect (`POST /api/pair`, see `splendid_protocol::pairing`).
//!
//! They live only in memory: a restart drops them and the TV asks again. Any device on the local
//! network may ask, so there are at most [`MAX_PENDING`] requests, [`MAX_PER_ADDRESS`] from one
//! address, each for `TTL_SECS`. A request ends when its TV picks up the outcome (the token comes
//! once), or when it expires.
use serde_json::{Value, json};
use splendid_protocol::pairing::{self, PairState};
use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const MAX_PENDING: usize = 8;
pub const MAX_PER_ADDRESS: usize = 2;

#[derive(Clone)]
enum Outcome {
    Pending,
    Approved { token: String },
    Denied,
}

struct Request {
    secret: String,
    name: String,
    model: Option<String>,
    webos: Option<String>,
    address: IpAddr,
    code: String,
    asked: u64,
    since: Instant,
    outcome: Outcome,
}

/// Why a TV's request was refused.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    Busy,
    Invalid(&'static str),
}

pub struct Pairings {
    inner: Mutex<HashMap<String, Request>>,
    ttl: Duration,
}

impl Default for Pairings {
    fn default() -> Self {
        Self::with_ttl(Duration::from_secs(pairing::TTL_SECS))
    }
}

impl Pairings {
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            inner: Mutex::default(),
            ttl,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Request>> {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let ttl = self.ttl;
        map.retain(|_, r| r.since.elapsed() < ttl);
        map
    }

    /// A TV asks to connect. Returns the request id and its secret.
    pub fn open(
        &self,
        address: IpAddr,
        server_key: &str,
        request: &pairing::PairRequest,
    ) -> Result<(String, String), Refusal> {
        if !pairing::valid_nonce(&request.nonce) {
            return Err(Refusal::Invalid("Invalid nonce"));
        }
        let name = pairing::clean_text(&request.name, 64);
        if name.is_empty() {
            return Err(Refusal::Invalid("Name the TV"));
        }
        let text = |t: &Option<String>| {
            t.as_deref()
                .map(|t| pairing::clean_text(t, 64))
                .filter(|t| !t.is_empty())
        };
        let mut map = self.lock();
        let waiting = map
            .values()
            .filter(|r| matches!(r.outcome, Outcome::Pending))
            .count();
        let from_here = map.values().filter(|r| r.address == address).count();
        if waiting >= MAX_PENDING || from_here >= MAX_PER_ADDRESS {
            return Err(Refusal::Busy);
        }
        let id = crate::store::random_token(16);
        let secret = crate::store::random_token(24);
        let code = pairing::code(server_key, &id, &request.nonce);
        map.insert(
            id.clone(),
            Request {
                secret: secret.clone(),
                name,
                model: text(&request.model),
                webos: text(&request.webos),
                address,
                code,
                asked: crate::store::now(),
                since: Instant::now(),
                outcome: Outcome::Pending,
            },
        );
        Ok((id, secret))
    }

    /// Whether `secret` is this request's (checked before the request takes a slot).
    pub fn secret_ok(&self, id: &str, secret: &str) -> bool {
        self.lock()
            .get(id)
            .is_some_and(|r| crate::store::same(secret, &r.secret))
    }

    /// The TV asks how its request stands. A decided request is answered once, then forgotten:
    /// the token is never handed out twice.
    pub fn poll(&self, id: &str, secret: &str) -> Option<PairState> {
        let mut map = self.lock();
        let request = map.get(id)?;
        if !crate::store::same(secret, &request.secret) {
            return None;
        }
        let state = match &request.outcome {
            Outcome::Pending => return Some(PairState::Pending),
            Outcome::Approved { token } => PairState::Approved {
                token: token.clone(),
            },
            Outcome::Denied => PairState::Denied,
        };
        map.remove(id);
        Some(state)
    }

    /// The TV that asked takes its request back (it stopped asking on the TV).
    pub fn withdraw(&self, id: &str, secret: &str) -> bool {
        let mut map = self.lock();
        if !map
            .get(id)
            .is_some_and(|r| crate::store::same(secret, &r.secret))
        {
            return false;
        }
        map.remove(id);
        true
    }

    /// The requests still waiting, for the page.
    pub fn list(&self) -> Vec<Value> {
        let map = self.lock();
        let mut list: Vec<(&String, &Request)> = map
            .iter()
            .filter(|(_, r)| matches!(r.outcome, Outcome::Pending))
            .collect();
        list.sort_by_key(|(_, r)| r.since);
        list.into_iter()
            .map(|(id, r)| {
                json!({
                    "id": id,
                    "name": r.name,
                    "model": r.model,
                    "webos": r.webos,
                    "address": r.address.to_string(),
                    "code": r.code,
                    "asked": r.asked,
                    "expires": r.asked + self.ttl.as_secs(),
                })
            })
            .collect()
    }

    /// The name a waiting request asked with, if it still waits.
    pub fn pending_name(&self, id: &str) -> Option<String> {
        self.lock()
            .get(id)
            .filter(|r| matches!(r.outcome, Outcome::Pending))
            .map(|r| r.name.clone())
    }

    /// Hands the new device's token to a waiting request. False when it no longer waits.
    pub fn approve(&self, id: &str, token: String) -> bool {
        match self.lock().get_mut(id) {
            Some(r) if matches!(r.outcome, Outcome::Pending) => {
                r.outcome = Outcome::Approved { token };
                true
            }
            _ => false,
        }
    }

    pub fn deny(&self, id: &str) -> bool {
        match self.lock().get_mut(id) {
            Some(r) if matches!(r.outcome, Outcome::Pending) => {
                r.outcome = Outcome::Denied;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use splendid_protocol::pairing::PairRequest;

    fn ask(name: &str) -> PairRequest {
        PairRequest {
            name: name.into(),
            model: Some("OLED65C4".into()),
            webos: Some("9.2.0".into()),
            nonce: "ab".repeat(16),
        }
    }

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn approved_token_comes_once_and_only_with_the_secret() {
        let p = Pairings::default();
        let tv: IpAddr = "192.0.2.20".parse().unwrap();
        let (id, secret) = p.open(tv, KEY, &ask("LG TV")).unwrap();
        assert_eq!(p.poll(&id, &secret), Some(PairState::Pending));
        let listed = p.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["code"], pairing::code(KEY, &id, &"ab".repeat(16)));
        assert_eq!(listed[0]["address"], "192.0.2.20");
        assert!(listed[0].get("secret").is_none());
        assert!(p.approve(&id, "t".repeat(48)));
        assert!(!p.approve(&id, "u".repeat(48)));
        assert!(p.list().is_empty());
        assert_eq!(p.poll(&id, "wrong"), None);
        assert_eq!(
            p.poll(&id, &secret),
            Some(PairState::Approved {
                token: "t".repeat(48)
            })
        );
        assert_eq!(p.poll(&id, &secret), None);
    }

    #[test]
    fn denied_and_expired_requests_end() {
        let p = Pairings::with_ttl(Duration::from_millis(50));
        let tv: IpAddr = "192.0.2.21".parse().unwrap();
        let (id, secret) = p.open(tv, KEY, &ask("LG TV")).unwrap();
        assert!(p.deny(&id));
        assert_eq!(p.poll(&id, &secret), Some(PairState::Denied));
        assert_eq!(p.poll(&id, &secret), None);
        let (id, secret) = p.open(tv, KEY, &ask("LG TV")).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(!p.secret_ok(&id, &secret));
        assert_eq!(p.poll(&id, &secret), None);
        assert!(p.list().is_empty());
        let (id, secret) = p.open(tv, KEY, &ask("LG TV")).unwrap();
        assert!(!p.withdraw(&id, "wrong"));
        assert!(p.withdraw(&id, &secret));
        assert!(p.list().is_empty());
        assert!(!p.withdraw(&id, &secret));
    }

    #[test]
    fn limits_requests_and_checks_what_a_tv_sends() {
        let p = Pairings::default();
        let tv: IpAddr = "192.0.2.22".parse().unwrap();
        p.open(tv, KEY, &ask("a")).unwrap();
        p.open(tv, KEY, &ask("b")).unwrap();
        assert_eq!(p.open(tv, KEY, &ask("c")), Err(Refusal::Busy));
        for n in 0..(MAX_PENDING - 2) {
            let other: IpAddr = format!("192.0.2.{}", 100 + n).parse().unwrap();
            p.open(other, KEY, &ask("x")).unwrap();
        }
        let last: IpAddr = "192.0.2.200".parse().unwrap();
        assert_eq!(p.open(last, KEY, &ask("y")), Err(Refusal::Busy));

        let p = Pairings::default();
        let mut bad = ask("tv");
        bad.nonce = "short".into();
        assert!(matches!(p.open(tv, KEY, &bad), Err(Refusal::Invalid(_))));
        assert!(matches!(
            p.open(tv, KEY, &ask(" \u{1b} ")),
            Err(Refusal::Invalid(_))
        ));
        let (id, _) = p.open(tv, KEY, &ask(&"N".repeat(200))).unwrap();
        assert_eq!(p.pending_name(&id).unwrap().len(), 64);
    }
}
