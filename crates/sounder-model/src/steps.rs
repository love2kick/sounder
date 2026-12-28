//! Step sequencer data: a view of the notes of a MIDI clip as a grid of steps.
//!
//! The notes stay the only data that plays. [`StepSettings`] tells the step
//! view how to read and write them:
//!
//! - Step `k` covers the ticks from `k * step` to `(k + 1) * step`. All notes
//!   of a row (a pitch) that start in this range belong to the step.
//! - The first note of a step starts at `k * step` plus the swing (odd steps
//!   only) plus the nudge. A ratchet of `n` gives `n` notes in the step.
//! - A row with its own length `L` repeats its first `L` steps over the clip
//!   (polymeter): an edit of step `k` also changes the steps `k + L`, `k + 2L`
//!   and so on.

use serde::{Deserialize, Serialize};
use sounder_core::midi::NoteOffsets;

use crate::generate::euclid_pattern;
use crate::midi::{FULL_CHANCE, Note, Random};

/// The highest number of notes in one step.
pub const MAX_RATCHET: u8 = 4;

/// The highest swing: a part of one step.
pub const MAX_SWING: f32 = 0.5;

/// The highest nudge: a part of one step.
pub const MAX_NUDGE: f32 = 0.45;

/// The part of a step that a note plays when the step view writes it.
const GATE: f64 = 0.9;

/// The settings of the step view of a MIDI clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepSettings {
    /// The step length in ticks.
    pub step: f64,
    /// The swing: the delay of each odd step, as a part of one step (0 to [`MAX_SWING`]).
    #[serde(default)]
    pub swing: f32,
    /// The rows with their own length. A row that is not in the list uses all steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<StepRow>,
}

/// A row of the step view with its own length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRow {
    /// The MIDI note of the row.
    pub pitch: u8,
    /// The number of steps before the row repeats.
    pub length: u16,
}

/// One step that has notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// The velocity from 1 to 127.
    pub velocity: u8,
    /// The chance in percent from 1 to 100.
    pub chance: u8,
    /// The number of notes in the step, from 1 to [`MAX_RATCHET`].
    pub ratchet: u8,
    /// The delay after the step start and the swing, as a part of one step (0 to [`MAX_NUDGE`]).
    pub nudge: f32,
    /// The pitch, pan and decay changes of all notes of the step.
    pub offsets: NoteOffsets,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            velocity: 100,
            chance: FULL_CHANCE,
            ratchet: 1,
            nudge: 0.0,
            offsets: NoteOffsets::default(),
        }
    }
}

impl StepSettings {
    /// Make settings with a step length in ticks, no swing and no row lengths.
    pub fn new(step: f64) -> Self {
        Self {
            step: step.max(1.0),
            swing: 0.0,
            rows: Vec::new(),
        }
    }

    /// Give the number of steps in a clip of `length` ticks.
    pub fn count(&self, length: f64) -> usize {
        ((length / self.step) - 1e-6).ceil().max(1.0) as usize
    }

    /// Give the number of steps before a row repeats, at most `count`.
    pub fn row_length(&self, pitch: u8, count: usize) -> usize {
        self.rows
            .iter()
            .find(|r| r.pitch == pitch)
            .map_or(count, |r| usize::from(r.length).clamp(1, count))
    }

    /// Set the number of steps of a row. A length of `count` or more removes the row length.
    pub fn set_row_length(&mut self, pitch: u8, length: usize, count: usize) {
        self.rows.retain(|r| r.pitch != pitch);
        if length < count {
            self.rows.push(StepRow {
                pitch,
                length: length.max(1) as u16,
            });
        }
    }

    /// Give the delay of the swing for step `index` in ticks.
    fn swing_ticks(&self, index: usize) -> f64 {
        if index % 2 == 1 {
            f64::from(self.swing.clamp(0.0, MAX_SWING)) * self.step
        } else {
            0.0
        }
    }

    /// Give the index of the step that a note start belongs to.
    fn index_of(&self, start: f64) -> usize {
        ((start + 1e-6) / self.step).floor().max(0.0) as usize
    }

    /// Tell for each of the first `count` steps of the row `pitch` if it has a note, as
    /// [`Self::read`] does. It reads the notes one time, not for each step.
    pub fn used_steps(&self, notes: &[Note], pitch: u8, count: usize) -> Vec<bool> {
        let mut used = vec![false; count];
        for note in notes.iter().filter(|note| note.pitch == pitch) {
            if let Some(step) = used.get_mut(self.index_of(note.start)) {
                *step = true;
            }
        }
        used
    }

