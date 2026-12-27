//! Two times oversampling for nonlinear parts (wave shapers, drive, wave folders).
//!
//! A nonlinear part makes harmonics above half the sample rate, and these
//! come back as aliasing. The oversampler runs the part at twice the sample
//! rate between two half-band low-pass filters (windowed sinc, [`TAPS`] taps).
//! A [`BlockOversampler2x`] with [`Quarters`] runs it at four times the rate.

use std::f32::consts::PI;
use std::ops::Range;

use crate::silence::is_silent;

mod quarters;

pub use quarters::{QuarterTaps, Quarters, SHARE};

/// The number of filter taps. Odd, so the filter has a center tap.
pub const TAPS: usize = 31;

/// The delay of one up and down pass, in frames at the base rate.
pub const LATENCY: usize = TAPS / 2;

/// The number of taps with an even index: the only taps of a half-band filter
/// that are not zero, besides the center tap.
const EVEN: usize = TAPS.div_ceil(2);

/// The center tap is at an odd index `2 * CENTER_DELAY + 1`: it reads the
/// sample `CENTER_DELAY` frames back at the base rate.
const CENTER_DELAY: usize = TAPS / 4;

/// A history of the last `N` samples, newest first, without a wrap.
///
/// Each sample is stored two times, `N` apart, so the last `N` samples are
/// always one slice.
#[derive(Debug, Clone, Copy)]
struct History<const N: usize> {
    samples: [[f32; N]; 2],
    position: usize,
}

impl<const N: usize> History<N> {
    const EMPTY: Self = Self {
        samples: [[0.0; N]; 2],
        position: 0,
    };

    fn push(&mut self, sample: f32) {
        self.position = if self.position == 0 {
            N - 1
        } else {
            self.position - 1
        };
        let flat = self.samples.as_flattened_mut();
        flat[self.position] = sample;
        flat[self.position + N] = sample;
    }

    /// Tell if all samples are silence: too small to change a sample of a sound.
    fn is_clear(&self) -> bool {
        self.last().iter().all(|&x| is_silent(x))
    }

    /// Give the last `N` samples: index 0 is the newest.
    fn last(&self) -> &[f32] {
        &self.samples.as_flattened()[self.position..self.position + N]
    }
}

/// Give the dot product of the even taps with a history, newest sample first.
///
/// `newest` is the sample at index 0, which the caller has just pushed.
#[inline(always)]
fn even_sum(even: &[f32; EVEN], newest: f32, newest_first: &[f32]) -> f32 {
    // Four partial sums: the compiler can keep them in one vector register.
    let mut sums = [0.0_f32; 4];
    for (k, (tap, &x)) in even.iter().zip(newest_first).enumerate() {
        // A vector load right after the store of one of its samples waits
        // until the store is in the cache: do not read the newest sample back.
        sums[k % 4] += tap * if k == 0 { newest } else { x };
    }
    (sums[0] + sums[1]) + (sums[2] + sums[3])
}

/// Give the half-band sinc (cutoff at a quarter of the doubled rate) with a Blackman
/// window at place `i` of the filter, which can be between two taps.
fn windowed_sinc(i: f32, center: f32) -> f32 {
    let x = i - center;
    let sinc = if x == 0.0 {
        0.5
    } else {
        (PI * x * 0.5).sin() / (PI * x)
    };
    let w = 2.0 * PI * i / (TAPS - 1) as f32;
    let window = 0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
    sinc * window
}

/// Give the taps of the half-band filter: the ones with an even index and the center tap.
fn half_band_taps() -> ([f32; EVEN], f32) {
    let center = (TAPS / 2) as f32;
    let mut taps = [0.0; TAPS];
    for (i, tap) in taps.iter_mut().enumerate() {
        *tap = windowed_sinc(i as f32, center);
    }
    let sum: f32 = taps.iter().sum();
    let mut even = [0.0; EVEN];
    for (j, tap) in even.iter_mut().enumerate() {
        *tap = taps[2 * j] / sum;
    }
    (even, taps[TAPS / 2] / sum)
}

/// A two times oversampler for one channel.
///
/// The filter is a half-band filter: each second tap is zero, except the
/// center tap. The polyphase form computes only the taps that are not zero:
/// 33 products for each input sample instead of 93.
#[derive(Debug, Clone, Copy)]
pub struct Oversampler2x {
    /// The taps with an even index, `taps[2 * j]`.
    even: [f32; EVEN],
    /// The center tap.
    center: f32,
    /// The inputs at the base rate, times 2 for the zero stuffing.
    input: History<EVEN>,
    /// The results of the part for the even samples at the doubled rate.
    first: History<{ CENTER_DELAY + 1 }>,
    /// The results of the part for the odd samples at the doubled rate.
    second: History<EVEN>,
}

