//! Splendid's own screensavers, drawn on black by the launcher: Clock, Starfield, Bokeh,
//! Tesseract, Filament and Rain. Their looks and rules follow GlassHouse's savers (MIT, see
//! THIRD_PARTY_NOTICES.md): nothing stays still and nothing has a fixed centre, each start has a
//! new random phase, colours turn the whole wheel every 5 minutes (blue and white subpixels age
//! fastest), the screen stays mostly black, and 30 frames a second is enough.
//!
//! Each style is a pure function of the time since it started and a seed, so a saver keeps no
//! state between frames and the Settings preview draws the same thing in miniature. Everything is
//! laid out on a 1920×1080 design and mapped into the area it is drawn in.
use crate::renderer::{Color, Draw, TextStyle};
use crate::state::Rect;
use std::f32::consts::{PI, TAU};
use std::time::Instant;

/// A drawn screensaver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Clock,
    Starfield,
    Bokeh,
    Tesseract,
    Filament,
    Rain,
}

impl Style {
    pub const ALL: [Style; 6] = [
        Style::Clock,
        Style::Starfield,
        Style::Bokeh,
        Style::Tesseract,
        Style::Filament,
        Style::Rain,
    ];

    /// The id in preferences and the shared schema (`appearance.saver_style`).
    pub fn id(self) -> &'static str {
        match self {
            Style::Clock => "clock",
            Style::Starfield => "starfield",
            Style::Bokeh => "bokeh",
            Style::Tesseract => "tesseract",
            Style::Filament => "filament",
            Style::Rain => "rain",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|s| s.id().eq_ignore_ascii_case(id))
    }

    pub fn name(self) -> &'static str {
        match self {
            Style::Clock => "Clock",
            Style::Starfield => "Starfield",
            Style::Bokeh => "Bokeh",
            Style::Tesseract => "Tesseract",
            Style::Filament => "Filament",
            Style::Rain => "Rain",
        }
    }

    /// One line on what it shows.
    pub fn about(self) -> &'static str {
        match self {
            Style::Clock => "The time and date, moving every minute",
            Style::Starfield => "Three depths of drifting stars and a meteor now and then",
            Style::Bokeh => "Soft out-of-focus lights fading in and out",
            Style::Tesseract => "A four-dimensional cube turning in thin light",
            Style::Filament => "Three swarms of light circling wandering points",
            Style::Rain => "Columns of falling glyphs",
        }
    }
}

/// What a choice (`wallpaper`, a style's id or `random`) starts: nothing drawn for the wallpaper;
/// `random` never picks the one shown last.
pub fn pick(choice: &str, seed: u64, last: Option<Style>) -> Option<Style> {
    if choice.eq_ignore_ascii_case("random") {
        let pool: Vec<Style> = Style::ALL
            .into_iter()
            .filter(|s| Some(*s) != last)
            .collect();
        return Some(pool[(mix(seed) % pool.len() as u64) as usize]);
    }
    Style::from_id(choice)
}

/// Fade in after the start, and out after a key.
pub const FADE_IN: f32 = 1.2;
pub const FADE_OUT: f32 = 0.35;

/// A saver on screen.
#[derive(Clone, Debug)]
pub struct Showing {
    pub style: Style,
    pub started: Instant,
    pub seed: u64,
    /// When a key ended it: it fades out, then goes.
    pub ended: Option<Instant>,
}

impl Showing {
    pub fn new(style: Style, seed: u64) -> Self {
        Self {
            style,
            started: Instant::now(),
            seed,
            ended: None,
        }
    }

    /// How much of it shows, 0 to 1.
    pub fn alpha(&self, reduced_motion: bool) -> f32 {
        if reduced_motion {
            return if self.ended.is_some() { 0. } else { 1. };
        }
        let fade_in = smooth(self.started.elapsed().as_secs_f32() / FADE_IN);
        let fade_out = self
            .ended
            .map_or(1., |e| 1. - smooth(e.elapsed().as_secs_f32() / FADE_OUT));
        fade_in * fade_out
    }

    /// Faded out after a key: it can go.
    pub fn gone(&self) -> bool {
        self.ended
            .is_some_and(|e| e.elapsed().as_secs_f32() >= FADE_OUT)
    }

    /// Covers the screen completely: what is under it (the video wallpaper) need not play.
    pub fn covers(&self) -> bool {
        self.ended.is_none() && self.started.elapsed().as_secs_f32() >= FADE_IN
    }
}

