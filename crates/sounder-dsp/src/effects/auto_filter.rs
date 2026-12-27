//! An auto filter: a resonant filter whose cutoff an LFO and an envelope follower move.
//!
//! The LFO runs free or follows the tempo (see [`crate::lfo::sync_beats`]).
//! "Phase" shifts the LFO of the right side, so the filter can move in
//! stereo. The envelope follower reads the louder side of the input. The
//! LFO and the envelope add their amounts in octaves to the cutoff. The
//! filter gets a new cutoff every [`STEP_FRAMES`] frames.
//!
//! The types, the slope and the drive are the ones of the [filter](super::filter): both use the
//! module `filter_core`. With the default values it has the samples of the auto filter
//! before project version 44.

use std::f32::consts::LN_2;

use super::filter_core::{self, FilterCore, STEP_FRAMES, Shape};
use super::{Ramps, level_db, mix, time_coefficient};
use crate::device::Device;
use crate::filter::{SvfCoefficients, damping};
use crate::lfo::{Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::trace::{FilterMove, TracePoint};
use crate::transport::TransportInfo;

/// The parameter index of the filter type.
pub const TYPE: usize = 0;
/// The parameter index of the cutoff.
pub const CUTOFF: usize = 1;
/// The parameter index of the resonance.
pub const RESONANCE: usize = 2;
/// The parameter index of the LFO amount in octaves.
pub const LFO_AMOUNT: usize = 3;
/// The parameter index of the LFO shape.
pub const SHAPE: usize = 4;
/// The parameter index of the free LFO rate.
pub const RATE: usize = 5;
/// The parameter index of the LFO sync step.
pub const SYNC: usize = 6;
/// The parameter index of the phase offset of the right LFO.
pub const PHASE: usize = 7;
/// The parameter index of the envelope amount in octaves.
pub const ENV_AMOUNT: usize = 8;
/// The parameter index of the envelope attack time.
pub const ENV_ATTACK: usize = 9;
/// The parameter index of the envelope release time.
pub const ENV_RELEASE: usize = 10;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 11;

/// The parameter index of the slope.
pub const SLOPE: usize = 12;
/// The parameter index of the drive.
pub const DRIVE: usize = 13;

const COUNT: usize = 14;

const fn params(kind: ParamInfo) -> [ParamInfo; COUNT] {
    [
        kind,
        ParamInfo::log("Cutoff", 20.0, 20_000.0, 1_000.0, Unit::Hertz),
        ParamInfo::linear("Resonance", 0.0, 1.0, 0.3, Unit::Percent),
        ParamInfo::linear("LFO amount", 0.0, 4.0, 1.0, Unit::Octaves),
        ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
        ParamInfo::log("Rate", 0.01, 20.0, 1.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::linear("Phase", 0.0, 360.0, 0.0, Unit::Suffix("°")),
        ParamInfo::linear("Env amount", -4.0, 4.0, 0.0, Unit::Octaves),
        ParamInfo::log("Env attack", 0.001, 0.5, 0.01, Unit::Seconds),
        ParamInfo::log("Env release", 0.01, 2.0, 0.2, Unit::Seconds),
        ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
        filter_core::SLOPE_PARAM,
        filter_core::DRIVE_PARAM,
    ]
}

/// The parameters of the auto filter.
pub static PARAMS: [ParamInfo; COUNT] = params(filter_core::type_param(true));

/// The parameters of an auto filter of an older project whose type a modulator,
/// a MIDI controller or a key moves (see [`super::filter::OLD_RANGE_PARAMS`]).
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] = params(filter_core::type_param(false));

/// The auto filter.
#[derive(Debug, Clone)]
pub struct AutoFilter {
    rate: f32,
    ramps: Ramps<COUNT>,
    core: FilterCore,
    /// The coefficients of the four old filters at the last cutoff.
    exact: [SvfCoefficients; 2],
    /// Tells if one of the old filters played in the last frame.
    was_exact: bool,
    lfo: Lfo,
    transport: TransportInfo,
    envelope: f32,
    attack: f32,
    release: f32,
    /// The frames until the next cutoff.
    countdown: u32,
    /// The state at the last cutoff.
    now: FilterMove,
    is_traced: bool,
}

impl AutoFilter {
    /// Make an auto filter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let kind = filter_core::kind(ramps.get(TYPE), ramps.get(SLOPE));
        let mut device = Self {
            rate,
            core: FilterCore::new(kind, ramps.get(DRIVE), rate),
            ramps,
            exact: [SvfCoefficients::default(); 2],
            was_exact: false,
            lfo: Lfo::new(0.0, 11),
            transport: TransportInfo::default(),
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            countdown: 0,
            now: FilterMove {
                cutoff: [f32::NAN; 2],
                ..FilterMove::NONE
            },
            is_traced: false,
        };
        device.update_times();
        let offset = device.ramps.get(PHASE) / 360.0;
        let shape = LfoShape::from_step(device.ramps.get(SHAPE));
        let resonance = device.ramps.get(RESONANCE);
        let values = [0.0, offset]
            .map(|phase| (device.cutoff(device.lfo.value_at(shape, phase)), resonance));
        device.core.start(&values);
        device
    }

    fn update_times(&mut self) {
        self.attack = time_coefficient(self.ramps.target(ENV_ATTACK), self.rate);
        self.release = time_coefficient(self.ramps.target(ENV_RELEASE), self.rate);
    }

    /// Give the cutoff in Hz for an LFO value and the envelope.
    fn cutoff(&self, lfo: f32) -> f32 {
        let octaves =
            lfo * self.ramps.get(LFO_AMOUNT) + self.envelope.min(1.0) * self.ramps.get(ENV_AMOUNT);
        self.ramps.get(CUTOFF) * (octaves * LN_2).exp()
    }

    /// Give the filter the cutoffs of now.
    fn update(&mut self, shape: LfoShape) {
        let offset = self.ramps.get(PHASE) / 360.0;
        let left = self.lfo.value_at(shape, 0.0);
        let left = (left, self.cutoff(left));
        let right = if offset == 0.0 {
            left
        } else {
            let lfo = self.lfo.value_at(shape, offset);
            (lfo, self.cutoff(lfo))
        };
        self.now.lfo = [left.0, right.0];
        self.now.cutoff = [left.1, right.1];
        let resonance = self.ramps.get(RESONANCE);
        let values = self.now.cutoff.map(|cutoff| (cutoff, resonance));
        if self.core.must_change() {
            self.core.change(&values);
        }
        if self.core.is_exact() {
            let k = damping(resonance);
            let c = SvfCoefficients::new(left.1, k, self.rate);
            self.exact = [c; 2];
            if right.1 != left.1 {
                self.exact[1] = SvfCoefficients::new(right.1, k, self.rate);
            }
        } else {
            self.core.aim(&values);
        }
    }
}

