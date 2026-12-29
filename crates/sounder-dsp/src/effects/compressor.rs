//! A stereo compressor with a soft knee and an optional lookahead.
//!
//! The detector uses the louder side, so both sides get the same gain and the
//! stereo image stays. The lookahead delays the audio, so the gain falls
//! before a peak arrives. The lookahead is the latency of the device: it is
//! fixed when the device is made (see [`crate::Device::latency`]).
//!
//! The detector ([`super::detector`]) can filter the side-chain and measure the
//! RMS level. With "Auto release" a second, slower reduction holds after a long
//! loud part. While none of these functions is on, the device runs a plain path.

use sounder_core::level::db_to_gain;

use super::detector::{self, Detector, Settings};
use super::gain_curve::knee_reduction;
use super::{FLOOR_DB, Ramps, level_db, mix, time_coefficient};
use crate::delay::DelayLine;
use crate::device::Device;
use crate::param::{ParamInfo, Snap, Unit};
use crate::trace::TracePoint;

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

/// The parameter index of the detector type (peak or RMS).
pub const DETECTOR: usize = 8;
/// The parameter index of the auto release switch.
pub const AUTO_RELEASE: usize = 9;
/// The parameter index of the low cut of the side-chain.
pub const LOW_CUT: usize = 10;
/// The parameter index of the high cut of the side-chain.
pub const HIGH_CUT: usize = 11;

/// The number of parameters.
const COUNT: usize = 12;

/// The number of parameters of [`OLD_PARAMS`].
const OLD_COUNT: usize = 8;

/// The index of a value that is no parameter: above 0.5, the output is the
/// side-chain after its filter. The project never has it.
pub const LISTEN: usize = COUNT;

const OLD: [ParamInfo; OLD_COUNT] = [
    ParamInfo::linear("Threshold", -60.0, 0.0, -18.0, Unit::Decibels),
    ParamInfo::log("Ratio", 1.0, 20.0, 4.0, Unit::None).snapping(Snap::Ratio),
    ParamInfo::log("Attack", 0.000_1, 0.1, 0.01, Unit::Seconds),
    ParamInfo::log("Release", 0.01, 2.0, 0.15, Unit::Seconds),
    ParamInfo::linear("Knee", 0.0, 12.0, 6.0, Unit::Decibels),
    ParamInfo::linear("Makeup", 0.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Lookahead", 0.0, 0.01, 0.0, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The first eight parameters: a compressor of a patch has only these.
pub static OLD_PARAMS: [ParamInfo; OLD_COUNT] = OLD;

/// The parameters of the compressor. The first eight are the ones of
/// [`OLD_PARAMS`]. The defaults of the others do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    OLD[THRESHOLD],
    OLD[RATIO],
    OLD[ATTACK],
    OLD[RELEASE],
    OLD[KNEE],
    OLD[MAKEUP],
    OLD[LOOKAHEAD],
    OLD[MIX],
    detector::KIND,
    ParamInfo::stepped("Auto release", &["Off", "On"], 0),
    detector::LOW_CUT,
    detector::HIGH_CUT,
];

/// The time of the slow release of the auto release, as a factor of Release.
const SLOW_RELEASE: f32 = 8.0;

/// The attack of the slow part of the auto release in seconds: only a long loud part builds it.
const SLOW_ATTACK: f32 = 0.3;

/// Give the latency in frames of a compressor with the values `params` at a sample rate in Hz.
pub fn latency(params: &[f32], rate: f32) -> u32 {
    let seconds = PARAMS[LOOKAHEAD].clamp(params.get(LOOKAHEAD).copied().unwrap_or(0.0));
    (seconds * rate).round() as u32
}

/// The compressor.
#[derive(Debug, Clone)]
pub struct Compressor {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// The gain reduction in dB after the attack and release smoothing. 0 or less.
    reduction: f32,
    /// The slow reduction in dB of the auto release. 0 or less, 0 without it.
    slow: f32,
    attack: f32,
    release: f32,
    slow_attack: f32,
    slow_release: f32,
    detector: Detector,
    /// Tells if the detector or the auto release runs. Else the plain path runs.
    is_full: bool,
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
            slow: 0.0,
            attack: 0.0,
            release: 0.0,
            slow_attack: time_coefficient(SLOW_ATTACK, rate),
            slow_release: 0.0,
            detector: Detector::new(rate),
            is_full: true,
            lookahead: DelayLine::new(latency(params, rate) as usize),
            side: None,
            gain: (0.0, 1.0),
        };
        compressor.update_times();
        compressor.choose_path();
        compressor
    }

    fn update_times(&mut self) {
        let coefficient = |seconds: f32| (-1.0 / (seconds * self.rate)).exp();
        self.attack = coefficient(self.ramps.target(ATTACK));
        self.release = coefficient(self.ramps.target(RELEASE));
        self.slow_release = coefficient(SLOW_RELEASE * self.ramps.target(RELEASE));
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
        let over = level - self.ramps.get(THRESHOLD);
        knee_reduction(over, self.ramps.get(RATIO), self.ramps.get(KNEE))
    }

    fn is_auto(&self) -> bool {
        self.ramps.target(AUTO_RELEASE) >= 0.5
    }

    /// Move the slow reduction of the auto release one frame to `target`.
    fn follow_slow(&mut self, target: f32) {
        if self.is_auto() {
            let coefficient = if target < self.slow {
                self.slow_attack
            } else {
                self.slow_release
            };
            self.slow = target + coefficient * (self.slow - target);
        }
    }

    /// The gain reduction in dB that applies: the larger one of the two parts.
    fn total(&self) -> f32 {
        self.reduction.min(self.slow)
    }

    /// The values of the detector at this frame.
    fn settings(&self) -> Settings {
        Settings {
            is_rms: self.ramps.get(DETECTOR) >= 0.5,
            cuts: [self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT)],
        }
    }

    /// Go back to the plain path if no function needs the full one.
    fn choose_path(&mut self) {
        self.is_full = self.is_auto() || self.detector.is_needed() || !self.settings().is_plain();
        if !self.is_full {
            self.detector.rest();
        }
    }

    /// Process one frame on the full path. It is not in line, so the plain path stays short.
    #[inline(never)]
    fn full_frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        let out = self.step::<true>(left, right);
        self.choose_path();
        out
    }

    /// Process one frame. The plain path (`FULL` is false) gives the same
    /// samples as the full one while all functions of the full one are off.
    #[inline]
    fn step<const FULL: bool>(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        // The side-chain signal controls the gain if the engine gave one.
        let side = self.side.take().unwrap_or((left, right));
        let level = if FULL {
            let settings = self.settings();
            self.detector.level(side, settings)
        } else {
            level_db(side.0.abs().max(side.1.abs()))
        };
        let target = self.target_reduction(level);
        self.follow(target);
        let mut reduction = self.reduction;
        if FULL {
            self.follow_slow(target);
            reduction = self.total();
        }

        let dry = self.lookahead.process(left, right);
        let db = reduction + self.ramps.get(MAKEUP);
        if db != self.gain.0 {
            self.gain = (db, db_to_gain(db));
        }
        let gain = self.gain.1;
        let out = mix(dry, (dry.0 * gain, dry.1 * gain), self.ramps.get(MIX));
        if FULL {
            self.detector.finish(out, level, reduction)
        } else {
            out
        }
    }
}

