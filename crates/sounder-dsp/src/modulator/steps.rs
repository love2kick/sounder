//! The step modulator: a pattern of up to 32 values that a person draws.

use super::notes::{NoteStarts, Retrigger};
use super::{NoteParts, initial, trace_point};
use crate::device::Device;
use crate::lfo::{SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::trace::TracePoint;
use crate::transport::TransportInfo;

/// The highest number of steps.
pub const STEPS: usize = 32;
/// The highest number of steps before phase 180.
pub const OLD_STEPS: usize = 16;
/// The parameter index of the sync step: the length of one step.
pub const SYNC: usize = 0;
/// The parameter index of the free rate in steps per second.
pub const RATE: usize = 1;
/// The parameter index of the number of steps that play.
pub const LENGTH: usize = 2;
/// The parameter index of the glide to the next step (a part of a step).
pub const GLIDE: usize = 3;
/// The parameter index of the value of step 1. The steps up to [`OLD_STEPS`] follow.
pub const FIRST: usize = 4;
/// The parameter index of the swing: the delay of each second step as a part of a step.
pub const SWING: usize = FIRST + OLD_STEPS;
/// The parameter index of what starts the pattern again (see [`Retrigger`]).
pub const RETRIGGER: usize = SWING + 1;
/// The parameter index of the first step after [`OLD_STEPS`].
const SECOND: usize = RETRIGGER + 1;

/// The number of parameters.
const COUNT: usize = SECOND + STEPS - OLD_STEPS;

/// Give the parameter index of the value of `step`, from 0.
pub const fn param_of(step: usize) -> usize {
    if step < OLD_STEPS {
        FIRST + step
    } else {
        SECOND + step - OLD_STEPS
    }
}

const fn step(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, default, Unit::Percent).in_group("Steps")
}

const fn params(steps: usize) -> [ParamInfo; COUNT] {
    [
        ParamInfo::stepped("Sync", &SYNC_NAMES, 8),
        ParamInfo::log("Rate", 0.1, 40.0, 4.0, Unit::Hertz),
        ParamInfo::linear("Length", 1.0, steps as f32, 8.0, Unit::Integer),
        ParamInfo::linear("Glide", 0.0, 1.0, 0.0, Unit::Percent),
        step("Step 1", 1.0),
        step("Step 2", 0.5),
        step("Step 3", 0.0),
        step("Step 4", -0.5),
        step("Step 5", -1.0),
        step("Step 6", -0.5),
        step("Step 7", 0.0),
        step("Step 8", 0.5),
        step("Step 9", 1.0),
        step("Step 10", 0.5),
        step("Step 11", 0.0),
        step("Step 12", -0.5),
        step("Step 13", -1.0),
        step("Step 14", -0.5),
        step("Step 15", 0.0),
        step("Step 16", 0.5),
        ParamInfo::linear("Swing", 0.0, 0.75, 0.0, Unit::Percent),
        ParamInfo::stepped("Retrigger", &Retrigger::NAMES, 0),
        step("Step 17", 1.0),
        step("Step 18", 0.5),
        step("Step 19", 0.0),
        step("Step 20", -0.5),
        step("Step 21", -1.0),
        step("Step 22", -0.5),
        step("Step 23", 0.0),
        step("Step 24", 0.5),
        step("Step 25", 1.0),
        step("Step 26", 0.5),
        step("Step 27", 0.0),
        step("Step 28", -0.5),
        step("Step 29", -1.0),
        step("Step 30", -0.5),
        step("Step 31", 0.0),
        step("Step 32", 0.5),
    ]
}

/// The parameters of the step modulator.
pub static PARAMS: [ParamInfo; COUNT] = params(STEPS);

/// The parameters of a step modulator of an older project whose length a modulator, a MIDI
/// controller or a key moves: [`PARAMS`] with up to [`OLD_STEPS`] steps. They move a value as a
/// part of its range.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] = params(OLD_STEPS);

/// Give the number of steps that play with the `values` of all parameters.
pub fn length(values: &[f32]) -> usize {
    (values[LENGTH].round() as usize).clamp(1, STEPS)
}

