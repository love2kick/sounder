//! A bus compressor ("glue"): fixed ratio, attack and release steps, an auto release and a soft clip.
//!
//! The detector is the louder side of the input or of the side-chain. The
//! auto release has two time constants: a fast one for short peaks and a
//! slow one for longer loud parts. The larger reduction of the two applies,
//! so the release follows the program. "Range" limits the reduction.
//!
//! The detector ([`super::detector`]) can filter the side-chain and measure the
//! RMS level. While it has nothing to do, the device runs a plain path.

use sounder_core::level::db_to_gain;

use super::detector::{self, Detector, Settings};
use super::gain_curve::knee_reduction;
use super::{FLOOR_DB, Ramps, level_db, mix, time_coefficient};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::trace::TracePoint;

/// The parameter index of the threshold.
pub const THRESHOLD: usize = 0;
/// The parameter index of the ratio step.
pub const RATIO: usize = 1;
/// The parameter index of the attack step.
pub const ATTACK: usize = 2;
/// The parameter index of the release step.
pub const RELEASE: usize = 3;
/// The parameter index of the makeup gain.
pub const MAKEUP: usize = 4;
/// The parameter index of the largest reduction.
pub const RANGE: usize = 5;
/// The parameter index of the soft clip switch.
pub const SOFT_CLIP: usize = 6;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 7;
/// The parameter index of the knee width.
pub const KNEE: usize = 8;
/// The parameter index of the detector type (peak or RMS).
pub const DETECTOR: usize = 9;
/// The parameter index of the low cut of the side-chain.
pub const LOW_CUT: usize = 10;
/// The parameter index of the high cut of the side-chain.
pub const HIGH_CUT: usize = 11;

/// The number of parameters.
const COUNT: usize = 12;

/// The index of a value that is no parameter: above 0.5, the output is the
/// side-chain after its filter. The project never has it.
pub const LISTEN: usize = COUNT;

/// The ratio of each ratio step.
const RATIOS: [f32; 3] = [2.0, 4.0, 10.0];
/// The attack time in seconds of each attack step.
const ATTACKS: [f32; 7] = [0.000_01, 0.000_1, 0.000_3, 0.001, 0.003, 0.01, 0.03];
/// The release time in seconds of each release step. The last step is auto.
const RELEASES: [f32; 6] = [0.1, 0.2, 0.4, 0.6, 0.8, 1.2];
/// The fast and the slow release of the auto release, in seconds.
const AUTO_RELEASE: (f32, f32) = (0.1, 1.2);
/// The attack of the slow part of the auto release, in seconds: only a long loud part builds it.
const SLOW_ATTACK: f32 = 0.3;

/// The parameters of the glue compressor. The defaults from the knee on do
/// not change the sound of an older project with 8 values.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::linear("Threshold", -40.0, 0.0, -10.0, Unit::Decibels),
    ParamInfo::stepped("Ratio", &["2:1", "4:1", "10:1"], 0),
    ParamInfo::stepped(
        "Attack",
        &[
            "0.01 ms", "0.1 ms", "0.3 ms", "1 ms", "3 ms", "10 ms", "30 ms",
        ],
        4,
    ),
    ParamInfo::stepped(
        "Release",
        &["0.1 s", "0.2 s", "0.4 s", "0.6 s", "0.8 s", "1.2 s", "Auto"],
        6,
    ),
    ParamInfo::linear("Makeup", 0.0, 20.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Range", 1.0, 60.0, 60.0, Unit::Decibels),
    ParamInfo::stepped("Soft clip", &["Off", "On"], 0),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Knee", 0.0, 12.0, 6.0, Unit::Decibels),
    detector::KIND,
    detector::LOW_CUT,
    detector::HIGH_CUT,
];

/// Give the ratio of a ratio step.
pub fn ratio(step: f32) -> f32 {
    RATIOS[(step as usize).min(RATIOS.len() - 1)]
}

/// Give the ratio step whose curve is the nearest one to a ratio.
pub fn ratio_step(ratio: f32) -> usize {
    // The part of the level over the threshold that stays decides.
    let distance = |step: &usize| (1.0 / RATIOS[*step] - 1.0 / ratio).abs();
    (0..RATIOS.len())
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))
        .unwrap_or(0)
}

/// Give a soft clip of a sample: no change below 0.7, a smooth knee up to 1.
pub(super) fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.7;
    let magnitude = x.abs();
    if magnitude <= KNEE {
        x
    } else {
        let over = (magnitude - KNEE) / (1.0 - KNEE);
        x.signum() * (KNEE + (1.0 - KNEE) * over.tanh())
    }
}