    /// Read step `index` of the row `pitch`, or `None` if it has no note.
    pub fn read(&self, notes: &[Note], pitch: u8, index: usize) -> Option<Step> {
        let mut in_step = notes
            .iter()
            .filter(|n| n.pitch == pitch && self.index_of(n.start) == index);
        let first = in_step.next()?;
        let ratchet = 1 + in_step.count();
        let offset = first.start - index as f64 * self.step - self.swing_ticks(index);
        Some(Step {
            velocity: first.velocity,
            chance: first.chance,
            ratchet: ratchet.min(usize::from(MAX_RATCHET)) as u8,
            nudge: ((offset / self.step) as f32).clamp(0.0, MAX_NUDGE),
            offsets: first.offsets,
        })
    }

    /// Give the notes with step `index` of the row `pitch` set to `step` (or
    /// cleared for `None`). The copies of the step in a shorter row change too.
    ///
    /// `length` is the clip length in ticks.
    pub fn write(
        &self,
        notes: &[Note],
        pitch: u8,
        index: usize,
        step: Option<Step>,
        length: f64,
    ) -> Vec<Note> {
        let count = self.count(length);
        let row = self.row_length(pitch, count);
        let indices: Vec<usize> = (index % row..count).step_by(row).collect();
        let mut out: Vec<Note> = notes
            .iter()
            .filter(|n| n.pitch != pitch || !indices.contains(&self.index_of(n.start)))
            .copied()
            .collect();
        if let Some(step) = step {
            for &index in &indices {
                out.extend(self.step_notes(pitch, index, step));
            }
        }
        out
    }

    /// Give the notes with `change` applied to each note of step `index` of the
    /// row `pitch` and of its copies in a shorter row. The starts and the
    /// lengths of the notes stay as they are. `length` is the clip length in ticks.
    pub fn change(
        &self,
        notes: &[Note],
        pitch: u8,
        index: usize,
        length: f64,
        change: impl Fn(&mut Note),
    ) -> Vec<Note> {
        let row = self.row_length(pitch, self.count(length));
        let mut notes = notes.to_vec();
        for note in &mut notes {
            if note.pitch == pitch && self.index_of(note.start) % row == index % row {
                change(note);
            }
        }
        notes
    }

    /// Make the notes of one step.
    fn step_notes(&self, pitch: u8, index: usize, step: Step) -> Vec<Note> {
        let begin = index as f64 * self.step;
        let offset = (self.swing_ticks(index)
            + f64::from(step.nudge.clamp(0.0, MAX_NUDGE)) * self.step)
            .min(self.step * 0.95);
        let ratchet = step.ratchet.clamp(1, MAX_RATCHET);
        let spacing = (self.step - offset) / f64::from(ratchet);
        (0..ratchet)
            .map(|i| Note {
                start: begin + offset + f64::from(i) * spacing,
                length: (spacing * GATE).max(1.0),
                pitch,
                velocity: step.velocity.clamp(1, 127),
                chance: step.chance.clamp(1, FULL_CHANCE),
                offsets: step.offsets,
                ..Default::default()
            })
            .collect()
    }

    /// Read the steps of the row `pitch`: one entry for each step before the
    /// row repeats. `length` is the clip length in ticks.
    pub fn row(&self, notes: &[Note], pitch: u8, length: f64) -> Vec<Option<Step>> {
        let row = self.row_length(pitch, self.count(length));
        (0..row)
            .map(|index| self.read(notes, pitch, index))
            .collect()
    }

    /// Give the notes with all steps of the row `pitch` replaced by `steps`.
    /// The steps repeat over the clip, so a pattern of a shorter row fills
    /// all steps. An empty `steps` clears the row. Notes of other pitches do
    /// not change.
    pub fn write_row(
        &self,
        notes: &[Note],
        pitch: u8,
        steps: &[Option<Step>],
        length: f64,
    ) -> Vec<Note> {
        let count = self.count(length);
        let mut out: Vec<Note> = notes
            .iter()
            .filter(|n| n.pitch != pitch || self.index_of(n.start) >= count)
            .copied()
            .collect();
        if steps.is_empty() {
            return out;
        }
        for index in 0..count {
            if let Some(step) = steps[index % steps.len()] {
                out.extend(self.step_notes(pitch, index, step));
            }
        }
        out
    }

    /// Give the notes of `pitches` read with these settings and written again
    /// with `new` settings, for a clip that changes from `length` to
    /// `new_length` ticks. Step `k` stays step `k`. Notes of other pitches do
    /// not change. The rows repeat with their new lengths.
    pub fn convert(
        &self,
        notes: &[Note],
        pitches: &[u8],
        length: f64,
        new: &StepSettings,
        new_length: f64,
    ) -> Vec<Note> {
        let count = self.count(length);
        let new_count = new.count(new_length);
        let mut out: Vec<Note> = notes
            .iter()
            .filter(|n| !pitches.contains(&n.pitch))
            .copied()
            .collect();
        for &pitch in pitches {
            let row = self.row_length(pitch, count);
            let new_row = new.row_length(pitch, new_count);
            for index in 0..new_count {
                // A step after the old content repeats the old row.
                let source = if index < row.min(new_row) {
                    index
                } else {
                    (index % new_row) % row
                };
                if let Some(step) = self.read(notes, pitch, source) {
                    out.extend(new.step_notes(pitch, index, step));
                }
            }
        }
        out
    }
}

