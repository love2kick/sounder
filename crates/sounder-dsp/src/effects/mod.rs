//! The built-in effects and their shared parts.
//!
//! Each effect has a `PARAMS` list and implements [`crate::Device`]. The
//! continuous parameters move in a short ramp ([`Ramps`]), so a change has no
//! zipper noise.

pub mod auto_filter;
pub mod auto_pan;
pub mod beat_repeat;
pub mod biquad;
pub mod chorus;
pub mod clipper;
pub mod compressor;
pub mod convolution;
pub mod crossover;
mod cut;
mod cut_peaks;
pub mod distortion;
pub mod echo;
pub mod ensemble;
pub mod eq;
pub mod filter;
mod filter_core;
pub mod filter_delay;
pub mod gain_curve;
pub mod gate;
pub mod glue;
pub mod grain_delay;
pub mod limiter;
pub mod multiband;
pub mod overdrive;
pub mod phaser;
pub mod redux;
pub mod reverb;
pub mod saturator;
pub mod time_shaper;
pub mod tools;
pub mod utility;
pub mod vocoder;

pub(crate) mod detector;
pub mod drawn_points;
pub mod drawn_shape;
mod ducker;
mod free_curve;
mod line;
pub mod side_lfo;
mod swap;
mod tone;

#[cfg(test)]
mod old_delays;
#[cfg(test)]
mod old_moves;
#[cfg(test)]
mod old_times;
#[cfg(test)]
mod old_vocoder;
#[cfg(test)]
pub(crate) mod testing;

use crate::device::Device;
use crate::oversample::PART;
use crate::param::ParamInfo;
use crate::silence::is_silent;
use crate::smoothed::SmoothedValue;

/// The length of a parameter ramp in seconds.
const PARAM_RAMP_SECONDS: f32 = 0.02;

/// The parameter values of a device, each with a ramp. Stepped values change at once.
#[derive(Debug, Clone)]
pub(crate) struct Ramps<const N: usize> {
    params: &'static [ParamInfo; N],
    values: [SmoothedValue; N],
    /// The indices of the moving ramps: the first `moving_count` entries.
    /// `advance` visits only these ramps.
    moving: [u16; N],
    moving_count: usize,
}

impl<const N: usize> Ramps<N> {
    /// Make the ramps at the start values `initial`. A missing value gives the default.
    pub(crate) fn new(params: &'static [ParamInfo; N], initial: &[f32], rate: f32) -> Self {
        let ramp = SmoothedValue::ramp_samples_for(PARAM_RAMP_SECONDS, rate);
        let values = std::array::from_fn(|i| {
            let info = &params[i];
            let value = info.clamp(initial.get(i).copied().unwrap_or(info.default));
            let length = if info.steps.is_empty() { ramp } else { 0 };
            SmoothedValue::new(value, length)
        });
        Self {
            params,
            values,
            moving: [0; N],
            moving_count: 0,
        }
    }

    /// Start a ramp of parameter `index` to `value`. Give `false` for an index out of range.
    pub(crate) fn set(&mut self, index: usize, value: f32) -> bool {
        let (Some(info), Some(ramp)) = (self.params.get(index), self.values.get_mut(index)) else {
            return false;
        };
        let listed = ramp.is_smoothing();
        ramp.set_target(info.clamp(value));
        if ramp.is_smoothing() && !listed {
            self.moving[self.moving_count] = index as u16;
            self.moving_count += 1;
        }
        true
    }

    /// Tell if `value` is the target of parameter `index` already.
    pub(crate) fn has_target(&self, index: usize, value: f32) -> bool {
        let info = self.params.get(index);
        info.is_some_and(|info| self.target_of(index) == Some(info.clamp(value)))
    }

    /// Move all ramps one sample. Give `true` if a value changed.
    ///
    /// A device with no moving ramp pays only one test.
    pub(crate) fn advance(&mut self) -> bool {
        self.advance_each(|_, _| {})
    }

