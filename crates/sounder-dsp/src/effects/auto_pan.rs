//! An auto pan: an LFO changes the level of each side.
//!
//! The right side uses the same LFO with a phase offset: 180° moves the
//! sound from one side to the other, 0° gives a tremolo. The LFO runs free
//! or follows the tempo (see [`crate::lfo::sync_beats`]).
//!
//! The shape "Drawn" has points of a person ([`DrawnShape`]). With steps it is a gate.
//! "Soften" rounds the edges of each shape. A new shape fades in 10 ms.

use super::Ramps;
use super::drawn_shape::{DrawnShape, LineKind, MAX_POINTS};
use super::side_lfo::{LfoWave, SideLfo, Tap};
use crate::device::Device;
use crate::lfo::{LfoShape, SYNC_NAMES};
use crate::param::{ParamInfo, Unit};
use crate::trace::{Movement, TracePoint};
use crate::transport::TransportInfo;

/// The parameter index of the amount.
pub const AMOUNT: usize = 0;
/// The parameter index of the LFO shape.
pub const SHAPE: usize = 1;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 2;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 3;
/// The parameter index of the phase offset of the right side.
pub const PHASE: usize = 4;
/// The parameter index of the phase offset of both sides.
pub const OFFSET: usize = 5;
/// The parameter index of the line between the drawn points.
pub const LINE: usize = 6;
/// The parameter index of the time in which an edge gets round.
pub const SOFTEN: usize = 7;
/// The parameter index of the number of drawn points.
pub const POINT_COUNT: usize = 8;
/// The parameter index of the time of point 1. Its level follows, then the other points.
pub const FIRST_POINT: usize = 9;

/// The step of [`SHAPE`] for the drawn shape.
pub const DRAWN: f32 = LfoShape::NAMES.len() as f32;

/// The number of parameters.
const COUNT: usize = FIRST_POINT + 2 * MAX_POINTS;

/// The time in seconds of an edge of the drawn shape: without it an edge clicks.
const EDGE_SECONDS: f32 = 0.001;

/// The names of the shapes.
const SHAPES: [&str; LfoShape::NAMES.len() + 1] = {
    let mut names = ["Drawn"; LfoShape::NAMES.len() + 1];
    let mut n = 0;
    while n < LfoShape::NAMES.len() {
        names[n] = LfoShape::NAMES[n];
        n += 1;
    }
    names
};

const fn point(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group("Drawn shape")
}

