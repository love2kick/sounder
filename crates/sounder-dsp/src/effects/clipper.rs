//! A clipper: cuts the peaks at a ceiling, with a hard or a soft knee.
//!
//! The clip runs at 2 or 4 times the sample rate (see [`crate::Oversampler2x`]),
//! so its harmonics make less aliasing. The filter back to the sample rate can
//! put a sample over the ceiling: a last cut at the sample rate stops it. Thus
//! no output sample is over the ceiling, at any mix. The true peak between the
//! samples can be higher.
//!
//! The oversampling gives the latency (see [`latency`]). The dry path of the
//! mix has the same delay.

use sounder_core::level::{db_to_gain, gain_to_db};

use super::{FLOOR_DB, Ramps, level_db, mix, time_coefficient};
use crate::approx;
use crate::delay::DelayLine;
use crate::device::Device;
use crate::oversample::{self, Oversampler2x};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the input gain.
pub const GAIN: usize = 0;
/// The parameter index of the ceiling.
pub const CEILING: usize = 1;
/// The parameter index of the knee: 0 is a hard clip, 1 bends from silence on.
pub const KNEE: usize = 2;
/// The parameter index of the oversampling (0 is 2x, 1 is 4x).
pub const OVERSAMPLING: usize = 3;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 4;

/// The parameters of the clipper.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Gain", -12.0, 36.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Ceiling", -24.0, 0.0, -0.3, Unit::Decibels),
    ParamInfo::linear("Knee", 0.0, 1.0, 0.2, Unit::Percent),
    ParamInfo::stepped("Oversampling", &["2x", "4x"], 0),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The time in which the meters fall to 1/e of a peak, in seconds.
const METER_SECONDS: f32 = 0.08;

/// Tell if the values `params` select the 4 times oversampling.
fn is_4x(params: &[f32]) -> bool {
    params.get(OVERSAMPLING).copied().unwrap_or(0.0) >= 0.5
}

/// Give the latency in frames of a clipper with the values `params`.
///
/// One pass of the oversampler delays by 14.5 samples at its lower rate. The
/// clipper adds half a sample (see [`Channel::process`]), so the delay is a
/// whole number of frames: 15 in the 2x mode. In the 4x mode the outer pass
/// takes 14.5 frames and the inner pass 7.5.
pub fn latency(params: &[f32]) -> u32 {
    let outer = oversample::LATENCY as u32;
    if is_4x(params) {
        outer + outer / 2
    } else {
        outer
    }
}

/// Give the clipped value of `x`, where 1 is the ceiling. Below `start` the
/// curve is a straight line, over it the curve bends to 1.
#[inline]
fn shape(x: f32, start: f32) -> f32 {
    let level = x.abs();
    if level <= start {
        return x;
    }
    let room = 1.0 - start;
    // A very short knee is a hard clip: the division has no use there.
    let bent = if room < 1e-3 {
        level.min(1.0)
    } else {
        start + room * approx::tanh_fine((level - start) / room)
    };
    bent.copysign(x)
}

/// Give the output of a clipper with the values `params` for a constant input `x` (linear).
pub fn transfer(params: &[f32], x: f32) -> f32 {
    let value = |i: usize| PARAMS[i].clamp(params.get(i).copied().unwrap_or(PARAMS[i].default));
    let ceiling = db_to_gain(value(CEILING));
    let wet = shape(x * db_to_gain(value(GAIN)) / ceiling, 1.0 - value(KNEE)) * ceiling;
    (x + (wet - x) * value(MIX)).clamp(-ceiling, ceiling)
}

/// One channel of the clipper.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    outer: Oversampler2x,
    inner: Oversampler2x,
    /// The last shaped sample: a delay of one sample at the highest rate.
    held: f32,
}

impl Channel {
    /// Run `part` on the samples between the frames and give one sample.
    ///
    /// The shaped samples wait for one sample at the highest rate: then the
    /// delay of the pass is a whole number of samples of the next lower rate.
    #[inline]
    fn process(&mut self, x: f32, four: bool, mut part: impl FnMut(f32) -> f32) -> f32 {
        let Self { outer, inner, held } = self;
        let mut part = |x| std::mem::replace(held, part(x));
        if four {
            outer.process(x, |x| inner.process(x, &mut part))
        } else {
            outer.process(x, part)
        }
    }
}

