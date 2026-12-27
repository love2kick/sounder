//! A curve that a person draws: some points and a smooth line through them.
//!
//! The points have fixed inputs ([`INPUTS`]) and a free output. Silence stays
//! silence: the curve always goes through 0. Between two points the line is a
//! cubic that goes up only if the points go up, so it never goes over a point
//! (monotone cubic interpolation of Fritsch and Butland).

/// The number of points on each side of 0.
const SIDE: usize = 4;

/// The number of points that a person can move.
pub const POINTS: usize = 2 * SIDE;

/// The inputs of the points, from the lowest to the highest. 0 has no point.
pub const INPUTS: [f32; POINTS] = [-1.0, -0.75, -0.5, -0.25, 0.25, 0.5, 0.75, 1.0];

/// One side of the curve: the output over the distance of the input from 0.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Side {
    /// The factors of the cubic of each part, from the constant to the cube.
    /// The place in a part goes from 0 to 1.
    parts: [[f32; 4]; SIDE],
    /// The output at the last point and after it.
    end: f32,
}

impl Side {
    /// Make a side from the outputs at 0 and at its points, and the slope at
    /// each of them for the length of one part.
    fn new(outputs: [f32; SIDE + 1], slopes: [f32; SIDE + 1]) -> Self {
        let part = |n: usize| {
            let (from, to) = (outputs[n], outputs[n + 1]);
            let (start, end) = (slopes[n], slopes[n + 1]);
            let step = to - from;
            [
                from,
                start,
                3.0 * step - 2.0 * start - end,
                start + end - 2.0 * step,
            ]
        };
        Self {
            parts: std::array::from_fn(part),
            end: outputs[SIDE],
        }
    }

    #[inline]
    fn at(&self, distance: f32) -> f32 {
        let place = distance * SIDE as f32;
        let Some([a, b, c, d]) = self.parts.get(place as usize) else {
            return self.end;
        };
        let place = place - place.trunc();
        a + place * (b + place * (c + place * d))
    }
}

/// A curve through 0 and [`POINTS`] points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreeCurve {
    below: Side,
    above: Side,
}

impl FreeCurve {
    /// Make the curve from the outputs at [`INPUTS`].
    pub fn new(outputs: [f32; POINTS]) -> Self {
        let all: [f32; POINTS + 1] = std::array::from_fn(|n| match n {
            SIDE => 0.0,
            n if n < SIDE => outputs[n],
            n => outputs[n - 1],
        });
        let step = |n: usize| all[n + 1] - all[n];
        let slopes: [f32; POINTS + 1] = std::array::from_fn(|n| match n {
            0 => step(0),
            POINTS => step(POINTS - 1),
            n => {
                let (before, after) = (step(n - 1), step(n));
                // At a peak the line is flat.
                if before * after <= 0.0 {
                    0.0
                } else {
                    2.0 * before * after / (before + after)
                }
            }
        });
        Self {
            // The lower side goes down from 0: its slopes turn around.
            below: Side::new(
                std::array::from_fn(|n| all[SIDE - n]),
                std::array::from_fn(|n| -slopes[SIDE - n]),
            ),
            above: Side::new(
                std::array::from_fn(|n| all[SIDE + n]),
                std::array::from_fn(|n| slopes[SIDE + n]),
            ),
        }
    }

    /// Give the output for an input. After the last point the output stays.
    #[inline]
    pub fn at(&self, x: f32) -> f32 {
        let side = if x < 0.0 { &self.below } else { &self.above };
        side.at(x.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_steps_give_a_straight_line_that_stops_at_its_ends() {
        let line = FreeCurve::new(INPUTS);
        for n in -3_000..=3_000 {
            let x = n as f32 / 1_000.0;
            assert!((line.at(x) - x.clamp(-1.0, 1.0)).abs() < 1e-6, "{x}");
        }
        // Quiet sound keeps its precision.
        assert!((line.at(1e-7) / 1e-7 - 1.0).abs() < 1e-5);
    }

    #[test]
    fn the_curve_goes_through_its_points_and_through_0() {
        let points = [0.5, -1.0, -0.2, -0.3, 0.6, 0.1, 0.9, -0.4];
        let curve = FreeCurve::new(points);
        assert_eq!(curve.at(0.0), 0.0);
        assert_eq!(curve.at(-0.0), 0.0);
        for (x, y) in INPUTS.into_iter().zip(points) {
            assert!((curve.at(x) - y).abs() < 1e-6, "{x}: {}", curve.at(x));
        }
        assert_eq!((curve.at(-9.0), curve.at(f32::MAX)), (0.5, -0.4));
    }

    /// The line stays between its two points, and it has no step.
    #[test]
    fn the_curve_has_no_overshoot_and_no_jump() {
        for points in [
            [-1.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0, 1.0],
            [1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0],
            [-0.2, -0.9, -0.95, -0.4, 0.05, 0.1, 0.8, 0.85],
        ] {
            let curve = FreeCurve::new(points);
            let mut knots = points.to_vec();
            knots.insert(SIDE, 0.0);
            let mut last = curve.at(-1.0);
            for n in 0..8_000 {
                let y = curve.at(n as f32 / 4_000.0 - 1.0);
                let ends = [knots[n / 1_000], knots[n / 1_000 + 1]];
                let (low, high) = (ends[0].min(ends[1]), ends[0].max(ends[1]));
                assert!((low - 1e-5..=high + 1e-5).contains(&y), "{n}: {y}");
                assert!((y - last).abs() < 4e-3, "{n}: {last} {y}");
                last = y;
            }
        }
    }
}
