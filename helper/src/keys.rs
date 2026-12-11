//! Home-key escape hatches that work even when the launcher is hung.
//!
//! The supervisor reads the remote's key events straight from `/dev/input/event*` (read-only, no
//! grab: the keys still reach the TV). Two gestures:
//! - hold Home for 1.5 s: open LG Home now; Splendid takes the slot back when another app opens;
//! - press Home 5 times within 3 s: give Home back to LG and enter safe mode.
//!
//! LG remotes report Home as evdev code 773 (IR_KEY_HOME 781 minus 8, per GlassHouse); keyboards
//! and some Bluetooth remotes send KEY_HOMEPAGE (172).
use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::{ErrorKind, Read},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

pub const HOME_CODES: [u16; 2] = [773, 172];
pub const HOLD_MS: u64 = 1_500;
pub const PANIC_PRESSES: usize = 5;
pub const PANIC_WINDOW_MS: u64 = 3_000;
/// How often `/dev/input` is looked through for devices without a reader: new ones, remotes that
/// reconnected and devices whose reader ended (native-tv found 5 s right).
pub const RESCAN: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Gesture {
    HomeHeld,
    Panic,
}

/// Pure gesture recogniser fed with (code, value, time). `value`: 1 press, 2 repeat, 0 release.
#[derive(Default)]
pub struct Detector {
    down_at: Option<u64>,
    held_fired: bool,
    presses: VecDeque<u64>,
}

impl Detector {
    pub fn feed(&mut self, code: u16, value: i32, now_ms: u64) -> Option<Gesture> {
        if !HOME_CODES.contains(&code) {
            return None;
        }
        match value {
            1 => {
                self.down_at = Some(now_ms);
                self.held_fired = false;
                self.presses.push_back(now_ms);
                while self
                    .presses
                    .front()
                    .is_some_and(|t| now_ms.saturating_sub(*t) > PANIC_WINDOW_MS)
                {
                    self.presses.pop_front();
                }
                if self.presses.len() >= PANIC_PRESSES {
                    self.presses.clear();
                    return Some(Gesture::Panic);
                }
                None
            }
            2 => self.check_hold(now_ms),
            0 => {
                let held = self.check_hold(now_ms);
                self.down_at = None;
                held
            }
            _ => None,
        }
    }

    /// Home is down and its hold has not fired yet: only then does the clock matter.
    pub fn holding(&self) -> bool {
        self.down_at.is_some() && !self.held_fired
    }

    /// Called on repeats and periodically: a held key fires once, without waiting for release.
    pub fn check_hold(&mut self, now_ms: u64) -> Option<Gesture> {
        let down = self.down_at?;
        if !self.held_fired && now_ms.saturating_sub(down) >= HOLD_MS {
            self.held_fired = true;
            self.presses.clear();
            return Some(Gesture::HomeHeld);
        }
        None
    }
}

/// Size of `struct input_event` on this architecture: a `timeval` (two longs) plus type, code
/// and value.
const EVENT_SIZE: usize = 2 * std::mem::size_of::<usize>() + 8;

fn parse_event(bytes: &[u8]) -> Option<(u16, u16, i32)> {
    if bytes.len() < EVENT_SIZE {
        return None;
    }
    let base = 2 * std::mem::size_of::<usize>();
    let kind = u16::from_ne_bytes([bytes[base], bytes[base + 1]]);
    let code = u16::from_ne_bytes([bytes[base + 2], bytes[base + 3]]);
    let value = i32::from_ne_bytes([
        bytes[base + 4],
        bytes[base + 5],
        bytes[base + 6],
        bytes[base + 7],
    ]);
    Some((kind, code, value))
}

/// Starts one reader thread per input device and returns a channel of recognised gestures.
pub fn watch(devices: PathBuf) -> mpsc::Receiver<Gesture> {
    watch_every(devices, RESCAN)
}

