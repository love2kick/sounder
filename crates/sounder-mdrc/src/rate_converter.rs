//! The change from the sample rate of the chips to the sample rate of the project.
//!
//! The converter is a windowed sinc with 256 phases and a straight line between two phases. Its
//! place in the input is a whole number, so the block size does not change the result.

use std::f64::consts::PI;

/// The input samples for one output frame.
const TAPS: usize = 128;

/// The places of the filter between two input samples.
const PHASES: usize = 256;

/// The bits of a place after the input sample.
const FRACTION_BITS: u32 = 48;

/// The most output frames in one call.
pub(crate) const MAX_FRAMES: usize = 64;

/// The lowest sample rate of the output in Hz.
const LOWEST_RATE: f64 = 8_000.0;

/// The most input samples in one call: 64 frames at the lowest rate, for the faster clock.
pub(crate) const MAX_INPUT: usize = 2_048;

/// The middle of the filter slope in Hz at an output rate of 48 kHz.
///
/// With 128 taps, a tone that folds back below 20 kHz is then in the stop band.
const CUTOFF_AT_48K: f64 = 21_500.0;

/// The highest cutoff in Hz: the full hearing range is then flat.
const HIGHEST_CUTOFF: f64 = 32_000.0;

/// The shape of the Kaiser window: a stop band near -90 dB.
const WINDOW: f64 = 9.0;

/// A rate converter for one stereo signal. Its delay is 64 input samples (0.26 ms).
pub struct RateConverter {
    /// The filter for each phase, and one more row for the line after the last phase.
    kernel: Box<[[f32; TAPS]]>,
    /// The last [`TAPS`] input samples of the left and the right side, and space for the next.
    history: Box<[[f32; TAPS + MAX_INPUT]; 2]>,
    /// The place of the last output frame after the last input sample, in `2^-FRACTION_BITS`.
    place: u64,
    /// The input samples for one output frame, in the same unit.
    step: u64,
}

impl RateConverter {
    /// Make a converter from `input_rate` to `output_rate` in Hz.
    pub fn new(input_rate: f64, output_rate: f64) -> Self {
        let output_rate = output_rate.max(LOWEST_RATE);
        let cutoff = (CUTOFF_AT_48K / 48_000.0 * output_rate).min(HIGHEST_CUTOFF);
        let kernel = (0..=PHASES)
            .map(|phase| kernel_row(phase as f64 / PHASES as f64, 2.0 * cutoff / input_rate))
            .collect();
        Self {
            kernel,
            history: Box::new([[0.0; TAPS + MAX_INPUT]; 2]),
            place: 0,
            step: step(input_rate, output_rate),
        }
    }

    /// Forget the input before this call.
    pub fn clear(&mut self) {
        for side in self.history.iter_mut() {
            side.fill(0.0);
        }
        self.place = 0;
    }

    /// Take the last input samples and the place of `other`, so the sound continues.
    ///
    /// The samples keep their number and not their time. At the two clocks of the chip this moves
    /// 0.5 ms of the sound by 4 %.
    pub(crate) fn take_over(&mut self, other: &Self) {
        for (side, old) in self.history.iter_mut().zip(other.history.iter()) {
            side[..TAPS].copy_from_slice(&old[..TAPS]);
        }
        self.place = other.place;
    }

    /// Give the number of input samples that the next `frames` output frames need.
    pub fn input_len(&self, frames: usize) -> usize {
        ((self.place + self.step * frames as u64) >> FRACTION_BITS) as usize
    }

