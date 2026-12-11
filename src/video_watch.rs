//! Whether the hardware video wallpaper really plays. The clip's still stays over the video plane
//! until the TV's decoder keeps giving frames, and comes back over it when they stop or the
//! decoder fails, so the wallpaper is never a black hole. A failed clip waits before it is tried
//! again, and after a few failures in a row its still stays until something changes. Pure, so the
//! hand-over is tested away from the TV; `hw_wallpaper.rs` feeds it what the decoder reports.
// Off the TV only the tests use it.
#![cfg_attr(
    not(all(feature = "webos", target_os = "linux", target_arch = "arm")),
    allow(dead_code)
)]
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// Frames must keep coming this long after the first one before the still gives way.
pub const HAND_OVER: Duration = Duration::from_millis(300);
/// No first frame this long after the clip opened: it failed.
pub const FIRST_FRAME_LIMIT: Duration = Duration::from_secs(15);
/// No new frame and no packet taken this long: the clip stopped (the decoder keeps only about a
/// quarter of a second queued, so its picture is frozen or gone by then).
pub const STALL_LIMIT: Duration = Duration::from_secs(2);
/// An error this close to the clip's end is its end.
pub const END_SLACK: f64 = 10.;
/// Played this long, a clip proves the decoder works: earlier failures are forgotten.
pub const HEALTHY: Duration = Duration::from_secs(30);
/// Waits before a failed clip is tried again, by failures in a row; past the last one it is not
/// tried again until it is asked for afresh.
const RETRY: [Duration; 2] = [Duration::from_secs(12), Duration::from_secs(60)];

/// What the decoder reports, read once per frame of the interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sample {
    /// Frames the TV says it showed (0 until the first).
    pub frames: i64,
    /// Packets the decoder took.
    pub fed: u64,
    /// The stream closed: the clip's end, or the network or demuxer gave up.
    pub stream_closed: bool,
    /// The decoder reported an error or took the video plane back.
    pub errored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The decoder would not open.
    Open,
    /// The stream closed before the first frame.
    StreamClosed,
    /// No first frame within `FIRST_FRAME_LIMIT`.
    NoPicture,
    /// The decoder reported an error or took the video plane back.
    Decoder,
    /// Frames stopped coming.
    Stalled,
}
impl Failure {
    /// For the launcher log.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Open => "the TV's decoder would not open",
            Self::StreamClosed => "its stream closed before the first frame",
            Self::NoPicture => "no picture 15 s after it opened",
            Self::Decoder => "the TV's decoder reported an error or took the video plane back",
            Self::Stalled => "its frames stopped for 2 s",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// No picture yet, or not for long enough: the still stays.
    Waiting,
    /// Frames keep coming: the still gives way to the video plane.
    Playing,
    /// Played to its end: the next clip may follow.
    Ended,
    /// Stopped or never started: back to the still.
    Failed(Failure),
}

/// One open clip.
#[derive(Debug)]
pub struct Watch {
    opened: Instant,
    /// When the first frame was seen, and the counts then.
    first: Option<(Instant, (i64, u64))>,
    /// The highest counts seen (the frame count may fall back to 0 on a busy decoder), and when
    /// they last rose.
    last: ((i64, u64), Instant),
    playing_since: Option<Instant>,
}
impl Watch {
    pub fn new(now: Instant) -> Self {
        Self {
            opened: now,
            first: None,
            last: ((0, 0), now),
            playing_since: None,
        }
    }

    /// The still has given way: the video plane shows the clip.
    pub fn playing(&self) -> bool {
        self.playing_since.is_some()
    }

    /// How long it has played since the hand-over.
    pub fn played(&self, now: Instant) -> Duration {
        self.playing_since
            .map_or(Duration::ZERO, |since| now.saturating_duration_since(since))
    }

    /// How long ago the clip opened.
    pub fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.opened)
    }

    /// How long after opening it was handed over.
    pub fn started_after(&self) -> Option<Duration> {
        self.playing_since
            .map(|since| since.saturating_duration_since(self.opened))
    }

    /// Takes the decoder's report. `near_end`: the clip has played to within `END_SLACK` of its
    /// known length.
    pub fn observe(&mut self, now: Instant, sample: Sample, near_end: bool) -> Verdict {
        let ((frames, fed), _) = self.last;
        let counts = (frames.max(sample.frames), fed.max(sample.fed));
        if counts != self.last.0 {
            self.last = (counts, now);
        }
        if sample.errored {
            return if self.playing() && near_end {
                Verdict::Ended
            } else {
                Verdict::Failed(Failure::Decoder)
            };
        }
        if counts.0 <= 0 {
            return if sample.stream_closed {
                Verdict::Failed(Failure::StreamClosed)
            } else if now.saturating_duration_since(self.opened) >= FIRST_FRAME_LIMIT {
                Verdict::Failed(Failure::NoPicture)
            } else {
                Verdict::Waiting
            };
        }
        let (first_at, first_counts) = *self.first.get_or_insert((now, counts));
        // One frame is not playing: a frame left over from the previous clip, or a decoder that
        // shows one picture and stops, would leave a black hole once the still is gone.
        if !self.playing()
            && counts != first_counts
            && now.saturating_duration_since(first_at) >= HAND_OVER
        {
            self.playing_since = Some(now);
        }
        if sample.stream_closed {
            return if self.playing() {
                Verdict::Ended
            } else {
                Verdict::Failed(Failure::StreamClosed)
            };
        }
        if now.saturating_duration_since(self.last.1) >= STALL_LIMIT {
            return Verdict::Failed(Failure::Stalled);
        }
        if self.playing() {
            Verdict::Playing
        } else {
            Verdict::Waiting
        }
    }
}

