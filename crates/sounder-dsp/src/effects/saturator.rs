//! A saturator: a wave shaper with drive, four curves and two times oversampling.
//!
//! The shaper runs at twice the sample rate (see [`crate::Oversampler2x`]), so
//! the harmonics above half the sample rate do not come back as aliasing.
//! The oversampler delays the signal by [`LATENCY`] frames. The dry path of
//! the mix has the same delay.

use sounder_core::level::db_to_gain;

use super::{Ramps, mix};
use crate::delay::DelayLine;
use crate::device::Device;
use crate::oversample::{self, Oversampler2x};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the drive.
pub const DRIVE: usize = 0;
/// The parameter index of the curve.
pub const CURVE: usize = 1;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;

/// The latency of the saturator in frames: the delay of the oversampler.
pub const LATENCY: u32 = oversample::LATENCY as u32;

/// The parameters of the saturator.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Drive", 0.0, 36.0, 6.0, Unit::Decibels),
    ParamInfo::stepped("Curve", &["Soft", "Tape", "Hard", "Fold"], 1),
    ParamInfo::linear("Output", -36.0, 12.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::None),
];

/// Give the shaped sample for a curve step.
fn shape(curve: usize, x: f32) -> f32 {
    match curve {
        0 => x / (1.0 + x.abs()),
        1 => x.tanh(),
        2 => x.clamp(-1.0, 1.0),
        // A sine fold: the peaks fold back instead of a clip.
        _ => (x * std::f32::consts::FRAC_PI_2).sin(),
    }
}

/// The saturator.
#[derive(Debug, Clone)]
pub struct Saturator {
    ramps: Ramps<4>,
    oversamplers: [Oversampler2x; 2],
    dry: DelayLine,
}

impl Saturator {
    /// Make a saturator for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&PARAMS, params, rate),
            oversamplers: [Oversampler2x::new(); 2],
            dry: DelayLine::new(LATENCY as usize),
        }
    }
}

impl Device for Saturator {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let drive = db_to_gain(self.ramps.get(DRIVE));
        let output = db_to_gain(self.ramps.get(OUTPUT));
        let curve = self.ramps.get(CURVE) as usize;
        let mut wet = [left, right];
        for (sample, oversampler) in wet.iter_mut().zip(&mut self.oversamplers) {
            *sample = oversampler.process(*sample, |x| shape(curve, x * drive)) * output;
        }
        let dry = self.dry.process(left, right);
        mix(dry, (wet[0], wet[1]), self.ramps.get(MIX))
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.oversamplers = [Oversampler2x::new(); 2];
        self.dry = DelayLine::new(LATENCY as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, magnitude, peak};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn run(changes: &[(usize, f32)], hz: f32, amplitude: f32) -> Vec<f32> {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        let mut device = Saturator::new(RATE, &params);
        (0..48_000)
            .map(|n| {
                let x = amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
                device.process(x, x).0
            })
            .collect()
    }

    #[test]
    fn drive_makes_odd_harmonics() {
        let out = run(&[(DRIVE, 24.0)], 1_000.0, 0.5);
        let third = magnitude(&out[4_800..], 3_000.0, RATE);
        assert!(third > 0.05, "{third}");
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn hard_curve_stays_near_the_output_level() {
        let out = run(
            &[(DRIVE, 36.0), (CURVE, 2.0), (OUTPUT, -6.0206)],
            100.0,
            0.9,
        );
        // The half-band filter rings a little after the clip edges.
        assert!(peak(&out) < 0.6, "{}", peak(&out));
    }

    #[test]
    fn dry_mix_gives_the_delayed_input() {
        let out = run(&[(MIX, 0.0)], 440.0, 0.5);
        let latency = LATENCY as usize;
        for (n, y) in out.iter().enumerate().skip(1_000).take(100) {
            let x = 0.5 * (std::f32::consts::TAU * 440.0 * (n - latency) as f32 / RATE).sin();
            assert!((y - x).abs() < 1e-5);
        }
    }

    #[test]
    fn small_signal_with_soft_curve_keeps_its_level() {
        // A quiet sine goes through the near-linear part of the curve.
        let out = run(&[(DRIVE, 0.0), (CURVE, 1.0)], 1_000.0, 0.01);
        let level = magnitude(&out[4_800..], 1_000.0, RATE);
        assert!((level - 0.01).abs() < 0.000_5, "{level}");
    }
}
