//! The transfer curve of a compressor: the output level for each input level.
//!
//! The devices use [`knee_reduction`] for each frame. The window paints
//! [`GainCurve`], which uses the same function with the parameter values.

use sounder_core::level::db_to_gain;

use super::{compressor, glue, level_db};
use crate::param::ParamInfo;

/// Give the wanted gain change in dB (0 or less) for a level that is `over` dB
/// over the threshold, with a soft knee of `knee` dB.
#[inline]
pub(super) fn knee_reduction(over: f32, ratio: f32, knee: f32) -> f32 {
    let slope = 1.0 / ratio - 1.0;
    if 2.0 * over <= -knee {
        0.0
    } else if knee > 0.0 && 2.0 * over.abs() <= knee {
        slope * (over + knee / 2.0).powi(2) / (2.0 * knee)
    } else {
        slope * over
    }
}

/// The transfer curve of a compressor for a steady level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GainCurve {
    /// The threshold in dB.
    pub threshold: f32,
    /// The ratio, 1 or more.
    pub ratio: f32,
    /// The width of the soft knee in dB.
    pub knee: f32,
    /// The largest reduction in dB, 0 or more.
    range: f32,
    /// The makeup gain in dB.
    makeup: f32,
    /// The part of the compressed sound from 0 to 1.
    mix: f32,
    soft_clip: bool,
}

/// Give the value of a parameter, or its default if `params` does not have it.
fn value(infos: &[ParamInfo], params: &[f32], index: usize) -> f32 {
    infos[index].clamp(params.get(index).copied().unwrap_or(infos[index].default))
}

impl GainCurve {
    /// Give the curve of a compressor ([`compressor::PARAMS`]).
    pub fn compressor(params: &[f32]) -> Self {
        let value = |index| value(&compressor::PARAMS, params, index);
        Self {
            threshold: value(compressor::THRESHOLD),
            ratio: value(compressor::RATIO),
            knee: value(compressor::KNEE),
            range: f32::INFINITY,
            makeup: value(compressor::MAKEUP),
            mix: value(compressor::MIX),
            soft_clip: false,
        }
    }

    /// Give the curve of a glue compressor ([`glue::PARAMS`]).
    pub fn glue(params: &[f32]) -> Self {
        let value = |index| value(&glue::PARAMS, params, index);
        Self {
            threshold: value(glue::THRESHOLD),
            ratio: glue::ratio(value(glue::RATIO)),
            knee: value(glue::KNEE),
            range: value(glue::RANGE),
            makeup: value(glue::MAKEUP),
            mix: value(glue::MIX),
            soft_clip: value(glue::SOFT_CLIP) >= 0.5,
        }
    }

    /// Give the gain change in dB (0 or less) for a detector level in dB.
    pub fn reduction(&self, level: f32) -> f32 {
        knee_reduction(level - self.threshold, self.ratio, self.knee).max(-self.range)
    }

    /// Give the level in dB of the compressed sound, without the dry sound,
    /// for an input level in dB.
    pub fn wet(&self, level: f32) -> f32 {
        level_db(self.wet_gain(level))
    }

    /// Give the output level in dB for an input level in dB.
    pub fn output(&self, level: f32) -> f32 {
        let dry = db_to_gain(level);
        level_db(dry + (self.wet_gain(level) - dry) * self.mix)
    }

    /// Give the level in dB of the compressed sound for an input level in dB
    /// over the knee, without the limit of the range and without the soft clip.
    pub fn straight(&self, level: f32) -> f32 {
        self.threshold + (level - self.threshold) / self.ratio + self.makeup
    }

    /// Give the ratio with which [`Self::straight`] gives `wet` for `level`: at
    /// least 1, infinite for a `wet` under the threshold.
    pub fn ratio_through(&self, level: f32, wet: f32) -> f32 {
        let left = wet - self.makeup - self.threshold;
        if left <= 0.0 {
            f32::INFINITY
        } else {
            ((level - self.threshold) / left).max(1.0)
        }
    }

    /// Tell if the dry sound is in the output.
    pub fn has_dry(&self) -> bool {
        self.mix < 1.0
    }

    /// Give the compressed level as a linear gain.
    fn wet_gain(&self, level: f32) -> f32 {
        let wet = db_to_gain(level + self.reduction(level) + self.makeup);
        if self.soft_clip {
            glue::soft_clip(wet)
        } else {
            wet
        }
    }
}

#[cfg(test)]
mod tests;
