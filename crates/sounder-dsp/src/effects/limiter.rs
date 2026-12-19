//! A lookahead peak limiter: no sample goes above the ceiling.
//!
//! The limiter delays the audio by the lookahead. For each frame it finds the
//! gain that keeps the frame below the ceiling. The smallest of these gains
//! over the lookahead window, smoothed by a moving average of the same
//! length, gives a gain that is down to the needed value when the peak
//! arrives. After the peak the gain comes back with the release time. The
//! lookahead is the latency of the device and is fixed when the device is made.
//!
//! In the true-peak mode the limiter finds the peaks between the samples with
//! the 4 times oversampling of the loudness meter (BS.1770), so the true peak
//! of the output stays under the ceiling, not only the sample peak. The mode
//! adds the delay of the oversampling filter to the latency.

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, time_coefficient};
use crate::delay::{DelayLine, wrap_next};
use crate::device::Device;
use crate::loudness::{StereoTruePeak, TRUE_PEAK_DELAY};
use crate::param::{ParamInfo, Unit};

/// The parameter index of the input gain.
pub const GAIN: usize = 0;
/// The parameter index of the ceiling.
pub const CEILING: usize = 1;
/// The parameter index of the release time.
pub const RELEASE: usize = 2;
/// The parameter index of the lookahead time.
pub const LOOKAHEAD: usize = 3;
/// The parameter index of the true-peak mode (0 off, 1 on).
pub const TRUE_PEAK: usize = 4;

/// The parameters of the limiter.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Gain", 0.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Ceiling", -24.0, 0.0, -0.3, Unit::Decibels),
    ParamInfo::log("Release", 0.001, 1.0, 0.05, Unit::Seconds),
    ParamInfo::linear("Lookahead", 0.0005, 0.01, 0.0015, Unit::Seconds),
    ParamInfo::stepped("True peak", &["Off", "On"], 0),
];

/// Tell if the values `params` turn the true-peak mode on.
pub fn true_peak_on(params: &[f32]) -> bool {
    params.get(TRUE_PEAK).copied().unwrap_or(0.0) >= 0.5
}

/// Give the latency in frames of a limiter with the values `params` at a sample rate in Hz.
pub fn latency(params: &[f32], rate: f32) -> u32 {
    let seconds = PARAMS[LOOKAHEAD].clamp(
        params
            .get(LOOKAHEAD)
            .copied()
            .unwrap_or(PARAMS[LOOKAHEAD].default),
    );
    let extra = if true_peak_on(params) {
        TRUE_PEAK_DELAY as u32
    } else {
        0
    };
    (seconds * rate).round().max(1.0) as u32 + extra
}

/// The true peak counts this much higher (0.1 dB) in the true-peak mode.
const TRUE_PEAK_MARGIN: f32 = 1.0116;

/// The minimum of the last `window` values, with a fixed-size queue (no allocation after `new`).
#[derive(Debug, Clone)]
struct WindowMin {
    values: Box<[f32]>,
    stamps: Box<[u64]>,
    head: usize,
    len: usize,
    window: u64,
    count: u64,
}

impl WindowMin {
    fn new(window: usize) -> Self {
        Self {
            values: vec![0.0; window + 1].into_boxed_slice(),
            stamps: vec![0; window + 1].into_boxed_slice(),
            head: 0,
            len: 0,
            window: window as u64,
            count: 0,
        }
    }

    /// Add a value and give the minimum of the window.
    fn push(&mut self, value: f32) -> f32 {
        let cap = self.values.len();
        // Values at the back that are not smaller can never be the minimum again.
        while self.len > 0 && self.values[(self.head + self.len - 1) % cap] >= value {
            self.len -= 1;
        }
        let back = (self.head + self.len) % cap;
        self.values[back] = value;
        self.stamps[back] = self.count;
        self.len += 1;
        while self.stamps[self.head] + self.window <= self.count {
            self.head = wrap_next(self.head, cap);
            self.len -= 1;
        }
        self.count += 1;
        self.values[self.head]
    }

    fn clear(&mut self) {
        self.len = 0;
    }
}

