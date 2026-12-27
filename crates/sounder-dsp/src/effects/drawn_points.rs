//! The parameters of a shape that a person draws ([`DrawnShape`]): the line, the number of
//! points, and the time and the level of each point. The auto pan and the LFO modulator have them.

use super::drawn_shape::{DrawnShape, LineKind, MAX_POINTS};
use super::side_lfo::LfoWave;
use crate::lfo::LfoShape;
use crate::param::{ParamInfo, Unit};

/// The section of the parameters.
const GROUP: &str = "Drawn shape";

/// The names of the shapes of an LFO with a drawn one after the fixed ones.
pub const SHAPES: [&str; LfoShape::NAMES.len() + 1] = {
    let mut names = ["Drawn"; LfoShape::NAMES.len() + 1];
    let mut n = 0;
    while n < LfoShape::NAMES.len() {
        names[n] = LfoShape::NAMES[n];
        n += 1;
    }
    names
};

/// The step of the drawn shape in [`SHAPES`].
pub const DRAWN: f32 = LfoShape::NAMES.len() as f32;

/// The parameter of the line between the points.
pub const LINE: ParamInfo = ParamInfo::stepped("Line", &LineKind::NAMES, 0).in_group(GROUP);

/// The parameter of the number of points.
pub const COUNT: ParamInfo =
    ParamInfo::linear("Points", 1.0, MAX_POINTS as f32, 2.0, Unit::Integer).in_group(GROUP);

const fn point(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group(GROUP)
}

/// The time and the level of each point. The start is a falling and a rising line.
pub const POINTS: [ParamInfo; 2 * MAX_POINTS] = [
    point("Point 1 time", 0.0),
    point("Point 1 level", 1.0),
    point("Point 2 time", 0.5),
    point("Point 2 level", 0.0),
    point("Point 3 time", 1.0),
    point("Point 3 level", 1.0),
    point("Point 4 time", 1.0),
    point("Point 4 level", 1.0),
    point("Point 5 time", 1.0),
    point("Point 5 level", 1.0),
    point("Point 6 time", 1.0),
    point("Point 6 level", 1.0),
    point("Point 7 time", 1.0),
    point("Point 7 level", 1.0),
    point("Point 8 time", 1.0),
    point("Point 8 level", 1.0),
    point("Point 9 time", 1.0),
    point("Point 9 level", 1.0),
    point("Point 10 time", 1.0),
    point("Point 10 level", 1.0),
    point("Point 11 time", 1.0),
    point("Point 11 level", 1.0),
    point("Point 12 time", 1.0),
    point("Point 12 level", 1.0),
    point("Point 13 time", 1.0),
    point("Point 13 level", 1.0),
    point("Point 14 time", 1.0),
    point("Point 14 level", 1.0),
    point("Point 15 time", 1.0),
    point("Point 15 level", 1.0),
    point("Point 16 time", 1.0),
    point("Point 16 level", 1.0),
];

/// Give the parameter list of a device: `first`, and then [`POINTS`].
///
/// # Panics
///
/// If `N` is not the length of both lists.
pub const fn with_points<const M: usize, const N: usize>(first: [ParamInfo; M]) -> [ParamInfo; N] {
    assert!(N == M + POINTS.len());
    let mut all = [POINTS[0]; N];
    let mut n = 0;
    while n < N {
        all[n] = if n < M { first[n] } else { POINTS[n - M] };
        n += 1;
    }
    all
}

/// The places of the parameters of a drawn shape in the list of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawnParams {
    /// The index of the shape: one of [`SHAPES`].
    pub shape: usize,
    /// The index of the line.
    pub line: usize,
    /// The index of the number of points.
    pub count: usize,
    /// The index of the time of point 1. Its level follows, then the other points.
    pub first: usize,
}

impl DrawnParams {
    /// Tell if parameter `index` changes the wave.
    pub fn has(&self, index: usize) -> bool {
        index == self.shape
            || index == self.line
            || index == self.count
            || (self.first..self.first + 2 * MAX_POINTS).contains(&index)
    }

    /// Give the wave of the parameter values that `value` gives. Does not allocate.
    pub fn wave(&self, value: impl Fn(usize) -> f32) -> LfoWave {
        if value(self.shape) != DRAWN {
            return LfoWave::Fixed(LfoShape::from_step(value(self.shape)));
        }
        let count = value(self.count).round() as usize;
        let points = (0..count).map(|n| {
            let place = self.first + 2 * n;
            [value(place), 2.0 * value(place + 1) - 1.0]
        });
        let line = LineKind::from_step(value(self.line));
        LfoWave::Drawn(DrawnShape::new(points, line))
    }

    /// Give the points that `value` gives: the time and the level of each one.
    pub fn points(&self, value: impl Fn(usize) -> f32) -> Vec<[f32; 2]> {
        (0..value(self.count).round() as usize)
            .map(|n| [0, 1].map(|part| value(self.first + 2 * n + part)))
            .collect()
    }

    /// Give the parameter changes that store `points` (the time and the level, 0
    /// to 1). Points after [`MAX_POINTS`] are lost.
    pub fn point_changes(&self, points: &[[f32; 2]]) -> Vec<(usize, f32)> {
        let kept = &points[..points.len().min(MAX_POINTS)];
        let values = kept.iter().flatten().enumerate();
        std::iter::once((self.count, kept.len() as f32))
            .chain(values.map(|(n, value)| (self.first + n, *value)))
            .collect()
    }

    /// Give the parameter changes that draw a fixed `shape` with points, or `None` for a random one.
    pub fn draw(&self, shape: LfoShape) -> Option<Vec<(usize, f32)>> {
        let (line, points) = drawing(shape)?;
        let mut changes = self.point_changes(&points);
        changes.extend([(self.shape, DRAWN), (self.line, line as usize as f32)]);
        Some(changes)
    }
}

/// Give the line and the points (the time and the level) that draw `shape`, or
/// `None` for a random shape.
pub fn drawing(shape: LfoShape) -> Option<(LineKind, Vec<[f32; 2]>)> {
    use sounder_modkit::lfo::LfoDef;
    let (line, points) = match shape {
        LfoShape::Sine => (
            LineKind::Smooth,
            // Each other one of 16 points: the line is smooth between them.
            LfoDef::sine().into_iter().step_by(2).collect(),
        ),
        LfoShape::Triangle => (LineKind::Corners, LfoDef::triangle()),
        LfoShape::SawUp => (LineKind::Corners, LfoDef::saw()),
        LfoShape::SawDown => (LineKind::Corners, LfoDef::ramp_down()),
        LfoShape::Square => (LineKind::Steps, LfoDef::square()),
        LfoShape::SampleHold | LfoShape::Random => return None,
    };
    let points = points.iter().map(|p| [p.x, 0.5 + 0.5 * p.y]);
    Some((line, points.collect()))
}