    /// Convert `input` to the output. Both sides of `output` have the same length, at most 64.
    ///
    /// # Panics
    ///
    /// Panics if `input` does not have [`input_len`](Self::input_len) samples, or if the output
    /// is longer than 64 frames.
    pub fn convert(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let [left, right] = output;
        let count = self.input_len(left.len());
        assert!(left.len() <= MAX_FRAMES && left.len() == right.len());
        for (history, input) in self.history.iter_mut().zip(input) {
            history[TAPS..TAPS + count].copy_from_slice(input);
        }
        if self.is_silent(count) {
            left.fill(0.0);
            right.fill(0.0);
            self.place += self.step * left.len() as u64;
        } else {
            for (left, right) in left.iter_mut().zip(right) {
                self.place += self.step;
                (*left, *right) = self.frame();
            }
        }
        self.place &= (1 << FRACTION_BITS) - 1;
        for history in self.history.iter_mut() {
            history.copy_within(count..count + TAPS, 0);
        }
    }

    /// Tell if the old and the `count` new input samples are all 0.
    fn is_silent(&self, count: usize) -> bool {
        let mut sides = self.history.iter();
        sides.all(|side| side[..TAPS + count].iter().all(|x| *x == 0.0))
    }

    /// Give the output at the present place.
    fn frame(&self) -> (f32, f32) {
        let first = (self.place >> FRACTION_BITS) as usize;
        let phase = (self.place >> (FRACTION_BITS - 8)) as usize % PHASES;
        // The bits below the phase as a number from 0 to 1.
        let rest = self.place & ((1 << (FRACTION_BITS - 8)) - 1);
        let between = rest as f32 / (1_u64 << (FRACTION_BITS - 8)) as f32;
        let rows = [&self.kernel[phase], &self.kernel[phase + 1]];
        let [left, right] = &*self.history;
        filter(
            rows,
            between,
            [&left[first..first + TAPS], &right[first..first + TAPS]],
        )
    }
}

/// Give the input samples for one output frame as a whole number of `2^-FRACTION_BITS`.
fn step(input_rate: f64, output_rate: f64) -> u64 {
    (input_rate / output_rate * (1_u64 << FRACTION_BITS) as f64).round() as u64
}

/// Apply the filter between two rows of the kernel to both sides.
#[inline]
fn filter(rows: [&[f32; TAPS]; 2], between: f32, sides: [&[f32]; 2]) -> (f32, f32) {
    // Eight sums side by side: the compiler makes vector code from them.
    const LANES: usize = 8;
    let mut left = [0.0; LANES];
    let mut right = [0.0; LANES];
    let [row, next] = rows.map(|row| row.as_chunks::<LANES>().0);
    let [left_in, right_in] = sides.map(|side| side.as_chunks::<LANES>().0);
    for (((row, next), left_in), right_in) in row.iter().zip(next).zip(left_in).zip(right_in) {
        for lane in 0..LANES {
            let weight = row[lane] + (next[lane] - row[lane]) * between;
            left[lane] += weight * left_in[lane];
            right[lane] += weight * right_in[lane];
        }
    }
    (left.iter().sum(), right.iter().sum())
}

/// Give the filter for a place `offset` (0 to 1) after the middle sample.
///
/// `band` is the cutoff relative to half the input rate. The sum of the row is 1, so a constant
/// input gives the same constant for each phase.
fn kernel_row(offset: f64, band: f64) -> [f32; TAPS] {
    let half = TAPS as f64 / 2.0;
    let row: [f64; TAPS] = std::array::from_fn(|tap| {
        let x = tap as f64 + 1.0 - half - offset;
        let edge = (1.0 - (x / half).powi(2)).max(0.0);
        sinc(band * x) * bessel(WINDOW * edge.sqrt())
    });
    let sum: f64 = row.iter().sum();
    row.map(|weight| (weight / sum) as f32)
}

/// Give `sin(πx) / (πx)`.
fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Give the modified Bessel function of order 0, the base of the Kaiser window.
fn bessel(x: f64) -> f64 {
    let mut term = 1.0;
    let mut sum = 1.0;
    for k in 1..40 {
        term *= (x / 2.0 / f64::from(k)).powi(2);
        sum += term;
    }
    sum
}

#[cfg(test)]
mod tests;
