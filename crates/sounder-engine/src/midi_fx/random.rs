//! The random effect: changes the pitch of notes by chance, and starts notes a little late.

use sounder_core::midi::MidiEvent;
use sounder_dsp::{ParamInfo, Unit};
use sounder_model::Random;

use super::KEYS;
use super::pitches::PitchMemory;
use super::values::{param, shifted, step, whole};
use super::waiting::{Entry, Waiting, frames};
use crate::midi::NoteBuffer;

/// The index of the chance that a note gets another pitch.
pub const CHANCE: usize = 0;
/// The index of the largest change in semitones.
pub const RANGE: usize = 1;
/// The index of the direction of the changes.
pub const DIRECTION: usize = 2;
/// The index of the distance between two possible changes in semitones.
pub const INTERVAL: usize = 3;
/// The index of the largest random delay of a note in seconds.
pub const LATE: usize = 4;

/// The largest change in semitones.
pub const MAX_RANGE: usize = 24;

/// The parameters. The first three are the ones of older projects.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Chance", 0.0, 1.0, 0.5, Unit::Percent),
    ParamInfo::linear("Range", 1.0, MAX_RANGE as f32, 12.0, Unit::Semitones),
    ParamInfo::stepped("Direction", &["Up", "Down", "Both"], 2),
    ParamInfo::linear("Interval", 1.0, 12.0, 1.0, Unit::Semitones),
    ParamInfo::linear("Late", 0.0, 0.1, 0.0, Unit::Seconds),
];

/// How many different changes are possible in one direction, and the distance between them. There
/// is always one, also if the interval is larger than the range.
fn changes(values: &[f32]) -> (i32, i32) {
    let interval = whole(values, &PARAMS, INTERVAL);
    ((whole(values, &PARAMS, RANGE) / interval).max(1), interval)
}

/// Give the chance of each change from -24 to 24 semitones. The change 0 is in the middle.
pub fn chances(values: &[f32]) -> [f32; 2 * MAX_RANGE + 1] {
    let mut all = [0.0; 2 * MAX_RANGE + 1];
    let chance = param(values, &PARAMS, CHANCE);
    all[MAX_RANGE] = 1.0 - chance;
    let (count, interval) = changes(values);
    let (up, down) = match step(values, &PARAMS, DIRECTION) {
        0 => (1.0, 0.0),
        1 => (0.0, 1.0),
        _ => (0.5, 0.5),
    };
    for n in 1..=count {
        let by = (n * interval) as usize;
        all[MAX_RANGE + by] = chance * up / count as f32;
        all[MAX_RANGE - by] = chance * down / count as f32;
    }
    all
}

/// The state of the random effect.
#[derive(Debug, Clone, Copy)]
pub(super) struct RandomPitch {
    memory: PitchMemory,
    random: Random,
    /// The starts and the ends of the notes that come late.
    waiting: Waiting,
    /// The delay in frames of the last start of each key: its end has the same one.
    late: [u32; KEYS],
}

impl RandomPitch {
    pub(super) fn new(random: Random) -> Self {
        Self {
            memory: PitchMemory::default(),
            random,
            waiting: Waiting::default(),
            late: [0; KEYS],
        }
    }

    /// Tell if the effect must run in frames without input events.
    pub(super) fn is_timed(&self) -> bool {
        !self.waiting.is_empty()
    }

    pub(super) fn process(
        &mut self,
        input: &NoteBuffer,
        out: &mut NoteBuffer,
        params: &[f32],
        rate: f64,
    ) {
        if !self.waiting.is_empty() {
            let memory = &mut self.memory;
            self.waiting.advance(|entry| give(entry, memory, out));
        }
        for (event, tag) in input.with_tags() {
            out.set_tag(tag);
            match event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    let to = self.pitch(pitch, params);
                    self.settle(pitch, out);
                    let most = param(params, &PARAMS, LATE);
                    // Without a delay no random number goes away: older songs keep their notes.
                    let late = if most > 0.0 {
                        frames(most * self.random.next_f64() as f32, rate)
                    } else {
                        0
                    };
                    let event = MidiEvent::NoteOn {
                        pitch: to,
                        velocity,
                    };
                    let entry = Entry::new(late, pitch, 0, (event, tag));
                    let waits = late > 0 && self.waiting.push(entry);
                    self.late[usize::from(pitch)] = if waits { late } else { 0 };
                    if !waits {
                        give(entry, &mut self.memory, out);
                    }
                    out.set_tag(tag);
                }
                MidiEvent::NoteOff { pitch, .. } => {
                    let late = self.late[usize::from(pitch)];
                    let entry = Entry::new(late, pitch, 0, (event, tag));
                    if late == 0 {
                        give(entry, &mut self.memory, out);
                    } else if !self.waiting.push(entry) {
                        self.settle(pitch, out);
                        give(entry, &mut self.memory, out);
                    }
                }
                MidiEvent::Control { .. } => out.push(event),
            }
        }
    }

    /// Give the pitch of a note by chance.
    fn pitch(&mut self, pitch: u8, params: &[f32]) -> u8 {
        let random = &mut self.random;
        if random.next_f64() >= f64::from(param(params, &PARAMS, CHANCE)) {
            return pitch;
        }
        let (count, interval) = changes(params);
        let amount = (1 + (random.next_f64() * f64::from(count)) as i32) * interval;
        let down = match step(params, &PARAMS, DIRECTION) {
            0 => false,
            1 => true,
            _ => random.next_f64() < 0.5,
        };
        shifted(pitch, if down { -amount } else { amount }).unwrap_or(pitch)
    }

    /// Bring the late events of a key to an end before its next event: a start that waits never
    /// comes, and an end comes now.
    fn settle(&mut self, key: u8, out: &mut NoteBuffer) {
        let Self {
            memory, waiting, ..
        } = self;
        let mut starts = false;
        waiting.take_key(key, |entry| match entry.event {
            MidiEvent::NoteOn { .. } => starts = true,
            // The end of a start that never came.
            _ if starts => starts = false,
            _ => give(entry, memory, out),
        });
    }

    /// End all notes.
    pub(super) fn flush(&mut self, out: &mut NoteBuffer) {
        self.waiting.clear();
        self.late = [0; KEYS];
        self.memory.flush(out);
    }
}

/// Give an event now.
fn give(entry: Entry, memory: &mut PitchMemory, out: &mut NoteBuffer) {
    out.set_tag(entry.tag);
    match entry.event {
        MidiEvent::NoteOn { pitch, velocity } => {
            memory.note_on(entry.key, pitch, velocity, out);
        }
        _ => memory.note_off(entry.key, out),
    }
}
