//! Two times oversampling for nonlinear parts (wave shapers, drive, wave folders).
//!
//! A nonlinear part makes harmonics above half the sample rate, and these
//! come back as aliasing. The oversampler runs the part at twice the sample
//! rate between two half-band low-pass filters (windowed sinc, [`TAPS`] taps).

use std::f32::consts::PI;

/// The number of filter taps. Odd, so the filter has a center tap.
pub const TAPS: usize = 31;

/// The delay of one up and down pass, in frames at the base rate.
pub const LATENCY: usize = TAPS / 2;

/// One FIR filter with its history.
///
/// The history holds each sample two times, [`TAPS`] apart, so the last
/// [`TAPS`] samples are always one slice without a wrap.
#[derive(Debug, Clone, Copy)]
struct Fir {
    history: [f32; 2 * TAPS],
    position: usize,
}

impl Fir {
    fn push(&mut self, sample: f32) {
        self.position = (self.position + 1) % TAPS;
        self.history[self.position] = sample;
        self.history[self.position + TAPS] = sample;
    }

    fn output(&self, taps: &[f32; TAPS]) -> f32 {
        // The slice has the oldest sample first: tap `TAPS - 1` goes with it.
        let window = &self.history[self.position + 1..=self.position + TAPS];
        taps.iter().rev().zip(window).map(|(tap, x)| tap * x).sum()
    }
}

/// A two times oversampler for one channel.
#[derive(Debug, Clone, Copy)]
pub struct Oversampler2x {
    taps: [f32; TAPS],
    up: Fir,
    down: Fir,
}

impl Default for Oversampler2x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler2x {
    /// Make an oversampler with an empty history.
    pub fn new() -> Self {
        let center = (TAPS / 2) as f32;
        let mut taps = [0.0; TAPS];
        for (i, tap) in taps.iter_mut().enumerate() {
            let x = i as f32 - center;
            // A half-band sinc (cutoff at a quarter of the doubled rate) with a Blackman window.
            let sinc = if x == 0.0 {
                0.5
            } else {
                (PI * x * 0.5).sin() / (PI * x)
            };
            let w = 2.0 * PI * i as f32 / (TAPS - 1) as f32;
            let window = 0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
            *tap = sinc * window;
        }
        let sum: f32 = taps.iter().sum();
        for tap in &mut taps {
            *tap /= sum;
        }
        let empty = Fir {
            history: [0.0; 2 * TAPS],
            position: 0,
        };
        Self {
            taps,
            up: empty,
            down: empty,
        }
    }

    /// Run `part` on two samples at the doubled rate and give one sample at the base rate.
    ///
    /// The output is [`LATENCY`] frames late.
    pub fn process(&mut self, input: f32, mut part: impl FnMut(f32) -> f32) -> f32 {
        // Zero stuffing halves the level: the factor 2 brings it back.
        self.up.push(2.0 * input);
        let first = part(self.up.output(&self.taps));
        self.up.push(0.0);
        let second = part(self.up.output(&self.taps));
        self.down.push(first);
        self.down.push(second);
        self.down.output(&self.taps)
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        self.up.history = [0.0; 2 * TAPS];
        self.down.history = [0.0; 2 * TAPS];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the level of a sine through the oversampler with no part.
    fn gain_at(frequency: f32) -> f32 {
        let mut over = Oversampler2x::new();
        let out: Vec<f32> = (0..4_800)
            .map(|i| over.process((2.0 * PI * frequency * i as f32 / RATE).sin(), |x| x))
            .collect();
        out[2_400..]
            .iter()
            .fold(0.0, |peak: f32, x| peak.max(x.abs()))
    }

    #[test]
    fn low_frequencies_pass_with_unity_gain() {
        for frequency in [100.0, 1_000.0, 8_000.0] {
            let gain = gain_at(frequency);
            assert!((gain - 1.0).abs() < 0.03, "{frequency} Hz: {gain}");
        }
    }

    #[test]
    fn identity_part_delays_by_latency() {
        let mut over = Oversampler2x::new();
        let out: Vec<f32> = (0..40)
            .map(|i| over.process(if i == 0 { 1.0 } else { 0.0 }, |x| x))
            .collect();
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        assert_eq!(peak, Some(LATENCY));
    }

    #[test]
    fn hard_clip_aliases_less_than_without_oversampling() {
        // A clipped 5 kHz sine has harmonics above 24 kHz that fold back.
        let frequency = 5_000.0;
        let clip = |x: f32| (3.0 * x).clamp(-1.0, 1.0);
        let input = |i: usize| (2.0 * PI * frequency * i as f32 / RATE).sin();
        let mut over = Oversampler2x::new();
        let oversampled: Vec<f32> = (0..9_600).map(|i| over.process(input(i), clip)).collect();
        let plain: Vec<f32> = (0..9_600).map(|i| clip(input(i))).collect();
        // The 7th harmonic (35 kHz) folds to 13 kHz at 48 kHz. At 96 kHz it stays
        // at 35 kHz, and the down filter removes it.
        let alias = |signal: &[f32]| crate::analysis::magnitude(&signal[4_800..], 13_000.0, RATE);
        assert!(alias(&oversampled) < 0.5 * alias(&plain));
    }
}
