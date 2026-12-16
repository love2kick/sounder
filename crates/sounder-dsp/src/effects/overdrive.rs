//! An overdrive: a band-pass before an asymmetric tube-like curve, then a tone filter.
//!
//! The band-pass sets which part of the spectrum gets the drive. The curve
//! is asymmetric, so it makes even harmonics too. A DC blocker removes the
//! offset that the asymmetry makes. The curve runs at twice the sample rate
//! (see [`crate::Oversampler2x`]): the device has a latency of [`LATENCY`] frames.

use sounder_core::level::db_to_gain;

use super::{OnePole, Ramps, mix};
use crate::delay::DelayLine;
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::{self, Oversampler2x};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the low edge of the band-pass.
pub const LOW: usize = 0;
/// The parameter index of the high edge of the band-pass.
pub const HIGH: usize = 1;
/// The parameter index of the drive.
pub const DRIVE: usize = 2;
/// The parameter index of the tone (the cutoff of the low-pass after the curve).
pub const TONE: usize = 3;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 4;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 5;

/// The latency of the overdrive in frames: the delay of the oversampler.
pub const LATENCY: u32 = oversample::LATENCY as u32;

/// The bias that makes the curve asymmetric.
const BIAS: f32 = 0.3;

/// The cutoff of the DC blocker in Hz.
const DC_CUTOFF: f32 = 10.0;

/// The parameters of the overdrive.
pub static PARAMS: [ParamInfo; 6] = [
    ParamInfo::log("Low", 20.0, 2_000.0, 80.0, Unit::Hertz),
    ParamInfo::log("High", 500.0, 20_000.0, 6_000.0, Unit::Hertz),
    ParamInfo::linear("Drive", 0.0, 40.0, 18.0, Unit::Decibels),
    ParamInfo::log("Tone", 500.0, 16_000.0, 4_000.0, Unit::Hertz),
    ParamInfo::linear("Output", -36.0, 12.0, -6.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::None),
];

/// The filters of one channel.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    low_cut: Svf,
    high_cut: Svf,
    tone: Svf,
    dc: OnePole,
    oversampler: Oversampler2x,
}

/// The overdrive.
#[derive(Debug, Clone)]
pub struct Overdrive {
    rate: f32,
    ramps: Ramps<6>,
    channels: [Channel; 2],
    coefficients: [SvfCoefficients; 3],
    dc: f32,
    dry: DelayLine,
}

impl Overdrive {
    /// Make an overdrive for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            channels: [Channel::default(); 2],
            coefficients: [SvfCoefficients::new(1_000.0, 2.0, rate); 3],
            dc: OnePole::coefficient(DC_CUTOFF, rate),
            dry: DelayLine::new(LATENCY as usize),
        };
        device.update_filters();
        device
    }

    fn update_filters(&mut self) {
        // Damping 2 (Q 0.5): gentle edges without a peak.
        let make = |hz| SvfCoefficients::new(hz, 2.0, self.rate);
        self.coefficients = [
            make(self.ramps.get(LOW)),
            make(self.ramps.get(HIGH)),
            make(self.ramps.get(TONE)),
        ];
    }
}

/// Give the asymmetric curve of a sample. Silence gives 0.
fn curve(x: f32) -> f32 {
    (x + BIAS).tanh() - BIAS.tanh()
}

impl Device for Overdrive {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.update_filters();
        }
        let drive = db_to_gain(self.ramps.get(DRIVE));
        let output = db_to_gain(self.ramps.get(OUTPUT));
        let [low, high, tone] = self.coefficients;
        let mut wet = [left, right];
        for (sample, channel) in wet.iter_mut().zip(&mut self.channels) {
            let band = channel.low_cut.process_with(*sample, &low).high;
            let band = channel.high_cut.process_with(band, &high).low;
            let driven = channel.oversampler.process(band, |x| curve(x * drive));
            let driven = channel.dc.high(driven, self.dc);
            *sample = channel.tone.process_with(driven, &tone).low * output;
        }
        let dry = self.dry.process(left, right);
        mix(dry, (wet[0], wet[1]), self.ramps.get(MIX))
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        self.dry = DelayLine::new(LATENCY as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, magnitude, rms};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn run(changes: &[(usize, f32)], hz: f32, amplitude: f32) -> Vec<f32> {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = Overdrive::new(RATE, &params);
        (0..48_000)
            .map(|n| {
                let x = amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
                device.process(x, x).0
            })
            .collect()
    }

    #[test]
    fn asymmetric_curve_makes_even_harmonics_and_no_dc() {
        let out = run(&[], 500.0, 0.5);
        assert!(magnitude(&out[9_600..], 1_000.0, RATE) > 0.01);
        let mean: f32 = out[9_600..].iter().sum::<f32>() / out[9_600..].len() as f32;
        assert!(mean.abs() < 1e-3, "{mean}");
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn band_pass_keeps_low_frequencies_out_of_the_drive() {
        let low = rms(&run(&[(LOW, 1_000.0)], 40.0, 0.5)[9_600..]);
        let mid = rms(&run(&[(LOW, 1_000.0)], 2_000.0, 0.5)[9_600..]);
        assert!(low < mid * 0.2, "{low} {mid}");
    }

    #[test]
    fn silence_stays_silent() {
        assert!(run(&[], 100.0, 0.0).iter().all(|x| *x == 0.0));
    }
}
