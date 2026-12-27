//! Filter coefficients that go in a line from one set to the next one.
//!
//! A device calculates new coefficients only each few frames. The line between
//! them has no steps, so a fast movement of the cutoff has no zipper noise.

use super::{CombCoefficients, FormantCoefficients, SvfCoefficients};

/// A set of numbers that two sets of the same kind can blend.
pub(crate) trait Blend: Copy + PartialEq {
    /// Give `f` of each number of this set and the same number of `other`.
    fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self;
}

/// A state variable filter with coefficients between two sets is stable: for each
/// set a step without input makes `ic1^2 + ic2^2` not larger, so a mix of two sets does the same.
impl Blend for SvfCoefficients {
    #[inline]
    fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            k: f(self.k, other.k),
            a1: f(self.a1, other.a1),
            a2: f(self.a2, other.a2),
            a3: f(self.a3, other.a3),
        }
    }
}

impl Blend for FormantCoefficients {
    #[inline]
    fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            bands: std::array::from_fn(|n| self.bands[n].zip(other.bands[n], &f)),
            levels: std::array::from_fn(|n| f(self.levels[n], other.levels[n])),
            k: f(self.k, other.k),
        }
    }
}

impl Blend for CombCoefficients {
    #[inline]
    fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        Self {
            delay: f(self.delay, other.delay),
            feedback: f(self.feedback, other.feedback),
            damp: f(self.damp, other.damp),
            gain: f(self.gain, other.gain),
        }
    }
}

impl<T: Blend> Blend for [T; 2] {
    #[inline]
    fn zip(self, other: Self, f: impl Fn(f32, f32) -> f32) -> Self {
        [self[0].zip(other[0], &f), self[1].zip(other[1], &f)]
    }
}

/// The part of the way to the target below which [`near`] is at the target.
const NEAR: f32 = 1e-5;

/// Give `now` after a step of `part` of the way to `to`. A set that is near its target gets there.
#[inline]
pub(crate) fn near<T: Blend>(now: T, to: T, part: f32) -> T {
    now.zip(to, |a, b| {
        if (b - a).abs() <= NEAR * b.abs() {
            b
        } else {
            a + (b - a) * part
        }
    })
}

/// Coefficients that move in a line to their target.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Gliding<T> {
    now: T,
    to: T,
    step: T,
    /// The frames to the target.
    left: u32,
}

impl<T: Blend> Gliding<T> {
    /// Start at `value` without a movement.
    pub(crate) fn new(value: T) -> Self {
        Self {
            now: value,
            to: value,
            step: value,
            left: 0,
        }
    }

    /// Start a line to `to` in `frames` frames.
    pub(crate) fn aim(&mut self, to: T, frames: u32) {
        self.to = to;
        self.left = if to == self.now { 0 } else { frames };
        let part = 1.0 / frames as f32;
        self.step = to.zip(self.now, |to, now| (to - now) * part);
    }

    /// Move one frame and give the coefficients.
    #[inline]
    pub(crate) fn next(&mut self) -> &T {
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.to
            } else {
                self.now.zip(self.step, |now, step| now + step)
            };
        }
        &self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ends_at_its_target() {
        let set = |hz| SvfCoefficients::pair(hz, 0.5, 48_000.0);
        let mut glide = Gliding::new(set(200.0));
        assert_eq!(*glide.next(), set(200.0));
        glide.aim(set(400.0), 8);
        let line: Vec<f32> = (0..8).map(|_| glide.next()[0].a2).collect();
        let (from, to) = (set(200.0)[0].a2, set(400.0)[0].a2);
        for (n, a2) in line.iter().enumerate() {
            let wanted = from + (to - from) * (n + 1) as f32 / 8.0;
            assert!((a2 - wanted).abs() < 1e-6, "{n}: {a2} {wanted}");
        }
        assert_eq!(*glide.next(), set(400.0));
    }

    /// A smooth way gets to its target exactly, so a device at rest does not move.
    #[test]
    fn a_smooth_way_ends_at_its_target() {
        let comb = |hz| CombCoefficients::new(hz, 0.7, false, 0.0, 48_000.0);
        let (mut now, to) = (comb(40.0), comb(4_000.0));
        let count = (0..10_000).find(|_| {
            now = near(now, to, 0.01);
            now == to
        });
        assert!(count.is_some_and(|n| n > 500), "{count:?}");
    }

    /// A state variable filter whose coefficients jump between two far cutoffs stays bounded.
    #[test]
    fn a_blended_filter_does_not_grow() {
        let mut filter = super::super::Svf::new();
        let ends = [40.0, 18_000.0].map(|hz| SvfCoefficients::new(hz, 0.04, 48_000.0));
        let mut glide = Gliding::new(ends[0]);
        filter.process_with(1.0, &ends[1]);
        let energy = |f: &super::super::Svf| f.ic1 * f.ic1 + f.ic2 * f.ic2;
        let mut last = energy(&filter);
        for n in 0..4_000 {
            if n % 8 == 0 {
                glide.aim(ends[n / 8 % 2], 8);
            }
            filter.process_with(0.0, glide.next());
            let now = energy(&filter);
            assert!(now <= last * 1.000_01 + 1e-30, "{n}: {last} {now}");
            last = now;
        }
    }
}
