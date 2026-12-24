//! A chorus and ensemble effect with a vibrato mode.
//!
//! Each side has one delay line. Moving read positions (voices) read it:
//! - Chorus: two voices for each side, a quarter cycle apart.
//! - Ensemble: three voices for each side, a third of a cycle apart, with a
//!   second, faster LFO for a richer movement.
//! - Vibrato: one voice for each side and only the wet signal.
//!
//! "Width" moves the wet signal from mono (0) to full stereo (1).

use std::f32::consts::TAU;

use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the mode.
pub const MODE: usize = 0;
/// The parameter index of the LFO rate.
pub const RATE: usize = 1;
/// The parameter index of the modulation amount.
pub const AMOUNT: usize = 2;
/// The parameter index of the center delay.
pub const DELAY: usize = 3;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 4;
/// The parameter index of the stereo width of the wet signal.
pub const WIDTH: usize = 5;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 6;

/// The parameters of the chorus and ensemble effect.
pub static PARAMS: [ParamInfo; 7] = [
    ParamInfo::stepped("Mode", &["Chorus", "Ensemble", "Vibrato"], 0),
    ParamInfo::log("Rate", 0.05, 8.0, 0.8, Unit::Hertz),
    ParamInfo::linear("Amount", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Delay", 0.002, 0.03, 0.012, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.9, 0.0, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The largest swing of the delay at full amount, in seconds.
const MAX_SWING_SECONDS: f32 = 0.004;

/// The rate of the second ensemble LFO as a factor of the first.
const ENSEMBLE_FAST: f32 = 5.3;

/// The chorus and ensemble effect.
#[derive(Debug, Clone)]
pub struct Ensemble {
    rate: f32,
    ramps: Ramps<7>,
    lines: [FractionalDelay; 2],
    /// The phases in cycles of the slow and the fast LFO.
    phase: (f32, f32),
    feedback: (f32, f32),
}

impl Ensemble {
    /// Make the effect for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let frames = ((PARAMS[DELAY].max + MAX_SWING_SECONDS) * rate) as usize + 4;
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            lines: [FractionalDelay::new(frames), FractionalDelay::new(frames)],
            phase: (0.0, 0.0),
            feedback: (0.0, 0.0),
        }
    }

    /// Give the wet sample of one side: the mean of the voices.
    fn voices(&self, side: usize, mode: usize, center: f32, swing: f32) -> f32 {
        let (count, spacing): (usize, f32) = match mode {
            0 => (2, 0.25),
            1 => (3, 1.0 / 3.0),
            _ => (1, 0.0),
        };
        // The right side starts half a voice spacing later, for a wide image.
        let side_offset = side as f32 * 0.5 * spacing.max(0.25);
        let mut sum = 0.0;
        for voice in 0..count {
            let offset = side_offset + voice as f32 * spacing;
            let mut lfo = ((self.phase.0 + offset) * TAU).sin();
            if mode == 1 {
                lfo = 0.8 * lfo + 0.2 * ((self.phase.1 + offset) * TAU).sin();
            }
            sum += self.lines[side].read(center + swing * lfo).0;
        }
        sum / count as f32
    }
}

impl Device for Ensemble {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let mode = self.ramps.get(MODE) as usize;
        let swing = self.ramps.get(AMOUNT) * MAX_SWING_SECONDS * self.rate;
        let center = (self.ramps.get(DELAY) * self.rate).max(swing + 1.0);
        let wet = (
            self.voices(0, mode, center, swing),
            self.voices(1, mode, center, swing),
        );
        let feedback = self.ramps.get(FEEDBACK);
        self.lines[0].write(left + self.feedback.0 * feedback, 0.0);
        self.lines[1].write(right + self.feedback.1 * feedback, 0.0);
        self.feedback = (flush_tiny(wet.0), flush_tiny(wet.1));
        let step = self.ramps.get(RATE) / self.rate;
        self.phase.0 = (self.phase.0 + step).fract();
        self.phase.1 = (self.phase.1 + step * ENSEMBLE_FAST).fract();

        let width = self.ramps.get(WIDTH);
        let mid = 0.5 * (wet.0 + wet.1);
        let wet = (mid + (wet.0 - mid) * width, mid + (wet.1 - mid) * width);
        let amount = if mode == 2 { 1.0 } else { self.ramps.get(MIX) };
        mix((left, right), wet, amount)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.clear();
        }
        self.feedback = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, rms, zero_crossing_pitch};
    use crate::param::defaults;

    const RATE_HZ: f32 = 48_000.0;

    fn run(changes: &[(usize, f32)], frames: usize) -> Vec<(f32, f32)> {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = Ensemble::new(RATE_HZ, &params);
        (0..frames)
            .map(|n| {
                let x = 0.5 * (TAU * 440.0 * n as f32 / RATE_HZ).sin();
                device.process(x, x)
            })
            .collect()
    }

    #[test]
    fn dry_mix_passes_the_input() {
        for (n, (l, _)) in run(&[(MIX, 0.0)], 1_000).into_iter().enumerate() {
            let x = 0.5 * (TAU * 440.0 * n as f32 / RATE_HZ).sin();
            assert_eq!(l, x);
        }
    }

    #[test]
    fn modes_keep_the_level_and_make_stereo() {
        for mode in 0..2 {
            let out = run(&[(MODE, mode as f32), (MIX, 1.0), (FEEDBACK, 0.5)], 48_000);
            let left: Vec<f32> = out.iter().map(|f| f.0).collect();
            let right: Vec<f32> = out.iter().map(|f| f.1).collect();
            let level = rms(&left[4_800..]);
            assert!(level > 0.2 && level < 0.8, "mode {mode}: {level}");
            assert!(left != right, "mode {mode}");
            assert!(!has_subnormal(&left));
        }
    }

    #[test]
    fn vibrato_moves_the_pitch_around_the_input_pitch() {
        let out = run(&[(MODE, 2.0), (AMOUNT, 1.0), (RATE, 1.0)], 48_000);
        let left: Vec<f32> = out.iter().map(|f| f.0).collect();
        // Over whole LFO cycles the mean pitch stays the input pitch.
        let mean = zero_crossing_pitch(&left[2_000..], RATE_HZ).unwrap();
        assert!((mean - 440.0).abs() < 2.0, "{mean}");
        let rising = zero_crossing_pitch(&left[0..4_000], RATE_HZ).unwrap();
        let falling = zero_crossing_pitch(&left[24_000..28_000], RATE_HZ).unwrap();
        assert!((rising - falling).abs() > 2.0, "{rising} {falling}");
    }
}