const fn params(shape: ParamInfo) -> [ParamInfo; COUNT] {
    [
        ParamInfo::linear("Amount", 0.0, 1.0, 1.0, Unit::Percent),
        shape,
        ParamInfo::log("Rate", 0.01, 20.0, 2.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::linear("Phase", 0.0, 360.0, 180.0, Unit::Suffix("°")),
        ParamInfo::linear("Offset", 0.0, 360.0, 0.0, Unit::Suffix("°")),
        ParamInfo::stepped("Line", &LineKind::NAMES, 0).in_group("Drawn shape"),
        ParamInfo::linear("Soften", 0.0, 0.1, 0.0, Unit::Seconds),
        ParamInfo::linear("Points", 1.0, MAX_POINTS as f32, 2.0, Unit::Integer)
            .in_group("Drawn shape"),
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
    ]
}

/// The parameters of the auto pan.
pub static PARAMS: [ParamInfo; COUNT] = params(ParamInfo::stepped("Shape", &SHAPES, 0));

/// The parameters of an auto pan of an older project whose shape something moves
/// (see [`AutoPan::keep_jumps`]): [`PARAMS`] without the drawn shape. A modulator, a MIDI
/// controller and a key move a value as a part of its range.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] =
    params(ParamInfo::stepped("Shape", &LfoShape::NAMES, 0));

/// Give the wave of parameter values.
fn wave_of(value: impl Fn(usize) -> f32) -> LfoWave {
    if value(SHAPE) != DRAWN {
        return LfoWave::Fixed(LfoShape::from_step(value(SHAPE)));
    }
    let count = value(POINT_COUNT).round() as usize;
    let points = (0..count).map(|n| {
        let place = FIRST_POINT + 2 * n;
        [value(place), 2.0 * value(place + 1) - 1.0]
    });
    LfoWave::Drawn(DrawnShape::new(points, LineKind::from_step(value(LINE))))
}

/// Give the wave of the values `params` for a picture.
pub fn wave(params: &[f32]) -> LfoWave {
    wave_of(|index| {
        let info = &PARAMS[index];
        info.clamp(params.get(index).copied().unwrap_or(info.default))
    })
}

/// Give the level of a side at an LFO value: from `1 - amount` to 1.
#[inline]
pub fn gain(amount: f32, lfo: f32) -> f32 {
    1.0 - amount * (0.5 - 0.5 * lfo)
}

/// Give the drawn points of `params`: the time and the level of each point.
pub fn points(params: &[f32]) -> Vec<[f32; 2]> {
    let value = |index: usize| params.get(index).copied().unwrap_or(PARAMS[index].default);
    (0..value(POINT_COUNT).round() as usize)
        .map(|n| [0, 1].map(|part| value(FIRST_POINT + 2 * n + part)))
        .collect()
}

/// Give the parameter changes that store `points` (the time and the level, 0
/// to 1). Points after [`MAX_POINTS`] are lost.
pub fn point_params(points: &[[f32; 2]]) -> Vec<(usize, f32)> {
    let kept = &points[..points.len().min(MAX_POINTS)];
    let values = kept.iter().flatten().enumerate();
    std::iter::once((POINT_COUNT, kept.len() as f32))
        .chain(values.map(|(n, value)| (FIRST_POINT + n, *value)))
        .collect()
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

/// The auto pan.
#[derive(Debug, Clone)]
pub struct AutoPan {
    ramps: Ramps<COUNT>,
    lfo: SideLfo,
    /// Tells if the shape or a point changed since the last wave.
    is_changed: bool,
    /// The LFO of now.
    now: [f32; 2],
    tap: Tap,
}

impl AutoPan {
    /// Make an auto pan for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let wave = wave_of(|index| ramps.target(index));
        let mut lfo = SideLfo::new(5, wave, edges(&wave), rate);
        lfo.set_softness(ramps.get(SOFTEN));
        Self {
            ramps,
            lfo,
            is_changed: false,
            now: [0.0; 2],
            tap: Tap::default(),
        }
    }

    /// Change the shape at once if `is_old`: a device of an older project whose shape
    /// something moves keeps its samples.
    pub fn keep_jumps(mut self, is_old: bool) -> Self {
        self.lfo.set_soft(!is_old);
        self
    }
}

/// Give the time of the edges of a wave. The fixed shapes have hard ones, as in older projects.
fn edges(wave: &LfoWave) -> f32 {
    match wave {
        LfoWave::Fixed(_) => 0.0,
        LfoWave::Drawn(_) => EDGE_SECONDS,
    }
}

impl Device for AutoPan {
    fn set_param(&mut self, index: usize, value: f32) {
        let old = self.ramps.target_of(index);
        self.ramps.set(index, value);
        // The automation sets a value again at each read.
        if matches!(index, SHAPE | LINE | POINT_COUNT..COUNT) {
            self.is_changed |= self.ramps.target_of(index) != old;
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut is_softened = false;
        self.ramps
            .advance_each(|index, _| is_softened |= index == SOFTEN);
        if is_softened {
            self.lfo.set_softness(self.ramps.get(SOFTEN));
        }
        if self.is_changed && !self.lfo.is_fading() {
            self.is_changed = false;
            let wave = wave_of(|index| self.ramps.target(index));
            self.lfo.go_to(wave, edges(&wave));
        }
        let offset = self.ramps.get(OFFSET) / 360.0;
        let phase = self.ramps.get(PHASE) / 360.0;
        let amount = self.ramps.get(AMOUNT);
        let (rate, sync) = (self.ramps.get(RATE), self.ramps.get(SYNC));
        self.now = self.lfo.next([offset, offset + phase], rate, sync);
        (
            left * gain(amount, self.now[0]),
            right * gain(amount, self.now[1]),
        )
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.tap.read(frames);
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.lfo.set_transport(transport);
    }

    fn set_traced(&mut self, on: bool) {
        self.tap.set(on);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let phase = self.lfo.phase() + self.ramps.get(OFFSET) / 360.0;
        let movement = Movement {
            lfo: self.now,
            phase: phase.fract(),
            ..Movement::NONE
        };
        self.tap.take(seconds, movement)
    }
}

#[cfg(test)]
mod tests;
