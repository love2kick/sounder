//! The LFO modulator: a fixed wave or one that a person draws.
//!
//! The notes of the track can start it again. Then it waits for the delay and fades in. With
//! "Once" it plays its shape one time after each note: a drawn shape is an envelope then.

use super::notes::{NoteStarts, Retrigger};
use super::{NoteParts, Softener, initial, trace_point};
use crate::device::Device;
use crate::effects::drawn_points::{self, DrawnParams};
use crate::effects::drawn_shape::MAX_POINTS;
use crate::effects::side_lfo::LfoWave;
use crate::lfo::{LAST_PHASE, Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::trace::TracePoint;
use crate::transport::TransportInfo;

/// The parameter index of the wave shape.
pub const SHAPE: usize = 0;
/// The parameter index of the free rate.
pub const RATE: usize = 1;
/// The parameter index of the sync step.
pub const SYNC: usize = 2;
/// The parameter index of the phase offset.
pub const PHASE: usize = 3;
/// The parameter index of the polarity.
pub const POLARITY: usize = 4;
/// The parameter index of the line between the drawn points.
pub const LINE: usize = 5;
/// The parameter index of the time in which the output goes to a new value.
pub const SOFTEN: usize = 6;
/// The parameter index of what starts the cycle again (see [`Retrigger`]).
pub const RETRIGGER: usize = 7;
/// The parameter index of the time from a note to the start of the cycle.
pub const DELAY: usize = 8;
/// The parameter index of the time in which the output comes in after the delay.
pub const FADE: usize = 9;
/// The parameter index of the number of drawn points.
pub const POINT_COUNT: usize = 10;
/// The parameter index of the time of point 1. Its level follows, then the other points.
pub const FIRST_POINT: usize = 11;

/// The names of the polarity steps.
pub const POLARITIES: [&str; 2] = ["Bipolar", "Unipolar"];

/// The places of the parameters of the drawn shape.
pub const DRAWING: DrawnParams = DrawnParams {
    shape: SHAPE,
    line: LINE,
    count: POINT_COUNT,
    first: FIRST_POINT,
};

/// The longest delay and the longest fade in seconds.
const TIME_MAX: f32 = 10.0;

/// The number of parameters.
const COUNT: usize = FIRST_POINT + 2 * MAX_POINTS;

const fn params(shape: ParamInfo) -> [ParamInfo; COUNT] {
    drawn_points::with_points([
        shape,
        ParamInfo::log("Rate", 0.01, 40.0, 1.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::linear("Phase", 0.0, 360.0, 0.0, Unit::Suffix("°")),
        ParamInfo::stepped("Polarity", &POLARITIES, 0),
        drawn_points::LINE,
        super::SOFTEN,
        ParamInfo::stepped("Retrigger", &Retrigger::NAMES, 0),
        ParamInfo::linear("Delay", 0.0, TIME_MAX, 0.0, Unit::Seconds),
        ParamInfo::linear("Fade in", 0.0, TIME_MAX, 0.0, Unit::Seconds),
        drawn_points::COUNT,
    ])
}

/// The parameters of the LFO modulator.
pub static PARAMS: [ParamInfo; COUNT] =
    params(ParamInfo::stepped("Shape", &drawn_points::SHAPES, 0));

/// The parameters of an LFO of an older project whose shape a modulator, a MIDI controller or a
/// key moves: [`PARAMS`] without the drawn shape. They move a value as a part of its range.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] =
    params(ParamInfo::stepped("Shape", &LfoShape::NAMES, 0));

/// Give the output at a value of the wave from -1 to 1: the same, or from 0 to 1 if the LFO `is_unipolar`.
#[inline]
pub fn polar(value: f32, is_unipolar: bool) -> f32 {
    if is_unipolar {
        0.5 + 0.5 * value
    } else {
        value
    }
}

/// An LFO that modulates parameters. The output goes from -1 to 1, or from 0
/// to 1 with the unipolar polarity.
#[derive(Debug, Clone)]
pub struct LfoModulator {
    sample_rate: f32,
    values: [f32; COUNT],
    lfo: Lfo,
    wave: LfoWave,
    /// Tells if the shape or a point changed since the last wave.
    is_changed: bool,
    transport: TransportInfo,
    retrigger: Retrigger,
    notes: NoteStarts,
    /// The frames since the last note.
    since_note: u32,
    soften: Softener,
    output: f32,
    is_traced: bool,
}

impl LfoModulator {
    /// Make an LFO modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
        let values = std::array::from_fn(|i| initial(&PARAMS, params, i));
        let mut modulator = Self {
            sample_rate,
            values,
            lfo: Lfo::new(0.0, 11),
            wave: DRAWING.wave(|index| values[index]),
            is_changed: false,
            transport: TransportInfo::default(),
            retrigger: Retrigger::from_step(values[RETRIGGER]),
            notes: NoteStarts::default(),
            since_note: 0,
            soften: Softener::default(),
            output: 0.0,
            is_traced: false,
        };
        modulator.soften.set(values[SOFTEN], sample_rate);
        if modulator.retrigger == Retrigger::Once {
            // The shape waits for the first note.
            modulator.lfo.reset(LAST_PHASE as f32);
        }
        modulator
    }

    /// Give the frames of a time parameter.
    fn frames(&self, index: usize) -> u32 {
        (self.values[index] * self.sample_rate) as u32
    }

    /// Give the output at the phase of now.
    fn value(&self) -> f32 {
        let value = self.wave.value(&self.lfo, self.values[PHASE] / 360.0);
        let value = polar(value, self.values[POLARITY] >= 0.5);
        match self.retrigger {
            Retrigger::Off => value,
            Retrigger::Notes | Retrigger::Once => value * self.level(),
        }
    }

    /// Give the part of the output after the delay and the fade of the last note.
    fn level(&self) -> f32 {
        let Some(since) = self.since_note.checked_sub(self.frames(DELAY)) else {
            return 0.0;
        };
        match self.frames(FADE) {
            0 => 1.0,
            fade => (since as f32 / fade as f32).min(1.0),
        }
    }

    /// Move the phase over `count` frames. The song or the notes set its place.
    fn advance(&mut self, count: u32) {
        if self.retrigger == Retrigger::Off {
            self.advance_wave(count);
            return;
        }
        // The cycle waits for the end of the delay.
        let waits = self.frames(DELAY).saturating_sub(self.since_note);
        self.since_note = self.since_note.saturating_add(count);
        let moves = count.saturating_sub(waits);
        // A stopped transport has the tempo, but no place in the song.
        let still = TransportInfo {
            playing: false,
            ..self.transport
        };
        let song = std::mem::replace(&mut self.transport, still);
        if self.retrigger == Retrigger::Once {
            let sync = sync_beats(self.values[SYNC]);
            let rate = self.values[RATE];
            (self.lfo).advance_to_end(moves, rate, sync, &still, self.sample_rate);
        } else {
            self.advance_wave(moves);
        }
        self.transport = song.advanced(count);
    }

    fn advance_wave(&mut self, count: u32) {
        let (rate, sync) = (self.values[RATE], sync_beats(self.values[SYNC]));
        if count == 0 {
            return;
        }
        if self.wave.is_random() {
            // A random shape needs each wrap of the phase.
            for _ in 0..count {
                self.lfo
                    .advance(rate, sync, &self.transport, self.sample_rate);
                self.transport = self.transport.advanced(1);
            }
        } else if sync.is_some() && self.transport.playing {
            // The song position sets the phase in each frame: only the last move counts.
            self.transport = self.transport.advanced(count - 1);
            self.lfo
                .advance(rate, sync, &self.transport, self.sample_rate);
            self.transport = self.transport.advanced(1);
        } else {
            let frames = count as usize;
            self.lfo
                .advance_frames(frames, rate, sync, &self.transport, self.sample_rate);
            self.transport = self.transport.advanced(count);
        }
    }
}

impl NoteParts for LfoModulator {
    fn notes(&mut self) -> &mut NoteStarts {
        &mut self.notes
    }

    fn start_note(&mut self) {
        let (now, last) = (self.wave.value(&self.lfo, 0.0), self.lfo.random_ends().1);
        let next = self.lfo.next_random();
        // The gliding random shape goes on from its value, the other one takes a new value.
        let is_gliding = self.wave == LfoWave::Fixed(LfoShape::Random);
        self.lfo
            .set_random_ends((if is_gliding { now } else { last }, next));
        self.lfo.reset(0.0);
        self.since_note = 0;
    }

    fn run(&mut self, count: usize) {
        if std::mem::take(&mut self.is_changed) {
            self.wave = DRAWING.wave(|index| self.values[index]);
        }
        if self.soften.is_on() {
            for _ in 0..count {
                self.output = self.soften.next(self.output, self.value());
                self.advance(1);
            }
            return;
        }
        self.advance(count as u32 - 1);
        self.output = self.value();
        self.advance(1);
    }
}

impl Device for LfoModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(info) = PARAMS.get(index) else {
            return;
        };
        let old = std::mem::replace(&mut self.values[index], info.clamp(value));
        // The automation sets a value again at each read.
        self.is_changed |= DRAWING.has(index) && self.values[index] != old;
        match index {
            SOFTEN => self.soften.set(self.values[SOFTEN], self.sample_rate),
            RETRIGGER => self.retrigger = Retrigger::from_step(self.values[RETRIGGER]),
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.run_parts(1);
        (left, right)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.run_parts(frames.len());
    }

    fn note_start(&mut self, frames: usize) {
        if self.retrigger != Retrigger::Off {
            self.notes.add(frames);
        }
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.transport.tempo = bpm;
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let phase = (self.lfo.phase() + self.values[PHASE] / 360.0).fract();
        (self.is_traced).then(|| trace_point(seconds, self.output, phase))
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }

    fn modulation_is_bipolar(&self) -> bool {
        self.values[POLARITY] < 0.5
    }
}
