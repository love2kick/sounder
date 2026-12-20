//! A three-band compressor with Linkwitz-Riley crossovers.
//!
//! Two crossovers of the fourth order (two Butterworth sections in a row)
//! split the signal into low, mid and high bands. The low band also goes
//! through the all-pass of the second crossover, so the three bands add up
//! to a flat response when no band compresses. Each band has its own
//! threshold, ratio and gain. The attack and the release are the same for
//! all bands. The detector of each band uses the louder side.

use std::f32::consts::SQRT_2;

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, time_coefficient};
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the low and mid crossover frequency.
pub const LOW_SPLIT: usize = 0;
/// The parameter index of the mid and high crossover frequency.
pub const HIGH_SPLIT: usize = 1;
/// The parameter index of the low band threshold. The ratio and the gain follow it.
pub const LOW: usize = 2;
/// The parameter index of the mid band threshold. The ratio and the gain follow it.
pub const MID: usize = 5;
/// The parameter index of the high band threshold. The ratio and the gain follow it.
pub const HIGH: usize = 8;
/// The parameter index of the attack time.
pub const ATTACK: usize = 11;
/// The parameter index of the release time.
pub const RELEASE: usize = 12;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 13;

/// The offsets of the ratio and the gain from the threshold of a band.
const RATIO: usize = 1;
const GAIN: usize = 2;

