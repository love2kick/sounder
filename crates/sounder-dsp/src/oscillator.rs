//! Oscillators.

use std::f32::consts::TAU;

/// A sine oscillator with a phase accumulator.
///
/// The caller gives the frequency for each sample. Thus a frequency change
/// does not cause a phase jump.
#[derive(Debug, Clone)]
pub struct SineOscillator {
    sample_rate: f32,
    /// The phase in cycles, in the range `0.0..1.0`.
    phase: f32,
}

impl SineOscillator {
    /// Make an oscillator for a sample rate in Hz. The phase starts at 0.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            phase: 0.0,
        }
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Give the next sample in the range `-1.0..=1.0` and move the phase.
    ///
    /// `frequency` is the frequency in Hz for this sample.
    pub fn next_sample(&mut self, frequency: f32) -> f32 {
        let value = (self.phase * TAU).sin();
        self.phase += frequency / self.sample_rate;
        // Subtract the floor, not 1.0: this also works for negative or very high frequencies.
        self.phase -= self.phase.floor();
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Count the changes from negative to positive values.
    fn rising_zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    #[test]
    fn one_second_has_one_cycle_per_hz() {
        let sample_rate = 48_000.0;
        let mut osc = SineOscillator::new(sample_rate);
        let samples: Vec<f32> = (0..48_000).map(|_| osc.next_sample(440.0)).collect();
        let cycles = rising_zero_crossings(&samples);
        assert!((439..=441).contains(&cycles), "cycles: {cycles}");
    }

    #[test]
    fn output_stays_in_range() {
        let mut osc = SineOscillator::new(44_100.0);
        for _ in 0..10_000 {
            let value = osc.next_sample(1_000.0);
            assert!((-1.0..=1.0).contains(&value));
        }
    }

    #[test]
    fn phase_stays_in_range_for_high_frequency() {
        let mut osc = SineOscillator::new(1_000.0);
        for _ in 0..100 {
            osc.next_sample(12_345.0);
            assert!((0.0..1.0).contains(&osc.phase));
        }
    }
}
