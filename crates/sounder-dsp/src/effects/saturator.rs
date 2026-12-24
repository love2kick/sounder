//! A saturator: a wave shaper with drive, four curves and two times oversampling.
//!
//! The shaper runs at twice the sample rate (see [`crate::Oversampler2x`]), so
//! the harmonics above half the sample rate do not come back as aliasing.
//! The oversampler delays the signal by half a frame less than [`LATENCY`]
//! frames. The dry path of the mix has the same delay ([`DryDelay`]).

use sounder_core::level::db_to_gain;

use super::{Ramps, mix};
use crate::approx;
use crate::device::Device;
use crate::oversample::{self, DryDelay, Oversampler2x};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the drive.
pub const DRIVE: usize = 0;
/// The parameter index of the curve.
pub const CURVE: usize = 1;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;

/// The latency of the saturator in frames: the delay of the oversampler, up to a whole frame.
pub const LATENCY: u32 = oversample::LATENCY as u32;

/// The parameters of the saturator.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Drive", 0.0, 36.0, 6.0, Unit::Decibels),
    ParamInfo::stepped("Curve", &["Soft", "Tape", "Hard", "Fold"], 1),
    ParamInfo::linear("Output", -36.0, 12.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// Give the shaped sample for a curve step.
fn shape(curve: usize, x: f32) -> f32 {
    match curve {
        0 => x / (1.0 + x.abs()),
        1 => approx::tanh_fine(x),
        2 => x.clamp(-1.0, 1.0),
        // A sine fold: the peaks fold back instead of a clip.
        _ => (x * std::f32::consts::FRAC_PI_2).sin(),
    }
}

/// Give the drive and the output as gains.
fn gains(ramps: &Ramps<4>) -> (f32, f32) {
    (db_to_gain(ramps.get(DRIVE)), db_to_gain(ramps.get(OUTPUT)))
}

/// The saturator.
#[derive(Debug, Clone)]
pub struct Saturator {
    ramps: Ramps<4>,
    /// The drive and the output as gains, made again when a parameter moves.
    gains: (f32, f32),
    /// Tells that each input so far had the same left and right sample: only
    /// the left oversampler runs (see [`Overdrive`](super::overdrive::Overdrive)).
    mono: bool,
    oversamplers: [Oversampler2x; 2],
    dry: DryDelay,
}

impl Saturator {
    /// Make a saturator for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            gains: gains(&ramps),
            mono: true,
            ramps,
            oversamplers: [Oversampler2x::new(); 2],
            dry: DryDelay::new(),
        }
    }
}

impl Device for Saturator {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        // A mono input runs only the left oversampler.
        let used = if self.mono { 1 } else { 2 };
        self.ramps.is_idle()
            && self.oversamplers[..used]
                .iter()
                .all(Oversampler2x::is_clear)
            && self.dry.is_clear()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.gains = gains(&self.ramps);
        }
        let (drive, output) = self.gains;
        let curve = self.ramps.get(CURVE) as usize;
        if self.mono && left != right {
            self.mono = false;
            self.oversamplers[1] = self.oversamplers[0];
        }
        let wet = if self.mono {
            let sample = self.oversamplers[0].process(left, |x| shape(curve, x * drive)) * output;
            [sample, sample]
        } else {
            let mut wet = [left, right];
            for (sample, oversampler) in wet.iter_mut().zip(&mut self.oversamplers) {
                *sample = oversampler.process(*sample, |x| shape(curve, x * drive)) * output;
            }
            wet
        };
        let amount = self.ramps.get(MIX);
        let dry = self.dry.process(left, right, amount);
        mix(dry, (wet[0], wet[1]), amount)
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.oversamplers = [Oversampler2x::new(); 2];
        self.mono = true;
        self.dry.reset();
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

    /// A quiet sine through the tape curve is nearly the input: at each mix
    /// the level stays, so the two paths do not cancel.
    #[test]
    fn each_mix_keeps_the_level_of_the_high_frequencies() {
        for hz in [1_000.0, 10_000.0, 14_000.0] {
            let level = |mix: f32| {
                let out = run(&[(DRIVE, 0.0), (MIX, mix)], hz, 0.01);
                magnitude(&out[4_800..], hz, RATE)
            };
            let (dry, wet) = (level(0.0), level(1.0));
            for mix in [0.25, 0.5, 0.75] {
                let expected = dry + (wet - dry) * mix;
                let ratio = level(mix) / expected;
                assert!((ratio - 1.0).abs() < 0.002, "{hz} Hz, {mix}: {ratio}");
            }
        }
    }

    #[test]
    fn dry_mix_gives_the_delayed_input() {
        let out = run(&[(MIX, 0.0)], 440.0, 0.5);
        // The delay of the oversampler: half a frame less than the latency.
        let delay = LATENCY as f32 - 0.5;
        for (n, y) in out.iter().enumerate().skip(1_000).take(100) {
            let x = 0.5 * (std::f32::consts::TAU * 440.0 * (n as f32 - delay) / RATE).sin();
            assert!((y - x).abs() < 1e-3, "frame {n}: {y} {x}");
        }
    }

    #[test]
    fn small_signal_with_soft_curve_keeps_its_level() {
        // A quiet sine goes through the near-linear part of the curve.
        let out = run(&[(DRIVE, 0.0), (CURVE, 1.0)], 1_000.0, 0.01);
        let level = magnitude(&out[4_800..], 1_000.0, RATE);
        assert!((level - 0.01).abs() < 0.000_5, "{level}");
    }

    /// A mono input runs one oversampler with the samples of two.
    #[test]
    fn a_mono_input_gives_the_samples_of_the_two_channel_path() {
        let params = defaults(&PARAMS);
        let mut mono = Saturator::new(RATE, &params);
        let mut stereo = Saturator::new(RATE, &params);
        for n in 0..4_800 {
            let x = 0.7 * (std::f32::consts::TAU * 330.0 * n as f32 / RATE).sin();
            let (left, right) = mono.process(x, x);
            assert_eq!(left, right);
            assert_eq!(left, stereo.process(x, 0.1).0, "frame {n}");
        }
    }
}