/// The parameters of the multiband compressor.
pub static PARAMS: [ParamInfo; 14] = [
    ParamInfo::log("Low split", 60.0, 1_000.0, 200.0, Unit::Hertz),
    ParamInfo::log("High split", 1_000.0, 12_000.0, 3_000.0, Unit::Hertz),
    ParamInfo::linear("Low threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("Low ratio", 1.0, 20.0, 3.0, Unit::None),
    ParamInfo::linear("Low gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Mid threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("Mid ratio", 1.0, 20.0, 3.0, Unit::None),
    ParamInfo::linear("Mid gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("High threshold", -60.0, 0.0, -24.0, Unit::Decibels),
    ParamInfo::log("High ratio", 1.0, 20.0, 3.0, Unit::None),
    ParamInfo::linear("High gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::log("Attack", 0.000_1, 0.1, 0.005, Unit::Seconds),
    ParamInfo::log("Release", 0.01, 2.0, 0.15, Unit::Seconds),
    ParamInfo::linear("Output", -24.0, 24.0, 0.0, Unit::Decibels),
];

/// The first parameter index of each band.
const BANDS: [usize; 3] = [LOW, MID, HIGH];

/// The crossover filters of one channel.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Crossover {
    low: [Svf; 2],
    rest: [Svf; 2],
    mid: [Svf; 2],
    high: [Svf; 2],
    all_pass: Svf,
}

impl Crossover {
    /// Split one sample into the low, mid and high bands.
    pub(crate) fn split(
        &mut self,
        x: f32,
        first: &SvfCoefficients,
        second: &SvfCoefficients,
    ) -> [f32; 3] {
        let low = self.low[0].process_with(x, first).low;
        let low = self.low[1].process_with(low, first).low;
        let rest = self.rest[0].process_with(x, first).high;
        let rest = self.rest[1].process_with(rest, first).high;
        let mid = self.mid[0].process_with(rest, second).low;
        let mid = self.mid[1].process_with(mid, second).low;
        let high = self.high[0].process_with(rest, second).high;
        let high = self.high[1].process_with(high, second).high;
        // The all-pass of the second crossover: input - 2 k band.
        let band = self.all_pass.process_with(low, second).band;
        [low - 2.0 * second.k * band, mid, high]
    }
}

/// The multiband compressor.
#[derive(Debug, Clone)]
pub struct Multiband {
    rate: f32,
    ramps: Ramps<14>,
    crossovers: [Crossover; 2],
    first: SvfCoefficients,
    second: SvfCoefficients,
    /// The reduction of each band in dB, 0 or less.
    reduction: [f32; 3],
    attack: f32,
    release: f32,
}

impl Multiband {
    /// Make a multiband compressor for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let mut device = Self {
            rate,
            first: SvfCoefficients::new(ramps.get(LOW_SPLIT), SQRT_2, rate),
            second: SvfCoefficients::new(ramps.get(HIGH_SPLIT), SQRT_2, rate),
            ramps,
            crossovers: [Crossover::default(); 2],
            reduction: [0.0; 3],
            attack: 0.0,
            release: 0.0,
        };
        device.update_times();
        device
    }

    fn update_times(&mut self) {
        self.attack = time_coefficient(self.ramps.target(ATTACK), self.rate);
        self.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
    }

    /// Give the wanted reduction in dB of band `band` for a level in dB (hard knee).
    fn target(&self, band: usize, level: f32) -> f32 {
        let first = BANDS[band];
        let over = level - self.ramps.get(first);
        let ratio = self.ramps.get(first + RATIO);
        if over > 0.0 {
            (1.0 / ratio - 1.0) * over
        } else {
            0.0
        }
    }
}

impl Device for Multiband {
    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.first = SvfCoefficients::new(self.ramps.get(LOW_SPLIT), SQRT_2, self.rate);
            self.second = SvfCoefficients::new(self.ramps.get(HIGH_SPLIT), SQRT_2, self.rate);
        }
        let bands_left = self.crossovers[0].split(left, &self.first, &self.second);
        let bands_right = self.crossovers[1].split(right, &self.first, &self.second);
        let mut out = (0.0, 0.0);
        for band in 0..3 {
            let (l, r) = (bands_left[band], bands_right[band]);
            let target = self.target(band, level_db(l.abs().max(r.abs())));
            let current = self.reduction[band];
            let coefficient = if target < current {
                self.attack
            } else {
                self.release
            };
            self.reduction[band] = target + coefficient * (current - target);
            let gain = db_to_gain(self.reduction[band] + self.ramps.get(BANDS[band] + GAIN));
            out.0 += l * gain;
            out.1 += r * gain;
        }
        let output = db_to_gain(self.ramps.get(OUTPUT));
        (out.0 * output, out.1 * output)
    }

    fn gain_reduction(&self) -> f32 {
        self.reduction.into_iter().fold(0.0, f32::min)
    }

    fn reset(&mut self) {
        self.crossovers = [Crossover::default(); 2];
        self.reduction = [0.0; 3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, magnitude};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn multiband(changes: &[(usize, f32)]) -> Multiband {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        Multiband::new(RATE, &params)
    }

    /// Give the output amplitude of a sine at `hz` with an input amplitude `amplitude`.
    fn response(device: &mut Multiband, hz: f32, amplitude: f32) -> f32 {
        let input: Vec<f32> = (0..96_000)
            .map(|n| amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
            .collect();
        let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
        assert!(!has_subnormal(&out));
        magnitude(&out[48_000..], hz, RATE) / amplitude
    }

    #[test]
    fn bands_add_up_to_a_flat_response() {
        let no_compression = [(LOW + RATIO, 1.0), (MID + RATIO, 1.0), (HIGH + RATIO, 1.0)];
        for hz in [50.0, 200.0, 700.0, 3_000.0, 10_000.0] {
            let gain = response(&mut multiband(&no_compression), hz, 0.5);
            assert!((gain - 1.0).abs() < 0.012, "{hz} Hz: {gain}");
        }
    }

    #[test]
    fn loud_low_band_is_compressed_and_high_band_is_not() {
        let changes = [(LOW, -30.0), (LOW + RATIO, 10.0), (HIGH, -30.0)];
        let low = response(&mut multiband(&changes), 60.0, 0.5);
        assert!(low < 0.2, "{low}");
        let mut quiet = multiband(&changes);
        let high = response(&mut quiet, 8_000.0, 0.01);
        assert!((high - 1.0).abs() < 0.02, "{high}");
    }

    #[test]
    fn band_gain_lifts_only_its_band() {
        let changes = [
            (LOW + RATIO, 1.0),
            (MID + RATIO, 1.0),
            (HIGH + RATIO, 1.0),
            (HIGH + GAIN, 6.0206),
        ];
        assert!((response(&mut multiband(&changes), 12_000.0, 0.1) - 2.0).abs() < 0.05);
        assert!((response(&mut multiband(&changes), 60.0, 0.1) - 1.0).abs() < 0.02);
    }
}