/// Failed clips: when each may be tried again, and which are in the launcher log already.
#[derive(Debug, Default)]
pub struct Failures {
    /// Failures in a row, of any clip, since one played well or the wallpaper stopped.
    strikes: usize,
    /// The clip that failed last, and when it may open again (`None`: not on its own).
    last: Option<(usize, Option<Instant>)>,
    reported: HashSet<usize>,
}
impl Failures {
    /// `clip` failed at `now`. Returns how long until it is tried again (`None`: not until it is
    /// asked for afresh) and whether this is its first failure in this run, to be logged.
    pub fn record(&mut self, clip: usize, now: Instant) -> (Option<Duration>, bool) {
        self.strikes += 1;
        let wait = RETRY.get(self.strikes - 1).copied();
        self.last = Some((clip, wait.map(|wait| now + wait)));
        (wait, self.reported.insert(clip))
    }

    /// Whether `clip` may be opened now. Another clip than the one that failed always may: the
    /// viewer asked for it.
    pub fn may_open(&self, clip: usize, now: Instant) -> bool {
        match self.last {
            Some((failed, retry)) if failed == clip => retry.is_some_and(|at| now >= at),
            _ => true,
        }
    }

    /// `clip` is the one waiting after a failure.
    pub fn holds(&self, clip: usize) -> bool {
        self.last.is_some_and(|(failed, _)| failed == clip)
    }

