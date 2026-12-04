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
    collections::VecDeque,
    fs,
    io::Read,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub const HOME_CODES: [u16; 2] = [773, 172];
pub const HOLD_MS: u64 = 1_500;
pub const PANIC_PRESSES: usize = 5;
pub const PANIC_WINDOW_MS: u64 = 3_000;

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

/// Starts one reader thread per input device (re-scanned every 30 s for remotes that reconnect)
/// and returns a channel of recognised gestures.
pub fn watch(devices: PathBuf) -> mpsc::Receiver<Gesture> {
    let (tx, rx) = mpsc::channel();
    let (raw_tx, raw_rx) = mpsc::channel::<(u16, i32)>();
    thread::spawn(move || {
        let start = Instant::now();
        let mut detector = Detector::default();
        loop {
            let event = raw_rx.recv_timeout(Duration::from_millis(250));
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
        let mut open: Vec<PathBuf> = vec![];
        loop {
            if let Ok(entries) = fs::read_dir(&devices) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.starts_with("event") || open.contains(&path) {
                        continue;
                    }
                    let Ok(mut file) = fs::File::open(&path) else {
                        continue;
                    };
                    open.push(path);
                    let raw_tx = raw_tx.clone();
                    thread::spawn(move || {
                        let mut buffer = [0u8; 64 * 24];
                        loop {
                            let Ok(n) = file.read(&mut buffer) else {
                                return;
                            };
                            if n == 0 {
                                return;
                            }
                            for chunk in buffer[..n].chunks(EVENT_SIZE) {
                                // EV_KEY only.
                                if let Some((1, code, value)) = parse_event(chunk)
                                    && raw_tx.send((code, value)).is_err()
                                {
                                    return;
                                }
                            }
                        }
                    });
                }
            }
            thread::sleep(Duration::from_secs(30));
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
