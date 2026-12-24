//! A stereo compressor with a soft knee and an optional lookahead.
//!
//! The detector uses the louder side, so both sides get the same gain and the
//! stereo image stays. The lookahead delays the audio, so the gain falls
//! before a peak arrives. The lookahead is the latency of the device: it is
//! fixed when the device is made (see [`crate::Device::latency`]).

use sounder_core::level::db_to_gain;

use super::{Ramps, mix};
use crate::delay::DelayLine;
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the threshold.
pub const THRESHOLD: usize = 0;
/// The parameter index of the ratio.
pub const RATIO: usize = 1;
/// The parameter index of the attack time.
pub const ATTACK: usize = 2;
/// The parameter index of the release time.
pub const RELEASE: usize = 3;
/// The parameter index of the knee width.
pub const KNEE: usize = 4;
/// The parameter index of the makeup gain.
pub const MAKEUP: usize = 5;
/// The parameter index of the lookahead time.
pub const LOOKAHEAD: usize = 6;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 7;

/// The parameters of the compressor.
pub static PARAMS: [ParamInfo; 8] = [
    ParamInfo::linear("Threshold", -60.0, 0.0, -18.0, Unit::Decibels),
    ParamInfo::log("Ratio", 1.0, 20.0, 4.0, Unit::None),
    ParamInfo::log("Attack", 0.000_1, 0.1, 0.01, Unit::Seconds),
    ParamInfo::log("Release", 0.01, 2.0, 0.15, Unit::Seconds),
    ParamInfo::linear("Knee", 0.0, 12.0, 6.0, Unit::Decibels),
    ParamInfo::linear("Makeup", 0.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Lookahead", 0.0, 0.01, 0.0, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The lowest detector level in dB, for silence.
const FLOOR_DB: f32 = -120.0;

/// Give the latency in frames of a compressor with the values `params` at a sample rate in Hz.
pub fn latency(params: &[f32], rate: f32) -> u32 {
    let seconds = PARAMS[LOOKAHEAD].clamp(params.get(LOOKAHEAD).copied().unwrap_or(0.0));
    (seconds * rate).round() as u32
}

/// The compressor.
#[derive(Debug, Clone)]
pub struct Compressor {
    rate: f32,
    ramps: Ramps<8>,
    /// The gain reduction in dB after the attack and release smoothing. 0 or less.
    reduction: f32,
    attack: f32,
    release: f32,
    lookahead: DelayLine,
    /// The side-chain frame for the next frame, if the engine gave one.
    side: Option<(f32, f32)>,
    /// The last gain in dB and its factor: the power function runs only when the gain moves.
    gain: (f32, f32),
}

impl Compressor {
    /// Make a compressor for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut compressor = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            reduction: 0.0,
            attack: 0.0,
            release: 0.0,
            lookahead: DelayLine::new(latency(params, rate) as usize),
            side: None,
            gain: (0.0, 1.0),
        };
        compressor.update_times();
        compressor
    }

    fn update_times(&mut self) {
        let coefficient = |seconds: f32| (-1.0 / (seconds * self.rate)).exp();
        self.attack = coefficient(self.ramps.target(ATTACK));
        self.release = coefficient(self.ramps.target(RELEASE));
    }

    /// Move the gain reduction one frame to `target`.
    fn follow(&mut self, target: f32) {
        // More reduction follows the attack time, less reduction the release time.
        let coefficient = if target < self.reduction {
            self.attack
        } else {
            self.release
        };
        self.reduction = target + coefficient * (self.reduction - target);
    }

    /// Give the wanted gain reduction in dB for a level in dB (soft knee).
    fn target_reduction(&self, level: f32) -> f32 {
        let threshold = self.ramps.get(THRESHOLD);
        let ratio = self.ramps.get(RATIO);
        let knee = self.ramps.get(KNEE);
        let over = level - threshold;
        let slope = 1.0 / ratio - 1.0;
        if 2.0 * over <= -knee {
            0.0
        } else if knee > 0.0 && 2.0 * over.abs() <= knee {
            slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
        } else {
            slope * over
        }
    }
}

