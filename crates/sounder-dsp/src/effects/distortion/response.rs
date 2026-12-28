//! The curves of a distortion for the window.

use sounder_core::level::db_to_gain;

use super::curve::{Curve, Kind};
use super::params::{
    BAND, COUNT, FilterKind, PARAM_COUNT, PARAMS, SPLIT, STATE_BYPASS, bands_of_value,
};
use crate::effects::crossover::Splits;
use crate::filter::SvfCoefficients;

/// The curves of a distortion for the window, from the coefficients and the
/// formulas that the engine uses. They have the target values, without the ramps.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    splits: Splits,
    values: [f32; PARAM_COUNT],
}

impl Response {
    /// Make the curves for the values `params` (a missing value has its
    /// default) at a sample rate in Hz.
    pub fn new(params: &[f32], rate: f32) -> Self {
        let values = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        let hz = std::array::from_fn(|n| values[SPLIT + n]);
        Self {
            rate,
            splits: Splits::new(hz, bands_of_value(values[COUNT]), rate),
            values,
        }
    }

    /// Give the number of bands that run.
    pub fn bands(&self) -> usize {
        self.splits.hz().len() + 1
    }

    /// Give the frequencies in Hz between the bands, as the engine uses them.
    pub fn splits(&self) -> &[f32] {
        self.splits.hz()
    }

    /// Give the lowest and the highest frequency in Hz of band `n` (from 0)
    /// in the range from 20 Hz to 20 kHz.
    pub fn range(&self, n: usize) -> (f32, f32) {
        let hz = self.splits();
        let low = n.checked_sub(1).and_then(|n| hz.get(n));
        (
            low.copied().unwrap_or(20.0),
            hz.get(n).copied().unwrap_or(20_000.0),
        )
    }

    /// Give the gain of band `n` (from 0) in dB at a frequency in Hz: the
    /// crossover, the filter and the level. The distortion itself has no
    /// gain that depends on the frequency.
    pub fn band_db(&self, n: usize, hz: f32) -> f32 {
        let place = &BAND[n];
        let value = |index: usize| self.values[index];
        let mut power = self.splits.power(n, hz, self.rate);
        // A band that is bypassed has no filter and no level.
        let is_on = value(place.state) != STATE_BYPASS;
        if is_on {
            let damping = 1.0 / value(place.resonance);
            let filter = SvfCoefficients::new(value(place.cutoff), damping, self.rate);
            let [low, band, high] = filter.powers(hz, self.rate);
            power *= match FilterKind::from_value(value(place.filter)) {
                FilterKind::Off => 1.0,
                FilterKind::LowPass => low,
                FilterKind::HighPass => high,
                FilterKind::BandPass => band * f64::from(damping).powi(2),
            };
        }
        let level = if is_on { value(place.level) } else { 0.0 };
        (10.0 * power.max(1e-20).log10()) as f32 + level
    }

    /// Give the curve of band `n` (from 0) with its drive.
    pub fn transfer(&self, n: usize) -> Transfer {
        let place = &BAND[n];
        let value = |index: usize| self.values[index];
        let kind = Kind::from_value(value(place.kind));
        let curve = Curve::new(kind, value(place.shape), value(place.bias));
        let drive = if kind == Kind::Clean {
            1.0
        } else {
            db_to_gain(value(place.drive))
        };
        Transfer { curve, drive }
    }
}

/// The curve of one band with its drive, before the gain that keeps the level.
#[derive(Debug, Clone, Copy)]
pub struct Transfer {
    pub(super) curve: Curve,
    /// The drive as a gain.
    pub drive: f32,
}

impl Transfer {
    /// Give the output for a sample of the band.
    pub fn at(&self, x: f32) -> f32 {
        self.curve.at(x * self.drive)
    }
}
