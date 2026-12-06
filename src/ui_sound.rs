//! Quiet Apple TV-style navigation clicks, synthesized at start-up.
//! No audio assets: two short damped tones are rendered once into PCM.

use sdl2::audio::{AudioQueue, AudioSpecDesired};

const RATE: i32 = 48_000;
/// The move click and the OK click: high and low partials (Hz), decay (ms) and gain.
const TICK: (f32, f32, f32, f32) = (2100., 420., 9., 0.10);
const SELECT: (f32, f32, f32, f32) = (1500., 300., 14., 0.13);

pub struct UiSound {
    queue: AudioQueue<i16>,
    tick: Vec<i16>,
    select: Vec<i16>,
}

/// A soft "tock": a high partial for the click, a low one for body,
/// both with a 1 ms attack and fast exponential decay.
fn tone(high: f32, low: f32, decay_ms: f32, gain: f32) -> Vec<i16> {
    let length = (RATE as f32 * decay_ms * 5. / 1000.) as usize;
    (0..length)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let attack = (t / 0.001).min(1.);
            let body = (-t / (decay_ms / 1000.)).exp();
            let click = (-t / (decay_ms / 2500.)).exp();
            let wave = 0.6 * (std::f32::consts::TAU * high * t).sin() * click
                + 0.4 * (std::f32::consts::TAU * low * t).sin() * body;
            (wave * attack * gain * i16::MAX as f32) as i16
        })
        .collect()
}

impl UiSound {
    fn new(audio: &sdl2::AudioSubsystem) -> Option<Self> {
        let spec = AudioSpecDesired {
            freq: Some(RATE),
            channels: Some(1),
            samples: Some(512),
        };
        let queue = audio.open_queue::<i16, _>(None, &spec).ok()?;
        queue.resume();
        Some(Self {
            queue,
            tick: tone(TICK.0, TICK.1, TICK.2, TICK.3),
            select: tone(SELECT.0, SELECT.1, SELECT.2, SELECT.3),
        })
    }

    fn play(&self, samples: &[i16]) {
        // Rapid moves restart the click instead of stacking a backlog.
        self.queue.clear();
        let _ = self.queue.queue_audio(samples);
    }

    pub fn tick(&self) {
        self.play(&self.tick);
    }

    pub fn select(&self) {
        self.play(&self.select);
    }
}

/// The move click's loudness over its length, in 24 steps, the loudest 1: a picture of it for
/// the setup's sounds step. Rendered once, without opening the sound device.
pub fn click_shape() -> &'static [f32] {
    static SHAPE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    SHAPE.get_or_init(|| {
        let samples = tone(TICK.0, TICK.1, TICK.2, TICK.3);
        let peaks: Vec<f32> = samples
            .chunks(samples.len().div_ceil(24))
            .map(|part| {
                part.iter()
                    .map(|s| f32::from(s.unsigned_abs()))
                    .fold(0., f32::max)
            })
            .collect();
        let loudest = peaks.iter().copied().fold(1., f32::max);
        // Square root: the ear hears the tail for longer than the numbers fall.
        peaks.iter().map(|p| (p / loudest).sqrt()).collect()
    })
}

/// The sound device, open only while it can be heard. Opening it is left until a frame is up
/// (PulseAudio takes its time, longest at boot, and Home needs no sound to appear), and it closes
/// while Home is hidden: an open device streams silence for ever, which kept SDL's audio thread
/// and two PulseAudio threads busy behind every app.
#[derive(Default)]
pub struct Lazy {
    /// The device, then the subsystem it needs: dropped in that order, which ends SDL's audio
    /// threads and PulseAudio's.
    open: Option<(UiSound, sdl2::AudioSubsystem)>,
    /// Opening failed since Home was last shown: not tried again until it is shown anew.
    failed: bool,
}

impl Lazy {
    pub fn get(&self) -> Option<&UiSound> {
        self.open.as_ref().map(|(sound, _)| sound)
    }

    /// Opens the device if `wanted` (`State::ui_sounds_wanted`), else closes it.
    pub fn open_if(&mut self, sdl: &sdl2::Sdl, wanted: bool) {
        if !wanted {
            self.open = None;
            return;
        }
        if self.open.is_some() || self.failed {
            return;
        }
        self.open = sdl
            .audio()
            .ok()
            .and_then(|audio| Some((UiSound::new(&audio)?, audio)));
        self.failed = self.open.is_none();
    }

    /// Home is hidden: nothing can be heard until it is shown again.
    pub fn close(&mut self) {
        self.open = None;
        self.failed = false;
    }
}