/// One frame of a saver: the time, and what the Clock shows.
pub struct Frame<'a> {
    /// Seconds since the saver started.
    pub t: f32,
    pub seed: u64,
    /// 0.2 to 1.
    pub brightness: f32,
    /// Fade, 0 to 1.
    pub alpha: f32,
    pub clock: &'a str,
    pub date: &'a str,
    /// The minute it is (any running count) and the seconds into it, for the Clock's moves.
    pub minute: i64,
    pub second: f32,
    /// Settings › Appearance's heading and text sizes (1 = 100 %): the savers' text keeps its
    /// size whatever they are.
    pub heading_scale: f32,
    pub text_scale: f32,
}

/// The design is 1920×1080; `area` is where it lands.
const W: f32 = 1920.;
const H: f32 = 1080.;

struct Pen<'a> {
    out: &'a mut Vec<Draw>,
    x: f32,
    y: f32,
    s: f32,
    brightness: f32,
    alpha: f32,
}

impl Pen<'_> {
    fn at(&self, p: [f32; 2]) -> [f32; 2] {
        [self.x + p[0] * self.s, self.y + p[1] * self.s]
    }
    fn color(&self, rgb: [f32; 3], a: f32) -> Color {
        let b = self.brightness;
        [
            rgb[0] * b,
            rgb[1] * b,
            rgb[2] * b,
            (a * self.alpha).clamp(0., 1.),
        ]
    }
    /// A disc of diameter `d` at `p`.
    fn dot(&mut self, p: [f32; 2], d: f32, rgb: [f32; 3], a: f32) {
        let [x, y] = self.at(p);
        // A miniature keeps its stars visible.
        let d = (d * self.s).max(d.min(1.4));
        let color = self.color(rgb, a);
        self.out.push(Draw::Shape(
            Rect::new(x - d / 2., y - d / 2., d, d),
            d / 2.,
            0.,
            color,
        ));
    }
    /// A soft disc: `d` across, its edge spread over `blur`.
    fn glow(&mut self, p: [f32; 2], d: f32, blur: f32, rgb: [f32; 3], a: f32) {
        let [x, y] = self.at(p);
        let (d, blur) = (d * self.s, blur * self.s);
        let color = self.color(rgb, a);
        self.out.push(Draw::Shadow(
            Rect::new(x - d / 2., y - d / 2., d, d),
            d / 2.,
            blur,
            color,
        ));
    }
    /// A ring `d` across, `width` wide.
    fn ring(&mut self, p: [f32; 2], d: f32, width: f32, rgb: [f32; 3], a: f32) {
        let [x, y] = self.at(p);
        let (d, width) = (d * self.s, (width * self.s).max(1.));
        let color = self.color(rgb, a);
        self.out.push(Draw::Shape(
            Rect::new(x - d / 2., y - d / 2., d, d),
            d / 2.,
            width,
            color,
        ));
    }
    fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, blur: f32, rgb: [f32; 3], a: f32) {
        let color = self.color(rgb, a);
        self.out.push(Draw::Segment(
            self.at(from),
            self.at(to),
            (width * self.s).max(0.75),
            blur * self.s,
            color,
        ));
    }
    /// Text centred on `center` (`size` in design pixels).
    fn text(&mut self, text: &str, center: [f32; 2], style: TextStyle, rgb: [f32; 3], a: f32) {
        let size = style.size * self.s;
        let style = TextStyle { size, ..style };
        let [x, y] = self.at(center);
        let w = W * self.s;
        let h = size * style.line_height;
        let color = self.color(rgb, a);
        self.out.push(Draw::Text(
            text.to_owned(),
            Rect::new(x - w / 2., y - h / 2., w, h),
            style,
            color,
            true,
        ));
    }
}

/// Draws `style` on black over `area` (16:9), its corners rounded by `radius`.
pub fn draw(out: &mut Vec<Draw>, area: Rect, radius: f32, style: Style, frame: &Frame) {
    out.push(Draw::Shape(area, radius, 0., [0., 0., 0., frame.alpha]));
    let mut pen = Pen {
        out,
        x: area.x,
        y: area.y,
        s: area.w / W,
        brightness: frame.brightness.clamp(0.2, 1.),
        alpha: frame.alpha,
    };
    pen.out.push(Draw::Clip(Some(area)));
    match style {
        Style::Clock => clock(&mut pen, frame),
        Style::Starfield => starfield(&mut pen, frame),
        Style::Bokeh => bokeh(&mut pen, frame),
        Style::Tesseract => tesseract(&mut pen, frame),
        Style::Filament => filament(&mut pen, frame),
        Style::Rain => rain(&mut pen, frame),
    }
    pen.out.push(Draw::Clip(None));
}

