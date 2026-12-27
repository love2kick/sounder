//! The curves of the time shaper for a picture: the pattern, the gate and the volume of parameter
//! values, the points of a drawn curve, and a pattern as points.

use super::curve::{CurvePoint, DrawnCurve, EPS, MAX_POINTS, REPEATS};
use super::reader::{Setup, drawn_curve};
use super::{CurveParams, DRAWN, GATE_WIDTH, PARAMS, VOLUME_CURVE, VOLUME_ON};
use crate::effects::drawn_shape::LineKind;

/// Give the value of a parameter from saved values.
fn value(params: &[f32], index: usize) -> f32 {
    let info = &PARAMS[index];
    info.clamp(params.get(index).copied().unwrap_or(info.default))
}

/// The curves of parameter values. A place in the pattern goes from 0 to 1.
#[derive(Debug, Clone)]
pub struct Curves {
    setup: Setup,
    volume: DrawnCurve,
    has_volume: bool,
    gate_width: f64,
    /// The length of the pattern in quarter notes.
    length: f64,
}

impl Curves {
    /// Take the curves of `params` for a bar of `bar_beats` quarter notes.
    pub fn new(params: &[f32], bar_beats: f64) -> Self {
        let value = |index| value(params, index);
        let setup = Setup::new(value);
        Self {
            setup,
            volume: drawn_curve(&VOLUME_CURVE, value),
            has_volume: value(VOLUME_ON) >= 0.5,
            gate_width: f64::from(value(GATE_WIDTH)),
            length: bar_beats * setup.bars,
        }
    }

    /// The length of the pattern in quarter notes.
    pub fn length(&self) -> f64 {
        self.length
    }

    /// Give how far back the sound at `x` is, as a part of the pattern length.
    pub fn back(&self, x: f32) -> f32 {
        let q = f64::from(x) * self.length;
        (self.setup.piece(q, self.length).at(q).0 / self.length) as f32
    }

    /// Give the level of the volume curve at `x`, also while it is off.
    pub fn drawn_volume(&self, x: f32) -> f32 {
        let q = f64::from(x) * self.length;
        self.volume.piece(q, self.length, 1.0).at(q).0 as f32
    }

    /// Give the level at `x` that the gate (without its fades) and the volume curve make.
    pub fn level(&self, x: f32) -> f32 {
        let q = f64::from(x) * self.length;
        let gate = (self.setup).gate_gain(q, self.length, self.gate_width, 0.0);
        if self.has_volume {
            gate * self.drawn_volume(x)
        } else {
            gate
        }
    }
}

/// Give the points of the curve `of` in the order of the time.
pub fn points(of: &CurveParams, params: &[f32]) -> Vec<CurvePoint> {
    let mut points: Vec<CurvePoint> = (0..value(params, of.count).round() as usize)
        .map(|n| CurvePoint {
            time: value(params, of.time(n)),
            value: value(params, of.value(n)),
            line: LineKind::from_step(value(params, of.line(n))),
        })
        .collect();
    points.sort_by(|a, b| a.time.total_cmp(&b.time));
    points
}

/// Give the parameter changes that store `points` as the curve `of`. Points after
/// [`MAX_POINTS`] are lost.
pub fn point_params(of: &CurveParams, points: &[CurvePoint]) -> Vec<(usize, f32)> {
    let kept = &points[..points.len().min(MAX_POINTS)];
    let values = kept.iter().enumerate().flat_map(|(n, point)| {
        [
            (of.time(n), point.time),
            (of.value(n), point.value),
            (of.line(n), point.line as usize as f32),
        ]
    });
    std::iter::once((of.count, kept.len() as f32))
        .chain(values)
        .collect()
}

/// Give the step of [`CurveParams::repeats`] and the points that draw the pattern of `params` for a
/// bar of `bar_beats` quarter notes. `None` for a drawn curve, and if the parts of the
/// pattern do not fit (for example 1/4 in 7/8).
pub fn pattern_points(params: &[f32], bar_beats: f64) -> Option<(usize, Vec<CurvePoint>)> {
    use LineKind::{Corners, Smooth, Steps};
    let setup = Setup::new(|index| value(params, index));
    let length = bar_beats * setup.bars;
    // The length of a run of the curve in quarter notes, and the points: the time as a part of
    // the run, the offset in quarter notes.
    let (run, points) = match setup.pattern {
        1 => (
            length,
            vec![
                (0.0, 0.0, Smooth),
                (0.5, 0.125 * length, Smooth),
                (1.0, 0.5 * length, Corners),
            ],
        ),
        2 => (
            length,
            vec![
                (0.0, 0.0, Corners),
                (0.75, 0.0, Smooth),
                (0.875, 0.031_25 * length, Smooth),
                (1.0, 0.125 * length, Corners),
            ],
        ),
        3 => (
            length,
            vec![(0.0, 0.0, Corners), (1.0, 0.5 * length, Corners)],
        ),
        4 => (1.0, vec![(0.0, 0.0, Corners), (1.0, 2.0, Corners)]),
        5 => (0.5, vec![(0.0, 0.0, Corners), (1.0, 1.0, Corners)]),
        6..=8 => {
            let step = [0.5, 0.25, 0.125][setup.pattern - 6];
            let group = 4.0 * step;
            // A pattern that ends in a group of slices has a point for each slice.
            let is_whole = (length / group).fract() < 1e-6;
            let run = if is_whole { group } else { length };
            let slices = (0..).map(f64::from).take_while(|n| n * step < run - EPS);
            let points: Vec<_> = slices
                .map(|n| (n * step / run, (n % 4.0) * step, Steps))
                .collect();
            if points.len() > MAX_POINTS {
                return None;
            }
            (run, points)
        }
        9 => {
            let points = (0..=8).map(|n| f64::from(n) / 8.0).map(|time| {
                let back = 0.5 - 0.5 * (std::f64::consts::TAU * time).cos();
                (time, 0.75 * back, Smooth)
            });
            (1.0, points.collect())
        }
        DRAWN => return None,
        _ => (length, vec![(0.0, 0.0, Corners), (1.0, 0.0, Corners)]),
    };
    let count = length / run;
    let repeats = (REPEATS.iter()).position(|n| (f64::from(*n) - count).abs() < 1e-6)?;
    let points = points
        .into_iter()
        .map(|(time, back, line)| CurvePoint::new(time as f32, (back / length) as f32, line));
    Some((repeats, points.collect()))
}
