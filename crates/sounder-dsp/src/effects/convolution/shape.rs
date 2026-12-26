//! The changes of an impulse before its transform: the part that sounds, the
//! stretch and the fades. This work is not for the audio thread.

use std::borrow::Cow;
use std::f32::consts::{FRAC_PI_2, PI};
use std::ops::Range;

use super::kernel::longest;
use super::{FADE_IN, FADE_OUT, LENGTH, PARAMS, START, STRETCH};

/// The zero crossings on each side of the interpolation filter.
const CROSSINGS: usize = 16;

/// The points of the filter table between two zero crossings.
const STEPS: usize = 256;

/// The values that change the impulse. The default changes nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    start: f32,
    length: f32,
    fade_in: f32,
    fade_out: f32,
    stretch: f32,
}

impl Shape {
    /// Take the shape from the parameter values of a reverb. A missing value has its default.
    pub fn new(values: &[f32]) -> Self {
        let value = |index: usize| {
            let info = &PARAMS[index];
            info.clamp(values.get(index).copied().unwrap_or(info.default))
        };
        Self {
            start: value(START),
            length: value(LENGTH),
            fade_in: value(FADE_IN),
            fade_out: value(FADE_OUT),
            stretch: value(STRETCH),
        }
    }

    /// Tell if the impulse stays as it is, bit for bit.
    pub fn is_neutral(&self) -> bool {
        *self == Self::new(&[])
    }

    /// Give the bits of the values: two shapes with the same bits give the same impulse.
    pub fn bits(&self) -> [u32; 5] {
        [
            self.start,
            self.length,
            self.fade_in,
            self.fade_out,
            self.stretch,
        ]
        .map(f32::to_bits)
    }

    /// The factor of the length.
    pub(super) fn stretch(&self) -> f32 {
        self.stretch
    }

    /// Give the frames of an impulse of `frames` frames that sound: at least one of them.
    pub(super) fn range(&self, frames: usize) -> Range<usize> {
        let at = |part: f32| (f64::from(part) * frames as f64).round() as usize;
        let start = at(self.start).min(frames.saturating_sub(1));
        start..(start + at(self.length).max(1)).min(frames)
    }

    /// Give the impulse that sounds at a sample rate in Hz.
    pub(super) fn apply<'a>(&self, sides: [&'a [f32]; 2], sample_rate: f32) -> [Cow<'a, [f32]>; 2] {
        if self.is_neutral() {
            return sides.map(Cow::Borrowed);
        }
        let range = self.range(sides[0].len().max(sides[1].len()));
        let table = (self.stretch != 1.0).then(filter_table);
        let frames = (range.len() as f64 * f64::from(self.stretch)).round() as usize;
        let frames = frames.clamp(1, longest(sample_rate));
        sides.map(|side| {
            let mut out = match &table {
                Some(table) => resample(side, range.start, frames, self.stretch, table),
                None => (range.clone().take(frames))
                    .map(|n| side.get(n).copied().unwrap_or(0.0))
                    .collect(),
            };
            self.fade(&mut out);
            Cow::Owned(out)
        })
    }

    /// Fade the start and the end of the impulse.
    fn fade(&self, side: &mut [f32]) {
        let frames = side.len();
        let count = |part: f32| (part * frames as f32).round() as usize;
        let gain = |n: usize, count: usize| (FRAC_PI_2 * n as f32 / count as f32).sin().powi(2);
        let (fade_in, fade_out) = (count(self.fade_in), count(self.fade_out));
        for (n, x) in side.iter_mut().take(fade_in).enumerate() {
            *x *= gain(n, fade_in);
        }
        for (n, x) in side.iter_mut().rev().take(fade_out).enumerate() {
            *x *= gain(n, fade_out);
        }
    }
}

/// Make one half of a windowed sinc filter: [`STEPS`] points for each zero crossing.
fn filter_table() -> Vec<f32> {
    // One more point, so a read between two points stays in the table.
    (0..=CROSSINGS * STEPS + 1)
        .map(|n| {
            let x = n as f32 / STEPS as f32;
            let place = (x / CROSSINGS as f32).min(1.0);
            let window = 0.42 + 0.5 * (PI * place).cos() + 0.08 * (2.0 * PI * place).cos();
            if n == 0 {
                1.0
            } else {
                (PI * x).sin() / (PI * x) * window
            }
        })
        .collect()
}

/// Read `frames` frames from the frame `start` of a side at the speed 1 / `stretch`.
///
/// The gain at each frequency stays: the response at `hz` is the one of the
/// source at `hz * stretch`. A shorter impulse loses what is over the highest frequency.
fn resample(side: &[f32], start: usize, frames: usize, stretch: f32, table: &[f32]) -> Vec<f32> {
    let cutoff = stretch.min(1.0);
    let reach = CROSSINGS as f32 / cutoff;
    let gain = cutoff / stretch;
    (0..frames)
        .map(|n| {
            let place = start as f64 + n as f64 / f64::from(stretch);
            let whole = place as usize;
            let rest = (place - whole as f64) as f32;
            let from = (whole + 1).saturating_sub(reach as usize);
            let to = (whole + reach as usize + 1).min(side.len());
            let Some(part) = side.get(from..to) else {
                return 0.0;
            };
            let first = from as f32 - whole as f32 - rest;
            let sum: f32 = (part.iter().enumerate())
                .map(|(i, x)| {
                    let at = (first + i as f32).abs() * cutoff * STEPS as f32;
                    let point = (at as usize).min(CROSSINGS * STEPS);
                    let value =
                        table[point] + (table[point + 1] - table[point]) * (at - point as f32);
                    x * value
                })
                .sum();
            sum * gain
        })
        .collect()
}