/// The colour wheel's turn at `t`: once round every 5 minutes, from the seed's start.
fn hue(frame: &Frame) -> f32 {
    (rnd(frame.seed, 0, 0) + frame.t / 300.).fract()
}

/// Clock: the time over the date, on black, at a new place every minute. It fades out over the
/// last half second of a minute and in over the first, and drifts a little within the minute.
fn clock(p: &mut Pen, f: &Frame) {
    let place = |minute: i64| {
        let m = minute as u64;
        [
            W * (0.36 + 0.28 * rnd(f.seed, 1, m)),
            H * (0.28 + 0.42 * rnd(f.seed, 2, m)),
        ]
    };
    let [x, y] = place(f.minute);
    let drift = rnd(f.seed, 3, f.minute as u64) * TAU;
    let k = f.second / 60.;
    let (x, y) = (x + 14. * k * drift.cos(), y + 14. * k * drift.sin());
    let a = smooth(f.second / 0.5) * smooth((60. - f.second) / 0.5);
    let tint = hsv(hue(f), 0.16, 1.);
    let time = TextStyle::new(150. / f.heading_scale.max(0.5))
        .weight(600)
        .display(true)
        .tabular();
    p.text(f.clock, [x, y - 24.], time, tint, 0.92 * a);
    let date = TextStyle::new(38. / f.text_scale.max(0.5))
        .weight(500)
        .tracking(0.02);
    p.text(f.date, [x, y + 76.], date, tint, 0.62 * a);
}

/// Starfield: three depths of stars drifting along a heading that turns once in 15 minutes,
/// twinkling; near stars are larger, brighter and faster. A meteor crosses every 9 s or so.
fn starfield(p: &mut Pen, f: &Frame) {
    const TURN: f32 = TAU / 900.;
    let heading = rnd(f.seed, 10, 0) * TAU;
    // Where the heading has carried a star of speed 1 by `t` (the closed form of the turn).
    let (sx, sy) = {
        let a = heading + TURN * f.t;
        (
            (a.sin() - heading.sin()) / TURN,
            (heading.cos() - a.cos()) / TURN,
        )
    };
    let h = hue(f);
    let tints = [
        [0.94, 0.95, 1.],
        hsv(h, 0.3, 1.),
        hsv((h + 0.5).fract(), 0.4, 1.),
    ];
    // (count, diameter, speed in px/s, brightness)
    let layers = [
        (180, 2.1, 9., 0.55),
        (90, 2.9, 20., 0.78),
        (36, 4., 42., 0.95),
    ];
    let pad = 8.;
    for (layer, (count, size, speed, bright)) in layers.into_iter().enumerate() {
        for i in 0..count {
            let id = (layer as u64) << 16 | i as u64;
            let x = (rnd(f.seed, 11, id) * W + sx * speed).rem_euclid(W + 2. * pad) - pad;
            let y = (rnd(f.seed, 12, id) * H + sy * speed).rem_euclid(H + 2. * pad) - pad;
            let twinkle = 0.72
                + 0.28
                    * (f.t * (0.5 + 1.6 * rnd(f.seed, 13, id)) + TAU * rnd(f.seed, 14, id)).sin();
            let tint = tints[(rnd(f.seed, 15, id) * 3.) as usize % 3];
            let a = bright * twinkle;
            if layer == 2 {
                p.glow([x, y], size * 1.6, 7., tint, a * 0.22);
            }
            p.dot([x, y], size, tint, a);
        }
    }
    const EVERY: f32 = 9.;
    const LIFE: f32 = 1.3;
    let now = (f.t / EVERY).floor();
    for k in [now - 1., now] {
        if k < 0. {
            continue;
        }
        let id = k as u64;
        let start = k * EVERY + 5. * rnd(f.seed, 20, id);
        let u = (f.t - start) / LIFE;
        if !(0. ..1.).contains(&u) {
            continue;
        }
        let from = [
            W * (0.1 + 0.8 * rnd(f.seed, 21, id)),
            H * (0.05 + 0.4 * rnd(f.seed, 22, id)),
        ];
        // Down and to one side, 18-40° under the horizon.
        let side = if rnd(f.seed, 23, id) < 0.5 { -1. } else { 1. };
        let angle = (18. + 22. * rnd(f.seed, 24, id)).to_radians();
        let dir = [side * angle.cos(), angle.sin()];
        let travel = 1100. * (f.t - start);
        let head = [from[0] + dir[0] * travel, from[1] + dir[1] * travel];
        let a = (PI * u).sin();
        let tail = 260. * a.max(0.2);
        let tint = tints[1];
        let at = |d: f32| [head[0] - dir[0] * d, head[1] - dir[1] * d];
        p.line(head, at(tail), 3., 9., tint, 0.22 * a);
        const PIECES: usize = 5;
        for n in 0..PIECES {
            let (d0, d1) = (
                tail * n as f32 / PIECES as f32,
                tail * (n + 1) as f32 / PIECES as f32,
            );
            let fade = 1. - n as f32 / PIECES as f32;
            p.line(at(d0), at(d1), 2.6 * fade + 0.6, 0.6, tint, a * fade * 0.9);
        }
        p.glow(head, 4., 5., [1., 1., 1.], a * 0.7);
    }
}

