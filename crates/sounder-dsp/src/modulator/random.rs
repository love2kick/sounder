//! The random modulator: new random values at a rate, or at each note.

use super::notes::NoteStarts;
use super::{NoteParts, Softener, initial, trace_point};
use crate::device::Device;
use crate::lfo::{LAST_PHASE, Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::trace::TracePoint;
use crate::transport::TransportInfo;

/// The parameter index of the free rate: new values a second.
pub const RATE: usize = 0;
/// The parameter index of the sync step.
pub const SYNC: usize = 1;
/// The parameter index of the smooth step: hold each value or glide.
pub const SMOOTH: usize = 2;
/// The parameter index of what makes a new value: the rate or the notes.
pub const NEW_VALUE: usize = 3;
/// The parameter index of the chance of a new value.
pub const CHANCE: usize = 4;
/// The parameter index of the lowest output.
pub const LOW: usize = 5;
/// The parameter index of the highest output.
pub const HIGH: usize = 6;
/// The parameter index of the time in which the output goes to a new value.
pub const SOFTEN: usize = 7;

/// The names of the smooth steps.
pub const SMOOTH_NAMES: [&str; 2] = ["Hold", "Glide"];

/// The names of the steps of [`NEW_VALUE`].
pub const NEW_VALUE_NAMES: [&str; 2] = ["Rate", "Notes"];

/// The number of parameters.
const COUNT: usize = 8;

/// The parameters of the random modulator.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::log("Rate", 0.1, 40.0, 2.0, Unit::Hertz),
    ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
    ParamInfo::stepped("Smooth", &SMOOTH_NAMES, 0),
    ParamInfo::stepped("New value", &NEW_VALUE_NAMES, 0),
    ParamInfo::linear("Chance", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Low", -1.0, 1.0, -1.0, Unit::Percent),
    ParamInfo::linear("High", -1.0, 1.0, 1.0, Unit::Percent),
    super::SOFTEN,
];

/// New random values at a rate or at each note. The output goes from -1 to 1.
#[derive(Debug, Clone)]
pub struct RandomModulator {
    sample_rate: f32,
    values: [f32; COUNT],
    lfo: Lfo,
    transport: TransportInfo,
    notes: NoteStarts,
    soften: Softener,
    output: f32,
    is_traced: bool,
}

impl RandomModulator {
    /// Make a random modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
        let mut modulator = Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&PARAMS, params, i)),
            lfo: Lfo::new(0.0, 23),
            transport: TransportInfo::default(),
            notes: NoteStarts::default(),
            soften: Softener::default(),
            output: 0.0,
            is_traced: false,
        };
        modulator.soften.set(modulator.values[SOFTEN], sample_rate);
        if modulator.follows_notes() {
            // The middle of the range until the first note.
            modulator.lfo.set_random_ends((0.0, 0.0));
            modulator.lfo.reset(LAST_PHASE as f32);
        }
        modulator
    }

    fn follows_notes(&self) -> bool {
        self.values[NEW_VALUE] >= 0.5
    }

    fn shape(&self) -> LfoShape {
        if self.values[SMOOTH] >= 0.5 {
            LfoShape::Random
        } else {
            LfoShape::SampleHold
        }
    }

    /// Give the output at the phase of now.
    fn value(&self) -> f32 {
        let value = self.lfo.value_at(self.shape(), 0.0);
        let (low, high) = (self.values[LOW], self.values[HIGH]);
        if (low, high) == (-1.0, 1.0) {
            value
        } else {
            low + (high - low) * (0.5 + 0.5 * value)
        }
    }

    /// Tell if a new value comes now.
    fn takes_chance(&mut self) -> bool {
        let chance = self.values[CHANCE];
        // The full chance does not use a random number: the values of an old project stay.
        chance >= 1.0 || 0.5 + 0.5 * self.lfo.next_random() < chance
    }

    /// Move the phase by one frame.
    fn advance(&mut self) {
        let (rate, sync) = (self.values[RATE], sync_beats(self.values[SYNC]));
        if self.follows_notes() {
            let still = TransportInfo {
                playing: false,
                ..self.transport
            };
            (self.lfo).advance_to_end(1, rate, sync, &still, self.sample_rate);
        } else {
            let old = self.lfo.random_ends();
            self.lfo
                .advance(rate, sync, &self.transport, self.sample_rate);
            let new = self.lfo.random_ends();
            if new != old && !self.takes_chance() {
                // The value of now stays for one more cycle.
                self.lfo.set_random_ends(match self.shape() {
                    LfoShape::Random => (old.1, old.1),
                    _ => (old.0, new.1),
                });
            }
        }
        self.transport = self.transport.advanced(1);
    }
}

impl NoteParts for RandomModulator {
    fn notes(&mut self) -> &mut NoteStarts {
        &mut self.notes
    }

    fn start_note(&mut self) {
        if !self.takes_chance() {
            return;
        }
        let now = self.lfo.value_at(self.shape(), 0.0);
        let next = self.lfo.next_random();
        let is_gliding = self.shape() == LfoShape::Random;
        self.lfo
            .set_random_ends((if is_gliding { now } else { next }, next));
        self.lfo.reset(0.0);
    }

    fn run(&mut self, count: usize) {
        if self.soften.is_on() {
            for _ in 0..count {
                self.output = self.soften.next(self.output, self.value());
                self.advance();
            }
            return;
        }
        for _ in 1..count {
            self.advance();
        }
        self.output = self.value();
        self.advance();
    }
}

impl Device for RandomModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = PARAMS.get(index) {
            self.values[index] = info.clamp(value);
            if index == SOFTEN {
                self.soften.set(self.values[SOFTEN], self.sample_rate);
            }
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
        if self.follows_notes() {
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
        (self.is_traced).then(|| trace_point(seconds, self.output, self.lfo.phase()))
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }
}
