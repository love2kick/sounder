//! The curves of the time shaper as pieces without a step: the rule of a piece, and the curve
//! that a person draws with points.
//!
//! A drawn curve has a line for each part: straight, smooth or a step. It is flat before its
//! first and after its last point. It can run some times in one pattern.

use crate::effects::drawn_shape::LineKind;

/// The highest number of points of a drawn curve.
pub const MAX_POINTS: usize = 16;

/// How often a drawn curve can run in one pattern, for each step of its parameter.
pub const REPEATS: [u8; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// A position this much before a line counts as on the line (quarter notes).
/// It takes the rounding of the positions, not a frame.
pub(super) const EPS: f64 = 1e-6;

/// The rule of one part of a curve: the value for a position `q` in the pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Law {
    /// A line through `offset` at `at` with a slope.
    Line { at: f64, offset: f64, slope: f64 },
    /// The tape slows down from `at` on and stops after `length`.
    Stop { at: f64, length: f64 },
    /// The hand moves the record back and forth, `depth` back, once in each quarter note.
    Scratch { depth: f64 },
    /// A smooth line from `at` on. The factors are for the place in the part, from 0 to 1.
    Smooth {
        at: f64,
        length: f64,
        factors: [f64; 4],
    },
}

/// A part of a curve without a step. All positions are in quarter notes from the pattern start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Piece {
    pub(super) start: f64,
    pub(super) end: f64,
    pub(super) law: Law,
}

impl Piece {
    pub(super) fn line(start: f64, end: f64, offset: f64, slope: f64) -> Self {
        Self {
            start,
            end,
            law: Law::Line {
                at: start,
                offset,
                slope,
            },
        }
    }

    /// Give the offset at `q` and its slope (0 is the normal speed, 1 stands
    /// still, 2 plays backwards). A position out of the piece continues its rule.
    pub(super) fn at(&self, q: f64) -> (f64, f32) {
        let (offset, slope) = match self.law {
            Law::Line { at, offset, slope } => (offset + slope * (q - at), slope),
            Law::Stop { at, length } => {
                let t = (q - at).clamp(0.0, length);
                (t * t / (2.0 * length), t / length)
            }
            Law::Scratch { depth } => {
                let (sin, cos) = (std::f64::consts::TAU * q).sin_cos();
                (
                    0.5 * depth * (1.0 - cos),
                    std::f64::consts::PI * depth * sin,
                )
            }
            Law::Smooth {
                at,
                length,
                factors: [a, b, c, d],
            } => {
                let place = (q - at) / length;
                // In front of its start the line is straight: a fade reads there.
                let t = place.max(0.0);
                let slope = b + t * (2.0 * c + t * 3.0 * d);
                let offset = a + t * (b + t * (c + t * d)) + place.min(0.0) * b;
                (offset, slope / length)
            }
        };
        // The curve reads only the past.
        if offset > 0.0 {
            (offset, slope as f32)
        } else {
            (0.0, 0.0)
        }
    }
}

/// A point of a drawn curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurvePoint {
    /// The place in the curve, from 0 to 1.
    pub time: f32,
    /// The value: how far back the sound is as a part of the pattern length, or the level.
    pub value: f32,
    /// The line to the next point.
    pub line: LineKind,
}

impl CurvePoint {
    /// Make a point.
    pub const fn new(time: f32, value: f32, line: LineKind) -> Self {
        Self { time, value, line }
    }
}

/// What is next to a part of a drawn curve, for the slope of a smooth line at that end.
#[derive(Debug, Clone, Copy)]
enum Side {
    /// A flat line.
    Flat,
    /// A jump or the end of the curve.
    End,
    /// A line with a length and a slope.
    Line(f64, f64),
}

/// A curve that a person draws, for the audio thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DrawnCurve {
    count: usize,
    /// The points in the order of the time.
    points: [CurvePoint; MAX_POINTS],
    /// How often the curve runs in one pattern.
    repeats: f64,
}

impl DrawnCurve {
    /// Make a curve from points in any order that runs `repeats` times in a pattern. It takes the
    /// first [`MAX_POINTS`] points.
    pub(super) fn new(points: impl IntoIterator<Item = CurvePoint>, repeats: u8) -> Self {
        let mut sorted = [CurvePoint::new(0.0, 0.0, LineKind::Corners); MAX_POINTS];
        let mut count = 0;
        for point in points.into_iter().take(MAX_POINTS) {
            // Automation can give the points in any order: an insertion sort
            // keeps points at the same time in their order.
            let mut slot = count;
            while slot > 0 && sorted[slot - 1].time > point.time {
                sorted[slot] = sorted[slot - 1];
                slot -= 1;
            }
            sorted[slot] = point;
            count += 1;
        }
        Self {
            count,
            points: sorted,
            repeats: f64::from(repeats.max(1)),
        }
    }

