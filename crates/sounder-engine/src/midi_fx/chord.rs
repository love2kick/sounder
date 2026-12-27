//! The chord effect: adds up to five notes at fixed intervals to each note.
//!
//! Each added voice has a part of the velocity of the key. A strum starts the voices one after
//! the other, from the lowest or from the highest one.

use sounder_core::midi::MidiEvent;
use sounder_dsp::{ParamInfo, Unit};

use super::KEYS;
use super::values::{bit, param, scaled, shifted, step, whole};
use super::waiting::{Entry, Waiting, frames};
use crate::midi::{NoteBuffer, NoteTag};

/// The number of voices that the effect can add to a note.
pub const VOICES: usize = 5;

/// The index of the time between two voices of the strum in seconds.
pub const STRUM: usize = 10;
/// The index of the direction of the strum.
pub const DIRECTION: usize = 11;

/// The indices of the intervals and of the velocities of the voices. The first three intervals
/// are the values of older projects.
const PLACES: [(usize, usize); VOICES] = [(0, 3), (1, 4), (2, 5), (6, 8), (7, 9)];

const fn shift(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, -24.0, 24.0, default, Unit::Semitones)
}

const fn velocity(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 2.0, 1.0, Unit::Percent)
}

/// The parameters. An interval of 0 adds no note, and a velocity of 0 % too.
pub static PARAMS: [ParamInfo; 12] = [
    shift("Shift 1", 4.0),
    shift("Shift 2", 7.0),
    shift("Shift 3", 0.0),
    velocity("Velocity 1"),
    velocity("Velocity 2"),
    velocity("Velocity 3"),
    shift("Shift 4", 0.0),
    shift("Shift 5", 0.0),
    velocity("Velocity 4"),
    velocity("Velocity 5"),
    ParamInfo::linear("Strum", 0.0, 0.2, 0.0, Unit::Seconds),
    ParamInfo::stepped("Strum from", &["Low", "High"], 0),
];

/// The chords with a name and their intervals over the key in semitones.
pub const CHORDS: [(&str, &[i8]); 16] = [
    ("Major", &[4, 7]),
    ("Minor", &[3, 7]),
    ("Diminished", &[3, 6]),
    ("Augmented", &[4, 8]),
    ("Sus 2", &[2, 7]),
    ("Sus 4", &[5, 7]),
    ("6", &[4, 7, 9]),
    ("Minor 6", &[3, 7, 9]),
    ("7", &[4, 7, 10]),
    ("Major 7", &[4, 7, 11]),
    ("Minor 7", &[3, 7, 10]),
    ("9", &[4, 7, 10, 14]),
    ("Major 9", &[4, 7, 11, 14]),
    ("Minor 9", &[3, 7, 10, 14]),
    ("Fifth", &[7, 12]),
    ("Octaves", &[12, -12]),
];

/// Give the index of the interval of voice `n` (from 0).
pub const fn shift_param(n: usize) -> usize {
    PLACES[n].0
}

/// Give the index of the velocity of voice `n` (from 0).
pub const fn velocity_param(n: usize) -> usize {
    PLACES[n].1
}

/// Give the name of the chord of the values, or `None`. The order of the voices does not count.
pub fn chord_name(values: &[f32]) -> Option<&'static str> {
    let set = |shifts: &mut dyn Iterator<Item = i32>| {
        shifts.fold(0_u64, |set, shift| match shift {
            0 => set,
            shift => set | 1 << (shift + 24),
        })
    };
    let now = set(&mut (0..VOICES).map(|n| whole(values, &PARAMS, shift_param(n))));
    CHORDS
        .iter()
        .find(|(_, shifts)| set(&mut shifts.iter().map(|shift| i32::from(*shift))) == now)
        .map(|(name, _)| *name)
}

/// Give the pitch and the velocity of voice `n` for a key, or `None` if it adds no note.
pub fn voice(values: &[f32], n: usize, (pitch, velocity): (u8, u8)) -> Option<(u8, u8)> {
    let shift = whole(values, &PARAMS, shift_param(n));
    let part = param(values, &PARAMS, velocity_param(n));
    if shift == 0 || part <= 0.0 {
        return None;
    }
    Some((shifted(pitch, shift)?, scaled(velocity, part)))
}