impl Default for Oversampler2x {
    fn default() -> Self {
        Self::new()
    }
}

impl Oversampler2x {
    /// Make an oversampler with an empty history.
    pub fn new() -> Self {
        let (even, center) = half_band_taps();
        Self {
            even,
            center,
            input: History::EMPTY,
            first: History::EMPTY,
            second: History::EMPTY,
        }
    }

    /// Run `part` on two samples at the doubled rate and give one sample at the base rate.
    ///
    /// The output is [`LATENCY`] frames late.
    pub fn process(&mut self, input: f32, mut part: impl FnMut(f32) -> f32) -> f32 {
        // Zero stuffing halves the level: the factor 2 brings it back. The
        // stuffed zeros meet only the odd taps, so the even sample of the
        // doubled rate needs the even taps and the odd sample only the center tap.
        let stuffed = 2.0 * input;
        self.input.push(stuffed);
        let inputs = self.input.last();
        let first = part(even_sum(&self.even, stuffed, inputs));
        let second = part(self.center * inputs[CENTER_DELAY]);
        self.first.push(first);
        self.second.push(second);
        even_sum(&self.even, second, self.second.last())
            + self.center * self.first.last()[CENTER_DELAY]
    }

    /// Tell if the history holds only silence.
    pub fn is_clear(&self) -> bool {
        self.input.is_clear() && self.first.is_clear() && self.second.is_clear()
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        self.input = History::EMPTY;
        self.first = History::EMPTY;
        self.second = History::EMPTY;
    }
}

/// The most frames of one call of [`BlockOversampler2x`] and [`FrameDelay`].
pub const PART: usize = 32;

/// The number of samples that a part needs from before it: the filter less one tap.
const PAST: usize = EVEN - 1;

/// A two times oversampler for one channel that works on parts of a block.
///
/// It has the filter of [`Oversampler2x`] and is about three times as fast:
/// it calculates one tap for all frames of the part at a time. The output is
/// the other sample of each pair at the doubled rate, so the delay is
/// exactly [`LATENCY`] frames, not half a frame less: a [`FrameDelay`] is in
/// phase with it. The size of the parts does not change the samples.
#[derive(Debug, Clone, Copy)]
pub struct BlockOversampler2x {
    /// The first half of the taps with an even index: the other half is the same.
    half: [f32; EVEN / 2],
    center: f32,
    /// The inputs at the base rate, times 2 for the zero stuffing.
    input: [f32; PAST + PART],
    /// The results of the curve for the even samples at the doubled rate.
    first: [f32; PAST + PART],
    /// The results of the curve for the odd samples at the doubled rate.
    second: [f32; PAST + PART],
}

impl Default for BlockOversampler2x {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockOversampler2x {
    /// Make an oversampler with an empty history.
    pub fn new() -> Self {
        let (even, center) = half_band_taps();
        Self {
            half: std::array::from_fn(|k| even[k]),
            center,
            input: [0.0; PAST + PART],
            first: [0.0; PAST + PART],
            second: [0.0; PAST + PART],
        }
    }

    /// Run `curve` on a part of at most [`PART`] frames in place. `curve` gets
    /// the first and the second sample of each pair at the doubled rate and
    /// changes them in place.
    ///
    /// # Panics
    ///
    /// Panics if the part has more than [`PART`] frames.
    pub fn process(&mut self, part: &mut [f32], curve: impl FnOnce(&mut [f32], &mut [f32])) {
        let new = self.up(part);
        curve(&mut self.first[new.clone()], &mut self.second[new]);
        self.down(part);
        self.shift(part.len());
    }

    /// Put a part in and give the place of its samples at the doubled rate.
    #[inline(always)]
    fn up(&mut self, part: &[f32]) -> Range<usize> {
        let new = PAST..PAST + part.len();
        for (x, sample) in self.input[new.clone()].iter_mut().zip(part) {
            *x = 2.0 * sample;
        }
        even_sums(&self.half, &self.input, &mut self.first[new.clone()]);
        let second = &mut self.second[new.clone()];
        for (y, x) in second.iter_mut().zip(&self.input[PAST - CENTER_DELAY..]) {
            *y = self.center * x;
        }
        new
    }