/// Bokeh: soft discs of light, each fading in and out over 22-48 s at a new place, drifting
/// slowly; their colours sit around the turning wheel, now and then across it.
fn bokeh(p: &mut Pen, f: &Frame) {
    let h = hue(f);
    for i in 0..26u64 {
        let period = 22. + 26. * rnd(f.seed, 30, i);
        let phase = f.t / period + rnd(f.seed, 31, i);
        let cycle = phase.floor() as u64;
        let u = phase.fract();
        let id = i << 32 | cycle;
        let r = 40. + 120. * rnd(f.seed, 32, id).powf(1.5);
        let angle = TAU * rnd(f.seed, 33, id);
        let reach = 30. + 70. * rnd(f.seed, 34, id);
        let x = W * rnd(f.seed, 35, id) + angle.cos() * reach * (u - 0.5);
        let y = H * rnd(f.seed, 36, id) + angle.sin() * reach * (u - 0.5);
        let swing = (PI * u).sin();
        let a = 0.5
            * swing
            * swing
            * (0.55 + 0.45 * rnd(f.seed, 37, id))
            * (1. - 0.4 * (r - 40.) / 120.);
        let across = if rnd(f.seed, 38, id) < 0.3 { 0.5 } else { 0. };
        let tint = hsv(
            (h + across + 0.24 * (rnd(f.seed, 39, id) - 0.5)).rem_euclid(1.),
            0.35 + 0.3 * rnd(f.seed, 40, id),
            1.,
        );
        p.glow([x, y], 2. * r * 0.86, r * 0.28, tint, a);
        p.ring([x, y], 2. * r, 2., tint, a * 0.35);
    }
}

