//! The scale effect: moves each note to a note of a scale.
//!
//! The scale is one of [`Scale::ALL`] or an own set of keys over the root. A note that is not in
//! the scale goes to the nearest key, up, down, or does not play. A shift moves the result along
//! the scale.

use sounder_core::midi::{MidiEvent, NOTE_NAMES, Scale};
use sounder_dsp::{ParamInfo, Unit};

use super::pitches::PitchMemory;
use super::values::{step, whole};
use crate::midi::NoteBuffer;

/// The index of the root note.
pub const ROOT: usize = 0;
/// The index of the scale.
pub const SCALE: usize = 1;
/// The index of the choice between the scale of the list and the own keys.
pub const KEYS: usize = 2;
/// The index of the first own key, the root. The other eleven follow.
pub const OWN: usize = 3;
/// The index of what happens to a note outside the scale.
pub const OUTSIDE: usize = 15;
/// The index of the shift along the scale in keys of the scale.
pub const SHIFT: usize = 16;

/// The names of the scales, in the order of [`Scale::ALL`].
const SCALE_NAMES: [&str; 13] = [
    "Major",
    "Minor",
    "Dorian",
    "Phrygian",
    "Lydian",
    "Mixolydian",
    "Locrian",
    "Harmonic minor",
    "Melodic minor",
    "Major pentatonic",
    "Minor pentatonic",
    "Blues",
    "Chromatic",
];

const fn own(name: &'static str, default: u8) -> ParamInfo {
    ParamInfo::stepped(name, &["Off", "On"], default).in_group("Own keys")
}

/// The parameters. The first two are the ones of older projects. The own keys start as the
/// major scale.
pub static PARAMS: [ParamInfo; 17] = [
    ParamInfo::stepped("Root", &NOTE_NAMES, 0),
    ParamInfo::stepped("Scale", &SCALE_NAMES, 0),
    ParamInfo::stepped("Keys", &["Scale", "Own"], 0),
    own("Own key 1", 1),
    own("Own key 2", 0),
    own("Own key 3", 1),
    own("Own key 4", 0),
    own("Own key 5", 1),
    own("Own key 6", 1),
    own("Own key 7", 0),
    own("Own key 8", 1),
    own("Own key 9", 0),
    own("Own key 10", 1),
    own("Own key 11", 0),
    own("Own key 12", 1),
    ParamInfo::stepped("Outside", &["Nearest", "Up", "Down", "Mute"], 0),
    ParamInfo::linear("Shift", -14.0, 14.0, 0.0, Unit::Integer),
];

/// Where the effect sends the notes that are not in the scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outside {
    Nearest,
    Up,
    Down,
    Mute,
}

/// The way of each note through the scale effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyMap {
    root: u8,
    /// The keys of the scale as semitones over the root, one bit for each.
    mask: u16,
    outside: Outside,
    shift: i32,
}

impl KeyMap {
    /// Read the way of the notes from the values of the device.
    pub fn of(values: &[f32]) -> Self {
        let mask = if step(values, &PARAMS, KEYS) == 1 {
            let is_on = |n: &usize| step(values, &PARAMS, OWN + n) == 1;
            (0..12).filter(is_on).fold(0, |mask, n| mask | 1 << n)
        } else {
            Scale::ALL[step(values, &PARAMS, SCALE)].mask()
        };
        Self {
            root: step(values, &PARAMS, ROOT) as u8,
            mask,
            outside: match step(values, &PARAMS, OUTSIDE) {
                0 => Outside::Nearest,
                1 => Outside::Up,
                2 => Outside::Down,
                _ => Outside::Mute,
            },
            shift: whole(values, &PARAMS, SHIFT),
        }
    }

    /// The keys of the scale as semitones over the root, one bit for each.
    pub fn mask(&self) -> u16 {
        self.mask
    }

    /// Tell if a pitch is in the scale.
    pub fn contains(&self, pitch: i32) -> bool {
        self.mask & 1 << (pitch - i32::from(self.root)).rem_euclid(12) != 0
    }

    /// Give the pitch that a note gets, or `None` for a note that does not play. Without a key in
    /// the scale all notes stay.
    pub fn target(&self, pitch: u8) -> Option<u8> {
        if self.mask == 0 {
            return Some(pitch);
        }
        let from = i32::from(pitch);
        // At the same distance, the lower note wins.
        let is_way = |offset: &i32| match self.outside {
            Outside::Nearest => true,
            Outside::Up => *offset >= 0,
            Outside::Down => *offset <= 0,
            Outside::Mute => *offset == 0,
        };
        let mut ways = (0..12).flat_map(|distance| [-distance, distance]);
        let is_key = |key: i32| (0..128).contains(&key) && self.contains(key);
        let Some(offset) = ways.find(|offset| is_way(offset) && is_key(from + offset)) else {
            // No key of the scale is in this direction in the range of the MIDI notes.
            return (self.outside != Outside::Mute).then_some(pitch);
        };
        let mut to = from + offset;
        for _ in 0..self.shift.abs() {
            let mut next = (1..=12).map(|distance| to + distance * self.shift.signum());
            // At the end of the MIDI notes the shift stops.
            let Some(key) = next.find(|key| is_key(*key)) else {
                break;
            };
            to = key;
        }
        Some(to as u8)
    }
}

/// Give each note of a frame its place in the scale.
pub(super) fn process(
    memory: &mut PitchMemory,
    input: &NoteBuffer,
    out: &mut NoteBuffer,
    params: &[f32],
) {
    let map = KeyMap::of(params);
    for (event, tag) in input.with_tags() {
        out.set_tag(tag);
        match event {
            MidiEvent::NoteOn { pitch, velocity } => match map.target(pitch) {
                Some(to) => memory.note_on(pitch, to, velocity, out),
                None => memory.mute(pitch, out),
            },
            MidiEvent::NoteOff { pitch, .. } => memory.note_off(pitch, out),
            MidiEvent::Control { .. } => out.push(event),
        }
    }
}