/// The lookahead limiter.
#[derive(Debug, Clone)]
pub struct LimiterEffect {
    rate: f32,
    ramps: Ramps<5>,
    min: WindowMin,
    /// The last gains of the minimum, for the moving average.
    average: Box<[f32]>,
    average_pos: usize,
    average_sum: f64,
    delay: DelayLine,
    /// The output gain after the release smoothing.
    gain: f32,
    release: f32,
    /// The true-peak detector, or `None` for the sample-peak mode.
    true_peak: Option<StereoTruePeak>,
}

impl LimiterEffect {
    /// Make a limiter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let true_peak = true_peak_on(params);
        // The peaks of the true-peak detector come late by its filter delay:
        // the audio waits that much longer, the gain window stays the same.
        let extra = if true_peak { TRUE_PEAK_DELAY } else { 0 };
        let window = latency(params, rate) as usize + 1 - extra;
        let ramps = Ramps::new(&PARAMS, params, rate);
        let release = time_coefficient(ramps.target(RELEASE), rate);
        Self {
            rate,
            ramps,
            min: WindowMin::new(window),
            average: vec![1.0; window].into_boxed_slice(),
            average_pos: 0,
            average_sum: window as f64,
            delay: DelayLine::new(window - 1 + extra),
            gain: 1.0,
            release,
            true_peak: true_peak.then(StereoTruePeak::new),
        }
    }
}