/// Give the step at a `position` in steps, and the part of it that is over (0 to 1). The
/// swing of `values` makes each second step start later.
pub fn place(values: &[f32], position: f64) -> (usize, f32) {
    let swing = f64::from(values[SWING]);
    let (step, part) = if swing <= 0.0 {
        (position.floor(), position.rem_euclid(1.0))
    } else {
        let pair = 2.0 * (position / 2.0).floor();
        let (place, long) = (position - pair, 1.0 + swing);
        if place < long {
            (pair, place / long)
        } else {
            (pair + 1.0, (place - long) / (2.0 - long))
        }
    };
    let step = step.rem_euclid(length(values) as f64) as usize;
    (step, part as f32)
}

/// Give the output in a `step` after the `part` of it (0 to 1).
pub fn output(values: &[f32], step: usize, part: f32) -> f32 {
    let value = values[param_of(step)];
    let glide = values[GLIDE];
    if glide <= 0.0 || part < 1.0 - glide {
        return value;
    }
    // The last part of the step glides to the value of the next step.
    let length = length(values);
    let next = (step + 1) % length;
    if next == 0 && Retrigger::from_step(values[RETRIGGER]) == Retrigger::Once {
        return value;
    }
    value + (values[param_of(next)] - value) * (part - (1.0 - glide)) / glide
}

/// A step sequence of values. The output goes from -1 to 1.
#[derive(Debug, Clone)]
pub struct StepModulator {
    sample_rate: f32,
    values: [f32; COUNT],
    /// The position in steps for a free rate, and after a note.
    position: f64,
    transport: TransportInfo,
    retrigger: Retrigger,
    notes: NoteStarts,
    output: f32,
    is_traced: bool,
}

impl StepModulator {
    /// Make a step modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
        let values: [f32; COUNT] = std::array::from_fn(|i| initial(&PARAMS, params, i));
        let mut modulator = Self {
            sample_rate,
            values,
            position: 0.0,
            transport: TransportInfo::default(),
            retrigger: Retrigger::from_step(values[RETRIGGER]),
            notes: NoteStarts::default(),
            output: 0.0,
            is_traced: false,
        };
        // The pattern waits at its end for the first note.
        modulator.position = if modulator.retrigger == Retrigger::Once {
            modulator.end()
        } else {
            0.0
        };
        modulator
    }

    /// Give the last position of a pattern that plays one time.
    fn end(&self) -> f64 {
        length(&self.values) as f64 - 1e-6
    }

    /// Give the length of a step in quarter notes while the song sets the position.
    fn song_beats(&self) -> Option<f64> {
        let is_free = self.retrigger != Retrigger::Off || !self.transport.playing;
        sync_beats(self.values[SYNC]).filter(|_| !is_free)
    }

    /// Move the position over `count` frames.
    fn advance(&mut self, count: usize) {
        self.position += match (self.song_beats(), sync_beats(self.values[SYNC])) {
            (Some(beats), _) => self.transport.beats_per_frame / beats,
            (None, Some(beats)) => {
                self.transport.tempo / 60.0 / beats / f64::from(self.sample_rate)
            }
            (None, None) => f64::from(self.values[RATE]) / f64::from(self.sample_rate),
        } * count as f64;
        if self.retrigger == Retrigger::Once {
            self.position = self.position.min(self.end());
        } else if self.position > 1.0e9 {
            self.position = self.position.rem_euclid(2.0 * length(&self.values) as f64);
        }
        self.transport = self.transport.advanced(count as u32);
    }
}

impl NoteParts for StepModulator {
    fn notes(&mut self) -> &mut NoteStarts {
        &mut self.notes
    }

    fn start_note(&mut self) {
        self.position = 0.0;
    }

    fn run(&mut self, count: usize) {
        // Only the output of the last frame counts. One move for the frames before it, up to the
        // rounding of the sum.
        self.advance(count - 1);
        if let Some(beats) = self.song_beats() {
            // The steps follow the song position.
            self.position = self.transport.beats / beats;
        }
        let (step, part) = place(&self.values, self.position);
        self.output = output(&self.values, step, part);
        self.advance(1);
    }
}

impl Device for StepModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = PARAMS.get(index) {
            self.values[index] = info.clamp(value);
            if index == RETRIGGER {
                self.retrigger = Retrigger::from_step(self.values[RETRIGGER]);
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

    /// The phase of the point is the place in the pattern, with the swing.
    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.is_traced.then(|| {
            let (step, part) = place(&self.values, self.position);
            let phase = (step as f32 + part) / length(&self.values) as f32;
            trace_point(seconds, self.output, phase)
        })
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }
}