/// The values that the parameters give.
#[derive(Debug, Clone, Copy)]
struct Gains {
    /// The gain that brings the ceiling to 1.
    pre: f32,
    ceiling: f32,
    /// The start of the knee, where 1 is the ceiling.
    start: f32,
}

impl Gains {
    fn new(ramps: &Ramps<5>) -> Self {
        let ceiling = db_to_gain(ramps.get(CEILING));
        Self {
            pre: db_to_gain(ramps.get(GAIN)) / ceiling,
            ceiling,
            start: 1.0 - ramps.get(KNEE),
        }
    }
}

/// The clipper.
#[derive(Debug, Clone)]
pub struct Clipper {
    ramps: Ramps<5>,
    gains: Gains,
    four: bool,
    /// Tells that each input so far had the same left and right sample: only
    /// the left channel runs (see [`Overdrive`](super::overdrive::Overdrive)).
    mono: bool,
    channels: [Channel; 2],
    dry: DelayLine,
    /// The peak before the clip, where 1 is the ceiling. It falls slowly.
    hot: f32,
    /// The peak of the input (linear). It falls slowly.
    level: f32,
    fall: f32,
}

impl Clipper {
    /// Make a clipper for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            gains: Gains::new(&ramps),
            ramps,
            four: is_4x(params),
            mono: true,
            channels: [Channel::default(); 2],
            dry: DelayLine::new(latency(params) as usize),
            hot: 0.0,
            level: 0.0,
            fall: time_coefficient(METER_SECONDS, rate),
        }
    }
}

impl Device for Clipper {
    fn at_rest(&self) -> bool {
        // The filters decay to silence, see the saturator.
        true
    }

    fn set_param(&mut self, index: usize, value: f32) {
        // The oversampling is fixed: a change needs a new device (the latency changes).
        if index != OVERSAMPLING {
            self.ramps.set(index, value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.gains = Gains::new(&self.ramps);
        }
        let Gains {
            pre,
            ceiling,
            start,
        } = self.gains;
        self.level = (self.level * self.fall).max(left.abs()).max(right.abs());
        let mut hot = self.hot * self.fall;
        if self.mono && left != right {
            self.mono = false;
            self.channels[1] = self.channels[0];
        }
        let four = self.four;
        let mut clip = |channel: &mut Channel, x: f32| {
            channel.process(x, four, |x| {
                let x = x * pre;
                hot = hot.max(x.abs());
                shape(x, start)
            }) * ceiling
        };
        let [first, second] = &mut self.channels;
        let wet_left = clip(first, left);
        let wet_right = if self.mono {
            wet_left
        } else {
            clip(second, right)
        };
        self.hot = hot;
        let dry = self.dry.process(left, right);
        let (l, r) = mix(dry, (wet_left, wet_right), self.ramps.get(MIX));
        (l.clamp(-ceiling, ceiling), r.clamp(-ceiling, ceiling))
    }

    fn latency(&self) -> u32 {
        self.dry.frames() as u32
    }

    /// The part of the peak that the clip cuts, in dB (0 or less).
    fn gain_reduction(&self) -> f32 {
        if self.hot <= self.gains.start.max(1e-4) {
            return 0.0;
        }
        gain_to_db(shape(self.hot, self.gains.start) / self.hot).min(0.0)
    }

    /// The peak of the input in dB, for the dot on the transfer curve.
    fn display_value(&self) -> f32 {
        if self.level > 0.0 {
            level_db(self.level)
        } else {
            FLOOR_DB
        }
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        self.mono = true;
        self.dry = DelayLine::new(self.dry.frames());
        self.hot = 0.0;
        self.level = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, peak};
    use crate::loudness::LoudnessMeter;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn clipper(changes: &[(usize, f32)]) -> Clipper {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        Clipper::new(RATE, &params)
    }

    fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
            .collect()
    }

