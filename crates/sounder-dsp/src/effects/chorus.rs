//! A stereo chorus: two delay lines that a slow LFO moves, a quarter cycle apart.

use super::{FractionalDelay, Ramps, flush_tiny, mix};
use crate::device::Device;
use crate::lfo::{Lfo, LfoShape};
use crate::param::{ParamInfo, Unit};
use crate::silence::is_silence;
use crate::transport::TransportInfo;

/// The parameter index of the LFO rate.
pub const RATE: usize = 0;
/// The parameter index of the modulation depth.
pub const DEPTH: usize = 1;
/// The parameter index of the center delay.
pub const DELAY: usize = 2;
/// The parameter index of the feedback.
pub const FEEDBACK: usize = 3;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 4;

/// The parameters of the chorus.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::log("Rate", 0.05, 8.0, 0.6, Unit::Hertz),
    ParamInfo::linear("Depth", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Delay", 0.005, 0.03, 0.012, Unit::Seconds),
    ParamInfo::linear("Feedback", 0.0, 0.9, 0.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent),
];

/// The largest swing of the delay at full depth, in seconds.
const MAX_SWING_SECONDS: f32 = 0.005;

/// The stereo chorus.
#[derive(Debug, Clone)]
pub struct Chorus {
    rate: f32,
    ramps: Ramps<5>,
    lines: [FractionalDelay; 2],
    lfos: [Lfo; 2],
    feedback: (f32, f32),
}

impl Chorus {
    /// Make a chorus for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let frames = ((PARAMS[DELAY].max + MAX_SWING_SECONDS) * rate) as usize + 4;
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            lines: [FractionalDelay::new(frames), FractionalDelay::new(frames)],
            lfos: [Lfo::new(0.0, 1), Lfo::new(0.25, 2)],
            feedback: (0.0, 0.0),
        }
    }
}

impl Device for Chorus {
    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle()
            && is_silence(&[self.feedback])
            && self.lines.iter().all(FractionalDelay::is_clear);
        if silent {
            let rate = self.ramps.get(RATE);
            let transport = TransportInfo::default();
            for lfo in &mut self.lfos {
                lfo.skip(0..frames as u32, rate, None, &transport, self.rate);
            }
        }
        silent
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let lfo_rate = self.ramps.get(RATE);
        let swing = self.ramps.get(DEPTH) * MAX_SWING_SECONDS * self.rate;
        let center = self.ramps.get(DELAY) * self.rate;
        let transport = TransportInfo::default();
        let mut delay = |side: usize| {
            let lfo =
                self.lfos[side].next_value(LfoShape::Sine, lfo_rate, None, &transport, self.rate);
            center + swing * lfo
        };
        let (delay_left, delay_right) = (delay(0), delay(1));
        let wet = (
            self.lines[0].read(delay_left).0,
            self.lines[1].read(delay_right).0,
        );
        let feedback = self.ramps.get(FEEDBACK);
        self.lines[0].write(left + self.feedback.0 * feedback, 0.0);
        self.lines[1].write(right + self.feedback.1 * feedback, 0.0);
        self.feedback = (flush_tiny(wet.0), flush_tiny(wet.1));
        mix((left, right), wet, self.ramps.get(MIX))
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
    use crate::param::defaults;

    const RATE_HZ: f32 = 48_000.0;

    #[test]
    fn dry_mix_passes_input() {
        let mut params = defaults(&PARAMS);
        params[MIX] = 0.0;
        let mut chorus = Chorus::new(RATE_HZ, &params);
        for i in 0..1_000 {
            let x = (i as f32 * 0.01).sin();
            assert_eq!(chorus.process(x, -x), (x, -x));
        }
    }

    #[test]
    fn wet_signal_is_delayed_by_center_delay() {
        let mut params = defaults(&PARAMS);
        params[MIX] = 1.0;
        params[DEPTH] = 0.0;
        let mut chorus = Chorus::new(RATE_HZ, &params);
        let delay = (params[DELAY] * RATE_HZ).round() as usize;
        let out: Vec<f32> = (0..delay + 10)
            .map(|i| chorus.process(if i == 0 { 1.0 } else { 0.0 }, 0.0).0)
            .collect();
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        assert_eq!(peak, Some(delay));
    }

    #[test]
    fn feedback_tail_ends_without_subnormal_numbers() {
        let mut params = defaults(&PARAMS);
        params[FEEDBACK] = 0.9;
        params[MIX] = 1.0;
        let mut chorus = Chorus::new(RATE_HZ, &params);
        chorus.process(1.0, 1.0);
        let tail: Vec<f32> = (0..20 * 48_000)
            .map(|_| chorus.process(0.0, 0.0).0)
            .collect();
        assert!(!crate::analysis::has_subnormal(&tail));
        assert_eq!(tail.last(), Some(&0.0));
    }

    #[test]
    fn output_stays_bounded_with_feedback() {
        let mut params = defaults(&PARAMS);
        params[FEEDBACK] = 0.9;
        params[MIX] = 1.0;
        let mut chorus = Chorus::new(RATE_HZ, &params);
        for i in 0..48_000 {
            let x = (i as f32 * 0.05).sin();
            let (l, r) = chorus.process(x, x);
            assert!(l.abs() < 20.0 && r.abs() < 20.0);
        }
    }
}
