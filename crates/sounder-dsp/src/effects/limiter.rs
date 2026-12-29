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
//!
//! While a panel shows the device ([`Device::set_traced`]), it also keeps the
//! peaks before and after the limiting and measures the loudness of its output.

use sounder_core::level::db_to_gain;

use super::cut_peaks::CutPeaks;
use super::{Ramps, level_db, time_coefficient};
use crate::delay::{DelayLine, wrap_next};
use crate::device::Device;
use crate::loudness::{Loudness, LoudnessMeter, StereoTruePeak, TRUE_PEAK_DELAY};
use crate::param::{ParamInfo, Snap, Unit};
use crate::trace::TracePoint;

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
    ParamInfo::linear("Ceiling", -24.0, 0.0, -0.3, Unit::Decibels).snapping(Snap::Ceiling),
    ParamInfo::log("Release", 0.001, 1.0, 0.05, Unit::Seconds),
    ParamInfo::linear("Lookahead", 0.0005, 0.01, 0.0015, Unit::Seconds),
    ParamInfo::stepped("True peak", &["Off", "On"], 0),
];

/// Tell if the values `params` turn the true-peak mode on.
fn true_peak_on(params: &[f32]) -> bool {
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
    /// The gain of the input and the ceiling as linear values.
    levels: (f32, f32),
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
    /// Tells if a panel shows the peaks and the loudness.
    is_traced: bool,
    peaks: CutPeaks,
    /// The loudness of the output. It measures only while a panel shows it, but
    /// its memory is always there: the audio thread cannot allocate it.
    loudness: Box<LoudnessMeter>,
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
            levels: levels(&ramps),
            ramps,
            min: WindowMin::new(window),
            average: vec![1.0; window].into_boxed_slice(),
            average_pos: 0,
            average_sum: window as f64,
            delay: DelayLine::new(window - 1 + extra),
            gain: 1.0,
            release,
            true_peak: true_peak.then(StereoTruePeak::new),
            is_traced: false,
            peaks: CutPeaks::default(),
            loudness: Box::new(LoudnessMeter::new(rate)),
        }
    }

    /// Process one frame. `TRACED` keeps its peaks for the window: the sound is the same.
    #[inline]
    fn step<const TRACED: bool>(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.levels = levels(&self.ramps);
        }
        let (input, ceiling) = self.levels;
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
        let out = (limit(l), limit(r));
        if TRACED {
            self.peaks.add((l, r), out);
        }
        out
    }
}

/// Give the gain of the input and the ceiling at this frame as linear values.
fn levels(ramps: &Ramps<5>) -> (f32, f32) {
    (db_to_gain(ramps.get(GAIN)), db_to_gain(ramps.get(CEILING)))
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
        if !self.is_traced {
            return self.step::<false>(left, right);
        }
        let out = self.step::<true>(left, right);
        self.loudness.process(out.0, out.1);
        out
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_traced {
            for frame in &mut *frames {
                *frame = self.step::<true>(frame.0, frame.1);
            }
            self.loudness.process_block(frames);
        } else {
            for frame in &mut *frames {
                *frame = self.step::<false>(frame.0, frame.1);
            }
        }
    }

    fn latency(&self) -> u32 {
        self.delay.frames() as u32
    }

    fn gain_reduction(&self) -> f32 {
        level_db(self.gain).min(0.0)
    }

    /// Turn the points and the loudness for the window on or off. The
    /// loudness starts again: it did not hear the time before.
    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
        self.peaks = CutPeaks::default();
        if on {
            self.loudness.reset();
        }
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.is_traced.then(|| self.peaks.take(seconds))
    }

    fn loudness(&self) -> Option<Loudness> {
        self.is_traced.then(|| self.loudness.loudness())
    }

    fn reset_loudness(&mut self) {
        self.loudness.reset();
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
mod tests;
