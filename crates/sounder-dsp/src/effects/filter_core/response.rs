//! The gain of a filter over the frequency, for the window. It comes from the
//! formulas and the coefficients of the filters that play.

use super::{TYPES, kind};
use crate::filter::kind::formant_vowel;
use crate::filter::{CombCoefficients, FilterKind, Formant, StackedSvf};
use crate::param::ParamInfo;

/// The level of silence in dB.
const SILENCE: f64 = 1e-12;

/// The values of a filter that give its curve. The drive is not in it: it changes
/// with the level of the sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    /// The step of the type.
    pub kind: f32,
    /// The step of the slope.
    pub slope: f32,
    /// The cutoff in Hz.
    pub cutoff: f32,
    /// The resonance from 0 to 1.
    pub resonance: f32,
    /// The part of the wet sound from 0 to 1.
    pub mix: f32,
}

impl Shape {
    /// Take the values of a device with the parameters `infos` from its values `params` (a
    /// missing value has its default). `indices` has the type, the slope, the cutoff, the
    /// resonance and the mix.
    pub(in crate::effects) fn of(infos: &[ParamInfo], params: &[f32], indices: [usize; 5]) -> Self {
        let [kind, slope, cutoff, resonance, mix] = indices.map(|index| {
            let info = &infos[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        });
        Self {
            kind,
            slope,
            cutoff,
            resonance,
            mix,
        }
    }

    /// Tell if the type is the one with the vowels.
    pub fn is_vowel(&self) -> bool {
        kind(self.kind, 0.0) == FilterKind::Formant
    }

    /// Tell if the slope changes the filter.
    pub fn has_slope(&self) -> bool {
        matches!(kind(self.kind, 0.0), FilterKind::Svf(..))
    }

    /// Give the cutoff in Hz at which a filter with the type "Vowel" has the vowel `n` (0 is A, 4 is U).
    pub fn vowel_hz(n: usize) -> f32 {
        20.0 * 1_000.0_f32.powf(n as f32 / 4.0)
    }

    /// Give the gain of the device in dB at `hz` for a sample rate in Hz.
    pub fn db(&self, hz: f32, rate: f32) -> f32 {
        debug_assert!((self.kind as usize) < TYPES.len());
        let (cutoff, resonance) = (self.cutoff, self.resonance);
        let wet = match kind(self.kind, self.slope) {
            FilterKind::Comb(negative) => {
                CombCoefficients::new(cutoff, resonance, negative, 0.0, rate).response(hz, rate)
            }
            FilterKind::Formant => {
                Formant::response(hz, formant_vowel(cutoff), resonance, 1.0, rate)
            }
            FilterKind::Svf(tap, is_steep) => {
                StackedSvf::response(tap, is_steep, hz, cutoff, resonance, rate)
            }
            _ => (1.0, 0.0),
        };
        // The dry sound is 1 + 0j.
        let mix = f64::from(self.mix);
        let sum = (1.0 + (wet.0 - 1.0) * mix, wet.1 * mix);
        (10.0 * (sum.0 * sum.0 + sum.1 * sum.1).max(SILENCE).log10()) as f32
    }
}