    /// Give the frames of the samples after the curve.
    #[inline(always)]
    fn down(&self, part: &mut [f32]) {
        even_sums(&self.half, &self.first, part);
        for (out, y) in part.iter_mut().zip(&self.second[PAST - CENTER_DELAY - 1..]) {
            *out += self.center * y;
        }
    }

    /// Keep the end of the histories for the next part.
    #[inline(always)]
    fn shift(&mut self, frames: usize) {
        for history in [&mut self.input, &mut self.first, &mut self.second] {
            history.copy_within(frames..frames + PAST, 0);
        }
    }

    /// Tell if the history holds only silence.
    pub fn is_clear(&self) -> bool {
        [&self.input, &self.first, &self.second]
            .iter()
            .all(|history| history[..PAST].iter().all(|&x| is_silent(x)))
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        for history in [&mut self.input, &mut self.first, &mut self.second] {
            history.fill(0.0);
        }
    }
}

/// Give the sum of the even taps with the samples up to each new sample of `history`.
fn even_sums(half: &[f32; EVEN / 2], history: &[f32; PAST + PART], out: &mut [f32]) {
    let frames = out.len();
    out.fill(0.0);
    for (k, tap) in half.iter().enumerate() {
        // The taps are symmetric: one product for two samples.
        let newer = &history[PAST - k..][..frames];
        let older = &history[k..][..frames];
        for ((sum, a), b) in out.iter_mut().zip(newer).zip(older) {
            *sum += tap * (a + b);
        }
    }
}

/// A delay of exactly [`LATENCY`] frames for one channel: the dry path next
/// to a [`BlockOversampler2x`]. It does not change the samples.
#[derive(Debug, Clone, Copy)]
pub struct FrameDelay {
    samples: [f32; LATENCY + PART],
}

impl Default for FrameDelay {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameDelay {
    /// Make a delay with an empty history.
    pub fn new() -> Self {
        Self {
            samples: [0.0; LATENCY + PART],
        }
    }

    /// Put a part of at most [`PART`] frames in and give the frames that come out.
    ///
    /// # Panics
    ///
    /// Panics if the part has more than [`PART`] frames.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let frames = input.len();
        self.samples[LATENCY..LATENCY + frames].copy_from_slice(input);
        output.copy_from_slice(&self.samples[..frames]);
        self.samples.copy_within(frames..frames + LATENCY, 0);
    }

    /// Tell if the history holds only silence.
    pub fn is_clear(&self) -> bool {
        self.samples[..LATENCY].iter().all(|&x| is_silent(x))
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        self.samples.fill(0.0);
    }
}

/// The taps of [`DryDelay`]. An even number: the center is between two samples.
const DRY_TAPS: usize = 30;

/// The dry path of a mix next to an [`Oversampler2x`], for a stereo signal.
///
/// The peak of one oversampler pass is at [`LATENCY`] frames less half a
/// frame: 14.5 frames. A delay of whole frames next to it cancels a part of
/// the high frequencies in the mix. This delay has exactly 14.5 frames: a
/// windowed sinc that reads between the samples. It passes up to about 20 kHz
/// at 48 kHz without a change of the level.
#[derive(Debug, Clone)]
pub struct DryDelay {
    taps: [f32; DRY_TAPS],
    history: [History<DRY_TAPS>; 2],
}

impl Default for DryDelay {
    fn default() -> Self {
        Self::new()
    }
}

impl DryDelay {
    /// Make a delay with an empty history.
    pub fn new() -> Self {
        let center = (DRY_TAPS - 1) as f32 * 0.5;
        let mut taps = [0.0; DRY_TAPS];
        for (i, tap) in taps.iter_mut().enumerate() {
            // The center is between two taps: `x` is never 0.
            let x = PI * (i as f32 - center);
            let window = (x / DRY_TAPS as f32).cos().powi(2);
            *tap = x.sin() / x * window;
        }
        let sum: f32 = taps.iter().sum();
        taps.iter_mut().for_each(|tap| *tap /= sum);
        Self {
            taps,
            history: [History::EMPTY; 2],
        }
    }

    /// Put one frame in and give the dry frame for the mix `mix` (1 is only wet).
    ///
    /// At `mix` 1 the dry frame has no part in the sound. It then comes from
    /// a delay of [`LATENCY`] whole frames, which costs nothing: the rounding
    /// of the mix is the same as in the versions before this delay.
    pub fn process(&mut self, left: f32, right: f32, mix: f32) -> (f32, f32) {
        let [first, second] = &mut self.history;
        first.push(left);
        second.push(right);
        if mix >= 1.0 {
            return (first.last()[LATENCY], second.last()[LATENCY]);
        }
        (
            dot(&self.taps, first.last()),
            dot(&self.taps, second.last()),
        )
    }