    /// Give the piece at `q` of a pattern of `length` quarter notes. The values go from 0 to `height`.
    pub(super) fn piece(&self, q: f64, length: f64, height: f64) -> Piece {
        let cycle = length / self.repeats;
        let start = (q / cycle).floor().clamp(0.0, self.repeats - 1.0) * cycle;
        let points = &self.points[..self.count];
        let time = |n: usize| start + f64::from(points[n].time) * cycle;
        let value = |n: usize| f64::from(points[n].value) * height;
        let after = (0..self.count).find(|n| time(*n) > q);
        let before = after.unwrap_or(self.count).checked_sub(1);
        match (before, after) {
            (Some(a), Some(b)) => {
                let (x0, x1, y0, y1) = (time(a), time(b), value(a), value(b));
                match points[a].line {
                    LineKind::Corners => Piece::line(x0, x1, y0, (y1 - y0) / (x1 - x0).max(EPS)),
                    LineKind::Steps => Piece::line(x0, x1, y0, 0.0),
                    LineKind::Smooth => Piece {
                        start: x0,
                        end: x1,
                        law: self.smooth(a, x0, (cycle, height)),
                    },
                }
            }
            (Some(n), None) => Piece::line(time(n), start + cycle, value(n), 0.0),
            (None, Some(n)) => Piece::line(start, time(n), value(n), 0.0),
            (None, None) => Piece::line(start, start + cycle, 0.0, 0.0),
        }
    }

    /// Give the smooth line from point `n` to the next one, which starts at `at`. It goes over no
    /// point (the slopes are at most 3 times the ones of its neighbors, as Fritsch and Carlson
    /// give it), and three points of a parabola give the parabola: a tape that stops.
    fn smooth(&self, n: usize, at: f64, (cycle, height): (f64, f64)) -> Law {
        let (a, b) = (self.points[n], self.points[n + 1]);
        let length = f64::from(b.time - a.time) * cycle;
        let step = f64::from(b.value - a.value) * height;
        let slope = step / length;
        let scaled = |side: Side| match side {
            Side::Line(length, slope) => Side::Line(length * cycle, slope * height / cycle),
            side => side,
        };
        let (before, after) = (scaled(self.before(n)), scaled(self.after(n + 1)));
        let first = slope_at(before, (length, slope), after) * length;
        let last = slope_at(after, (length, slope), before) * length;
        Law::Smooth {
            at,
            length,
            factors: [
                f64::from(a.value) * height,
                first,
                3.0 * step - 2.0 * first - last,
                first + last - 2.0 * step,
            ],
        }
    }

    /// Give the line from point `n` to the next one as a [`Side`].
    fn part(&self, n: usize) -> Side {
        let (a, b) = (self.points[n], self.points[n + 1]);
        let length = f64::from(b.time - a.time);
        if length <= EPS {
            return Side::End;
        }
        Side::Line(length, f64::from(b.value - a.value) / length)
    }

    /// Tell if the end of the curve is the start of its next run without a jump.
    fn is_closed(&self) -> bool {
        let (first, last) = (self.points[0], self.points[self.count - 1]);
        self.count > 1 && first.time <= 0.0 && last.time >= 1.0 && first.value == last.value
    }

    /// Give what is before point `n`.
    fn before(&self, n: usize) -> Side {
        let line = match n.checked_sub(1) {
            Some(n) => n,
            None if self.is_closed() => self.count - 2,
            None if self.points[0].time > 0.0 => return Side::Flat,
            None => return Side::End,
        };
        // A step ends with a jump.
        if self.points[line].line == LineKind::Steps {
            return Side::End;
        }
        self.part(line)
    }

    /// Give what is after point `n`.
    fn after(&self, n: usize) -> Side {
        let line = if n + 1 < self.count {
            n
        } else if self.is_closed() {
            0
        } else if self.points[n].time < 1.0 {
            return Side::Flat;
        } else {
            return Side::End;
        };
        match self.part(line) {
            Side::Line(..) if self.points[line].line == LineKind::Steps => Side::Flat,
            side => side,
        }
    }
}

/// Give the slope of a smooth line with a length and a mean slope at the end next to `near`. `far`
/// is at its other end.
fn slope_at(near: Side, (length, slope): (f64, f64), far: Side) -> f64 {
    let limit = |wanted: f64, most: f64| {
        if wanted * slope <= 0.0 {
            0.0
        } else {
            wanted.clamp(-most.abs(), most.abs())
        }
    };
    match near {
        Side::Flat => 0.0,
        Side::Line(_, other) if other * slope <= 0.0 => 0.0,
        Side::Line(other_length, other) => {
            let mean = (other_length * slope + length * other) / (length + other_length);
            limit(mean, 3.0 * slope.abs().min(other.abs()))
        }
        Side::End => match far {
            Side::End => slope,
            Side::Flat => 1.5 * slope,
            Side::Line(far_length, far) => {
                let turn = length * (slope - far) / (length + far_length);
                limit(slope + turn, 3.0 * slope)
            }
        },
    }
}
