//! The multimode filter of Mono: 12 dB/octave with a non-linear resonance.
//!
//! The reference synth has a Steiner-Parker type filter: a 2-pole filter
//! with low-pass, band-pass, high-pass and notch outputs, and a resonance that
//! goes into self-oscillation. The published descriptions give the behavior,
//! not a circuit model. This filter is a zero-delay-feedback state variable
//! filter (the "TPT" form of Zavalishin and Simper) with two changes:
//!
//! - The damping depends on the level of the band-pass state (a van der Pol
//!   term). Above a resonance of about 0.96 the linear damping is negative,
//!   so the filter oscillates. The level term limits the oscillation to an
//!   amplitude of about 1 without a hard clip.
//! - A soft clip (`tanh`) at the input gives the drive.
//!
//! The level term uses the band-pass state of the previous sample, so each
//! sample still has a linear solve.

use std::f32::consts::PI;

/// The output of the filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterMode {
    /// Low pass.
    LowPass,
    /// Band pass.
    BandPass,
    /// High pass.
    HighPass,
    /// Notch (band reject).
    Notch,
}

impl FilterMode {
    /// All modes, in the order of the parameter steps.
    pub const ALL: [Self; 4] = [Self::LowPass, Self::BandPass, Self::HighPass, Self::Notch];

    /// The names of the modes for a stepped parameter.
    pub const NAMES: [&str; 4] = ["Low pass", "Band pass", "High pass", "Notch"];

    /// Give the mode for a parameter step. A step out of range gives low pass.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::LowPass)
    }
}

/// The linear damping at resonance 0 (a flat, Butterworth-like response is 1.41).
const DAMPING_OPEN: f32 = 2.0;

/// The linear damping at resonance 1. Negative: the filter oscillates.
const DAMPING_FULL: f32 = -0.08;

/// The damping for each unit of squared band-pass level. With [`DAMPING_FULL`]
/// the oscillation settles at an amplitude of `sqrt(-2 * DAMPING_FULL / LEVEL_DAMPING)` = 1.
const LEVEL_DAMPING: f32 = 0.16;

/// The highest cutoff as a part of the sample rate. `tan` grows without limit near 0.5.
const MAX_CUTOFF: f32 = 0.45;

/// The state of one filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct MonoFilter {
    /// The two integrator states.
    ic1: f32,
    ic2: f32,
}

impl MonoFilter {
    /// Make a filter with an empty state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Filter one sample.
    ///
    /// `cutoff` is in Hz, `resonance` goes from 0 to 1 (self-oscillation from
    /// about 0.96). `sample_rate` is the rate of this call (the oversampled rate).
    pub fn process(
        &mut self,
        input: f32,
        mode: FilterMode,
        cutoff: f32,
        resonance: f32,
        sample_rate: f32,
    ) -> f32 {
        let g = (PI * (cutoff / sample_rate).clamp(1e-5, MAX_CUTOFF)).tan();
        let linear = DAMPING_OPEN + (DAMPING_FULL - DAMPING_OPEN) * resonance.clamp(0.0, 1.0);
        let k = linear + LEVEL_DAMPING * self.ic1 * self.ic1;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2;
        let band = a1 * self.ic1 + a2 * v3;
        let low = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = flush(2.0 * band - self.ic1);
        self.ic2 = flush(2.0 * low - self.ic2);
        match mode {
            FilterMode::LowPass => low,
            FilterMode::BandPass => band,
            FilterMode::HighPass => input - k * band - low,
            FilterMode::Notch => input - k * band,
        }
    }
}

/// Give 0 for a value that is so small that it would become subnormal.
fn flush(value: f32) -> f32 {
    if value.abs() < 1e-20 { 0.0 } else { value }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::analysis::{peak, zero_crossing_pitch};

    use super::*;

    const RATE: f32 = 96_000.0;

    /// Give the peak output for a sine at `frequency` through a filter at 1 kHz.
    fn response(mode: FilterMode, frequency: f32) -> f32 {
        let mut filter = MonoFilter::new();
        let out: Vec<f32> = (0..9_600)
            .map(|i| {
                let x = (2.0 * PI * frequency * i as f32 / RATE).sin() * 0.1;
                filter.process(x, mode, 1_000.0, 0.0, RATE)
            })
            .collect();
        peak(&out[4_800..]) / 0.1
    }

    #[test]
    fn modes_pass_and_stop_the_right_bands() {
        assert!(response(FilterMode::LowPass, 100.0) > 0.95);
        assert!(response(FilterMode::LowPass, 10_000.0) < 0.02);
        assert!(response(FilterMode::HighPass, 100.0) < 0.02);
        assert!(response(FilterMode::HighPass, 10_000.0) > 0.95);
        assert!(response(FilterMode::BandPass, 100.0) < 0.25);
        assert!(response(FilterMode::Notch, 1_000.0) < 0.05);
        assert!(response(FilterMode::Notch, 100.0) > 0.95);
    }

    #[test]
    fn full_resonance_oscillates_at_the_cutoff_with_a_stable_level() {
        let mut filter = MonoFilter::new();
        let out: Vec<f32> = (0..96_000)
            .map(|i| {
                let kick = if i == 0 { 0.01 } else { 0.0 };
                filter.process(kick, FilterMode::BandPass, 440.0, 1.0, RATE)
            })
            .collect();
        let pitch = zero_crossing_pitch(&out[48_000..], RATE).unwrap_or(0.0);
        assert!((pitch - 440.0).abs() < 440.0 * 0.01, "{pitch}");
        let level = peak(&out[48_000..]);
        assert!(level > 0.5 && level < 1.5, "{level}");
        assert!((peak(&out[48_000..72_000]) - peak(&out[72_000..])).abs() < 0.05);
    }
}
