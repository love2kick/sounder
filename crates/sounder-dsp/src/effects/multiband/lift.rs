//! The compression up: the gain that lifts the quiet sound of a band.

use super::super::{FLOOR_DB, flush_tiny, time_coefficient};
use super::params::{BAND, PARAMS, UP_FLOOR, UP_LIMIT};

/// The time in seconds in which the held level falls to about 1/3. It is longer
/// than the wave of a bass note: a zero crossing is not a quiet sound.
const HOLD_SECONDS: f32 = 0.05;

/// The values of the compression up of one band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiftCurve {
    /// The level in dB under which the sound gets louder.
    pub threshold: f32,
    /// The ratio, 1 or more. 1 is off.
    pub ratio: f32,
    /// The most gain in dB.
    pub limit: f32,
    /// The level in dB under which there is no gain.
    pub floor: f32,
}

impl LiftCurve {
    /// Give the values of a band from the parameter values. `value` gives a value by its index.
    ///
    /// The threshold stays at or under the threshold of the compression down:
    /// else a louder input could give a quieter output.
    #[inline]
    pub(super) fn of(band: usize, value: impl Fn(usize) -> f32) -> Self {
        let place = &BAND[band];
        Self {
            threshold: value(place.up_threshold).min(value(place.threshold)),
            ratio: value(place.up_ratio),
            limit: value(UP_LIMIT),
            floor: value(UP_FLOOR),
        }
    }

    /// Give the values of a band (from 0) from a list of parameter values. A
    /// missing value is the default.
    pub fn from_params(band: usize, params: &[f32]) -> Self {
        Self::of(band, |index| {
            let info = &PARAMS[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        })
    }

    /// Give the gain in dB (0 or more) for a level in dB.
    ///
    /// Over the floor the gain is at most the distance to the floor. So it goes
    /// to 0 without a step, and silence and noise under the floor stay quiet.
    #[inline]
    pub fn gain(&self, level: f32) -> f32 {
        let wanted = (1.0 - 1.0 / self.ratio) * (self.threshold - level);
        wanted.min(self.limit).min(level - self.floor).max(0.0)
    }
}

/// The compression up of one band while it runs.
#[derive(Debug, Clone, Copy)]
pub(super) struct Lift {
    /// The highest level in dB, which falls slowly.
    held: f32,
    /// The fall of the held level in dB for each frame.
    fall: f32,
    /// The gain in dB, 0 or more.
    pub(super) gain: f32,
}

impl Lift {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            held: FLOOR_DB,
            fall: -20.0 * time_coefficient(HOLD_SECONDS, rate).log10(),
            gain: 0.0,
        }
    }

    /// Move the gain one frame. Less gain follows the attack, more gain the release.
    #[inline]
    pub(super) fn step(&mut self, level: f32, curve: &LiftCurve, attack: f32, release: f32) {
        self.held = level.max(self.held - self.fall);
        let target = curve.gain(self.held);
        let coefficient = if target < self.gain { attack } else { release };
        self.gain = flush_tiny(target + coefficient * (self.gain - target));
    }

    /// Forget the sound.
    pub(super) fn reset(&mut self) {
        (self.held, self.gain) = (FLOOR_DB, 0.0);
    }
}
