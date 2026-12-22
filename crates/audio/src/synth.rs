//! The parts sounds are built from: noise, filters, envelopes, struck metal.

use im_core::Pcg32;
use std::f32::consts::{PI, TAU};

/// Samples a second.
pub const RATE: u32 = 48_000;

/// Random numbers for sound: the simulation's generator, read as floats.
pub struct Dice(Pcg32);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(Pcg32::from_seed(seed))
    }

    /// 0 to 1.
    pub fn roll(&mut self) -> f32 {
        self.0.next_u32() as f32 / u32::MAX as f32
    }

    pub fn between(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.roll()
    }

    /// White noise, -1 to 1.
    pub fn noise(&mut self) -> f32 {
        self.roll() * 2.0 - 1.0
    }
}

/// A two-pole state-variable filter (Simper's form), steady while its cutoff moves.
#[derive(Default)]
pub struct Filter {
    a: f32,
    b: f32,
}

pub struct Bands {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Filter {
    /// `q` of 0.7 is flat; more rings at `cutoff`.
    pub fn run(&mut self, x: f32, cutoff: f32, q: f32) -> Bands {
        let g = (PI * (cutoff / RATE as f32).clamp(1e-5, 0.45)).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let v3 = x - self.b;
        let v1 = a1 * self.a + g * a1 * v3;
        let v2 = self.b + g * v1;
        self.a = 2.0 * v1 - self.a;
        self.b = 2.0 * v2 - self.b;
        Bands { low: v2, band: v1 * k, high: x - k * v1 - v2 }
    }
}

/// An oscillator whose pitch may move; gives its phase, 0 to 1.
#[derive(Default)]
pub struct Phase(f32);

impl Phase {
    pub fn run(&mut self, hertz: f32) -> f32 {
        self.0 = (self.0 + hertz / RATE as f32).fract();
        self.0
    }

    pub fn sine(&mut self, hertz: f32) -> f32 {
        (self.run(hertz) * TAU).sin()
    }
}

/// Up over `attack` seconds, then dying away; at `decay` seconds it is down to a third.
pub fn hit(t: f32, attack: f32, decay: f32) -> f32 {
    if t < 0.0 { 0.0 } else { (t / attack).min(1.0) * (-t / decay).exp() }
}

/// A slide from `from` to `to`, most of it within `time` seconds.
pub fn slide(t: f32, from: f32, to: f32, time: f32) -> f32 {
    to + (from - to) * (-t.max(0.0) / time).exp()
}

/// Struck metal: partials (hertz, loudness, seconds to die away) that do not
/// line up the way a string's do.
pub fn ring(t: f32, pitch: f32, partials: &[(f32, f32, f32)]) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    partials.iter().map(|(f, a, d)| (TAU * f * pitch * t).sin() * a * (-t / d).exp()).sum()
}

/// Renders `seconds` of a one-off sound. It is faded over the last tenth, so
/// it never ends with a click, and brought to a set peak.
pub fn shot(seconds: f32, mut at: impl FnMut(f32) -> f32) -> Vec<f32> {
    let n = (seconds * RATE as f32) as usize;
    let mut out: Vec<f32> =
        (0..n).map(|i| at(i as f32 / RATE as f32) * ((n - i) as f32 / (0.1 * n as f32)).min(1.0)).collect();
    finish(&mut out);
    out
}

/// Renders a loop of `n` samples without a seam. `at` gets the index within
/// the loop and must repeat with it, apart from filters: it is run round twice
/// so they have settled, and the second round is kept.
pub fn round(n: usize, mut at: impl FnMut(usize) -> f32) -> Vec<f32> {
    let mut out: Vec<f32> = (0..2 * n).map(|i| at(i % n)).skip(n).collect();
    finish(&mut out);
    out
}

/// Sets the peak to 0.9.
fn finish(out: &mut [f32]) {
    let peak = out.iter().fold(1e-6f32, |m, x| m.max(x.abs()));
    out.iter_mut().for_each(|x| *x *= 0.9 / peak);
}
