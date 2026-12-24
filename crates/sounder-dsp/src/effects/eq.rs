//! A four-band equalizer: low shelf, two peak bands and high shelf.

use sounder_core::level::db_to_gain;

use super::Ramps;
use super::biquad::{Biquad, BiquadShape};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The quality of the shelf bands (a flat shelf without a peak).
const SHELF_Q: f32 = 0.707;

/// The parameter index of the low shelf frequency.
pub const LOW_FREQ: usize = 0;
/// The parameter index of the low shelf gain.
pub const LOW_GAIN: usize = 1;
/// The parameter index of the frequency of peak band 1.
pub const MID1_FREQ: usize = 2;
/// The parameter index of the gain of peak band 1.
pub const MID1_GAIN: usize = 3;
/// The parameter index of the quality of peak band 1.
pub const MID1_Q: usize = 4;
/// The parameter index of the frequency of peak band 2.
pub const MID2_FREQ: usize = 5;
/// The parameter index of the gain of peak band 2.
pub const MID2_GAIN: usize = 6;
/// The parameter index of the quality of peak band 2.
pub const MID2_Q: usize = 7;
/// The parameter index of the high shelf frequency.
pub const HIGH_FREQ: usize = 8;
/// The parameter index of the high shelf gain.
pub const HIGH_GAIN: usize = 9;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 10;

/// The parameters of the equalizer.
pub static PARAMS: [ParamInfo; 11] = [
    ParamInfo::log("Low freq", 20.0, 1_000.0, 100.0, Unit::Hertz),
    ParamInfo::linear("Low gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 1 freq", 50.0, 10_000.0, 500.0, Unit::Hertz),
    ParamInfo::linear("Mid 1 gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 1 Q", 0.3, 8.0, 1.0, Unit::None),
    ParamInfo::log("Mid 2 freq", 200.0, 16_000.0, 3_000.0, Unit::Hertz),
    ParamInfo::linear("Mid 2 gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::log("Mid 2 Q", 0.3, 8.0, 1.0, Unit::None),
    ParamInfo::log("High freq", 1_000.0, 20_000.0, 8_000.0, Unit::Hertz),
    ParamInfo::linear("High gain", -18.0, 18.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Output", -18.0, 18.0, 0.0, Unit::Decibels),
];

/// The equalizer.
#[derive(Debug, Clone)]
pub struct Eq {
    rate: f32,
    ramps: Ramps<11>,
    bands: [Biquad; 4],
    /// The output gain as a factor, from the output value in dB.
    output: f32,
}

impl Eq {
    /// Make an equalizer for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut eq = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            bands: [Biquad::new(); 4],
            output: 1.0,
        };
        eq.update_bands();
        eq
    }

    /// Calculate the coefficients of all bands from the current values.
    fn update_bands(&mut self) {
        self.output = db_to_gain(self.ramps.get(OUTPUT));
        let r = &self.ramps;
        let rate = self.rate;
        let [low, mid1, mid2, high] = &mut self.bands;
        low.set(
            BiquadShape::LowShelf,
            r.get(LOW_FREQ),
            SHELF_Q,
            r.get(LOW_GAIN),
            rate,
        );
        mid1.set(
            BiquadShape::Peak,
            r.get(MID1_FREQ),
            r.get(MID1_Q),
            r.get(MID1_GAIN),
            rate,
        );
        mid2.set(
            BiquadShape::Peak,
            r.get(MID2_FREQ),
            r.get(MID2_Q),
            r.get(MID2_GAIN),
            rate,
        );
        high.set(
            BiquadShape::HighShelf,
            r.get(HIGH_FREQ),
            SHELF_Q,
            r.get(HIGH_GAIN),
            rate,
        );
    }
}

/// Give the gain of an equalizer with the values `params` in dB at a frequency in Hz.
///
/// The user interface draws the curve with it. It uses the target values, without the ramps.
pub fn response_db(params: &[f32], hz: f32, rate: f32) -> f32 {
    let value = |index: usize| {
        PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
    };
    let bands = [
        (BiquadShape::LowShelf, LOW_FREQ, None, LOW_GAIN),
        (BiquadShape::Peak, MID1_FREQ, Some(MID1_Q), MID1_GAIN),
        (BiquadShape::Peak, MID2_FREQ, Some(MID2_Q), MID2_GAIN),
        (BiquadShape::HighShelf, HIGH_FREQ, None, HIGH_GAIN),
    ];
    let mut total = value(OUTPUT);
    for (shape, freq, q, gain) in bands {
        let mut band = Biquad::new();
        band.set(
            shape,
            value(freq),
            q.map_or(SHELF_Q, value),
            value(gain),
            rate,
        );
        total += band.response_db(hz, rate);
    }
    total
}

impl Device for Eq {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        self.ramps.is_idle() && self.bands.iter().all(Biquad::is_clear)
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && index == OUTPUT {
            self.output = db_to_gain(self.ramps.get(OUTPUT));
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.update_bands();
        }
        let mut frame = (left, right);
        for band in &mut self.bands {
            frame = band.process(frame.0, frame.1);
        }
        (frame.0 * self.output, frame.1 * self.output)
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            band.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn gain_db(eq: &mut Eq, hz: f32) -> f32 {
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let (output, _) = eq.process(input, input);
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        20.0 * peak.log10()
    }

    #[test]
    fn flat_settings_pass_signal() {
        let mut eq = Eq::new(RATE, &defaults(&PARAMS));
        for hz in [50.0, 1_000.0, 12_000.0] {
            assert!(gain_db(&mut eq, hz).abs() < 0.1, "{hz} Hz");
        }
    }

    #[test]
    fn peak_band_boosts_after_ramp() {
        let mut eq = Eq::new(RATE, &defaults(&PARAMS));
        eq.set_param(MID1_FREQ, 1_000.0);
        eq.set_param(MID1_GAIN, 12.0);
        assert!((gain_db(&mut eq, 1_000.0) - 12.0).abs() < 0.3);
    }

    #[test]
    fn response_follows_bands_and_output() {
        let mut values = defaults(&PARAMS);
        values[MID1_FREQ] = 1_000.0;
        values[MID1_GAIN] = 12.0;
        values[OUTPUT] = -3.0;
        assert!((response_db(&values, 1_000.0, RATE) - 9.0).abs() < 0.3);
        assert!((response_db(&values, 30.0, RATE) + 3.0).abs() < 0.3);
        let mut eq = Eq::new(RATE, &values);
        assert!((gain_db(&mut eq, 2_500.0) - response_db(&values, 2_500.0, RATE)).abs() < 0.2);
    }

    #[test]
    fn output_gain_applies() {
        let mut values = defaults(&PARAMS);
        values[OUTPUT] = -6.0;
        let mut eq = Eq::new(RATE, &values);
        assert!((gain_db(&mut eq, 1_000.0) + 6.0).abs() < 0.1);
    }
}
