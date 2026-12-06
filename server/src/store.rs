//! What the server keeps in its data folder (0700; files 0600):
//! - `admin-token`: the browser pairing token (unless SPLENDID_TOKEN is set)
//! - `devices.json`: paired TVs; device tokens are stored only as SHA-256
//! - `builds/`: uploaded .ipk files the TVs may download
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub token_sha256: String,
    pub created: u64,
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).expect("system randomness");
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

/// Constant-time comparison of two strings (for tokens).
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn private_dir(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Atomic 0600 write: temporary file in the same folder, fsync, rename. Each write has a
/// temporary file of its own, so two writes at once never share one.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "tmp-{}-{}",
        std::process::id(),
        WRITES.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

fn parse_seed(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut seed = [0u8; 32];
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(seed)
}

pub struct Store {
    pub root: PathBuf,
    /// Held across each read-modify-write of devices.json, so two pairings at once
    /// cannot drop one of the TVs.
    devices_lock: Mutex<()>,
}

impl Store {
    pub fn open(root: &Path) -> std::io::Result<Self> {
        private_dir(root)?;
        private_dir(&root.join("builds"))?;
        Ok(Self {
            root: root.into(),
            devices_lock: Mutex::new(()),
        })
    }

    /// The admin token: from the environment, or kept in the data folder.
    pub fn admin_token(&self, configured: Option<&str>) -> std::io::Result<String> {
        if let Some(token) = configured {
            return Ok(token.to_owned());
        }
        let path = self.root.join("admin-token");
        if let Ok(token) = std::fs::read_to_string(&path)
            && token.trim().len() >= 16
        {
            return Ok(token.trim().to_owned());
        }
        let token = random_token(24);
        write_private(&path, token.as_bytes())?;
        Ok(token)
    }

    /// The server's Ed25519 signing key: TVs pin its public half at pairing and refuse any
    /// request it did not sign. Kept as a 32-byte seed (hex, 0600) in the data folder.
    pub fn signing_key(&self) -> std::io::Result<splendid_protocol::SigningKey> {
        let path = self.root.join("server-key");
        let seed = match std::fs::read_to_string(&path) {
            Ok(text) => parse_seed(&text).ok_or_else(|| {
                std::io::Error::other(
                    "server-key is damaged: restore it or delete it and pair every TV again",
                )
            })?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut seed = [0u8; 32];
                getrandom::fill(&mut seed).map_err(std::io::Error::other)?;
                let text: String = seed.iter().map(|b| format!("{b:02x}")).collect();
                write_private(&path, text.as_bytes())?;
                seed
            }
            Err(e) => return Err(e),
        };
        Ok(splendid_protocol::SigningKey::from_seed(seed))
    }

    pub fn devices(&self) -> Vec<Device> {
        std::fs::read(self.root.join("devices.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Callers hold `devices_lock`.
    fn save_devices(&self, devices: &[Device]) -> std::io::Result<()> {
        let bytes = serde_json::to_vec_pretty(devices).map_err(std::io::Error::other)?;
        write_private(&self.root.join("devices.json"), &bytes)
    }

    /// Adds a TV; returns it and its token (shown once, stored only hashed).
    pub fn add_device(&self, name: &str) -> std::io::Result<(Device, String)> {
        let token = random_token(24);
        let device = Device {
            id: format!("tv-{}", random_token(6)),
            name: name.chars().filter(|c| !c.is_control()).take(64).collect(),
            token_sha256: sha256_hex(token.as_bytes()),
            created: now(),
        };
        let _held = self.devices_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut devices = self.devices();
        devices.push(device.clone());
        self.save_devices(&devices)?;
        Ok((device, token))
    }

    pub fn remove_device(&self, id: &str) -> std::io::Result<bool> {
        let _held = self.devices_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut devices = self.devices();
        let before = devices.len();
        devices.retain(|d| d.id != id);
        if devices.len() == before {
            return Ok(false);
        }
        self.save_devices(&devices)?;
        Ok(true)
    }

    pub fn device_for_token(&self, token: &str) -> Option<Device> {
        let hash = sha256_hex(token.as_bytes());
        self.devices()
            .into_iter()
            .find(|d| same(&d.token_sha256, &hash))
    }

    pub fn build_path(&self, name: &str) -> Option<PathBuf> {
        splendid_protocol::valid_build_path(&format!("/api/builds/{name}"))
            .then(|| self.root.join("builds").join(name))
    }

    pub fn builds(&self) -> Vec<serde_json::Value> {
        let mut list = vec![];
        if let Ok(entries) = std::fs::read_dir(self.root.join("builds")) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if self.build_path(&name).is_none() {
                    continue;
                }
                let Ok(bytes) = std::fs::read(entry.path()) else {
                    continue;
                };
                list.push(serde_json::json!({
                    "name": name,
                    "size": bytes.len(),
                    "sha256": sha256_hex(&bytes),
                    "path": format!("/api/builds/{name}"),
                }));
            }
        }
        list.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_round_trip_and_tokens_are_hashed() {
        let dir = std::env::temp_dir().join(format!("splendid-store-{}", std::process::id()));
        let store = Store::open(&dir).unwrap();
        let (device, token) = store.add_device("Living room\u{7}").unwrap();
        assert_eq!(device.name, "Living room");
        assert_eq!(token.len(), 48);
        let saved = std::fs::read_to_string(dir.join("devices.json")).unwrap();
        assert!(!saved.contains(&token), "tokens are never stored in clear");
        assert_eq!(store.device_for_token(&token).unwrap().id, device.id);
        assert!(store.device_for_token("wrong-token-wrong-token").is_none());
        assert!(store.remove_device(&device.id).unwrap());
        assert!(store.device_for_token(&token).is_none());
        let admin = store.admin_token(None).unwrap();
        assert_eq!(
            store.admin_token(None).unwrap(),
            admin,
            "kept across restarts"
        );
        let key = store.signing_key().unwrap().public_hex();
        assert_eq!(
            store.signing_key().unwrap().public_hex(),
            key,
            "the key is kept too"
        );
        assert!(splendid_protocol::valid_public_key(&key));
        assert!(store.build_path("../x.ipk").is_none());
        assert!(
            store
                .build_path("uk.scoty.splendid_0.2.0_arm.ipk")
                .is_some()
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pairings_at_once_keep_every_tv() {
        let dir = std::env::temp_dir().join(format!("splendid-store-race-{}", std::process::id()));
        let store = std::sync::Arc::new(Store::open(&dir).unwrap());
        let workers: Vec<_> = (0..8)
            .map(|n| {
                let store = store.clone();
                std::thread::spawn(move || {
                    (0..5)
                        .map(|i| store.add_device(&format!("TV {n}-{i}")).unwrap().0.id)
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        let added: Vec<String> = workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect();
        let kept: Vec<String> = store.devices().into_iter().map(|d| d.id).collect();
        assert_eq!(kept.len(), 40, "no pairing is lost");
        assert!(added.iter().all(|id| kept.contains(id)));
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .count();
        assert_eq!(leftovers, 0, "no temporary file is left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn constant_time_compare() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }
}
