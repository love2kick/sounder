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

/// The wave shape of a [`WaveOscillator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waveform {
    /// A sawtooth. Bright, with all harmonics.
    Saw,
    /// A square. Hollow, with the odd harmonics.
    Square,
    /// A triangle. Soft, with weak odd harmonics.
    Triangle,
    /// A sine. No harmonics.
    Sine,
}

impl Waveform {
    /// All shapes, in the order of the parameter steps.
    pub const ALL: [Self; 4] = [Self::Saw, Self::Square, Self::Triangle, Self::Sine];

    /// Give the shape for a parameter step. A step out of range gives a saw.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Saw)
    }
}

/// An oscillator with a choice of wave shapes.
///
/// The saw and the square use PolyBLEP corrections at their steps. This
/// removes most of the aliasing at a low cost. The triangle has no steps and
/// little aliasing.
#[derive(Debug, Clone, Copy, Default)]
pub struct WaveOscillator {
    /// The phase in cycles, in the range `0.0..1.0`.
    phase: f32,
}

impl WaveOscillator {
    /// Make an oscillator with the phase at `phase` cycles.
    pub fn new(phase: f32) -> Self {
        Self {
            phase: phase - phase.floor(),
        }
    }

    /// Give the next sample in the range `-1.0..=1.0` and move the phase.
    ///
    /// `increment` is the frequency divided by the sample rate. It must be
    /// from 0 to 0.5.
    pub fn next_sample(&mut self, waveform: Waveform, increment: f32) -> f32 {
        let t = self.phase;
        let value = match waveform {
            Waveform::Saw => 2.0 * t - 1.0 - poly_blep(t, increment),
            Waveform::Square => {
                let naive = if t < 0.5 { 1.0 } else { -1.0 };
                naive + poly_blep(t, increment) - poly_blep((t + 0.5).fract(), increment)
            }
            Waveform::Triangle => 1.0 - 4.0 * (t - 0.5).abs(),
            Waveform::Sine => (t * TAU).sin(),
        };
        self.phase += increment;
        self.phase -= self.phase.floor();
        value
    }
}

/// Give the PolyBLEP correction for a step at phase 0 of a wave with this `increment`.
///
/// `t` is the phase in cycles (`0.0..1.0`). Subtract the result from a naive
/// saw, or add it at each rising step of a pulse.
pub fn poly_blep(t: f32, increment: f32) -> f32 {
    if increment <= 0.0 {
        0.0
    } else if t < increment {
        let x = t / increment;
        x + x - x * x - 1.0
    } else if t > 1.0 - increment {
        let x = (t - 1.0) / increment;
        x * x + x + x + 1.0
    } else {
        0.0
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
    fn wave_oscillator_stays_in_range_and_has_right_pitch() {
        for waveform in Waveform::ALL {
            let mut osc = WaveOscillator::new(0.0);
            let samples: Vec<f32> = (0..48_000)
                .map(|_| osc.next_sample(waveform, 220.0 / 48_000.0))
                .collect();
            assert!(samples.iter().all(|s| s.abs() <= 1.2), "{waveform:?}");
            let crossings = rising_zero_crossings(&samples);
            assert!(
                (218..=222).contains(&crossings),
                "{waveform:?}: {crossings}"
            );
        }
    }

    #[test]
    fn waveform_from_step() {
        assert_eq!(Waveform::from_step(1.0), Waveform::Square);
        assert_eq!(Waveform::from_step(9.0), Waveform::Saw);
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