/// Tesseract: the 16 corners and 32 edges of a 4D cube, turning in the XW, ZW and YW planes and
/// slowly in 3D, seen in perspective twice; far edges fainter and more violet. Its centre wanders.
fn tesseract(p: &mut Pen, f: &Frame) {
    let t = f.t;
    let phase = |n: u64| TAU * rnd(f.seed, 50, n);
    let (xw, zw, yw, xy) = (
        t * 0.21 + phase(0),
        t * 0.13 + phase(1),
        t * 0.17 + phase(2),
        t * 0.05 + phase(3),
    );
    let rotate = |a: &mut f32, b: &mut f32, angle: f32| {
        let (s, c) = angle.sin_cos();
        let (x, y) = (*a, *b);
        *a = c * x - s * y;
        *b = s * x + c * y;
    };
    let center = [
        W / 2. + 0.22 * W * (t * 0.031 + phase(4)).sin(),
        H / 2. + 0.17 * H * (t * 0.043 + phase(5)).sin(),
    ];
    let scale = 1000.;
    let corners: Vec<([f32; 2], f32)> = (0..16u32)
        .map(|n| {
            let mut v = [0.; 4].map(|_| 0.);
            for (axis, c) in v.iter_mut().enumerate() {
                *c = if n >> axis & 1 == 1 { 1. } else { -1. };
            }
            let [mut x, mut y, mut z, mut w] = v;
            rotate(&mut x, &mut w, xw);
            rotate(&mut z, &mut w, zw);
            rotate(&mut y, &mut w, yw);
            rotate(&mut x, &mut y, xy);
            let k4 = 1. / (3. - w);
            let (x, y, z) = (x * k4, y * k4, z * k4);
            let k3 = 1. / (2.6 - z);
            // Far: the w and z most away from the eye, 0 near to 1 far.
            let far = (((-w + 1.) / 2. + (-z * k4 + 0.5)) / 2.).clamp(0., 1.);
            (
                [center[0] + x * k3 * scale, center[1] + y * k3 * scale],
                far,
            )
        })
        .collect();
    let near = hsv(hue(f), 0.32, 1.);
    let violet = [0.62, 0.45, 1.];
    let mut edges = Vec::with_capacity(32);
    for a in 0..16usize {
        for axis in 0..4 {
            let b = a ^ (1 << axis);
            if a < b {
                edges.push((a, b));
            }
        }
    }
    let mixed = |far: f32| [0, 1, 2].map(|i| near[i] + (violet[i] - near[i]) * far);
    for &(a, b) in &edges {
        let far = (corners[a].1 + corners[b].1) / 2.;
        p.line(
            corners[a].0,
            corners[b].0,
            3.,
            11.,
            mixed(far),
            0.2 * (1. - 0.6 * far),
        );
    }
    for &(a, b) in &edges {
        let far = (corners[a].1 + corners[b].1) / 2.;
        p.line(
            corners[a].0,
            corners[b].0,
            2.2,
            0.6,
            mixed(far),
            0.95 - 0.6 * far,
        );
    }
    for (point, far) in &corners {
        p.glow(*point, 7., 4., mixed(*far), 0.9 - 0.6 * far);
    }
}

/// Filament: three swarms of points circling wandering attractors, each point trailing a fading
/// line; one colour family per swarm, a third of the wheel apart.
fn filament(p: &mut Pen, f: &Frame) {
    const SWARMS: u64 = 3;
    const POINTS: u64 = 40;
    const TRAIL: usize = 7;
    const STEP: f32 = 0.07;
    let h = hue(f);
    let attractor = |s: u64, t: f32| {
        let r = |n: u64| rnd(f.seed, 60 + n, s);
        [
            W / 2.
                + 0.32 * W * (t * (0.05 + 0.04 * r(0)) + TAU * r(1)).sin()
                + 0.06 * W * (t * (0.23 + 0.1 * r(2)) + TAU * r(3)).sin(),
            H / 2.
                + 0.3 * H * (t * (0.06 + 0.05 * r(4)) + TAU * r(5)).sin()
                + 0.06 * H * (t * (0.19 + 0.1 * r(6)) + TAU * r(7)).cos(),
        ]
    };
    for s in 0..SWARMS {
        let tint = hsv((h + s as f32 / 3.).fract(), 0.58, 1.);
        for i in 0..POINTS {
            let id = s << 16 | i;
            let radius = 50. + 190. * rnd(f.seed, 70, id);
            let speed = (0.5 + 0.8 * rnd(f.seed, 71, id))
                * if rnd(f.seed, 72, id) < 0.5 { -1. } else { 1. };
            let squash = 0.45 + 0.55 * rnd(f.seed, 73, id);
            let tilt = TAU * rnd(f.seed, 74, id);
            let start = TAU * rnd(f.seed, 75, id);
            let lag = 2.5 * rnd(f.seed, 76, id);
            let breath = 0.15 * rnd(f.seed, 77, id);
            let at = |t: f32| {
                let c = attractor(s, t - lag);
                let a = speed * t + start;
                let r = radius * (1. + breath * (0.3 * t + start).sin());
                let (x, y) = (r * a.cos(), r * squash * a.sin());
                let (ts, tc) = tilt.sin_cos();
                [c[0] + tc * x - ts * y, c[1] + ts * x + tc * y]
            };
            let mut last = at(f.t);
            for k in 1..=TRAIL {
                let next = at(f.t - k as f32 * STEP);
                let fade = 1. - (k - 1) as f32 / TRAIL as f32;
                p.line(
                    last,
                    next,
                    0.9 + 1.5 * fade,
                    0.8,
                    tint,
                    0.75 * fade.powf(1.5),
                );
                last = next;
            }
            p.glow(at(f.t), 4., 4., tint, 0.55);
        }
    }
}