    /// Move all ramps one sample like [`Ramps::advance`] and give the index
    /// and the new value of each ramp that moved to `changed`.
    #[inline]
    pub(crate) fn advance_each(&mut self, mut changed: impl FnMut(usize, f32)) -> bool {
        let any = self.moving_count > 0;
        let mut n = 0;
        while n < self.moving_count {
            let index = usize::from(self.moving[n]);
            let value = &mut self.values[index];
            changed(index, value.next_value());
            if value.is_smoothing() {
                n += 1;
            } else {
                // The order of the list has no meaning: the last entry fills the gap.
                self.moving_count -= 1;
                self.moving[n] = self.moving[self.moving_count];
            }
        }
        any
    }

    /// Tell if no value moves. A ramp to the same value does not count: the
    /// automation sets its value again at each read.
    pub(crate) fn is_idle(&self) -> bool {
        self.moving[..self.moving_count]
            .iter()
            .all(|&index| self.values[usize::from(index)].is_still())
    }

    /// The current value of parameter `index`.
    pub(crate) fn get(&self, index: usize) -> f32 {
        self.values[index].current()
    }

    /// The target value of parameter `index`, or `None` for an index out of range.
    pub(crate) fn target_of(&self, index: usize) -> Option<f32> {
        self.values.get(index).map(SmoothedValue::target)
    }

    /// The target value of parameter `index`.
    pub(crate) fn target(&self, index: usize) -> f32 {
        self.values[index].target()
    }
}

/// Bring a place below twice the length of a line into the line.
#[inline]
fn wrap(place: usize, len: usize) -> usize {
    if place >= len { place - len } else { place }
}

/// The level under which nobody hears an echo (-120 dBFS). An engine that
/// stops lets a device with a more quiet echo sleep.
const FAINT: f32 = 1e-6;

/// A stereo delay line with a fractional read position.
///
/// The constructor allocates the buffer. A smooth change of the read delay
/// gives a short pitch glide, not a click.
#[derive(Debug, Clone)]
pub(crate) struct FractionalDelay {
    buffer: Box<[(f32, f32)]>,
    write: usize,
    /// The number of frames of silence since the last sound went in.
    silent: usize,
    /// The number of frames since the last sound over [`FAINT`] went in.
    faint: usize,
}

impl FractionalDelay {
    /// Make a delay line that holds `frames` frames.
    pub(crate) fn new(frames: usize) -> Self {
        Self {
            buffer: vec![(0.0, 0.0); frames.max(2)].into_boxed_slice(),
            write: 0,
            silent: usize::MAX,
            faint: usize::MAX,
        }
    }

    /// The longest delay in frames.
    pub(crate) fn max_delay(&self) -> f32 {
        (self.buffer.len() - 2) as f32
    }

    /// Give the frame from `delay` frames before the next write (linear interpolation).
    pub(crate) fn read(&self, delay: f32) -> (f32, f32) {
        let delay = delay.clamp(1.0, self.max_delay());
        let len = self.buffer.len();
        let whole = delay.floor();
        let fraction = delay - whole;
        let first = wrap(self.write + len - whole as usize, len);
        let second = wrap(first + len - 1, len);
        let (a, b) = (self.buffer[first], self.buffer[second]);
        (a.0 + (b.0 - a.0) * fraction, a.1 + (b.1 - a.1) * fraction)
    }

    /// Give the gain of [`Self::read`] at a frequency in Hz for a delay of `delay` frames: between
    /// two frames it is a little quieter at high frequencies.
    pub(crate) fn read_gain(delay: f32, hz: f32, rate: f32) -> f32 {
        let turn = 1.0 - (std::f32::consts::TAU * hz / rate).cos();
        let place = delay.fract();
        (1.0 - 2.0 * place * (1.0 - place) * turn).max(0.0).sqrt()
    }