/// The state of the chord effect.
#[derive(Debug, Clone, Copy)]
pub(super) struct Chord {
    /// The added notes of each input note that started.
    added: [[Option<u8>; VOICES]; KEYS],
    /// The notes that the strum starts later.
    waiting: Waiting,
    /// The keys whose own note plays.
    own: u128,
}

impl Default for Chord {
    fn default() -> Self {
        Self {
            added: [[None; VOICES]; KEYS],
            waiting: Waiting::default(),
            own: 0,
        }
    }
}

impl Chord {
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
            let Self {
                added,
                waiting,
                own,
            } = self;
            waiting.advance(|entry| start(entry, (added, own), out));
        }
        for (event, tag) in input.with_tags() {
            out.set_tag(tag);
            match event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    self.release(pitch, out);
                    self.play((pitch, velocity), tag, out, params, rate);
                }
                MidiEvent::NoteOff { pitch, .. } => {
                    let mut waits = false;
                    // A voice that did not start yet never starts.
                    self.waiting
                        .take_key(pitch, |entry| waits |= entry.voice == 0);
                    // A key that starts two times without an end: its first note plays.
                    if !waits || self.own & bit(pitch) != 0 {
                        out.note_off(pitch);
                    }
                    self.own &= !bit(pitch);
                    self.end(pitch, out);
                }
                MidiEvent::Control { .. } => out.push(event),
            }
        }
    }

    /// Start the key and its voices, now or with the strum.
    fn play(
        &mut self,
        key: (u8, u8),
        tag: NoteTag,
        out: &mut NoteBuffer,
        params: &[f32],
        rate: f64,
    ) {
        let mut notes = [None; VOICES + 1];
        notes[0] = Some(key);
        for (n, note) in notes[1..].iter_mut().enumerate() {
            *note = voice(params, n, key);
        }
        let strum = frames(param(params, &PARAMS, STRUM), rate);
        let from_high = step(params, &PARAMS, DIRECTION) == 1;
        for (n, note) in notes.iter().enumerate() {
            let Some((pitch, velocity)) = *note else {
                continue;
            };
            // The place in the strum: the number of voices before this one.
            let order = |(place, pitch): (usize, u8)| {
                let height = i32::from(pitch);
                (if from_high { -height } else { height }, place)
            };
            let voices = notes.iter().enumerate();
            let before = voices
                .filter_map(|(m, other)| Some((m, (*other)?.0)))
                .filter(|other| order(*other) < order((n, pitch)))
                .count();
            let event = MidiEvent::NoteOn { pitch, velocity };
            let entry = Entry::new(strum * before as u32, key.0, n as u8, (event, tag));
            if strum * before as u32 == 0 || !self.waiting.push(entry) {
                start(entry, (&mut self.added, &mut self.own), out);
            }
        }
        out.set_tag(tag);
    }

    /// End the voices of a key that starts again, also the ones that wait.
    fn release(&mut self, key: u8, out: &mut NoteBuffer) {
        self.waiting.take_key(key, |_| {});
        self.end(key, out);
    }

    /// End the added notes of the input note `key`.
    fn end(&mut self, key: u8, out: &mut NoteBuffer) {
        let added = self.added[usize::from(key)].iter_mut();
        for note in added.filter_map(Option::take) {
            out.note_off(note);
        }
    }

    /// End all added notes.
    pub(super) fn flush(&mut self, out: &mut NoteBuffer) {
        self.waiting.clear();
        self.own = 0;
        for key in 0..KEYS as u8 {
            self.end(key, out);
        }
    }
}

/// Start a voice. The key itself (voice 0) ends with the key: only an added note is kept.
fn start(
    entry: Entry,
    (added, own): (&mut [[Option<u8>; VOICES]; KEYS], &mut u128),
    out: &mut NoteBuffer,
) {
    out.set_tag(entry.tag);
    out.push(entry.event);
    let MidiEvent::NoteOn { pitch, .. } = entry.event else {
        return;
    };
    match usize::from(entry.voice).checked_sub(1) {
        Some(voice) => added[usize::from(entry.key)][voice] = Some(pitch),
        None => *own |= bit(pitch),
    }
}
