//! The shape of an LFO that a person draws with points.
//!
//! The points and their rules are the ones of the Mod kit
//! ([`sounder_modkit::lfo::Shape`]): after the last point the line goes back to the
//! first one, two points at one phase make a jump, and a point at phase 1 ends the
//! shape there. This form has the lines ready, so a value for each frame costs little, and
//! it has a smooth line.

/// The highest number of points.
pub const MAX_POINTS: usize = 16;

/// The line from a point to the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// Straight lines with corners at the points.
    Corners,
    /// A smooth line through the points. It never goes over a point.
    Smooth,
    /// The value stays until the next point.
    Steps,
}

impl LineKind {
    /// The names for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Corners", "Smooth", "Steps"];

    /// Give the line for a parameter step.
    pub fn from_step(step: f32) -> Self {
        match step.round() as i32 {
            1 => Self::Smooth,
            2 => Self::Steps,
            _ => Self::Corners,
        }
    }
}

/// The part of the shape from one point to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Part {
    /// The phase of the point.
    start: f32,
    /// 1 over the length of the part.
    scale: f32,
    /// The factors of the cubic over the place in the part (0 to 1), from the
    /// constant to the cube.
    factors: [f32; 4],
}

/// A shape from 1 to [`MAX_POINTS`] points, for the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawnShape {
    parts: [Part; MAX_POINTS],
    count: usize,
}

impl DrawnShape {
    /// Make a shape from points in any order: the phase from 0 to 1 and the value
    /// from -1 to 1. It takes the first [`MAX_POINTS`] points. No point gives the value 0.
    pub fn new(points: impl IntoIterator<Item = [f32; 2]>, line: LineKind) -> Self {
        // An insertion sort keeps points at one phase in their order.
        let mut sorted = [[0.0; 2]; MAX_POINTS];
        let mut count = 0;
        for point in points.into_iter().take(MAX_POINTS) {
            let mut slot = count;
            while slot > 0 && sorted[slot - 1][0] > point[0] {
                sorted[slot] = sorted[slot - 1];
                slot -= 1;
            }
            sorted[slot] = point;
            count += 1;
        }
        let points = &sorted[..count.max(1)];
        let count = points.len();
        let next = |n: usize| (n + 1) % count;
        let length = |n: usize| {
            let turn = if n + 1 == count { 1.0 } else { 0.0 };
            points[next(n)][0] + turn - points[n][0]
        };
        let height = |n: usize| points[next(n)][1] - points[n][1];
        // The slope at a point: 0 at a peak and next to a jump, else a mean of the two sides
        // that never makes the line go over a point (Fritsch and Butland).
        let slope = |n: usize| {
            let before = (n + count - 1) % count;
            let (h0, h1) = (length(before), length(n));
            if h0 <= 0.0 || h1 <= 0.0 {
                return 0.0;
            }
            let (d0, d1) = (height(before) / h0, height(n) / h1);
            if d0 * d1 <= 0.0 {
                return 0.0;
            }
            let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
            (w0 + w1) / (w0 / d0 + w1 / d1)
        };
        let mut parts = [Part::default(); MAX_POINTS];
        for (n, part) in parts[..count].iter_mut().enumerate() {
            let ([start, from], length, step) = (points[n], length(n), height(n));
            part.start = start;
            part.scale = if length > 0.0 { 1.0 / length } else { 0.0 };
            part.factors = match line {
                LineKind::Corners => [from, step, 0.0, 0.0],
                LineKind::Steps => [from, 0.0, 0.0, 0.0],
                LineKind::Smooth => {
                    let (a, b) = (slope(n) * length, slope(next(n)) * length);
                    [from, a, 3.0 * step - 2.0 * a - b, a + b - 2.0 * step]
                }
            };
        }
        Self { parts, count }
    }

    /// Give the value at a phase from 0 to 1.
    #[inline]
    pub fn at(&self, phase: f32) -> f32 {
        let parts = &self.parts[..self.count];
        let phase = if phase < parts[0].start {
            phase + 1.0
        } else {
            phase
        };
        let after = parts[1..].iter().take_while(|part| part.start <= phase);
        let part = &parts[after.count()];
        let place = ((phase - part.start) * part.scale).min(1.0);
        let [a, b, c, d] = part.factors;
        a + place * (b + place * (c + place * d))
    }
}

#[cfg(test)]
mod tests {
    use sounder_modkit::lfo::{Point, Shape};

    use super::*;
    use crate::effects::testing::Noise;

    /// Give `count` random points. Some have the same phase, some are at the ends.
    fn random_points(noise: &mut Noise, count: usize) -> Vec<[f32; 2]> {
        (0..count)
            .map(|_| [(noise.next() * 6.0).round().abs() / 5.0, noise.next()])
            .map(|[x, y]| [x.min(1.0), y])
            .collect()
    }

    /// The corners and the steps are the shapes of the Mod kit.
    #[test]
    fn the_shape_has_the_values_of_the_mod_kit() {
        let mut noise = Noise(7);
        for count in 1..=MAX_POINTS {
            let mut points = random_points(&mut noise, count);
            points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            for (line, step) in [(LineKind::Corners, false), (LineKind::Steps, true)] {
                let kit: Vec<Point> = (points.iter())
                    .map(|[x, y]| Point {
                        step,
                        ..Point::new(*x, *y)
                    })
                    .collect();
                let (kit, shape) = (Shape::new(&kit), DrawnShape::new(points.clone(), line));
                for n in 0..1_000 {
                    let phase = n as f32 / 1_000.0;
                    let (a, b) = (kit.value_at(phase), shape.at(phase));
                    assert!((a - b).abs() < 1e-4, "{points:?} {line:?} {phase}: {a} {b}");
                }
            }
        }
    }

    /// The points can come in any order: a point can go past another one during a drag.
    #[test]
    fn the_order_of_the_points_has_no_meaning() {
        let points: [[f32; 2]; 3] = [[0.7, 0.5], [0.1, -1.0], [0.4, 1.0]];
        let mut sorted = points;
        sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for line in [LineKind::Corners, LineKind::Smooth, LineKind::Steps] {
            assert_eq!(DrawnShape::new(points, line), DrawnShape::new(sorted, line));
        }
        assert_eq!(DrawnShape::new([], LineKind::Smooth).at(0.3), 0.0);
        assert_eq!(DrawnShape::new([[0.5, 0.7]], LineKind::Smooth).at(0.1), 0.7);
    }

    /// The smooth line goes through its points, stays between two of them, and has no jump
    /// and no corner, also at the end of the cycle.
    #[test]
    fn the_smooth_line_has_no_overshoot_and_no_corner() {
        let points = [[0.1, -0.5], [0.3, 1.0], [0.45, 0.9], [0.8, -1.0]];
        let shape = DrawnShape::new(points, LineKind::Smooth);
        for [x, y] in points {
            assert!((shape.at(x) - y).abs() < 1e-5);
        }
        const COUNT: usize = 20_000;
        let at = |n: usize| shape.at((n % COUNT) as f32 / COUNT as f32);
        let mut last_step = at(1) - at(0);
        for n in 1..=COUNT {
            let (y, step) = (at(n), at(n + 1) - at(n));
            assert!((-1.0..=1.0).contains(&y));
            // The steepest line is 12 per cycle: 0.0006 for each step.
            assert!((step - last_step).abs() < 2e-5, "{n}: {last_step} {step}");
            last_step = step;
        }
        // Between the points 2 and 3 the line only falls.
        let falls = (6_001..9_000).all(|n| at(n + 1) <= at(n) + 1e-6);
        assert!(falls);
    }
}