/// Give the values of the curve of an auto filter with the values `params`, at the
/// cutoff without a movement.
pub fn shape(params: &[f32]) -> Shape {
    Shape::of(&PARAMS, params, [TYPE, SLOPE, CUTOFF, RESONANCE, MIX])
}

impl Device for AutoFilter {
    fn display_value(&self) -> f32 {
        self.now.cutoff[0]
    }

    fn has_echo(&self) -> bool {
        self.core.has_echo()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        if !self.ramps.set(index, value) {
            return;
        }
        match index {
            ENV_ATTACK | ENV_RELEASE => self.update_times(),
            TYPE | SLOPE => {
                let kind = filter_core::kind(self.ramps.get(TYPE), self.ramps.get(SLOPE));
                // Automation of older projects keeps its samples: its types jump.
                let is_old = !self.core.is_driven();
                self.core.want(kind, is_old);
            }
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut is_driven = false;
        self.ramps
            .advance_each(|index, _| is_driven |= index == DRIVE);
        if is_driven {
            self.core.set_drive(self.ramps.get(DRIVE));
        }
        let level = left.abs().max(right.abs());
        let coefficient = if level > self.envelope {
            self.attack
        } else {
            self.release
        };
        self.envelope = level + coefficient * (self.envelope - level);

        // Another filter needs its coefficients at once.
        let is_exact = self.core.is_exact();
        if self.core.must_change() || is_exact != self.was_exact {
            self.countdown = 0;
        }
        if self.countdown == 0 {
            self.countdown = STEP_FRAMES;
            self.update(LfoShape::from_step(self.ramps.get(SHAPE)));
        }
        self.was_exact = self.core.is_exact();
        self.countdown -= 1;
        let sync = sync_beats(self.ramps.get(SYNC));
        self.lfo
            .advance(self.ramps.get(RATE), sync, &self.transport, self.rate);
        self.transport = self.transport.advanced(1);

        let wet = if self.was_exact {
            self.core.process_exact(left, right, &self.exact)
        } else {
            self.core.process(left, right)
        };
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.is_traced.then(|| TracePoint {
            seconds,
            level: level_db(self.envelope),
            filter: FilterMove {
                phase: self.lfo.phase(),
                envelope: self.envelope.min(1.0),
                ..self.now
            },
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        self.core.reset();
        self.envelope = 0.0;
    }
}

#[cfg(test)]
mod tests;
