//! The notes of a clip and the changes of a list of notes.

use serde::{Deserialize, Serialize};
use sounder_core::midi::NoteOffsets;

/// One note of a MIDI clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Note {
    /// The start in ticks from the clip start.
    pub start: f64,
    /// The length in ticks.
    pub length: f64,
    /// The MIDI note number (60 is C4).
    pub pitch: u8,
    /// The velocity from 1 to 127.
    pub velocity: u8,
    /// The chance in percent (1 to 100) that the note plays at each pass.
    #[serde(default = "full_chance", skip_serializing_if = "is_full_chance")]
    pub chance: u8,
    /// Tells if the note is muted: it stays in the clip, but it does not play.
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// The velocity range: each play gives a random velocity from `velocity`
    /// to `velocity + velocity_range` (a negative range goes down).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub velocity_range: i8,
    /// The release velocity from 0 to 127.
    #[serde(
        default = "default_release",
        skip_serializing_if = "is_default_release"
    )]
    pub release_velocity: u8,
    /// The pitch, pan and decay changes for the drum machine.
    #[serde(default, skip_serializing_if = "NoteOffsets::is_default")]
    pub offsets: NoteOffsets,
}

impl Default for Note {
    /// A note at the clip start: one quarter note of C4 with velocity 100.
    fn default() -> Self {
        Self {
            start: 0.0,
            length: f64::from(sounder_core::time::TICKS_PER_QUARTER),
            pitch: 60,
            velocity: 100,
            chance: FULL_CHANCE,
            muted: false,
            velocity_range: 0,
            release_velocity: DEFAULT_RELEASE,
            offsets: NoteOffsets::default(),
        }
    }
}

impl Note {
    /// Make a note that always plays. `start` and `length` are in ticks.
    pub fn new(start: f64, length: f64, pitch: u8, velocity: u8) -> Self {
        Self {
            start,
            length,
            pitch,
            velocity,
            ..Self::default()
        }
    }

    /// The end of the note in ticks from the clip start.
    pub fn end(&self) -> f64 {
        self.start + self.length
    }

    /// Give the velocity of one play. `random` is a number from 0 to 1.
    pub fn play_velocity(&self, random: f64) -> u8 {
        if self.velocity_range == 0 {
            return self.velocity;
        }
        let change = (f64::from(self.velocity_range) * random).round() as i32;
        (i32::from(self.velocity) + change).clamp(1, 127) as u8
    }
}

/// The release velocity of a note when the input gives none.
pub const DEFAULT_RELEASE: u8 = 64;

/// The chance of a note that always plays.
pub const FULL_CHANCE: u8 = 100;

/// A small random number generator (xorshift64*): the same seed gives the same numbers.
#[derive(Debug, Clone, Copy)]
pub struct Random(u64);

impl Random {
    /// Make a generator. A seed of 0 is changed to 1: xorshift cannot use 0.
    pub fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// Give the next number from 0 (included) to 1 (excluded).
    pub fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn default_release() -> u8 {
    DEFAULT_RELEASE
}

fn is_default_release(velocity: &u8) -> bool {
    *velocity == DEFAULT_RELEASE
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero(value: &i8) -> bool {
    *value == 0
}

fn full_chance() -> u8 {
    FULL_CHANCE
}

fn is_full_chance(chance: &u8) -> bool {
    *chance >= FULL_CHANCE
}

/// Move notes toward the nearest steps of a grid.
///
/// `step` is the grid step in ticks. `strength` is the part of the way to the
/// grid step, from 0 to 1 (1 puts the notes on the grid). `swing` moves each
/// second grid step later by a part of half a step, from 0 to 1. With `ends`,
/// the note ends also move. A note end that comes at or before its start gets
/// one step of length. A start that comes at or after `length` (the clip end)
/// goes to 0: the next loop of the clip.
pub fn quantize_notes(
    notes: &[Note],
    step: f64,
    strength: f32,
    swing: f32,
    ends: bool,
    length: f64,
) -> Vec<Note> {
    if step <= 0.0 {
        return notes.to_vec();
    }
    let strength = f64::from(strength.clamp(0.0, 1.0));
    let swing = f64::from(swing.clamp(0.0, 1.0)) * step * 0.5;
    let grid = |tick: f64| {
        let index = (tick / step).round();
        index * step
            + if index.rem_euclid(2.0) == 1.0 {
                swing
            } else {
                0.0
            }
    };
    let toward_grid = |tick: f64| tick + (grid(tick) - tick) * strength;
    notes
        .iter()
        .map(|note| {
            let start = toward_grid(note.start);
            let mut end = note.start + note.length;
            if ends {
                end = toward_grid(end);
                if end <= start {
                    end = start + step;
                }
            }
            let start = if start >= length { 0.0 } else { start.max(0.0) };
            Note {
                start,
                length: (end - start).max(1.0),
                ..*note
            }
        })
        .collect()
}

/// Make each note end at the start of the next later note. The last notes end at `length`.
///
/// Notes that start at the same tick (a chord) end at the same tick.
pub fn legato_notes(notes: &[Note], length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| {
            let next = notes
                .iter()
                .map(|n| n.start)
                .filter(|&start| start > note.start + 1e-6)
                .fold(length, f64::min);
            Note {
                length: (next - note.start).max(1.0),
                ..*note
            }
        })
        .collect()
}

/// Move the notes and change their velocities by random amounts.
///
/// Each start moves by at most `timing` ticks to each side and each velocity
/// changes by at most `velocity` to each side. The same `seed` gives the same
/// result. The notes stay in the clip of `length` ticks.
pub fn humanize_notes(
    notes: &[Note],
    timing: f64,
    velocity: u8,
    seed: u64,
    length: f64,
) -> Vec<Note> {
    let mut random = Random::new(seed);
    notes
        .iter()
        .map(|note| {
            let shift = (random.next_f64() * 2.0 - 1.0) * timing;
            let start = (note.start + shift).clamp(0.0, (length - 1.0).max(0.0));
            let change = ((random.next_f64() * 2.0 - 1.0) * f64::from(velocity)).round() as i32;
            Note {
                start,
                length: note.length.min(length - start).max(1.0),
                velocity: (i32::from(note.velocity) + change).clamp(1, 127) as u8,
                ..*note
            }
        })
        .collect()
}