impl Device for Compressor {
    fn at_rest(&self) -> bool {
        // The gain reduction must be back at 0 (under 1e-5 dB): else the first
        // frame after a skip would get an old reduction.
        self.reduction.abs() < 1e-5
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle()
            && self.side.is_none()
            && self.target_reduction(FLOOR_DB) == 0.0
            && self.lookahead.is_clear();
        if silent {
            for _ in 0..frames {
                if self.reduction == 0.0 {
                    break;
                }
                self.follow(0.0);
            }
        }
        silent
    }

    fn set_param(&mut self, index: usize, value: f32) {
        // The lookahead is fixed: a change needs a new device (the latency changes).
        if index != LOOKAHEAD && self.ramps.set(index, value) && matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        // The side-chain signal controls the gain if the engine gave one.
        let (side_left, side_right) = self.side.take().unwrap_or((left, right));
        let peak = side_left.abs().max(side_right.abs());
        let level = if peak > 0.0 {
            (20.0 * peak.log10()).max(FLOOR_DB)
        } else {
            FLOOR_DB
        };
        self.follow(self.target_reduction(level));

        let dry = self.lookahead.process(left, right);
        let db = self.reduction + self.ramps.get(MAKEUP);
        if db != self.gain.0 {
            self.gain = (db, db_to_gain(db));
        }
        let gain = self.gain.1;
        mix(dry, (dry.0 * gain, dry.1 * gain), self.ramps.get(MIX))
    }

    fn latency(&self) -> u32 {
        self.lookahead.frames() as u32
    }

    fn gain_reduction(&self) -> f32 {
        self.reduction
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn reset(&mut self) {
        self.reduction = 0.0;
        self.lookahead = DelayLine::new(self.lookahead.frames());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn compressor(changes: &[(usize, f32)]) -> Compressor {
        let mut values = defaults(&PARAMS);
        for (index, value) in changes {
            values[*index] = *value;
        }
        Compressor::new(RATE, &values)
    }

    /// Run a constant level for one second. Give the last output.
    fn settle(compressor: &mut Compressor, level: f32) -> f32 {
        let mut out = 0.0;
        for _ in 0..48_000 {
            out = compressor.process(level, level).0;
        }
        out
    }

    #[test]
    fn quiet_signal_passes() {
        let mut c = compressor(&[(THRESHOLD, -20.0), (KNEE, 0.0)]);
        assert!((settle(&mut c, 0.01) - 0.01).abs() < 1e-6);
        assert_eq!(c.gain_reduction(), 0.0);
    }

    #[test]
    fn loud_signal_follows_ratio() {
        // -6 dB in, threshold -18 dB, ratio 4: 12 dB over gives 3 dB over: -15 dB out.
        let mut c = compressor(&[(THRESHOLD, -18.0), (RATIO, 4.0), (KNEE, 0.0)]);
        let out = settle(&mut c, db_to_gain(-6.0));
        assert!((20.0 * out.log10() + 15.0).abs() < 0.1, "{out}");
    }

    #[test]
    fn soft_knee_is_continuous() {
        let c = compressor(&[(THRESHOLD, -20.0), (KNEE, 6.0)]);
        let below = c.target_reduction(-23.0 - 1e-3);
        let edge = c.target_reduction(-23.0);
        assert!((below - edge).abs() < 1e-3);
        assert!(c.target_reduction(-20.0) < 0.0);
    }

    #[test]
    fn lookahead_is_latency() {
        let mut c = compressor(&[(LOOKAHEAD, 0.005), (THRESHOLD, 0.0)]);
        assert_eq!(c.latency(), 240);
        assert_eq!(latency(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.005], RATE), 240);
        let out: Vec<f32> = (0..241).map(|_| c.process(0.1, 0.1).0).collect();
        assert_eq!(out[239], 0.0);
        assert!((out[240] - 0.1).abs() < 1e-6);
        // A change of the lookahead does nothing in the running device.
        c.set_param(LOOKAHEAD, 0.0);
        assert_eq!(c.latency(), 240);
    }
}