/// Rain: columns of glyphs falling at their own speeds; the head of each stream is near white,
/// the tail takes the wheel's colour and fades. Glyphs change now and then.
fn rain(p: &mut Pen, f: &Frame) {
    const GLYPHS: &[&str] = &[
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "A", "C", "E", "F", "H", "K", "L", "M",
        "N", "R", "T", "X", "Z", "+", "=", "<", ">", "*", ":",
    ];
    const COLUMN: f32 = 48.;
    const CELL: f32 = 38.;
    let rows = (H / CELL).ceil() as i64;
    let columns = (W / COLUMN) as u64;
    let tint = hsv(hue(f), 0.62, 1.);
    let head = [0.9, 0.96, 0.92];
    let style = TextStyle::new(30. / f.text_scale.max(0.5))
        .weight(600)
        .tabular();
    for c in 0..columns {
        let length = 8 + (rnd(f.seed, 80, c) * 18.) as i64;
        let speed = 5. + 9. * rnd(f.seed, 81, c);
        let gap = 4. + 22. * rnd(f.seed, 82, c);
        let span = rows as f32 + length as f32 + gap;
        let lead = (f.t * speed / span + rnd(f.seed, 83, c)).fract() * span;
        let lead_row = lead.floor() as i64;
        let x = c as f32 * COLUMN + COLUMN / 2. + (W - columns as f32 * COLUMN) / 2.;
        for k in 0..length {
            let row = lead_row - k;
            if row < 0 || row >= rows {
                continue;
            }
            let cell = (c << 32) | row as u64;
            let change =
                (f.t * (0.3 + 0.9 * rnd(f.seed, 84, cell)) + rnd(f.seed, 85, cell)).floor();
            let glyph = GLYPHS[(mix(f.seed ^ cell.wrapping_mul(31) ^ change as u64)
                % GLYPHS.len() as u64) as usize];
            let y = row as f32 * CELL + CELL / 2.;
            if k == 0 {
                p.text(glyph, [x, y], style, head, 0.95);
            } else {
                let fade = (1. - k as f32 / length as f32).powf(1.2);
                p.text(glyph, [x, y], style, tint, 0.85 * fade);
            }
        }
    }
}

fn smooth(u: f32) -> f32 {
    let u = u.clamp(0., 1.);
    u * u * (3. - 2. * u)
}

/// `h` in turns, `s` and `v` 0 to 1.
fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(1.) * 6.;
    let k = |n: f32| {
        let k = (n + h) % 6.;
        v - v * s * k.min(4. - k).clamp(0., 1.)
    };
    [k(5.), k(3.), k(1.)]
}