impl Device for LimiterEffect {
    fn set_param(&mut self, index: usize, value: f32) {
        // The lookahead and the mode are fixed: a change needs a new device
        // (the latency changes).
        if index != LOOKAHEAD
            && index != TRUE_PEAK
            && self.ramps.set(index, value)
            && index == RELEASE
        {
            self.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let input = db_to_gain(self.ramps.get(GAIN));
        let ceiling = db_to_gain(self.ramps.get(CEILING));
        let (left, right) = (left * input, right * input);
        let peak = match &mut self.true_peak {
            // The peaks between the samples, with a small margin for the
            // gain that moves while the filter rings.
            Some(detector) => detector.process(left, right) * TRUE_PEAK_MARGIN,
            None => left.abs().max(right.abs()),
        };
        let needed = if peak > ceiling { ceiling / peak } else { 1.0 };
        let held = self.min.push(needed);
        self.average_sum += f64::from(held) - f64::from(self.average[self.average_pos]);
        self.average[self.average_pos] = held;
        self.average_pos = wrap_next(self.average_pos, self.average.len());
        let smooth = (self.average_sum / self.average.len() as f64) as f32;
        self.gain = if smooth < self.gain {
            smooth
        } else {
            smooth + self.release * (self.gain - smooth)
        };
        let (l, r) = self.delay.process(left, right);
        // The clamp only catches rounding errors of the moving average.
        let limit = |x: f32| (x * self.gain).clamp(-ceiling, ceiling);
        (limit(l), limit(r))
    }

    fn latency(&self) -> u32 {
        self.delay.frames() as u32
    }

    fn gain_reduction(&self) -> f32 {
        level_db(self.gain).min(0.0)
    }

    fn reset(&mut self) {
        self.min.clear();
        self.average.fill(1.0);
        self.average_sum = self.average.len() as f64;
        self.gain = 1.0;
        self.delay = DelayLine::new(self.delay.frames());
        if let Some(detector) = &mut self.true_peak {
            detector.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{has_subnormal, peak};
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn limiter(changes: &[(usize, f32)]) -> LimiterEffect {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        LimiterEffect::new(RATE, &params)
    }

    fn sine(frames: usize, amplitude: f32) -> Vec<f32> {
        (0..frames)
            .map(|n| amplitude * (n as f32 * 0.05).sin())
            .collect()
    }

    #[test]
    fn loud_signal_never_goes_above_the_ceiling() {
        let mut device = limiter(&[(GAIN, 12.0), (CEILING, -6.0)]);
        let ceiling = db_to_gain(-6.0);
        let out: Vec<f32> = sine(48_000, 0.9)
            .into_iter()
            .map(|x| device.process(x, -x).0)
            .collect();
        assert!(peak(&out) <= ceiling + 1e-6, "{}", peak(&out));
        assert!(peak(&out[24_000..]) > ceiling * 0.95);
        assert!(device.gain_reduction() < -6.0);
        assert!(!has_subnormal(&out));
    }

    #[test]
    fn quiet_signal_passes_after_the_lookahead() {
        let mut device = limiter(&[]);
        let latency = device.latency() as usize;
        assert_eq!(latency, latency_frames());
        let input = sine(2_000, 0.5);
        let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
        for n in latency..2_000 {
            assert!((out[n] - input[n - latency]).abs() < 1e-6);
        }
    }

    fn latency_frames() -> usize {
        latency(&defaults(&PARAMS), RATE) as usize
    }

    #[test]
    fn gain_falls_before_a_peak_arrives() {
        let mut device = limiter(&[(CEILING, -12.0)]);
        let latency = device.latency() as usize;
        let mut out = Vec::new();
        for n in 0..4_000 {
            let x = if n >= 1_000 { 1.0 } else { 0.1 };
            out.push(device.process(x, x).0);
        }
        // The step arrives at the output at 1000 + latency: no overshoot there.
        assert!(out[1_000 + latency] <= db_to_gain(-12.0) + 1e-6);
        assert!(
            out[1_000 + latency - 1] < 0.1,
            "the gain fell before the step"
        );
    }

    /// Give the true peak in dBTP of a stereo signal with the loudness meter.
    fn true_peak_db(left: &[f32], right: &[f32]) -> f32 {
        crate::loudness::LoudnessMeter::measure(left, right, RATE).true_peak
    }

    /// Limit `input` (the same on both channels) with 12 dB of gain and a
    /// ceiling of -3 dB. Give the output after the attack.
    fn limit_hard(input: &[f32], true_peak: bool) -> Vec<f32> {
        let mode = if true_peak { 1.0 } else { 0.0 };
        let mut device = limiter(&[(GAIN, 12.0), (CEILING, -3.0), (TRUE_PEAK, mode)]);
        let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
        out[4_800..].to_vec()
    }

    /// A sine at a quarter of the sample rate with a phase of 45 degrees:
    /// each sample is 3 dB under the peak between the samples.
    fn quarter_rate_sine(frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| {
                0.5 * (std::f32::consts::FRAC_PI_2 * n as f32 + std::f32::consts::FRAC_PI_4).sin()
            })
            .collect()
    }

    /// A square wave of 1 kHz: hard edges ring between the samples.
    fn square(frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| if (n / 24) % 2 == 0 { 0.5 } else { -0.5 })
            .collect()
    }

    #[test]
    fn the_sample_peak_mode_lets_the_true_peak_over_the_ceiling() {
        let out = limit_hard(&quarter_rate_sine(48_000), false);
        assert!(peak(&out) <= db_to_gain(-3.0) + 1e-6);
        assert!(
            true_peak_db(&out, &out) > -1.0,
            "{}",
            true_peak_db(&out, &out)
        );
    }

    #[test]
    fn the_true_peak_mode_keeps_the_true_peak_under_the_ceiling() {
        for (name, input) in [
            ("sine at fs/4", quarter_rate_sine(48_000)),
            ("square", square(48_000)),
        ] {
            let out = limit_hard(&input, true);
            let tp = true_peak_db(&out, &out);
            assert!(tp <= -3.0 + 0.05, "{name}: {tp} dBTP");
            // The limiter still works hard: the output is near the ceiling.
            assert!(tp > -5.0, "{name}: {tp} dBTP");
        }
    }

    #[test]
    fn the_true_peak_mode_adds_the_filter_delay_to_the_latency() {
        let device = limiter(&[(TRUE_PEAK, 1.0)]);
        assert_eq!(
            device.latency() as usize,
            latency_frames() + TRUE_PEAK_DELAY
        );
        let mut device = limiter(&[(TRUE_PEAK, 1.0)]);
        let latency = device.latency() as usize;
        let input = sine(2_000, 0.2);
        let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
        for n in latency..2_000 {
            assert!((out[n] - input[n - latency]).abs() < 1e-6);
        }
    }

    #[test]
    fn lookahead_change_is_ignored_by_a_running_device() {
        let mut device = limiter(&[]);
        let before = device.latency();
        device.set_param(LOOKAHEAD, 0.01);
        assert_eq!(device.latency(), before);
        assert_eq!(latency(&[0.0, 0.0, 0.1, 0.01], RATE), 480);
    }
}
