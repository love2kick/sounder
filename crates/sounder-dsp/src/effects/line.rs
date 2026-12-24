//! Parts of the effects with long lines: a delay line that gives slices, an
//! allpass filter, and the cross-fade to new lengths.

use crate::oversample::PART;
use crate::smoothed::Glide;

/// The time in seconds of the cross-fade to new lengths.
pub(super) const CROSS_SECONDS: f32 = 0.05;

/// The frames after the end of a line that repeat its start, so each read
/// of a part is one slice.
pub(super) const GUARD: usize = PART + 8;

/// The level under which a sound in a line ends (-180 dB). Without it a tail
/// decays into subnormal numbers and never ends.
pub(super) const END: f32 = 1e-9;

/// The number of allpass filters of one side.
pub(super) const ALLPASSES: usize = 4;

/// The fewest frames of a line and of an allpass filter: a part of a block
/// needs no sound of the same part, also at a low sample rate.
pub(super) const SHORTEST: usize = PART + 16;

/// The allpass coefficient at a diffusion of 1.
const DIFFUSION_MAX: f32 = 0.7;

/// The lengths of the allpass filters in ms at the factor 1, for each side.
const ALLPASS_MS: [[f32; ALLPASSES]; 2] = [[4.3, 6.1, 10.7, 15.1], [4.7, 6.7, 9.9, 14.3]];

/// Give the frames of a time in ms.
pub(super) fn frames(ms: f32, rate: f32) -> usize {
    (ms * 0.001 * rate).round() as usize
}

/// Give the frames of the allpass filters of each side for a factor of their lengths.
pub(super) fn allpass_frames(factor: f32, rate: f32) -> [[usize; ALLPASSES]; 2] {
    ALLPASS_MS.map(|side| side.map(|ms| frames(ms * factor, rate).max(SHORTEST)))
}

/// Give the coefficient of the allpass filters for a value of Diffusion.
pub(super) fn diffusion(value: f32) -> f32 {
    DIFFUSION_MAX * value
}

/// Give 0 for a sound that ends.
#[inline(always)]
pub(super) fn end(x: f32) -> f32 {
    if x.abs() < END { 0.0 } else { x }
}

/// A delay line that gives its frames as slices.
#[derive(Debug, Clone)]
pub(super) struct Line {
    /// The frames, and [`GUARD`] frames that repeat the first ones.
    buffer: Box<[f32]>,
    len: usize,
    write: usize,
}

impl Line {
    /// Make a line for delays of at most `longest` frames.
    pub(super) fn new(longest: usize) -> Self {
        let len = longest + GUARD;
        Self {
            buffer: vec![0.0; len + GUARD].into_boxed_slice(),
            len,
            write: 0,
        }
    }

    /// Give `count` frames from the one that is `delay` frames before the
    /// next write. `count` is at most [`GUARD`].
    #[inline]
    pub(super) fn frames(&self, delay: usize, count: usize) -> &[f32] {
        debug_assert!(count <= delay.min(GUARD) && delay <= self.len);
        let at = self.write + self.len - delay;
        let at = if at >= self.len { at - self.len } else { at };
        &self.buffer[at..at + count]
    }

    /// Write at most [`PART`] frames.
    #[inline]
    pub(super) fn write(&mut self, samples: &[f32]) {
        let first = samples.len().min(self.len - self.write);
        let (head, rest) = samples.split_at(first);
        self.put(self.write, head);
        self.put(0, rest);
        self.write += samples.len();
        if self.write >= self.len {
            self.write -= self.len;
        }
    }

    fn put(&mut self, at: usize, samples: &[f32]) {
        self.buffer[at..at + samples.len()].copy_from_slice(samples);
        if at < GUARD {
            let count = samples.len().min(GUARD - at);
            self.buffer[self.len + at..][..count].copy_from_slice(&samples[..count]);
        }
    }

    /// Fill the line with silence.
    pub(super) fn clear(&mut self) {
        self.buffer.fill(0.0);
    }
}

/// The lengths of a part: the old and the new ones, and the place of the
/// cross-fade between them (0 is the old one).
#[derive(Debug, Clone, Copy)]
pub(super) struct Crossing<G> {
    pub(super) old: G,
    pub(super) new: G,
    pub(super) place: Glide,
}

impl<G: Copy> Crossing<G> {
    /// Stay at some lengths.
    pub(super) fn at(lengths: G) -> Self {
        Self {
            old: lengths,
            new: lengths,
            place: Glide::at(0.0),
        }
    }

    /// Tell if the two lengths are not the same now.
    pub(super) fn runs(&self) -> bool {
        !self.place.is_zero()
    }

    /// Start a cross-fade to new lengths that moves by `step` in each part.
    pub(super) fn start(&mut self, new: G, step: f32) {
        self.new = new;
        self.place.to = step;
    }

    /// Go one part on by `step`. Give `true` if a cross-fade still runs.
    pub(super) fn go(&mut self, step: f32) -> bool {
        self.place.settle();
        if self.place.to >= 1.0 {
            self.old = self.new;
            self.place = Glide::at(0.0);
        } else if self.place.to > 0.0 {
            self.place.to = (self.place.to + step).min(1.0);
            return true;
        }
        false
    }
}

/// Run an allpass filter in place. Give the bits of the frames that went into its line.
pub(super) fn allpass(
    line: &mut Line,
    frames: usize,
    coefficients: &[f32; PART],
    samples: &mut [f32],
) -> u32 {
    let mut written = [0.0; PART];
    let written = &mut written[..samples.len()];
    let mut bits = 0;
    let delayed = line.frames(frames, samples.len());
    let values = delayed.iter().zip(coefficients);
    for ((x, v), (d, c)) in samples.iter_mut().zip(&mut *written).zip(values) {
        *v = end(*x + c * d);
        *x = d - c * *v;
        bits |= v.to_bits();
    }
    line.write(written);
    bits
}

/// Give the frames of silence after a part with the sample bits `written`, and clear them.
pub(super) fn silence_after(silent: usize, written: &mut u32) -> usize {
    match std::mem::take(written) {
        0 => silent.saturating_add(PART),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gives_the_frames_of_each_delay_over_its_end() {
        let mut line = Line::new(100);
        let mut written: Vec<f32> = vec![0.0; 200];
        for part in 0..40 {
            let samples: Vec<f32> = (0..part % PART + 1)
                .map(|n| (part * 100 + n) as f32)
                .collect();
            line.write(&samples);
            written.extend(samples);
            for delay in [1, 7, PART, 99, 100] {
                let count = delay.min(GUARD);
                let from = written.len() - delay;
                assert_eq!(line.frames(delay, count), &written[from..from + count]);
            }
        }
    }
}