    /// Tell if the history holds only silence.
    pub fn is_clear(&self) -> bool {
        self.history.iter().all(History::is_clear)
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        self.history = [History::EMPTY; 2];
    }
}

/// Give the dot product of the taps of a [`DryDelay`] with a history.
#[inline]
fn dot(taps: &[f32; DRY_TAPS], samples: &[f32]) -> f32 {
    // Four partial sums: the compiler can keep them in one vector register.
    let mut sums = [0.0_f32; 4];
    for (k, (tap, x)) in taps.iter().zip(samples).enumerate() {
        sums[k % 4] += tap * x;
    }
    (sums[0] + sums[1]) + (sums[2] + sums[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the level of a sine through the oversampler with no part.
    fn gain_at(frequency: f32) -> f32 {
        let mut over = Oversampler2x::new();
        let out: Vec<f32> = (0..4_800)
            .map(|i| over.process((2.0 * PI * frequency * i as f32 / RATE).sin(), |x| x))
            .collect();
        out[2_400..]
            .iter()
            .fold(0.0, |peak: f32, x| peak.max(x.abs()))
    }

    #[test]
    fn low_frequencies_pass_with_unity_gain() {
        for frequency in [100.0, 1_000.0, 8_000.0] {
            let gain = gain_at(frequency);
            assert!((gain - 1.0).abs() < 0.03, "{frequency} Hz: {gain}");
        }
    }

    /// The direct form of the filter with all taps: the reference for the polyphase form.
    fn direct(input: &[f32], part: impl Fn(f32) -> f32) -> Vec<f32> {
        direct_at(input, part, 1)
    }

    /// The direct form that gives sample 0 or 1 of each pair at the doubled rate.
    fn direct_at(input: &[f32], part: impl Fn(f32) -> f32, sample: usize) -> Vec<f32> {
        let center = (TAPS / 2) as f32;
        let mut taps = [0.0_f64; TAPS];
        for (i, tap) in taps.iter_mut().enumerate() {
            let x = i as f64 - center as f64;
            let sinc = if x == 0.0 {
                0.5
            } else {
                (std::f64::consts::PI * x * 0.5).sin() / (std::f64::consts::PI * x)
            };
            let w = 2.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64;
            *tap = sinc * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos());
        }
        let sum: f64 = taps.iter().sum();
        let fir = |history: &[f64], m: usize| -> f64 {
            (0..TAPS)
                .filter(|k| *k <= m)
                .map(|k| taps[k] / sum * history[m - k])
                .sum()
        };
        let up: Vec<f64> = input
            .iter()
            .flat_map(|x| [2.0 * f64::from(*x), 0.0])
            .collect();
        let shaped: Vec<f64> = (0..up.len())
            .map(|m| f64::from(part(fir(&up, m) as f32)))
            .collect();
        (0..input.len())
            .map(|n| fir(&shaped, 2 * n + sample) as f32)
            .collect()
    }

    #[test]
    fn polyphase_form_gives_the_direct_filter() {
        let input: Vec<f32> = (0..2_000)
            .map(|i| 0.8 * (2.0 * PI * 3_100.0 * i as f32 / RATE).sin())
            .collect();
        let clip = |x: f32| (4.0 * x).tanh();
        let mut over = Oversampler2x::new();
        let fast: Vec<f32> = input.iter().map(|x| over.process(*x, clip)).collect();
        let slow = direct(&input, clip);
        let error = fast
            .iter()
            .zip(&slow)
            .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(error < 2e-6, "{error}");
    }

    /// The part form has the filter of the direct form, half a frame later,
    /// for each size of the parts.
    #[test]
    fn block_form_gives_the_direct_filter() {
        let input: Vec<f32> = (0..2_000)
            .map(|i| 0.8 * (2.0 * PI * 3_100.0 * i as f32 / RATE).sin())
            .collect();
        let clip = |x: f32| (4.0 * x).tanh();
        let run = |size: usize| {
            let mut over = BlockOversampler2x::new();
            let mut out = input.clone();
            for part in out.chunks_mut(size) {
                over.process(part, |a, b| {
                    a.iter_mut().chain(b).for_each(|x| *x = clip(*x));
                });
            }
            out
        };
        let slow = direct_at(&input, clip, 0);
        let fast = run(PART);
        let error = (fast.iter().zip(&slow)).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(error < 2e-6, "{error}");
        for size in [1, 7, 31] {
            assert_eq!(run(size), fast, "{size}");
        }
    }

    /// The dry path is the input, and it is in phase with the oversampler: at
    /// each frequency the two paths differ only in level.
    #[test]
    fn frame_delay_is_in_phase_with_the_block_form() {
        for hz in [100.0, 5_000.0, 15_000.0] {
            let input: Vec<f32> = (0..9_600)
                .map(|i| (2.0 * PI * hz * i as f32 / RATE).sin())
                .collect();
            let (mut over, mut delay) = (BlockOversampler2x::new(), FrameDelay::new());
            let mut wet = input.clone();
            let mut dry = vec![0.0; input.len()];
            for (wet, out) in wet.chunks_mut(7).zip(dry.chunks_mut(7)) {
                delay.process(wet, out);
                over.process(wet, |_, _| {});
            }
            assert_eq!(dry[LATENCY..], input[..input.len() - LATENCY]);
            let level = crate::analysis::rms(&wet[96..]) / crate::analysis::rms(&dry[96..]);
            for (wet, dry) in wet[96..].iter().zip(&dry[96..]) {
                assert!((wet - level * dry).abs() < 1e-3, "{hz} Hz: {wet} {dry}");
            }
            assert!(!over.is_clear() && !delay.is_clear());
            over.reset();
            delay.reset();
            assert!(over.is_clear() && delay.is_clear());
        }
    }

    #[test]
    fn identity_part_delays_by_latency() {
        let mut over = Oversampler2x::new();
        let out: Vec<f32> = (0..40)
            .map(|i| over.process(if i == 0 { 1.0 } else { 0.0 }, |x| x))
            .collect();
        let peak = out
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i);
        assert_eq!(peak, Some(LATENCY));
    }

    /// A mix of the oversampler path and the dry path keeps the level of a
    /// sine: no frequency cancels. With a dry delay of whole frames, 15 kHz
    /// loses 1.1 dB at the mix 50 %.
    #[test]
    fn dry_delay_is_in_phase_with_the_oversampler() {
        for hz in [100.0, 1_000.0, 5_000.0, 9_000.0, 15_000.0] {
            let mut over = Oversampler2x::new();
            let mut dry = DryDelay::new();
            let mut last = 0.0_f32;
            let mut wet_peak = 0.0_f32;
            let mut dry_peak = 0.0_f32;
            for n in 0..9_600 {
                let x = (2.0 * PI * hz * n as f32 / RATE).sin();
                let wet = over.process(x, |x| x);
                let (d, right) = dry.process(x, x, 0.5);
                assert_eq!(d, right);
                if n > 100 {
                    last = last.max((wet - d).abs());
                    wet_peak = wet_peak.max(wet.abs());
                    dry_peak = dry_peak.max(d.abs());
                }
            }
            // 15 kHz has few samples for each period: the peak is a little low.
            assert!((dry_peak - 1.0).abs() < 0.02, "{hz} Hz: {dry_peak}");
            // The rest is the level of the two paths: no phase error adds to it.
            let level = (dry_peak - wet_peak).abs();
            assert!(last < level + 0.02, "{hz} Hz: {last}, level {level}");
        }
    }

    #[test]
    fn dry_delay_at_full_mix_is_a_delay_of_whole_frames() {
        let mut dry = DryDelay::new();
        for n in 0..100 {
            let out = dry.process(n as f32, -(n as f32), 1.0);
            let expected = n.max(LATENCY) - LATENCY;
            assert_eq!(out, (expected as f32, -(expected as f32)));
        }
        dry.reset();
        assert_eq!(dry.process(1.0, 1.0, 1.0), (0.0, 0.0));
    }

    #[test]
    fn hard_clip_aliases_less_than_without_oversampling() {
        // A clipped 5 kHz sine has harmonics above 24 kHz that fold back.
        let frequency = 5_000.0;
        let clip = |x: f32| (3.0 * x).clamp(-1.0, 1.0);
        let input = |i: usize| (2.0 * PI * frequency * i as f32 / RATE).sin();
        let mut over = Oversampler2x::new();
        let oversampled: Vec<f32> = (0..9_600).map(|i| over.process(input(i), clip)).collect();
        let plain: Vec<f32> = (0..9_600).map(|i| clip(input(i))).collect();
        // The 7th harmonic (35 kHz) folds to 13 kHz at 48 kHz. At 96 kHz it stays
        // at 35 kHz, and the down filter removes it.
        let alias = |signal: &[f32]| crate::analysis::magnitude(&signal[4_800..], 13_000.0, RATE);
        assert!(alias(&oversampled) < 0.5 * alias(&plain));
    }
}
