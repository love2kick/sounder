//! An overdrive: a band-pass before an asymmetric tube-like curve, then a tone filter.
//!
//! The band-pass sets which part of the spectrum gets the drive. The curve
//! is asymmetric, so it makes even harmonics too. A DC blocker removes the
//! offset that the asymmetry makes. The curve runs at twice the sample rate
//! (see [`crate::Oversampler2x`]): the device has a latency of [`LATENCY`] frames.
//! The dry path of the mix has the delay of the oversampler ([`DryDelay`]).

use sounder_core::level::db_to_gain;

use super::{OnePole, Ramps, mix};
use crate::approx;
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::{self, DryDelay, Oversampler2x};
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

/// The latency of the overdrive in frames: the delay of the oversampler, up to a whole frame.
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
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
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

impl Channel {
    /// Tell if all filters hold silence.
    fn is_clear(&self) -> bool {
        self.low_cut.is_clear()
            && self.high_cut.is_clear()
            && self.tone.is_clear()
            && self.dc.is_clear()
            && self.oversampler.is_clear()
    }
}

/// The overdrive.
#[derive(Debug, Clone)]
pub struct Overdrive {
    rate: f32,
    ramps: Ramps<6>,
    channels: [Channel; 2],
    coefficients: [SvfCoefficients; 3],
    dc: f32,
    /// The drive and the output as gains, made again when a parameter moves.
    gains: (f32, f32),
    /// Tells that each input so far had the same left and right sample: the
    /// right channel state is then the left one, and only the left one runs.
    mono: bool,
    dry: DryDelay,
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
            gains: (1.0, 1.0),
            mono: true,
            dry: DryDelay::new(),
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
        self.gains = (
            db_to_gain(self.ramps.get(DRIVE)),
            db_to_gain(self.ramps.get(OUTPUT)),
        );
    }
}

/// Give the asymmetric curve of a sample. Silence gives 0.
pub(super) fn curve(x: f32) -> f32 {
    // The same approximation for the offset, so silence stays exact silence.
    approx::tanh_fine(x + BIAS) - approx::tanh_fine(BIAS)
}

impl Device for Overdrive {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        // A mono input runs only the left channel.
        let used = if self.mono { 1 } else { 2 };
        self.ramps.is_idle()
            && self.channels[..used].iter().all(Channel::is_clear)
            && self.dry.is_clear()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.update_filters();
        }
        let (drive, output) = self.gains;
        let [low, high, tone] = self.coefficients;
        let dc = self.dc;
        let run = |channel: &mut Channel, sample: f32| {
            let band = channel.low_cut.process_with(sample, &low).high;
            let band = channel.high_cut.process_with(band, &high).low;
            let driven = channel.oversampler.process(band, |x| curve(x * drive));
            let driven = channel.dc.high(driven, dc);
            channel.tone.process_with(driven, &tone).low * output
        };
        if self.mono && left != right {
            // The first stereo input: the right state starts as a copy of the left one.
            self.mono = false;
            self.channels[1] = self.channels[0];
        }
        let wet = if self.mono {
            // A mono input (most synth tracks): both channels give the same samples.
            let sample = run(&mut self.channels[0], left);
            (sample, sample)
        } else {
            let [first, second] = &mut self.channels;
            (run(first, left), run(second, right))
        };
        let amount = self.ramps.get(MIX);
        let dry = self.dry.process(left, right, amount);
        mix(dry, wet, amount)
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        self.mono = true;
        self.dry.reset();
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

    /// A mono input runs one channel: the left output must be the same as
    /// with a different right input, where both channels run.
    #[test]
    fn a_mono_input_gives_the_samples_of_the_two_channel_path() {
        let params = defaults(&PARAMS);
        let mut mono = Overdrive::new(RATE, &params);
        let mut stereo = Overdrive::new(RATE, &params);
        for n in 0..9_600 {
            let x = 0.6 * (std::f32::consts::TAU * 220.0 * n as f32 / RATE).sin();
            let (left, right) = mono.process(x, x);
            assert_eq!(left, right);
            assert_eq!(left, stereo.process(x, -0.5 * x).0, "frame {n}");
        }
        // The first stereo input: the right channel goes on from the left state.
        for n in 0..100 {
            let x = 0.01 * n as f32;
            let (left, _) = mono.process(x, -x);
            assert_eq!(left, stereo.process(x, 0.5).0, "stereo frame {n}");
        }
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

    /// The dry path has the delay of the oversampler: 14.5 frames.
    #[test]
    fn the_dry_path_has_the_delay_of_the_curve() {
        let out = run(&[(MIX, 0.0)], 10_000.0, 0.5);
        let delay = LATENCY as f64 - 0.5;
        for (n, y) in out.iter().enumerate().skip(1_000).take(100) {
            let x = 0.5 * (std::f64::consts::TAU * 10_000.0 * (n as f64 - delay) / 48_000.0).sin();
            assert!((f64::from(*y) - x).abs() < 0.005, "frame {n}: {y} {x}");
        }
    }

    #[test]
    fn silence_stays_silent() {
        assert!(run(&[], 100.0, 0.0).iter().all(|x| *x == 0.0));
    }
}
