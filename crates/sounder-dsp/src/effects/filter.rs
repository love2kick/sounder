//! A resonant filter effect: low-pass, high-pass, band-pass or notch.

use super::{Ramps, mix};
use crate::device::Device;
use crate::filter::Svf;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the filter type.
pub const TYPE: usize = 0;
/// The parameter index of the cutoff frequency.
pub const CUTOFF: usize = 1;
/// The parameter index of the resonance.
pub const RESONANCE: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;

/// The parameters of the filter effect.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::stepped("Type", &["Low-pass", "High-pass", "Band-pass", "Notch"], 0),
    ParamInfo::log("Cutoff", 20.0, 20_000.0, 2_000.0, Unit::Hertz),
    ParamInfo::linear("Resonance", 0.0, 1.0, 0.2, Unit::None),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::None),
];

/// The filter effect.
#[derive(Debug, Clone)]
pub struct FilterEffect {
    rate: f32,
    ramps: Ramps<4>,
    filters: [Svf; 2],
}

impl FilterEffect {
    /// Make a filter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            filters: [Svf::new(); 2],
        }
    }
}

impl Device for FilterEffect {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let cutoff = self.ramps.get(CUTOFF);
        let resonance = self.ramps.get(RESONANCE);
        let kind = self.ramps.get(TYPE) as usize;
        let rate = self.rate;
        let mut filter = |side: usize, input: f32| {
            let out = self.filters[side].process_all(input, cutoff, resonance, rate);
            match kind {
                1 => out.high,
                2 => out.band,
                3 => out.low + out.high,
                _ => out.low,
            }
        };
        let wet = (filter(0, left), filter(1, right));
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn reset(&mut self) {
        self.filters = [Svf::new(); 2];
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn gain(kind: f32, hz: f32) -> f32 {
        let mut values = defaults(&PARAMS);
        values[TYPE] = kind;
        values[CUTOFF] = 1_000.0;
        values[RESONANCE] = 0.0;
        let mut filter = FilterEffect::new(RATE, &values);
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let (out, _) = filter.process(input, input);
            if n > 24_000 {
                peak = peak.max(out.abs());
            }
        }
        peak
    }

    #[test]
    fn types_pass_their_band() {
        assert!(gain(0.0, 100.0) > 0.9 && gain(0.0, 10_000.0) < 0.05);
        assert!(gain(1.0, 100.0) < 0.05 && gain(1.0, 10_000.0) > 0.9);
        assert!(gain(2.0, 1_000.0) > gain(2.0, 100.0) * 5.0);
        assert!(gain(3.0, 1_000.0) < 0.05 && gain(3.0, 100.0) > 0.9);
    }
}
