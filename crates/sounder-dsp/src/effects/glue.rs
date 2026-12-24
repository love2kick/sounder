//! A bus compressor ("glue"): fixed ratio, attack and release steps, an auto release and a soft clip.
//!
//! The detector is the louder side of the input or of the side-chain. The
//! auto release has two time constants: a fast one for short peaks and a
//! slow one for longer loud parts. The larger reduction of the two applies,
//! so the release follows the program. "Range" limits the reduction.

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, mix, time_coefficient};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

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
/// The width of the soft knee in dB.
const KNEE_DB: f32 = 6.0;

/// The parameters of the glue compressor.
pub static PARAMS: [ParamInfo; 8] = [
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
];

/// Give a soft clip of a sample: no change below 0.7, a smooth knee up to 1.
fn soft_clip(x: f32) -> f32 {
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
    ramps: Ramps<8>,
    /// The fast and the slow reduction in dB, 0 or less. Without auto release only the first is used.
    reduction: (f32, f32),
    attack: f32,
    slow_attack: f32,
    release: (f32, f32),
    side: Option<(f32, f32)>,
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
            side: None,
        };
        glue.update_times();
        glue
    }

    fn is_auto(&self) -> bool {
        self.ramps.target(RELEASE) as usize >= RELEASES.len()
    }

    fn update_times(&mut self) {
        let attack = ATTACKS[(self.ramps.target(ATTACK) as usize).min(ATTACKS.len() - 1)];
        self.attack = time_coefficient(attack, self.rate);
        self.release = if self.is_auto() {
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
        let ratio = RATIOS[(self.ramps.get(RATIO) as usize).min(RATIOS.len() - 1)];
        let over = level - self.ramps.get(THRESHOLD);
        let slope = 1.0 / ratio - 1.0;
        let reduction = if 2.0 * over <= -KNEE_DB {
            0.0
        } else if 2.0 * over.abs() <= KNEE_DB {
            slope * (over + KNEE_DB / 2.0).powi(2) / (2.0 * KNEE_DB)
        } else {
            slope * over
        };
        reduction.max(-self.ramps.get(RANGE))
    }

    /// Move the fast and the slow reduction one frame to `target`.
    fn follow(&mut self, target: f32) {
        self.reduction.0 = follow(self.reduction.0, target, self.attack, self.release.0);
        self.reduction.1 = if self.is_auto() {
            follow(self.reduction.1, target, self.slow_attack, self.release.1)
        } else {
            0.0
        };
    }

    fn total(&self) -> f32 {
        self.reduction.0.min(self.reduction.1)
    }
}

/// Move a reduction to the target: more reduction with the attack, less with the release.
fn follow(current: f32, target: f32, attack: f32, release: f32) -> f32 {
    let coefficient = if target < current { attack } else { release };
    target + coefficient * (current - target)
}

impl Device for Glue {
    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent =
            self.ramps.is_idle() && self.side.is_none() && self.target(level_db(0.0)) == 0.0;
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

    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let (side_left, side_right) = self.side.take().unwrap_or((left, right));
        let target = self.target(level_db(side_left.abs().max(side_right.abs())));
        self.follow(target);
        let gain = db_to_gain(self.total() + self.ramps.get(MAKEUP));
        let mut wet = (left * gain, right * gain);
        if self.ramps.get(SOFT_CLIP) >= 0.5 {
            wet = (soft_clip(wet.0), soft_clip(wet.1));
        }
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn gain_reduction(&self) -> f32 {
        self.total()
    }

    fn reset(&mut self) {
        self.reduction = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn glue(changes: &[(usize, f32)]) -> Glue {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        Glue::new(RATE, &params)
    }

    fn settle(device: &mut Glue, level: f32) -> f32 {
        let mut out = 0.0;
        for _ in 0..96_000 {
            out = device.process(level, level).0;
        }
        out
    }

    #[test]
    fn ratio_two_halves_the_level_over_the_threshold() {
        // 10 dB over the threshold at 2:1 gives 5 dB of reduction.
        let mut device = glue(&[(THRESHOLD, -20.0), (RELEASE, 0.0)]);
        settle(&mut device, db_to_gain(-10.0));
        assert!(
            (device.gain_reduction() + 5.0).abs() < 0.1,
            "{}",
            device.gain_reduction()
        );
    }

    #[test]
    fn range_limits_the_reduction() {
        let mut device = glue(&[(THRESHOLD, -40.0), (RATIO, 2.0), (RANGE, 3.0)]);
        settle(&mut device, 1.0);
        assert!((device.gain_reduction() + 3.0).abs() < 0.05);
    }

    #[test]
    fn auto_release_is_slower_after_a_long_loud_part() {
        let mut short = glue(&[(THRESHOLD, -30.0)]);
        let mut long = glue(&[(THRESHOLD, -30.0)]);
        for _ in 0..480 {
            short.process(1.0, 1.0);
        }
        settle(&mut long, 1.0);
        for _ in 0..9_600 {
            short.process(0.0, 0.0);
            long.process(0.0, 0.0);
        }
        // 200 ms after the end the long part still holds more reduction.
        assert!(long.gain_reduction() < short.gain_reduction() - 1.0);
    }

    #[test]
    fn soft_clip_keeps_the_output_below_one() {
        let mut device = glue(&[(MAKEUP, 20.0), (SOFT_CLIP, 1.0), (RANGE, 1.0)]);
        let out = settle(&mut device, 0.9);
        assert!(out <= 1.0 && out > 0.99, "{out}");
        assert_eq!(soft_clip(0.5), 0.5);
    }

    #[test]
    fn sidechain_controls_the_gain() {
        let mut device = glue(&[(THRESHOLD, -30.0)]);
        for _ in 0..48_000 {
            device.set_sidechain(1.0, 1.0);
            device.process(0.01, 0.01);
        }
        assert!(device.gain_reduction() < -10.0);
    }
}
