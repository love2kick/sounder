//! An auto pan: an LFO changes the level of each side.
//!
//! The right side uses the same LFO with a phase offset: 180° moves the
//! sound from one side to the other, 0° gives a tremolo. The LFO runs free
//! or follows the tempo (see [`crate::lfo::sync_beats`]).
//!
//! The shape "Drawn" has points of a person ([`drawn_points`]). With steps it is a gate.
//! "Soften" rounds the edges of each shape. A new shape fades in 10 ms.

use super::Ramps;
use super::drawn_points::{self, DrawnParams};
use super::drawn_shape::MAX_POINTS;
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
pub const DRAWN: f32 = drawn_points::DRAWN;

/// The places of the parameters of the drawn shape.
pub const DRAWING: DrawnParams = DrawnParams {
    shape: SHAPE,
    line: LINE,
    count: POINT_COUNT,
    first: FIRST_POINT,
};

/// The number of parameters.
const COUNT: usize = FIRST_POINT + 2 * MAX_POINTS;

/// The time in seconds of an edge of the drawn shape: without it an edge clicks.
const EDGE_SECONDS: f32 = 0.001;

const fn params(shape: ParamInfo) -> [ParamInfo; COUNT] {
    drawn_points::with_points([
        ParamInfo::linear("Amount", 0.0, 1.0, 1.0, Unit::Percent),
        shape,
        ParamInfo::log("Rate", 0.01, 20.0, 2.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::linear("Phase", 0.0, 360.0, 180.0, Unit::Suffix("°")),
        ParamInfo::linear("Offset", 0.0, 360.0, 0.0, Unit::Suffix("°")),
        drawn_points::LINE,
        ParamInfo::linear("Soften", 0.0, 0.1, 0.0, Unit::Seconds),
        drawn_points::COUNT,
    ])
}

/// The parameters of the auto pan.
pub static PARAMS: [ParamInfo; COUNT] =
    params(ParamInfo::stepped("Shape", &drawn_points::SHAPES, 0));

/// The parameters of an auto pan of an older project whose shape something moves
/// (see [`AutoPan::keep_jumps`]): [`PARAMS`] without the drawn shape. A modulator, a MIDI
/// controller and a key move a value as a part of its range.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] =
    params(ParamInfo::stepped("Shape", &LfoShape::NAMES, 0));

/// Give the wave of the values `params` for a picture.
pub fn wave(params: &[f32]) -> LfoWave {
    DRAWING.wave(|index| {
        let info = &PARAMS[index];
        info.clamp(params.get(index).copied().unwrap_or(info.default))
    })
}

/// Give the level of a side at an LFO value: from `1 - amount` to 1.
#[inline]
pub fn gain(amount: f32, lfo: f32) -> f32 {
    1.0 - amount * (0.5 - 0.5 * lfo)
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
        let wave = DRAWING.wave(|index| ramps.target(index));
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
        if DRAWING.has(index) {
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
            let wave = DRAWING.wave(|index| self.ramps.target(index));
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