    /// A clip played well or to its end, or the wallpaper stopped (Splendid hidden, a player, a
    /// screen saver): the next start is a fresh one. What was logged stays logged.
    pub fn clear(&mut self) {
        self.strikes = 0;
        self.last = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    fn sample(frames: i64, fed: u64) -> Sample {
        Sample {
            frames,
            fed,
            ..Sample::default()
        }
    }

    #[test]
    fn the_still_stays_until_frames_keep_coming() {
        let t = Instant::now();
        let mut watch = Watch::new(t);
        assert_eq!(
            watch.observe(at(t, 100), sample(0, 5), false),
            Verdict::Waiting
        );
        // The first frame alone does not hand over.
        assert_eq!(
            watch.observe(at(t, 600), sample(1, 20), false),
            Verdict::Waiting
        );
        assert!(!watch.playing());
        // More frames, but not for long enough yet.
        assert_eq!(
            watch.observe(at(t, 700), sample(4, 23), false),
            Verdict::Waiting
        );
        assert_eq!(
            watch.observe(at(t, 950), sample(11, 30), false),
            Verdict::Playing
        );
        assert!(watch.playing());
        assert_eq!(watch.started_after(), Some(Duration::from_millis(950)));
    }

    #[test]
    fn a_single_frame_that_never_moves_on_fails_without_handing_over() {
        let t = Instant::now();
        let mut watch = Watch::new(t);
        assert_eq!(
            watch.observe(at(t, 500), sample(1, 21), false),
            Verdict::Waiting
        );
        assert_eq!(
            watch.observe(at(t, 2400), sample(1, 21), false),
            Verdict::Waiting
        );
        assert_eq!(
            watch.observe(at(t, 2500), sample(1, 21), false),
            Verdict::Failed(Failure::Stalled)
        );
        assert!(!watch.playing());
    }

    #[test]
    fn frames_that_stop_after_a_second_bring_the_still_back() {
        let t = Instant::now();
        let mut watch = Watch::new(t);
        watch.observe(at(t, 400), sample(1, 15), false);
        assert_eq!(
            watch.observe(at(t, 800), sample(12, 27), false),
            Verdict::Playing
        );
        assert_eq!(
            watch.observe(at(t, 1400), sample(30, 45), false),
            Verdict::Playing
        );
        // Nothing more from the decoder: still playing until the stall limit, then failed.
        assert_eq!(
            watch.observe(at(t, 3300), sample(30, 45), false),
            Verdict::Playing
        );
        assert_eq!(
            watch.observe(at(t, 3400), sample(30, 45), false),
            Verdict::Failed(Failure::Stalled)
        );
    }

    #[test]
    fn a_frame_count_that_falls_back_to_zero_still_counts_as_shown() {
        // Without FRAMEREADY the shim reports frames only while the decoder's queue is short.
        let t = Instant::now();
        let mut watch = Watch::new(t);
        watch.observe(at(t, 500), sample(21, 21), false);
        assert_eq!(
            watch.observe(at(t, 900), sample(33, 33), false),
            Verdict::Playing
        );
        assert_eq!(
            watch.observe(at(t, 1000), sample(0, 36), false),
            Verdict::Playing
        );
        // A full queue and no packet taken: it stopped, even though the count reads 0.
        assert_eq!(
            watch.observe(at(t, 3000), sample(0, 36), false),
            Verdict::Failed(Failure::Stalled)
        );
    }

    #[test]
    fn packets_alone_keep_a_playing_clip_alive() {
        // Firmware that reports only the first frame: packets taken show it plays on.
        let t = Instant::now();
        let mut watch = Watch::new(t);
        watch.observe(at(t, 500), sample(1, 20), false);
        assert_eq!(
            watch.observe(at(t, 900), sample(1, 32), false),
            Verdict::Playing
        );
        for second in 1..10 {
            assert_eq!(
                watch.observe(
                    at(t, 900 + second * 1000),
                    sample(1, 32 + second * 30),
                    false
                ),
                Verdict::Playing
            );
        }
    }

    #[test]
    fn no_picture_and_a_closed_stream_fail() {
        let t = Instant::now();
        let mut watch = Watch::new(t);
        assert_eq!(
            watch.observe(at(t, 14_000), sample(0, 0), false),
            Verdict::Waiting
        );
        assert_eq!(
            watch.observe(at(t, 15_000), sample(0, 0), false),
            Verdict::Failed(Failure::NoPicture)
        );
        let mut watch = Watch::new(t);
        let closed = Sample {
            stream_closed: true,
            ..Sample::default()
        };
        assert_eq!(
            watch.observe(at(t, 800), closed, false),
            Verdict::Failed(Failure::StreamClosed)
        );
    }

    #[test]
    fn errors_fail_but_near_the_end_they_end_the_clip() {
        let t = Instant::now();
        let error = |frames, fed| Sample {
            frames,
            fed,
            errored: true,
            ..Sample::default()
        };
        // An error before any picture, or in the middle of the clip, is a failure.
        let mut watch = Watch::new(t);
        assert_eq!(
            watch.observe(at(t, 300), error(0, 3), false),
            Verdict::Failed(Failure::Decoder)
        );
        let mut watch = Watch::new(t);
        watch.observe(at(t, 400), sample(1, 15), false);
        watch.observe(at(t, 800), sample(12, 27), false);
        assert_eq!(
            watch.observe(at(t, 1200), error(20, 35), false),
            Verdict::Failed(Failure::Decoder)
        );
        // At the clip's end it is the end.
        assert_eq!(
            watch.observe(at(t, 1300), error(20, 35), true),
            Verdict::Ended
        );
    }

    #[test]
    fn the_stream_closing_after_playing_is_the_clips_end() {
        let t = Instant::now();
        let mut watch = Watch::new(t);
        watch.observe(at(t, 400), sample(1, 15), false);
        watch.observe(at(t, 800), sample(12, 27), false);
        let closed = Sample {
            frames: 1800,
            fed: 1800,
            stream_closed: true,
            errored: false,
        };
        assert_eq!(watch.observe(at(t, 60_000), closed, false), Verdict::Ended);
    }

    #[test]
    fn failed_clips_back_off_then_wait_for_a_change() {
        let t = Instant::now();
        let mut failures = Failures::default();
        assert!(failures.may_open(7, t));
        // First failure: logged, tried again after 12 s.
        assert_eq!(failures.record(7, t), (Some(RETRY[0]), true));
        assert!(failures.holds(7));
        assert!(!failures.may_open(7, at(t, 11_000)));
        assert!(failures.may_open(7, at(t, 12_000)));
        // Another clip may always open: the viewer asked for it.
        assert!(failures.may_open(8, at(t, 1000)));
        // Second failure in a row: a minute, and the same clip is not logged twice.
        assert_eq!(failures.record(7, at(t, 12_000)), (Some(RETRY[1]), false));
        assert!(!failures.may_open(7, at(t, 71_000)));
        assert!(failures.may_open(7, at(t, 72_000)));
        // Third: its still stays until something changes.
        assert_eq!(failures.record(7, at(t, 72_000)), (None, false));
        assert!(!failures.may_open(7, at(t, 3_600_000)));
        failures.clear();
        assert!(failures.may_open(7, at(t, 3_600_000)));
        assert!(!failures.holds(7));
        // Logged once per clip for the whole run, even after a fresh start.
        assert_eq!(
            failures.record(7, at(t, 3_600_000)),
            (Some(RETRY[0]), false)
        );
        assert_eq!(failures.record(9, at(t, 3_600_000)), (Some(RETRY[1]), true));
    }
}
