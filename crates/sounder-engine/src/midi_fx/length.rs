//! The note length effect: each note ends after a fixed time, a note value or a time in seconds.
//!
//! The end of the key does nothing, or it ends a note that is too long.

use sounder_core::midi::MidiEvent;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::{ParamInfo, Unit};

use super::values::{param, step};
use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The index of the note value.
pub const LENGTH: usize = 0;
/// The index of the part of the note value.
pub const GATE: usize = 1;
/// The index of the choice between a note value and a time.
pub const UNIT: usize = 2;
/// The index of the time in seconds.
pub const TIME: usize = 3;
/// The index of what the end of the key does.
pub const KEY_UP: usize = 4;

/// The note values in quarter notes.
pub const LENGTH_QUARTERS: [f64; 6] = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0];

/// The largest number of notes that the effect holds at the same time.
const NOTES: usize = 64;

/// The parameters. The first two are the ones of older projects.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::stepped("Length", &["1/32", "1/16", "1/8", "1/4", "1/2", "1 bar"], 2),
    ParamInfo::linear("Gate", 0.05, 2.0, 1.0, Unit::Percent),
    ParamInfo::stepped("Unit", &["Note", "Time"], 0),
    ParamInfo::log("Time", 0.005, 5.0, 0.25, Unit::Seconds),
    ParamInfo::stepped("Key up", &["Ignore", "End"], 0),
];

/// Tell if the length is a time in seconds, not a note value.
pub fn is_time(values: &[f32]) -> bool {
    step(values, &PARAMS, UNIT) == 1
}

/// Tell if the end of the key ends a longer note.
pub fn ends_with_key(values: &[f32]) -> bool {
    step(values, &PARAMS, KEY_UP) == 1
}

/// Give the length of a note in seconds at a tempo in quarter notes for each second.
pub fn seconds(values: &[f32], quarters_per_second: f64) -> f64 {
    if is_time(values) {
        return f64::from(param(values, &PARAMS, TIME));
    }
    let gate = f64::from(param(values, &PARAMS, GATE));
    LENGTH_QUARTERS[step(values, &PARAMS, LENGTH)] * gate / quarters_per_second
}

/// The state of the note length effect.
#[derive(Debug, Clone, Copy)]
pub(super) struct NoteLength {
    /// The notes that play: pitch and frames until the end.
    notes: [(u8, f64); NOTES],
    len: usize,
}

impl Default for NoteLength {
    fn default() -> Self {
        Self {
            notes: [(0, 0.0); NOTES],
            len: 0,
        }
    }
}

impl NoteLength {
    /// Tell if the effect must run in frames without input events.
    pub(super) fn is_timed(&self) -> bool {
        self.len > 0
    }

    pub(super) fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        (frame, rate): (&TransportFrame, f64),
    ) {
        let mut index = 0;
        while index < self.len {
            self.notes[index].1 -= 1.0;
            if self.notes[index].1 <= 0.0 {
                out.note_off(self.notes[index].0);
                self.remove(index);
            } else {
                index += 1;
            }
        }
        for (event, tag) in input.with_tags() {
            out.set_tag(tag);
            match event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    self.end(pitch, out);
                    if self.len < NOTES {
                        out.note_on(pitch, velocity);
                        self.notes[self.len] = (pitch, note_frames(params, frame, rate));
                        self.len += 1;
                    }
                }
                MidiEvent::NoteOff { pitch, .. } if ends_with_key(params) => self.end(pitch, out),
                MidiEvent::NoteOff { .. } => {}
                MidiEvent::Control { .. } => out.push(event),
            }
        }
    }

    /// End a note if it plays.
    fn end(&mut self, pitch: u8, out: &mut NoteBuffer) {
        if let Some(index) = self.notes[..self.len].iter().position(|n| n.0 == pitch) {
            out.note_off(pitch);
            self.remove(index);
        }
    }

    fn remove(&mut self, index: usize) {
        self.len -= 1;
        self.notes[index] = self.notes[self.len];
    }

    /// End all notes.
    pub(super) fn flush(&mut self, out: &mut NoteBuffer) {
        for (pitch, _) in &self.notes[..self.len] {
            out.note_off(*pitch);
        }
        self.len = 0;
    }
}

/// Give the length of a note in frames, at least 1.
fn note_frames(params: &[f32], frame: &TransportFrame, rate: f64) -> f64 {
    let frames = if is_time(params) {
        (f64::from(param(params, &PARAMS, TIME)) * rate).round()
    } else {
        // The order of the factors gives the same length as in older versions.
        LENGTH_QUARTERS[step(params, &PARAMS, LENGTH)]
            * f64::from(TICKS_PER_QUARTER)
            * frame.samples_per_tick
            * f64::from(param(params, &PARAMS, GATE))
    };
    frames.max(1.0)
}
