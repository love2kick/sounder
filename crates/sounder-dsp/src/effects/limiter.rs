//! A lookahead peak limiter: no sample goes above the ceiling.
//!
//! The limiter delays the audio by the lookahead. For each frame it finds the
//! gain that keeps the frame below the ceiling. The smallest of these gains
//! over the lookahead window, smoothed by a moving average of the same
//! length, gives a gain that is down to the needed value when the peak
//! arrives. After the peak the gain comes back with the release time. The
//! lookahead is the latency of the device and is fixed when the device is made.

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, time_coefficient};
use crate::delay::DelayLine;
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the input gain.
pub const GAIN: usize = 0;
/// The parameter index of the ceiling.
pub const CEILING: usize = 1;
/// The parameter index of the release time.
pub const RELEASE: usize = 2;
/// The parameter index of the lookahead time.
pub const LOOKAHEAD: usize = 3;

/// The parameters of the limiter.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Gain", 0.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Ceiling", -24.0, 0.0, -0.3, Unit::Decibels),
    ParamInfo::log("Release", 0.001, 1.0, 0.05, Unit::Seconds),
    ParamInfo::linear("Lookahead", 0.0005, 0.01, 0.0015, Unit::Seconds),
];

/// Give the latency in frames of a limiter with the values `params` at a sample rate in Hz.
pub fn latency(params: &[f32], rate: f32) -> u32 {
    let seconds = PARAMS[LOOKAHEAD].clamp(
        params
            .get(LOOKAHEAD)
            .copied()
            .unwrap_or(PARAMS[LOOKAHEAD].default),
    );
    (seconds * rate).round().max(1.0) as u32
}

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
            self.head = (self.head + 1) % cap;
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
    ramps: Ramps<4>,
    min: WindowMin,
    /// The last gains of the minimum, for the moving average.
    average: Box<[f32]>,
    average_pos: usize,
    average_sum: f64,
    delay: DelayLine,
    /// The output gain after the release smoothing.
    gain: f32,
    release: f32,
}

impl LimiterEffect {
    /// Make a limiter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let window = latency(params, rate) as usize + 1;
        let ramps = Ramps::new(&PARAMS, params, rate);
        let release = time_coefficient(ramps.target(RELEASE), rate);
        Self {
            rate,
            ramps,
            min: WindowMin::new(window),
            average: vec![1.0; window].into_boxed_slice(),
            average_pos: 0,
            average_sum: window as f64,
            delay: DelayLine::new(window - 1),
            gain: 1.0,
            release,
        }
    }
}

impl Device for LimiterEffect {
    fn set_param(&mut self, index: usize, value: f32) {
        // The lookahead is fixed: a change needs a new device (the latency changes).
        if index != LOOKAHEAD && self.ramps.set(index, value) && index == RELEASE {
            self.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let input = db_to_gain(self.ramps.get(GAIN));
        let ceiling = db_to_gain(self.ramps.get(CEILING));
        let (left, right) = (left * input, right * input);
        let peak = left.abs().max(right.abs());
        let needed = if peak > ceiling { ceiling / peak } else { 1.0 };
        let held = self.min.push(needed);
        self.average_sum += f64::from(held) - f64::from(self.average[self.average_pos]);
        self.average[self.average_pos] = held;
        self.average_pos = (self.average_pos + 1) % self.average.len();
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

    #[test]
    fn lookahead_change_is_ignored_by_a_running_device() {
        let mut device = limiter(&[]);
        let before = device.latency();
        device.set_param(LOOKAHEAD, 0.01);
        assert_eq!(device.latency(), before);
        assert_eq!(latency(&[0.0, 0.0, 0.1, 0.01], RATE), 480);
    }
}