    fn run(device: &mut Clipper, input: &[f32]) -> Vec<f32> {
        input.iter().map(|x| device.process(*x, *x).0).collect()
    }

    /// A signal with hard steps, noise and a loud sine: the worst case for the ceiling.
    fn harsh(frames: usize) -> Vec<f32> {
        let mut seed = 7_u32;
        (0..frames)
            .map(|n| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                let square = if (n / 37) % 2 == 0 { 1.5 } else { -1.5 };
                noise + square
            })
            .collect()
    }

    #[test]
    fn no_sample_goes_over_the_ceiling() {
        for over in [0.0, 1.0] {
            for knee in [0.0, 0.5, 1.0] {
                for mix in [0.0, 0.5, 1.0] {
                    let changes = [
                        (GAIN, 12.0),
                        (CEILING, -3.0),
                        (KNEE, knee),
                        (OVERSAMPLING, over),
                        (MIX, mix),
                    ];
                    let mut device = clipper(&changes);
                    let out = run(&mut device, &harsh(20_000));
                    let ceiling = db_to_gain(-3.0);
                    assert!(peak(&out) <= ceiling, "{changes:?}: {}", peak(&out));
                    assert!(peak(&out) > ceiling * 0.9, "{changes:?}");
                }
            }
        }
    }

    #[test]
    fn the_curve_is_a_line_then_bends_to_the_ceiling() {
        let mut params = defaults(&PARAMS);
        params[CEILING] = -6.0;
        params[KNEE] = 0.0;
        let ceiling = db_to_gain(-6.0);
        // Hard: a line to the ceiling, then flat.
        assert!((transfer(&params, 0.4) - 0.4).abs() < 1e-6);
        assert!((transfer(&params, 0.9) - ceiling).abs() < 1e-6);
        assert!((transfer(&params, -3.0) + ceiling).abs() < 1e-6);
        // Soft: no step in the curve, always rising, never over the ceiling.
        for knee in [0.2, 0.6, 1.0] {
            params[KNEE] = knee;
            let curve: Vec<f32> = (0..=400)
                .map(|n| transfer(&params, n as f32 * 0.01))
                .collect();
            assert!(
                curve
                    .windows(2)
                    .all(|w| w[1] > w[0] - 1e-5 && w[1] - w[0] < 0.0101)
            );
            assert!(curve.iter().all(|y| *y <= ceiling));
            // The bend starts at the knee.
            let below = ceiling * (1.0 - knee) * 0.99;
            assert!((transfer(&params, below) - below).abs() < 1e-6);
            assert!(transfer(&params, ceiling) < ceiling * 0.999);
        }
        // The device gives the same level as the curve for a slow signal.
        params[GAIN] = 6.0;
        let mut device = Clipper::new(RATE, &params);
        let out = run(&mut device, &vec![0.3; 2_000]);
        assert!((out[1_999] - transfer(&params, 0.3)).abs() < 1e-4);
    }

    #[test]
    fn dry_and_wet_have_the_same_latency() {
        for over in [0.0, 1.0] {
            // Below the knee the wet path is the input: the mix must not comb.
            let mut wet = clipper(&[(KNEE, 0.0), (OVERSAMPLING, over)]);
            let mut half = clipper(&[(KNEE, 0.0), (OVERSAMPLING, over), (MIX, 0.5)]);
            let mut dry = clipper(&[(OVERSAMPLING, over), (MIX, 0.0)]);
            let delay = dry.latency() as usize;
            assert_eq!(delay, if over > 0.0 { 22 } else { 15 });
            let input = sine(3_000.0, 0.5, 4_000);
            let (wet, half, dry) = (
                run(&mut wet, &input),
                run(&mut half, &input),
                run(&mut dry, &input),
            );
            assert_eq!(dry[delay..], input[..input.len() - delay]);
            for n in 200..4_000 {
                assert!(
                    (wet[n] - input[n - delay]).abs() < 2e-3,
                    "{over} {n} {}",
                    wet[n] - input[n - delay]
                );
                assert!((half[n] - input[n - delay]).abs() < 2e-3, "{over} {n}");
            }
        }
    }

    /// Give the aliasing below 16 kHz against the harmonics in dB, for a
    /// clipped sine of 2999 Hz.
    fn aliasing(out: &[f32]) -> f64 {
        use rustfft::num_complex::Complex;
        let mut bins: Vec<Complex<f64>> = out[4_800..]
            .iter()
            .map(|x| Complex::new(f64::from(*x), 0.0))
            .collect();
        // One second: bin n is n Hz, and the fundamental is a prime number.
        assert_eq!(bins.len(), 48_000);
        rustfft::FftPlanner::new()
            .plan_fft_forward(bins.len())
            .process(&mut bins);
        let (mut harmonics, mut rest) = (0.0, 0.0);
        for (hz, bin) in bins.iter().enumerate().take(16_000).skip(1) {
            if hz % 2_999 == 0 {
                harmonics += bin.norm_sqr();
            } else {
                rest += bin.norm_sqr();
            }
        }
        10.0 * f64::log10(rest / harmonics)
    }

    #[test]
    fn oversampling_gives_less_aliasing() {
        let input: Vec<f32> = (0..52_800_u64)
            .map(|n| {
                let turns = (n * 2_999 % 48_000) as f64 / 48_000.0;
                (0.9 * (std::f64::consts::TAU * turns).sin()) as f32
            })
            .collect();
        let gain = db_to_gain(12.0);
        let ceiling = db_to_gain(-0.3);
        let naive: Vec<f32> = input
            .iter()
            .map(|x| (x * gain).clamp(-ceiling, ceiling))
            .collect();
        let of = |over| {
            aliasing(&run(
                &mut clipper(&[(GAIN, 12.0), (OVERSAMPLING, over)]),
                &input,
            ))
        };
        let (none, two, four) = (aliasing(&naive), of(0.0), of(1.0));
        println!("aliasing: none {none:.1}, 2x {two:.1}, 4x {four:.1} dB");
        assert!(two < none - 6.0, "{none} {two}");
        assert!(four < two - 0.5, "{two} {four}");
    }

    #[test]
    fn the_true_peak_can_be_over_the_ceiling() {
        let mut device = clipper(&[(GAIN, 12.0), (CEILING, -1.0), (KNEE, 0.0)]);
        let out = run(&mut device, &harsh(48_000));
        let loudness = LoudnessMeter::measure(&out, &out, RATE);
        println!(
            "true peak {:.2} dBTP at a ceiling of -1 dB",
            loudness.true_peak
        );
        assert!(loudness.true_peak > -1.0);
    }

    #[test]
    fn meters_show_the_clip_and_the_input_level() {
        let mut device = clipper(&[(GAIN, 6.0), (CEILING, 0.0), (KNEE, 0.0)]);
        run(&mut device, &sine(100.0, 0.25, 4_800));
        assert_eq!(device.gain_reduction(), 0.0);
        run(&mut device, &sine(100.0, 1.0, 4_800));
        assert!(
            (device.gain_reduction() + 6.0).abs() < 0.7,
            "{}",
            device.gain_reduction()
        );
        assert!(
            device.display_value().abs() < 0.7,
            "{}",
            device.display_value()
        );
        run(&mut device, &vec![0.0; 48_000]);
        assert_eq!(device.gain_reduction(), 0.0);
    }

    #[test]
    fn mono_and_stereo_paths_are_the_same_and_decay_to_silence() {
        let input = harsh(4_000);
        let mut mono = clipper(&[(GAIN, 6.0), (OVERSAMPLING, 1.0)]);
        let mut stereo = clipper(&[(GAIN, 6.0), (OVERSAMPLING, 1.0)]);
        for (n, x) in input.iter().enumerate() {
            let a = mono.process(*x, *x);
            // The right side differs from frame 2000 on.
            let b = stereo.process(*x, if n < 2_000 { *x } else { -*x });
            assert_eq!(a.0, b.0);
            if n < 2_000 {
                assert_eq!(a.1, b.1);
            }
        }
        let tail = run(&mut mono, &vec![0.0; 2_000]);
        assert!(peak(&tail[100..]) == 0.0);
        assert!(!has_subnormal(&tail));
    }
}
