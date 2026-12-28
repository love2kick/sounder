//! The LFO of FM6.

use crate::{PARAM_COUNT, algorithms, index, tables};

/// The LFO of the synth: one for all voices, as in the reference.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct GlobalLfo {
    pub(super) phase: f32,
    /// The time since the last note start in seconds, for the delay.
    pub(super) time: f32,
    pub(super) random: f32,
    pub(super) seed: u32,
}

impl GlobalLfo {
    /// Advance by `seconds` and give the bipolar value (-1 to 1) and the delay gain (0 to 1).
    pub(super) fn advance(&mut self, values: &[f32; PARAM_COUNT], seconds: f32) -> (f32, f32) {
        let frequency = tables::lfo_frequency(values[index::LFO_SPEED]);
        let phase = self.phase + frequency * seconds;
        if phase >= 1.0 {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        }
        self.phase = phase.fract();
        self.time += seconds;
        let p = self.phase;
        let value = match values[index::LFO_WAVE].round() as usize {
            0 => 1.0 - 4.0 * (p - 0.5).abs(),
            1 => 1.0 - 2.0 * p,
            2 => 2.0 * p - 1.0,
            3 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => algorithms::sine(p),
            _ => self.random,
        };
        let delay = tables::lfo_delay(values[index::LFO_DELAY]);
        let gain = if delay <= 0.0 {
            1.0
        } else {
            ((self.time - delay) / delay).clamp(0.0, 1.0)
        };
        (value, gain)
    }

    pub(super) fn note_start(&mut self, sync: bool) {
        self.time = 0.0;
        if sync {
            // The triangle and the sine start at 0 and go up.
            self.phase = 0.75;
        }
    }
}