    /// Give one side as [`Self::read`] gives it after `ahead` more writes. The
    /// delay is at least `ahead + 1` frames.
    #[inline]
    pub(crate) fn read_side(&self, side: usize, delay: f32, ahead: usize) -> f32 {
        let delay = delay.clamp(1.0, self.max_delay());
        let len = self.buffer.len();
        let whole = delay as usize;
        let fraction = delay - whole as f32;
        debug_assert!(whole > ahead);
        let first = wrap(self.write + ahead + len - whole, len);
        let second = wrap(first + len - 1, len);
        let (a, b) = (self.buffer[first], self.buffer[second]);
        let (a, b) = if side == 0 { (a.0, b.0) } else { (a.1, b.1) };
        a + (b - a) * fraction
    }

    /// Give the frames of [`Self::read_side`] for the delays of `out.len()`
    /// writes. It is fast while the delays have the same whole frame.
    #[inline]
    pub(crate) fn read_run(&self, side: usize, delays: &[f32], out: &mut [f32]) {
        let len = self.buffer.len();
        let whole = delays[0] as usize;
        let same = delays
            .iter()
            .fold(true, |same, x| same & (*x as i32 == whole as i32));
        let first = wrap(self.write + len - whole.clamp(1, len), len);
        if !same || first == 0 || first + out.len() > len || delays[0] > self.max_delay() {
            for (ahead, (out, delay)) in out.iter_mut().zip(delays).enumerate() {
                *out = self.read_side(side, *delay, ahead);
            }
            return;
        }
        let whole = whole as f32;
        let frames = &self.buffer[first - 1..first + out.len()];
        let mix = |a: f32, b: f32, delay: f32| a + (b - a) * (delay - whole);
        let rows = out.iter_mut().zip(delays).zip(frames.windows(2));
        if side == 0 {
            rows.for_each(|((out, delay), pair)| *out = mix(pair[1].0, pair[0].0, *delay));
        } else {
            rows.for_each(|((out, delay), pair)| *out = mix(pair[1].1, pair[0].1, *delay));
        }
    }

    /// Give the frame of one side that is `delay` whole frames before the write after `ahead`
    /// more writes. The delay is at least `ahead + 1` frames.
    #[inline]
    pub(crate) fn whole(&self, side: usize, delay: usize, ahead: usize) -> f32 {
        let len = self.buffer.len();
        debug_assert!(delay > ahead);
        let frame = self.buffer[wrap(self.write + ahead + len - delay.min(len), len)];
        if side == 0 { frame.0 } else { frame.1 }
    }

    /// Write one frame.
    pub(crate) fn write(&mut self, left: f32, right: f32) {
        self.silent = if is_silent(left) && is_silent(right) {
            self.silent.saturating_add(1)
        } else {
            0
        };
        self.faint = if left.abs() <= FAINT && right.abs() <= FAINT {
            self.faint.saturating_add(1)
        } else {
            0
        };
        self.buffer[self.write] = (left, right);
        self.write = crate::delay::wrap_next(self.write, self.buffer.len());
    }

    /// Write frames like as many calls of [`Self::write`].
    pub(crate) fn write_sides(&mut self, left: &[f32], right: &[f32]) {
        let mut written = 0;
        for (left, right) in left.iter().zip(right) {
            written |= u32::from(!is_silent(*left)) | u32::from(!is_silent(*right));
        }
        if written == 0 || self.write + left.len() > self.buffer.len() {
            for (left, right) in left.iter().zip(right) {
                self.write(*left, *right);
            }
            return;
        }
        let frames = &mut self.buffer[self.write..self.write + left.len()];
        for ((frame, left), right) in frames.iter_mut().zip(left).zip(right) {
            *frame = (*left, *right);
        }
        let silent = |(left, right): &(&f32, &f32)| is_silent(**left) && is_silent(**right);
        self.silent = left.iter().zip(right).rev().take_while(silent).count();
        let faint = |(left, right): &(&f32, &f32)| left.abs() <= FAINT && right.abs() <= FAINT;
        let count = left.iter().zip(right).rev().take_while(faint).count();
        let before = if count == left.len() { self.faint } else { 0 };
        self.faint = before.saturating_add(count);
        self.write = wrap(self.write + left.len(), self.buffer.len());
    }

