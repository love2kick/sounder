//! Four times oversampling on top of a [`BlockOversampler2x`].
//!
//! The samples at four times the rate are the ones of the doubled rate and
//! one more after each of them. A filter with the same length in time gives both:
//! its taps with an even index are the half-band filter. Thus four times
//! the rate has the same delay ([`LATENCY`](super::LATENCY) whole frames) and the same
//! frequency response as two times the rate, and the output is the mean of
//! two sums: the one of [`BlockOversampler2x`] and the one of the samples in
//! between. The first one goes on when the samples in between start or end,
//! so a line between the two sums has no click and no jump in time.

use std::ops::Range;

use super::{BlockOversampler2x, PART, PAST, TAPS, windowed_sinc};
use crate::silence::is_silent;

/// The part of the samples in between in the output at four times the rate.
pub const SHARE: f32 = 0.5;

/// The number of taps for each of the two samples in between of a frame.
const QUARTERS: usize = TAPS / 2;

/// The number of samples that a part needs from before it.
const BEFORE: usize = QUARTERS;

/// The taps between the taps of the half-band filter.
#[derive(Debug, Clone, Copy)]
pub struct QuarterTaps([f32; QUARTERS]);

impl Default for QuarterTaps {
    fn default() -> Self {
        Self::new()
    }
}

impl QuarterTaps {
    /// Make the taps of the first sample in between. The second one has them in
    /// the other order: the filter is symmetric.
    pub fn new() -> Self {
        let center = (TAPS / 2) as f32;
        let mut taps = std::array::from_fn(|n| windowed_sinc(2.0 * n as f32 + 0.5, center));
        let sum: f32 = taps.iter().sum();
        // The input of the oversampler is times 2, so the sum 0.5 keeps the level.
        taps.iter_mut().for_each(|tap| *tap *= 0.5 / sum);
        Self(taps)
    }

    /// Add up the products of the taps with a history, for all frames of `out`.
    /// `newest` is the place of the newest sample of the first frame. The taps are in their
    /// order for `forward`, else in the other one.
    #[inline(always)]
    fn add(&self, history: &[f32], newest: usize, forward: bool, out: &mut [f32]) {
        for n in 0..QUARTERS {
            let tap = self.0[if forward { n } else { QUARTERS - 1 - n }];
            for (sum, x) in out.iter_mut().zip(&history[newest - n..]) {
                *sum += tap * x;
            }
        }
    }
}

/// The samples in between of one channel after the curve.
#[derive(Debug, Clone, Copy)]
pub struct Quarters {
    /// The sample after the first and after the second sample of each pair.
    samples: [[f32; BEFORE + PART]; 2],
}

impl Default for Quarters {
    fn default() -> Self {
        Self::new()
    }
}

impl Quarters {
    /// Make an empty history.
    pub fn new() -> Self {
        Self {
            samples: [[0.0; BEFORE + PART]; 2],
        }
    }

    /// Tell if the history holds only silence.
    pub fn is_clear(&self) -> bool {
        (self.samples.iter()).all(|history| history[..BEFORE].iter().all(|&x| is_silent(x)))
    }

    /// Clear the history.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Give the samples in between for the input of `over`.
    fn up(&mut self, taps: &QuarterTaps, over: &BlockOversampler2x, new: Range<usize>) {
        for (history, forward) in self.samples.iter_mut().zip([true, false]) {
            let out = &mut history[new.clone()];
            out.fill(0.0);
            taps.add(&over.input, PAST, forward, out);
        }
    }

    /// Give the frames of the samples after the curve and keep their end for the next part.
    fn down(&mut self, taps: &QuarterTaps, out: &mut [f32]) {
        let frames = out.len();
        // The samples in between of a frame are after its first sample: the output needs the
        // ones of the frames before it.
        for (history, forward) in self.samples.iter_mut().zip([false, true]) {
            taps.add(history, BEFORE - 1, forward, out);
            history.copy_within(frames..frames + BEFORE, 0);
        }
    }
}

impl BlockOversampler2x {
    /// Run `curve` on a part of at most [`PART`] frames in place at four times
    /// the rate. `curve` gets the four samples of each frame in the order of
    /// the time. `share` gives the part of the samples in between for each frame: 0 is
    /// the output of [`Self::process`], [`SHARE`] the one of four times the rate.
    ///
    /// # Panics
    ///
    /// Panics if the part has more than [`PART`] frames.
    pub fn process_4x(
        &mut self,
        (quarters, taps): (&mut Quarters, &QuarterTaps),
        part: &mut [f32],
        share: impl Fn(usize) -> f32,
        curve: impl FnOnce([&mut [f32]; 4]),
    ) {
        let frames = part.len();
        let new = self.up(part);
        let between = BEFORE..BEFORE + frames;
        quarters.up(taps, self, between.clone());
        let [second, fourth] = &mut quarters.samples;
        curve([
            &mut self.first[new.clone()],
            &mut second[between.clone()],
            &mut self.second[new],
            &mut fourth[between],
        ]);
        self.down(part);
        let mut sums = [0.0; PART];
        let sums = &mut sums[..frames];
        quarters.down(taps, sums);
        for (frame, (out, sum)) in part.iter_mut().zip(sums).enumerate() {
            *out += (*sum - *out) * share(frame);
        }
        self.shift(frames);
    }
}

#[cfg(test)]
mod tests;
