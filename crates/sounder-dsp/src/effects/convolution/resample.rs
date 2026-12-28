//! The stretch of an impulse: a windowed sinc filter reads it at another speed.
//!
//! The frames go through the filter in groups of [`LANES`], both sides with the same filter
//! values. Each frame still adds its products in the order of the source, so its bits do not
//! depend on the groups.

use std::f32::consts::PI;

/// The zero crossings on each side of the interpolation filter.
const CROSSINGS: usize = 16;

/// The points of the filter table between two zero crossings.
const STEPS: usize = 256;

/// The frames that go through the filter together.
const LANES: usize = 4;

/// Read `frames` frames from the frame `start` of both sides at the speed 1 / `stretch`.
///
/// The gain at each frequency stays: the response at `hz` is the one of the
/// source at `hz * stretch`. A shorter impulse loses what is over the highest frequency.
pub(super) fn resample(
    sides: [&[f32]; 2],
    start: usize,
    frames: usize,
    stretch: f32,
) -> [Vec<f32>; 2] {
    let filter = Filter::new(stretch);
    let mut out = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
    let mut n = 0;
    while n < frames {
        let places: [Place; LANES] =
            std::array::from_fn(|lane| Place::new(start, n + lane, stretch));
        if n + LANES <= frames
            && let Some(group) = filter.group(sides, &places)
        {
            for (out, values) in out.iter_mut().zip(group) {
                out.extend(values);
            }
            n += LANES;
        } else {
            for (out, side) in out.iter_mut().zip(sides) {
                out.push(filter.frame(side, &places[0]));
            }
            n += 1;
        }
    }
    out
}

/// The place of a new frame in the source.
struct Place {
    whole: usize,
    rest: f32,
}

impl Place {
    fn new(start: usize, n: usize, stretch: f32) -> Self {
        let place = start as f64 + n as f64 / f64::from(stretch);
        let whole = place as usize;
        Self {
            whole,
            rest: (place - whole as f64) as f32,
        }
    }

    /// Give the way from the place to the source frame `from`, in frames.
    fn way_to(&self, from: usize) -> f32 {
        from as f32 - self.whole as f32 - self.rest
    }
}

/// The filter for one stretch.
struct Filter {
    /// One half of the windowed sinc: [`STEPS`] points for each zero crossing. Each point has
    /// its value and the step to the next point.
    table: Vec<[f32; 2]>,
    cutoff: f32,
    /// The source frames that the filter reads on each side of a place.
    reach: usize,
    gain: f32,
}

impl Filter {
    fn new(stretch: f32) -> Self {
        let cutoff = stretch.min(1.0);
        let points: Vec<f32> = (0..=CROSSINGS * STEPS + 1).map(point).collect();
        Self {
            table: (points.windows(2))
                .map(|pair| [pair[0], pair[1] - pair[0]])
                .collect(),
            cutoff,
            reach: (CROSSINGS as f32 / cutoff) as usize,
            gain: cutoff / stretch,
        }
    }

    /// Give the value of the filter for a source frame that is `way` frames from the place.
    #[inline(always)]
    fn value(&self, way: f32) -> f32 {
        let at = way.abs() * self.cutoff * STEPS as f32;
        let point = (at as i32).min((CROSSINGS * STEPS) as i32);
        let [value, step] = self.table[point as usize];
        value + step * (at - point as f32)
    }

    /// Give the frame at `place`. The source is silent before its start and after its end.
    fn frame(&self, side: &[f32], place: &Place) -> f32 {
        let from = (place.whole + 1).saturating_sub(self.reach);
        let to = (place.whole + self.reach + 1).min(side.len());
        let Some(part) = side.get(from..to) else {
            return 0.0;
        };
        let first = place.way_to(from);
        let sum: f32 = (part.iter().enumerate())
            .map(|(i, x)| x * self.value(first + i as f32))
            .sum();
        sum * self.gain
    }

    /// Give the frames at `places` of both sides, as [`Self::frame`] gives each one. `None` if
    /// the filter reads over an end of a side.
    fn group(&self, sides: [&[f32]; 2], places: &[Place; LANES]) -> Option<[[f32; LANES]; 2]> {
        let count = 2 * self.reach;
        let mut parts = [[&[][..]; LANES]; 2];
        let mut first = [0.0; LANES];
        for (lane, place) in places.iter().enumerate() {
            let from = (place.whole + 1).checked_sub(self.reach)?;
            for (parts, side) in parts.iter_mut().zip(sides) {
                parts[lane] = side.get(from..from + count)?;
            }
            first[lane] = place.way_to(from);
        }
        // A sum of the standard library starts with this zero too.
        let mut sums = [[-0.0_f32; LANES]; 2];
        for i in 0..count {
            let values = first.map(|first| self.value(first + i as f32));
            for (sums, parts) in sums.iter_mut().zip(&parts) {
                for lane in 0..LANES {
                    sums[lane] += parts[lane][i] * values[lane];
                }
            }
        }
        Some(sums.map(|side| side.map(|sum| sum * self.gain)))
    }
}

/// Give the point `n` of the filter table.
fn point(n: usize) -> f32 {
    if n == 0 {
        return 1.0;
    }
    let x = n as f32 / STEPS as f32;
    let place = (x / CROSSINGS as f32).min(1.0);
    let window = 0.42 + 0.5 * (PI * place).cos() + 0.08 * (2.0 * PI * place).cos();
    (PI * x).sin() / (PI * x) * window
}

#[cfg(test)]
mod tests;