/// A device node: its path and what is behind it (device number and inode), so a node that was
/// replaced under the same name counts as a new device.
type Node = (PathBuf, u64, u64);

fn node(path: PathBuf) -> Option<Node> {
    let metadata = fs::metadata(&path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((path, metadata.rdev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Some((path, 0, 0))
    }
}

/// Takes its device out of the open set when its reader ends, however it ends, so the next scan
/// opens the device again.
struct Reading {
    node: Node,
    open: Arc<Mutex<HashSet<Node>>>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        if let Ok(mut open) = self.open.lock() {
            open.remove(&self.node);
        }
    }
}

/// Reads key events from one device until it ends. End of file and lasting errors (the device
/// went away) close it: retrying such a descriptor only spins (native-tv measured a reader at 85 %
/// CPU on one). Interrupted reads are retried.
fn read_device(mut file: fs::File, reading: Reading, raw_tx: mpsc::Sender<(u16, i32)>) {
    let _reading = reading;
    // A whole number of events on 32- and 64-bit alike (16 and 24 bytes each).
    let mut buffer = [0u8; 64 * 24];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => {
                for chunk in buffer[..n].chunks(EVENT_SIZE) {
                    // EV_KEY only.
                    if let Some((1, code, value)) = parse_event(chunk)
                        && raw_tx.send((code, value)).is_err()
                    {
                        return;
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(250))
            }
            Err(_) => return,
        }
    }
}

