//! A state variable filter (topology-preserving transform, after A. Simper / Cytomic).
//!
//! The filter stays stable when the cutoff changes at each sample, so an
//! envelope can move it without clicks.

use std::f32::consts::PI;

/// The highest cutoff as a part of the sample rate. A higher cutoff makes the filter unstable.
const MAX_CUTOFF_RATIO: f32 = 0.49;

/// The outputs of a state variable filter for one sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvfOutput {
    /// The low-pass output.
    pub low: f32,
    /// The band-pass output.
    pub band: f32,
    /// The high-pass output.
    pub high: f32,
}

/// Give the damping `k` (1 / Q) of a resonance from 0 to 1: Q goes from 0.5 to 25.
pub fn damping(resonance: f32) -> f32 {
    let resonance = resonance.clamp(0.0, 1.0);
    1.0 / (0.5 + 24.5 * resonance * resonance)
}

/// A state variable filter with resonance: low-pass, band-pass and high-pass outputs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// Make a filter with an empty state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Filter one sample. Give the low-pass output.
    ///
    /// `cutoff` is in Hz. `resonance` goes from 0 (no peak) to 1 (a strong peak, close to
    /// self-oscillation).
    pub fn process(&mut self, input: f32, cutoff: f32, resonance: f32, sample_rate: f32) -> f32 {
        self.process_all(input, cutoff, resonance, sample_rate).low
    }

    /// Filter one sample. Give all outputs. The arguments are as for [`Svf::process`].
    pub fn process_all(
        &mut self,
        input: f32,
        cutoff: f32,
        resonance: f32,
        sample_rate: f32,
    ) -> SvfOutput {
        let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
        let g = (PI * cutoff / sample_rate).tan();
        let k = damping(resonance);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        SvfOutput {
            low: v2,
            band: v1,
            high: input - k * v1 - v2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the output amplitude of a sine at `hz` after the filter settles.
    fn gain_at(hz: f32, cutoff: f32, resonance: f32) -> f32 {
        let mut filter = Svf::new();
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let output = filter.process(input, cutoff, resonance, RATE);
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        peak
    }

    /// Give the high-pass output amplitude of a sine at `hz` after the filter settles.
    fn high_gain_at(hz: f32, cutoff: f32) -> f32 {
        let mut filter = Svf::new();
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let output = filter.process_all(input, cutoff, 0.0, RATE).high;
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        peak
    }

    #[test]
    fn high_pass_cuts_low_frequencies() {
        assert!(high_gain_at(50.0, 2_000.0) < 0.05);
        assert!((high_gain_at(10_000.0, 500.0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn passes_low_and_cuts_high_frequencies() {
        assert!((gain_at(100.0, 2_000.0, 0.0) - 1.0).abs() < 0.05);
        assert!(gain_at(10_000.0, 1_000.0, 0.0) < 0.05);
    }

    #[test]
    fn resonance_makes_a_peak_at_cutoff() {
        assert!(gain_at(1_000.0, 1_000.0, 0.8) > 3.0);
        assert!(gain_at(1_000.0, 1_000.0, 0.0) < 0.6);
    }

    #[test]
    fn stays_finite_with_extreme_cutoff() {
        let mut filter = Svf::new();
        for n in 0..10_000 {
            let cutoff = if n % 2 == 0 { 1.0e6 } else { 0.0 };
            let output = filter.process(1.0, cutoff, 1.0, RATE);
            assert!(output.is_finite());
        }
    }
}