/// The glue compressor.
#[derive(Debug, Clone)]
pub struct Glue {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// The fast and the slow reduction in dB, 0 or less. Without auto release only the first is used.
    reduction: (f32, f32),
    attack: f32,
    slow_attack: f32,
    release: (f32, f32),
    /// Tells if the release is auto.
    is_auto: bool,
    side: Option<(f32, f32)>,
    detector: Detector,
    /// Tells if the detector runs. Else the plain path runs.
    is_full: bool,
}

impl Glue {
    /// Make a glue compressor for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut glue = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            reduction: (0.0, 0.0),
            attack: 0.0,
            slow_attack: time_coefficient(SLOW_ATTACK, rate),
            release: (0.0, 0.0),
            is_auto: false,
            side: None,
            detector: Detector::new(rate),
            is_full: true,
        };
        glue.update_times();
        glue.choose_path();
        glue
    }

    fn update_times(&mut self) {
        let attack = ATTACKS[(self.ramps.target(ATTACK) as usize).min(ATTACKS.len() - 1)];
        self.attack = time_coefficient(attack, self.rate);
        self.is_auto = self.ramps.target(RELEASE) as usize >= RELEASES.len();
        self.release = if self.is_auto {
            (
                time_coefficient(AUTO_RELEASE.0, self.rate),
                time_coefficient(AUTO_RELEASE.1, self.rate),
            )
        } else {
            let release =
                time_coefficient(RELEASES[self.ramps.target(RELEASE) as usize], self.rate);
            (release, release)
        };
    }

    /// Give the wanted reduction in dB for a level in dB (soft knee, limited by the range).
    fn target(&self, level: f32) -> f32 {
        let over = level - self.ramps.get(THRESHOLD);
        let reduction = knee_reduction(over, ratio(self.ramps.get(RATIO)), self.ramps.get(KNEE));
        reduction.max(-self.ramps.get(RANGE))
    }

    /// Move the fast and the slow reduction one frame to `target`.
    fn follow(&mut self, target: f32) {
        self.reduction.0 = follow(self.reduction.0, target, self.attack, self.release.0);
        self.reduction.1 = if self.is_auto {
            follow(self.reduction.1, target, self.slow_attack, self.release.1)
        } else {
            0.0
        };
    }

    fn total(&self) -> f32 {
        self.reduction.0.min(self.reduction.1)
    }

    /// The values of the detector at this frame.
    fn settings(&self) -> Settings {
        Settings {
            is_rms: self.ramps.get(DETECTOR) >= 0.5,
            cuts: [self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT)],
        }
    }

    /// Go back to the plain path if no function needs the detector.
    fn choose_path(&mut self) {
        self.is_full = self.detector.is_needed() || !self.settings().is_plain();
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
    /// samples as the full one while the detector has nothing to do.
    #[inline]
    fn step<const FULL: bool>(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let side = self.side.take().unwrap_or((left, right));
        let level = if FULL {
            let settings = self.settings();
            self.detector.level(side, settings)
        } else {
            level_db(side.0.abs().max(side.1.abs()))
        };
        let target = self.target(level);
        self.follow(target);
        let reduction = self.total();
        let gain = db_to_gain(reduction + self.ramps.get(MAKEUP));
        let mut wet = (left * gain, right * gain);
        if self.ramps.get(SOFT_CLIP) >= 0.5 {
            wet = (soft_clip(wet.0), soft_clip(wet.1));
        }
        let out = mix((left, right), wet, self.ramps.get(MIX));
        if FULL {
            self.detector.finish(out, level, reduction)
        } else {
            out
        }
    }
}

/// Move a reduction to the target: more reduction with the attack, less with the release.
fn follow(current: f32, target: f32, attack: f32, release: f32) -> f32 {
    let coefficient = if target < current { attack } else { release };
    target + coefficient * (current - target)
}

impl Device for Glue {
    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle()
            && self.side.is_none()
            && self.target(FLOOR_DB) == 0.0
            && self.detector.is_quiet();
        if silent {
            for _ in 0..frames {
                if self.reduction == (0.0, 0.0) {
                    break;
                }
                self.follow(0.0);
            }
        }
        silent
    }

    /// Change parameter `index`, or the listening to the side-chain ([`LISTEN`]).
    fn set_param(&mut self, index: usize, value: f32) {
        if index == LISTEN {
            self.detector.set_listen(value >= 0.5);
        } else if !self.ramps.set(index, value) {
            return;
        } else if matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
        if index >= DETECTOR {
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

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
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

    fn reset(&mut self) {
        self.reduction = (0.0, 0.0);
        self.detector.rest();
    }
}

#[cfg(test)]
mod tests;