pub(crate) fn watch_every(devices: PathBuf, every: Duration) -> mpsc::Receiver<Gesture> {
    let (tx, rx) = mpsc::channel();
    let (raw_tx, raw_rx) = mpsc::channel::<(u16, i32)>();
    thread::spawn(move || {
        let start = Instant::now();
        let mut detector = Detector::default();
        loop {
            // A hold fires without a release, so while Home is down the clock is looked at four
            // times a second; otherwise the thread sleeps until the next key (it used to wake
            // four times a second all day for nothing).
            let event = if detector.holding() {
                raw_rx.recv_timeout(Duration::from_millis(250))
            } else {
                raw_rx
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            };
            let now = start.elapsed().as_millis() as u64;
            let gesture = match event {
                Ok((code, value)) => detector.feed(code, value, now),
                Err(mpsc::RecvTimeoutError::Timeout) => detector.check_hold(now),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            if let Some(gesture) = gesture
                && tx.send(gesture).is_err()
            {
                return;
            }
        }
    });
    thread::spawn(move || {
        // Devices with a reader. Readers remove their own entry as they end.
        let open: Arc<Mutex<HashSet<Node>>> = Arc::default();
        loop {
            if let Ok(entries) = fs::read_dir(&devices) {
                for entry in entries.flatten() {
                    if !entry.file_name().to_string_lossy().starts_with("event") {
                        continue;
                    }
                    let Some(node) = node(entry.path()) else {
                        continue;
                    };
                    if open.lock().map_or(true, |open| open.contains(&node)) {
                        continue;
                    }
                    let Ok(file) = fs::File::open(&node.0) else {
                        continue;
                    };
                    if let Ok(mut set) = open.lock() {
                        set.insert(node.clone());
                    }
                    let reading = Reading {
                        node,
                        open: Arc::clone(&open),
                    };
                    let raw_tx = raw_tx.clone();
                    thread::spawn(move || read_device(file, reading, raw_tx));
                }
            }
            thread::sleep(every);
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holding_home_fires_once_without_waiting_for_release() {
        let mut d = Detector::default();
        assert_eq!(d.feed(773, 1, 0), None);
        assert_eq!(d.feed(773, 2, 600), None);
        assert_eq!(d.check_hold(1_499), None);
        assert_eq!(d.check_hold(1_500), Some(Gesture::HomeHeld));
        assert_eq!(d.feed(773, 2, 2_000), None);
        assert_eq!(d.feed(773, 0, 2_100), None);
    }

    #[test]
    fn the_clock_matters_only_while_home_is_down_and_not_yet_held() {
        let mut d = Detector::default();
        assert!(!d.holding());
        d.feed(28, 1, 0);
        assert!(!d.holding(), "other keys never");
        d.feed(773, 1, 100);
        assert!(d.holding());
        d.feed(773, 0, 300);
        assert!(!d.holding(), "released");
        d.feed(773, 1, 5_000);
        assert_eq!(d.check_hold(6_500), Some(Gesture::HomeHeld));
        assert!(!d.holding(), "the hold fired");
    }

    /// Held down with no repeats coming (some remotes send none), the hold still fires: the
    /// watcher looks at the clock while Home is down.
    #[test]
    fn a_hold_fires_without_repeats_or_release() {
        let dir = std::env::temp_dir().join(format!("splendid-hold-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // Home pressed, never released; the device then ends.
        fs::write(dir.join("event0"), event(773, 1)).unwrap();
        let gestures = watch_every(dir.clone(), Duration::from_secs(60));
        let gesture = gestures.recv_timeout(Duration::from_secs(5));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(gesture, Ok(Gesture::HomeHeld));
    }

    #[test]
    fn short_presses_are_ignored_and_five_quick_ones_panic() {
        let mut d = Detector::default();
        for i in 0..4 {
            assert_eq!(d.feed(773, 1, i * 400), None);
            assert_eq!(d.feed(773, 0, i * 400 + 100), None);
        }
        assert_eq!(d.feed(773, 1, 1_700), Some(Gesture::Panic));
    }

    #[test]
    fn slow_presses_never_panic_and_other_keys_are_ignored() {
        let mut d = Detector::default();
        for i in 0..10 {
            assert_eq!(d.feed(773, 1, i * 1_000), None);
            assert_eq!(d.feed(773, 0, i * 1_000 + 50), None);
        }
        assert_eq!(d.feed(28, 1, 20_000), None);
        assert_eq!(d.check_hold(40_000), None);
    }

    fn event(code: u16, value: i32) -> Vec<u8> {
        let mut bytes = vec![0u8; EVENT_SIZE];
        let base = 2 * std::mem::size_of::<usize>();
        bytes[base..base + 2].copy_from_slice(&1u16.to_ne_bytes());
        bytes[base + 2..base + 4].copy_from_slice(&code.to_ne_bytes());
        bytes[base + 4..base + 8].copy_from_slice(&value.to_ne_bytes());
        bytes
    }

    /// A device that ended (here: a file at its end) is closed and opened again by a later scan,
    /// where a remembered path once kept it shut for good.
    #[test]
    fn a_device_that_ended_is_opened_again_by_the_next_scan() {
        let dir = std::env::temp_dir().join(format!("splendid-keys-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // One short Home press per opening; five openings in 3 s read as the panic gesture.
        let mut press = event(773, 1);
        press.extend(event(773, 0));
        fs::write(dir.join("event3"), press).unwrap();
        fs::write(dir.join("mouse0"), event(773, 1)).unwrap();
        let gestures = watch_every(dir.clone(), Duration::from_millis(20));
        let gesture = gestures.recv_timeout(Duration::from_secs(5));
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(gesture, Ok(Gesture::Panic));
    }

    #[test]
    fn input_events_parse_on_this_architecture() {
        let mut bytes = vec![0u8; EVENT_SIZE];
        let base = 2 * std::mem::size_of::<usize>();
        bytes[base..base + 2].copy_from_slice(&1u16.to_ne_bytes());
        bytes[base + 2..base + 4].copy_from_slice(&773u16.to_ne_bytes());
        bytes[base + 4..base + 8].copy_from_slice(&1i32.to_ne_bytes());
        assert_eq!(parse_event(&bytes), Some((1, 773, 1)));
        assert_eq!(parse_event(&bytes[..4]), None);
    }
}