/// Give a row moved `by` steps to the right (a negative value moves it to
/// the left). The steps that leave one end come in at the other end.
pub fn shift_row(steps: &[Option<Step>], by: isize) -> Vec<Option<Step>> {
    let mut out = steps.to_vec();
    if !out.is_empty() {
        let by = by.rem_euclid(out.len() as isize) as usize;
        out.rotate_right(by);
    }
    out
}

/// Give a row of `count` steps with `step` on each `every`-th step, from the first.
pub fn fill_row(count: usize, every: usize, step: Step) -> Vec<Option<Step>> {
    (0..count)
        .map(|index| index.is_multiple_of(every.max(1)).then_some(step))
        .collect()
}

/// Give a row of `count` steps where each step has `step` with a chance of
/// `chance` percent. The same seed gives the same row.
pub fn random_row(count: usize, chance: u8, seed: u64, step: Step) -> Vec<Option<Step>> {
    let mut random = Random::new(seed);
    let limit = f64::from(chance.min(100)) / 100.0;
    (0..count)
        .map(|_| (random.next_f64() < limit).then_some(step))
        .collect()
}

/// Give a row of `count` steps with a Euclidean rhythm: `pulses` hits spread
/// as evenly as possible, moved `rotation` steps to the right.
pub fn euclid_row(count: usize, pulses: usize, rotation: usize, step: Step) -> Vec<Option<Step>> {
    euclid_pattern(count, pulses, rotation)
        .into_iter()
        .map(|hit| hit.then_some(step))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sixteenth note at 960 ticks for each quarter note.
    const STEP: f64 = 240.0;
    const BAR: f64 = 3_840.0;

    #[test]
    fn write_and_read_give_the_same_step() {
        let settings = StepSettings::new(STEP);
        let step = Step {
            velocity: 90,
            chance: 50,
            ratchet: 3,
            nudge: 0.2,
            offsets: NoteOffsets {
                pitch: 7,
                pan: -40,
                decay: 20,
            },
        };
        let notes = settings.write(&[], 36, 5, Some(step), BAR);
        assert_eq!(notes.len(), 3);
        assert!(
            notes
                .iter()
                .all(|n| n.start >= 5.0 * STEP && n.start < 6.0 * STEP)
        );
        let read = settings.read(&notes, 36, 5).unwrap();
        assert_eq!((read.velocity, read.chance, read.ratchet), (90, 50, 3));
        assert!((read.nudge - 0.2).abs() < 1e-4);
        assert_eq!(read.offsets, step.offsets);
        assert!(notes.iter().all(|n| n.offsets == step.offsets), "each hit");
        assert_eq!(settings.read(&notes, 36, 4), None);
        assert_eq!(settings.read(&notes, 38, 5), None);
        let cleared = settings.write(&notes, 36, 5, None, BAR);
        assert!(cleared.is_empty());
    }

    #[test]
    fn swing_delays_odd_steps_only() {
        let mut settings = StepSettings::new(STEP);
        settings.swing = 0.25;
        let notes = settings.write(&[], 36, 0, Some(Step::default()), BAR);
        let notes = settings.write(&notes, 36, 1, Some(Step::default()), BAR);
        assert_eq!(notes[0].start, 0.0);
        assert_eq!(notes[1].start, STEP + 60.0);
        assert_eq!(settings.read(&notes, 36, 1).unwrap().nudge, 0.0);
    }

    #[test]
    fn short_row_repeats_its_steps() {
        let mut settings = StepSettings::new(STEP);
        settings.set_row_length(42, 3, 16);
        assert_eq!(settings.row_length(42, 16), 3);
        assert_eq!(settings.row_length(36, 16), 16);
        let notes = settings.write(&[], 42, 1, Some(Step::default()), BAR);
        let starts: Vec<f64> = notes.iter().map(|n| n.start / STEP).collect();
        assert_eq!(starts, [1.0, 4.0, 7.0, 10.0, 13.0]);
        settings.set_row_length(42, 16, 16);
        assert!(settings.rows.is_empty());
    }

    #[test]
    fn a_change_acts_on_each_hit_of_a_step_and_its_copies() {
        let mut settings = StepSettings::new(STEP);
        settings.set_row_length(42, 8, 16);
        let step = Step {
            ratchet: 2,
            ..Step::default()
        };
        let mut notes = settings.write(&[], 42, 1, Some(step), BAR);
        notes.push(Note::new(STEP, 10.0, 36, 100));
        // A note by hand keeps its length and its place in the step.
        notes[0].length = 31.0;
        let changed = settings.change(&notes, 42, 1, BAR, |n| n.offsets.pitch = 5);
        assert_eq!(changed[0].length, 31.0);
        let pitches: Vec<i8> = changed.iter().map(|n| n.offsets.pitch).collect();
        assert_eq!(pitches, [5, 5, 5, 5, 0]);
        let starts = |notes: &[Note]| notes.iter().map(|n| n.start).collect::<Vec<_>>();
        assert_eq!(starts(&changed), starts(&notes));
    }

    #[test]
    fn convert_keeps_steps_for_new_resolution_and_length() {
        let old = StepSettings::new(STEP);
        let mut notes = old.write(&[], 36, 0, Some(Step::default()), BAR);
        notes = old.write(&notes, 36, 3, Some(Step::default()), BAR);
        notes.push(Note {
            start: 100.0,
            length: 10.0,
            pitch: 60,
            velocity: 100,
            chance: FULL_CHANCE,
            ..Default::default()
        });
        // Eighth notes, 32 steps: the 16 old steps repeat one time.
        let new = StepSettings::new(480.0);
        let converted = old.convert(&notes, &[36], BAR, &new, 32.0 * 480.0);
        let mut starts: Vec<f64> = converted
            .iter()
            .filter(|n| n.pitch == 36)
            .map(|n| n.start / 480.0)
            .collect();
        starts.sort_by(f64::total_cmp);
        assert_eq!(starts, [0.0, 3.0, 16.0, 19.0]);
        assert!(converted.iter().any(|n| n.pitch == 60 && n.start == 100.0));
    }

    fn hits(row: &[Option<Step>]) -> Vec<usize> {
        row.iter()
            .enumerate()
            .filter_map(|(i, s)| s.map(|_| i))
            .collect()
    }

    #[test]
    fn row_round_trip_and_short_pattern_repeats() {
        let settings = StepSettings::new(STEP);
        let notes = settings.write(&[], 36, 2, Some(Step::default()), BAR);
        let row = settings.row(&notes, 36, BAR);
        assert_eq!(row.len(), 16);
        assert_eq!(hits(&row), [2]);
        // A pattern of 4 steps fills all 16 steps. The other pitch stays.
        let mut notes = settings.write(&notes, 38, 0, Some(Step::default()), BAR);
        notes = settings.write_row(&notes, 36, &fill_row(4, 4, Step::default()), BAR);
        assert_eq!(hits(&settings.row(&notes, 36, BAR)), [0, 4, 8, 12]);
        assert_eq!(hits(&settings.row(&notes, 38, BAR)), [0]);
        let cleared = settings.write_row(&notes, 36, &[], BAR);
        assert!(cleared.iter().all(|n| n.pitch == 38));
    }

    #[test]
    fn shift_fill_random_and_euclid_rows() {
        let step = Step::default();
        let row = fill_row(8, 3, step);
        assert_eq!(hits(&row), [0, 3, 6]);
        assert_eq!(hits(&shift_row(&row, 1)), [1, 4, 7]);
        assert_eq!(hits(&shift_row(&row, -1)), [2, 5, 7]);
        assert_eq!(hits(&euclid_row(8, 3, 0, step)), [0, 3, 6]);
        assert_eq!(random_row(16, 100, 1, step).iter().flatten().count(), 16);
        assert_eq!(random_row(16, 0, 1, step).iter().flatten().count(), 0);
        assert_eq!(random_row(16, 50, 7, step), random_row(16, 50, 7, step));
    }

    #[test]
    fn count_rounds_up() {
        let settings = StepSettings::new(STEP);
        assert_eq!(settings.count(BAR), 16);
        assert_eq!(settings.count(BAR + 1.0), 17);
    }

    #[test]
    fn used_steps_are_the_steps_that_read_finds() {
        let mut settings = StepSettings::new(STEP);
        settings.swing = 0.25;
        let mut notes = Vec::new();
        for (pitch, index, ratchet) in [(36, 0, 1), (36, 3, 4), (38, 3, 1), (36, 15, 2)] {
            let step = Step {
                ratchet,
                ..Step::default()
            };
            notes = settings.write(&notes, pitch, index, Some(step), BAR);
        }
        // A note after the end and one at the edge of a step.
        notes.push(Note::new(BAR + 1.0, 10.0, 36, 100));
        notes.push(Note::new(5.0 * STEP - 1e-7, 10.0, 36, 100));
        for pitch in [36, 38, 40] {
            let found = (0..16).map(|index| settings.read(&notes, pitch, index).is_some());
            assert_eq!(
                settings.used_steps(&notes, pitch, 16),
                found.collect::<Vec<_>>()
            );
        }
        assert!(settings.used_steps(&notes, 36, 16)[5]);
    }
}