    /// Tell if a sound that a person can hear is in the last `frames` frames of the line.
    pub(crate) fn has_sound(&self, frames: f32) -> bool {
        self.faint < frames.min(self.max_delay()) as usize + 2
    }

    /// Tell if the line holds only silence. The write position then has
    /// no meaning: a skip of silent frames does not need to move it.
    pub(crate) fn is_clear(&self) -> bool {
        self.silent >= self.buffer.len()
    }

    /// Fill the line with silence.
    pub(crate) fn clear(&mut self) {
        (self.silent, self.faint) = (usize::MAX, usize::MAX);
        self.buffer.fill((0.0, 0.0));
    }
}

/// A one-pole low-pass filter for one channel.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct OnePole {
    state: f32,
}

impl OnePole {
    /// Give the filter coefficient for a cutoff in Hz.
    pub(crate) fn coefficient(cutoff: f32, rate: f32) -> f32 {
        1.0 - (-2.0 * std::f32::consts::PI * cutoff / rate).exp()
    }

    /// Give the response of the low-pass filter with the coefficient `a` at a
    /// frequency in Hz as a complex number.
    pub(crate) fn response(a: f32, hz: f32, rate: f32) -> (f32, f32) {
        let (sin, cos) = (std::f32::consts::TAU * hz / rate).sin_cos();
        let (re, im) = (1.0 - (1.0 - a) * cos, (1.0 - a) * sin);
        let power = re * re + im * im;
        (a * re / power, -a * im / power)
    }

    /// Tell if the state is silence.
    pub(crate) fn is_clear(&self) -> bool {
        is_silent(self.state)
    }

    /// Filter one sample with the coefficient `a`. Give the low-pass output.
    pub(crate) fn low(&mut self, input: f32, a: f32) -> f32 {
        self.state = flush_tiny(self.state + a * (input - self.state));
        self.state
    }

    /// Filter one sample with the coefficient `a`. Give the high-pass output.
    pub(crate) fn high(&mut self, input: f32, a: f32) -> f32 {
        input - self.low(input, a)
    }
}

/// Give 0 for a value that is too small to hear.
///
/// A feedback loop that decays makes subnormal numbers, and these are slow
/// on most processors. The loops flush the value to 0 before it gets there.
pub(crate) fn flush_tiny(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// The lowest detector level in dB, for silence.
pub(crate) const FLOOR_DB: f32 = -120.0;

/// Give the level in dB of a linear peak value, at least [`FLOOR_DB`].
pub(crate) fn level_db(peak: f32) -> f32 {
    if peak > 0.0 {
        (20.0 * peak.log10()).max(FLOOR_DB)
    } else {
        FLOOR_DB
    }
}

/// The time in seconds in which a shown level falls to about 1/3.
const SHOWN_SECONDS: f32 = 0.25;

/// Give the peak that the window shows after `frames` frames with the peak
/// `now`. It falls slowly from `shown`.
pub(crate) fn shown_peak(shown: f32, now: f32, frames: usize, rate: f32) -> f32 {
    now.max(shown * (1.0 - frames as f32 / (SHOWN_SECONDS * rate)))
}

/// Process the two sides of a block with [`Device::process_frames`].
pub(crate) fn process_sides(device: &mut impl Device, left: &mut [f32], right: &mut [f32]) {
    for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
        let mut frames = [(0.0, 0.0); PART];
        let frames = &mut frames[..left.len()];
        for ((frame, l), r) in frames.iter_mut().zip(&*left).zip(&*right) {
            *frame = (*l, *r);
        }
        device.process_frames(frames);
        for ((frame, l), r) in frames.iter().zip(left).zip(right) {
            (*l, *r) = *frame;
        }
    }
}

