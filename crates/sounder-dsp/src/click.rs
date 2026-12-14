//! A short decaying tone for the metronome.

use crate::SineOscillator;

/// The length of one click in seconds.
const CLICK_SECONDS: f32 = 0.03;

/// The decay of the click over its full length, in dB.
const CLICK_DECAY_DB: f32 = -60.0;

/// A sine tone with an exponential decay. A new trigger starts it again.
#[derive(Debug, Clone)]
pub struct ClickVoice {
    oscillator: SineOscillator,
    frequency: f32,
    amplitude: f32,
    /// The amplitude multiplier for each sample.
    decay: f32,
    length: u32,
    remaining: u32,
}

impl ClickVoice {
    /// Make a silent click voice for a sample rate in Hz.
    pub fn new(sample_rate: f32) -> Self {
        let length = (CLICK_SECONDS * sample_rate).round().max(1.0) as u32;
        let decay = 10.0_f32.powf(CLICK_DECAY_DB / 20.0 / length as f32);
        Self {
            oscillator: SineOscillator::new(sample_rate),
            frequency: 0.0,
            amplitude: 0.0,
            decay,
            length,
            remaining: 0,
        }
    }

    /// Start a click with a frequency in Hz and a peak level as a linear gain.
    pub fn trigger(&mut self, frequency: f32, level: f32) {
        // Start at phase 0: the sine starts at 0, so the click has no step at its start.
        self.oscillator = SineOscillator::new(self.oscillator.sample_rate());
        self.frequency = frequency;
        self.amplitude = level;
        self.remaining = self.length;
    }

    /// Give the next sample. After the end of the click, the value is 0.
    pub fn next_sample(&mut self) -> f32 {
        if self.remaining == 0 {
            return 0.0;
        }
        self.remaining -= 1;
        let value = self.oscillator.next_sample(self.frequency) * self.amplitude;
        self.amplitude *= self.decay;
        value
    }

    /// Tell if the click makes sound now.
    pub fn is_active(&self) -> bool {
        self.remaining > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_before_trigger() {
        let mut click = ClickVoice::new(48_000.0);
        assert!(!click.is_active());
        assert_eq!(click.next_sample(), 0.0);
    }

    #[test]
    fn click_has_fixed_length_and_decays() {
        let mut click = ClickVoice::new(48_000.0);
        click.trigger(1_000.0, 0.5);
        let samples: Vec<f32> = (0..2_000).map(|_| click.next_sample()).collect();

        let length = (CLICK_SECONDS * 48_000.0) as usize;
        assert!(samples[length..].iter().all(|&s| s == 0.0));
        let peak = |range: &[f32]| range.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak(&samples[..100]) > 0.4);
        assert!(peak(&samples[length - 100..length]) < 0.001);
        assert!(!click.is_active());
    }

    #[test]
    fn trigger_starts_again() {
        let mut click = ClickVoice::new(48_000.0);
        click.trigger(1_000.0, 0.5);
        for _ in 0..5_000 {
            click.next_sample();
        }
        click.trigger(1_000.0, 0.5);
        assert!(click.is_active());
    }
}