/// SplitMix64's finaliser.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A number in 0..1 for (seed, what, which), always the same for the same three.
fn rnd(seed: u64, what: u64, which: u64) -> f32 {
    let x = mix(seed ^ mix(what.wrapping_mul(0x1000_0000_01b3) ^ mix(which)));
    (x >> 40) as f32 / (1u64 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(t: f32) -> Frame<'static> {
        Frame {
            t,
            seed: 7,
            brightness: 1.,
            alpha: 1.,
            clock: "20:41",
            date: "Thursday, 22 October",
            minute: 1000,
            second: t % 60.,
            heading_scale: 1.3,
            text_scale: 0.9,
        }
    }

    #[test]
    fn ids_and_choices_match_the_schema() {
        let schema = splendid_protocol::settings::SAVER_STYLES;
        for style in Style::ALL {
            let value = serde_json::Value::from(style.id());
            let choice = schema
                .iter()
                .find(|c| c.value.matches(&value))
                .unwrap_or_else(|| panic!("{} is not in the schema", style.id()));
            assert_eq!(choice.label, style.name());
            assert_eq!(Style::from_id(style.id()), Some(style));
        }
        // The wallpaper, every drawn style, and random.
        assert_eq!(schema.len(), Style::ALL.len() + 2);
        assert_eq!(pick("wallpaper", 1, None), None);
        assert_eq!(pick("bokeh", 1, None), Some(Style::Bokeh));
    }

    #[test]
    fn random_never_repeats_the_last_one() {
        for seed in 0..200 {
            for last in Style::ALL {
                let next = pick("random", seed, Some(last)).unwrap();
                assert_ne!(next, last);
            }
        }
        let seen: std::collections::HashSet<_> =
            (0..200).filter_map(|s| pick("random", s, None)).collect();
        assert_eq!(seen.len(), Style::ALL.len());
    }

    #[test]
    fn every_style_draws_on_black_inside_its_area() {
        let area = Rect::new(100., 50., 640., 360.);
        for style in Style::ALL {
            for t in [0., 3.7, 61.2, 3600.5] {
                let mut out = vec![];
                draw(&mut out, area, 0., style, &frame(t));
                assert!(
                    matches!(out.first(), Some(Draw::Shape(r, _, _, [0., 0., 0., _])) if *r == area),
                    "{style:?}: black first"
                );
                assert!(matches!(out.last(), Some(Draw::Clip(None))));
                assert!(out.len() > 3, "{style:?} at {t}: drew {}", out.len());
                assert!(out.len() < 2400, "{style:?} at {t}: {} draws", out.len());
                for d in &out {
                    let color = match d {
                        Draw::Shape(_, _, _, c)
                        | Draw::Shadow(_, _, _, c)
                        | Draw::Segment(_, _, _, _, c)
                        | Draw::Text(_, _, _, c, _) => *c,
                        _ => continue,
                    };
                    assert!(
                        color
                            .iter()
                            .all(|v| v.is_finite() && (0. ..=1.).contains(v)),
                        "{style:?} at {t}: {color:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn brightness_dims_every_colour() {
        for style in Style::ALL {
            let (mut bright, mut dim) = (vec![], vec![]);
            draw(&mut bright, Rect::new(0., 0., W, H), 0., style, &frame(12.));
            let dimmed = Frame {
                brightness: 0.5,
                ..frame(12.)
            };
            draw(&mut dim, Rect::new(0., 0., W, H), 0., style, &dimmed);
            let sum = |out: &[Draw]| -> f32 {
                out.iter()
                    .map(|d| match d {
                        Draw::Shape(_, _, _, c)
                        | Draw::Shadow(_, _, _, c)
                        | Draw::Segment(_, _, _, _, c)
                        | Draw::Text(_, _, _, c, _) => c[0] + c[1] + c[2],
                        _ => 0.,
                    })
                    .sum()
            };
            let (a, b) = (sum(&bright), sum(&dim));
            assert!((b - a / 2.).abs() < a * 0.01, "{style:?}: {a} vs {b}");
        }
    }

    /// Where everything is and its colour.
    fn signature(out: &[Draw]) -> Vec<f32> {
        out.iter()
            .flat_map(|d| match d {
                Draw::Shape(r, _, _, c) | Draw::Shadow(r, _, _, c) | Draw::Text(_, r, _, c, _) => {
                    vec![r.x, r.y, r.w, r.h, c[0], c[1], c[2], c[3]]
                }
                Draw::Segment(a, b, w, _, c) => vec![a[0], a[1], b[0], b[1], *w, c[0], c[3]],
                _ => vec![],
            })
            .collect()
    }

    #[test]
    fn nothing_stays_still() {
        for style in Style::ALL {
            let (mut a, mut b) = (vec![], vec![]);
            let area = Rect::new(0., 0., W, H);
            draw(&mut a, area, 0., style, &frame(20.));
            draw(&mut b, area, 0., style, &frame(20.5));
            assert_ne!(signature(&a), signature(&b), "{style:?}");
        }
    }

    #[test]
    fn colours_turn_the_whole_wheel_in_five_minutes() {
        let at = |t| hue(&frame(t));
        assert!((at(0.) - at(300.)).abs() < 1e-3 || (at(0.) - at(300.)).abs() > 0.999);
        assert!((at(150.) - at(0.)).rem_euclid(1.) > 0.49);
        assert_eq!(hsv(0., 0., 1.), [1., 1., 1.]);
        let red = hsv(0., 1., 1.);
        assert!(red[0] > 0.99 && red[1] < 0.01 && red[2] < 0.01, "{red:?}");
    }

    #[test]
    fn a_shown_saver_fades_in_and_out() {
        let mut showing = Showing::new(Style::Clock, 1);
        assert!(showing.alpha(false) < 0.05);
        assert_eq!(showing.alpha(true), 1.);
        assert!(!showing.covers());
        showing.started -= std::time::Duration::from_secs(2);
        assert_eq!(showing.alpha(false), 1.);
        assert!(showing.covers());
        showing.ended = Some(Instant::now() - std::time::Duration::from_secs(1));
        assert!(showing.gone());
        assert_eq!(showing.alpha(false), 0.);
        assert!(!showing.covers());
    }
}