/// Give the coefficient of a one-pole smoother with a time constant in seconds.
pub(crate) fn time_coefficient(seconds: f32, rate: f32) -> f32 {
    (-1.0 / (seconds.max(1e-6) * rate)).exp()
}

/// Give the length in seconds of a delay sync step (see [`echo::SYNC_STEPS`])
/// at a tempo in quarter notes per minute, or `None` for step 0 (off).
pub(crate) fn sync_seconds(step: f32, bpm: f64) -> Option<f32> {
    let index = (step.max(0.0).round() as usize).min(echo::SYNC_BEATS.len() - 1);
    (index > 0).then(|| (echo::SYNC_BEATS[index] * 60.0 / bpm.max(1.0)) as f32)
}

/// Mix a dry and a wet frame. `mix` 0 gives the dry frame, 1 gives the wet frame.
pub(crate) fn mix(dry: (f32, f32), wet: (f32, f32), mix: f32) -> (f32, f32) {
    (dry.0 + (wet.0 - dry.0) * mix, dry.1 + (wet.1 - dry.1) * mix)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::Unit;

    static PARAMS: [ParamInfo; 2] = [
        ParamInfo::linear("Gain", 0.0, 1.0, 0.5, Unit::None),
        ParamInfo::stepped("Mode", &["A", "B"], 0),
    ];

    #[test]
    fn continuous_values_ramp_and_steps_jump() {
        let mut ramps = Ramps::new(&PARAMS, &[0.0], 1_000.0);
        assert_eq!(ramps.get(0), 0.0);
        assert_eq!(ramps.get(1), 0.0);
        ramps.set(0, 1.0);
        ramps.set(1, 1.0);
        assert_eq!(ramps.get(1), 1.0);
        assert!(ramps.advance());
        let first = ramps.get(0);
        assert!(first > 0.0 && first < 1.0);
        for _ in 0..100 {
            ramps.advance();
        }
        assert_eq!(ramps.get(0), 1.0);
        assert!(!ramps.advance());
        assert!(!ramps.set(9, 1.0));
    }

    #[test]
    fn advance_gives_each_moving_ramp_until_its_target() {
        static THREE: [ParamInfo; 3] = [ParamInfo::linear("Gain", 0.0, 1.0, 0.0, Unit::None); 3];
        // A ramp has 20 frames.
        let mut ramps = Ramps::new(&THREE, &[], 1_000.0);
        ramps.set(2, 1.0);
        for _ in 0..10 {
            ramps.advance();
        }
        ramps.set(0, 0.5);
        ramps.set(0, 1.0);
        let mut counts = [0; 3];
        while ramps.advance_each(|index, value| {
            counts[index] += 1;
            assert!(value > 0.0);
        }) {}
        assert_eq!(counts, [20, 0, 10]);
        assert_eq!((ramps.get(0), ramps.get(2)), (1.0, 1.0));
    }

    #[test]
    fn fractional_delay_reads_between_frames() {
        let mut line = FractionalDelay::new(8);
        for n in 1..=4 {
            line.write(n as f32, 0.0);
        }
        // The last write is 4.0 (delay 1), the one before is 3.0 (delay 2).
        assert_eq!(line.read(1.0).0, 4.0);
        assert_eq!(line.read(2.0).0, 3.0);
        assert_eq!(line.read(1.5).0, 3.5);
    }

    #[test]
    fn one_pole_passes_dc_on_low_side_only() {
        let a = OnePole::coefficient(100.0, 48_000.0);
        let mut low = OnePole::default();
        let mut high = OnePole::default();
        let (mut l, mut h) = (0.0, 1.0);
        for _ in 0..48_000 {
            l = low.low(1.0, a);
            h = high.high(1.0, a);
        }
        assert!((l - 1.0).abs() < 1e-4);
        assert!(h.abs() < 1e-4);
    }
}