impl Device for Compressor {
    fn at_rest(&self) -> bool {
        // The gain reduction must be back at 0 (under 1e-5 dB): else the first
        // frame after a skip would get an old reduction.
        self.total().abs() < 1e-5 && self.detector.is_quiet()
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle()
            && self.side.is_none()
            && self.target_reduction(FLOOR_DB) == 0.0
            && self.detector.is_quiet()
            && self.lookahead.is_clear();
        if silent {
            for _ in 0..frames {
                if self.total() == 0.0 {
                    break;
                }
                self.follow(0.0);
                self.follow_slow(0.0);
            }
        }
        silent
    }

    /// Change parameter `index`, or the listening to the side-chain ([`LISTEN`]).
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            // The lookahead is fixed: a change needs a new device (the latency changes).
            LOOKAHEAD => return,
            LISTEN => self.detector.set_listen(value >= 0.5),
            _ if !self.ramps.set(index, value) => return,
            ATTACK | RELEASE => self.update_times(),
            AUTO_RELEASE if !self.is_auto() => {
                // The release goes on from the reduction of now.
                self.reduction = self.total();
                self.slow = 0.0;
            }
            _ => {}
        }
        if index >= OLD_COUNT {
            self.choose_path();
        }
    }

    /// Set all parameters. A new project state ends the listening, if it has
    /// no value for [`LISTEN`].
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().take(COUNT).enumerate() {
            self.set_param(index, *value);
        }
        self.set_param(LISTEN, params.get(LISTEN).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.is_full {
            self.full_frame(left, right)
        } else {
            self.step::<false>(left, right)
        }
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_full {
            for frame in &mut *frames {
                *frame = self.step::<true>(frame.0, frame.1);
            }
            self.choose_path();
        } else {
            for frame in &mut *frames {
                *frame = self.step::<false>(frame.0, frame.1);
            }
        }
    }

    fn latency(&self) -> u32 {
        self.lookahead.frames() as u32
    }

    fn gain_reduction(&self) -> f32 {
        self.total()
    }

    fn set_traced(&mut self, on: bool) {
        self.detector.set_traced(on);
        self.choose_path();
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.detector.take_trace(seconds, self.total())
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn reset(&mut self) {
        self.reduction = 0.0;
        self.slow = 0.0;
        self.detector.rest();
        self.lookahead = DelayLine::new(self.lookahead.frames());
    }
}

#[cfg(test)]
mod tests;
