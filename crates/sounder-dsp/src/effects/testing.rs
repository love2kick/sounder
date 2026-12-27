//! Parts of the tests of the effects: test sounds, a hash of samples and the search for clicks.

use std::f32::consts::TAU;

use super::biquad::{Biquad, BiquadShape};

/// The sample rate of the tests in Hz.
const RATE: f32 = 48_000.0;

/// A hash of the bits of the samples (FNV-1a).
pub(super) struct Hash(pub(super) u64);

impl Hash {
    /// Make the hash of no sample.
    pub(super) fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    /// Add a frame.
    pub(super) fn add(&mut self, frame: (f32, f32)) {
        for bits in [frame.0.to_bits(), frame.1.to_bits()] {
            for byte in bits.to_le_bytes() {
                self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
}

/// White noise from a fixed seed.
pub(crate) struct Noise(pub(crate) u32);

impl Noise {
    /// Give the next sample from -1 to 1.
    pub(crate) fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Give noise from a fixed seed.
pub(super) fn noise(frames: usize, amplitude: f32) -> Vec<(f32, f32)> {
    let mut seed = 1_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * amplitude
    };
    (0..frames).map(|_| (next(), next())).collect()
}

/// Give a sine on both sides.
pub(super) fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<(f32, f32)> {
    (0..frames)
        .map(|n| (f64::from(hz) * n as f64 / f64::from(RATE)).fract() as f32)
        .map(|phase| amplitude * (TAU * phase).sin())
        .map(|x| (x, x))
        .collect()
}

/// Give the peak of a signal above 4 kHz: a click of a low sine is there.
pub(super) fn clicks(frames: &[(f32, f32)]) -> f32 {
    let mut filters = [Biquad::new(); 3];
    for filter in &mut filters {
        filter.set(BiquadShape::HighPass, 4_000.0, 0.707, 0.0, RATE);
    }
    (frames.iter().enumerate()).fold(0.0, |peak: f32, (n, frame)| {
        let start = (frame.0 - frames[0].0, frame.1 - frames[0].1);
        let out = filters
            .iter_mut()
            .fold(start, |f, filter| filter.process(f.0, f.1));
        // The filter starts in a sound.
        if n < 90 {
            peak
        } else {
            peak.max(out.0.abs()).max(out.1.abs())
        }
    })
}

/// Give the largest step between two frames.
pub(super) fn step(frames: &[(f32, f32)]) -> f32 {
    frames.windows(2).fold(0.0, |step, pair| {
        let (a, b) = (pair[0], pair[1]);
        step.max((b.0 - a.0).abs()).max((b.1 - a.1).abs())
    })
}
