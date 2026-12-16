//! Edits of the selected notes: the right-click menu, the "Transform" menu
//! and the keys of the piano roll use them.

use sounder_model::{FULL_CHANCE, Note};

/// The shortest note in ticks after an edit.
const MIN_NOTE_TICKS: f64 = 1.0;

/// An edit of a group of notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum NoteEdit {
    /// Set the velocity (1 to 127).
    Velocity(u8),
    /// Multiply the velocity by a factor.
    ScaleVelocity(f32),
    /// Set the chance in percent (1 to 100).
    Chance(u8),
    /// Multiply the length by a factor.
    ScaleLength(f64),
    /// Move the pitch by a number of semitones.
    Transpose(i32),
    /// Make each note end at the start of the next note of the group.
    Legato,
    /// Cut each note that crosses a tick into two notes.
    Split(f64),
}

impl NoteEdit {
    /// The name of the edit in the undo history.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Velocity(_) | Self::ScaleVelocity(_) => "Velocity",
            Self::Chance(_) => "Chance",
            Self::ScaleLength(_) => "Change note length",
            Self::Transpose(_) => "Transpose notes",
            Self::Legato => "Legato",
            Self::Split(_) => "Split notes",
        }
    }
}

/// Give `notes` after `edit`. The notes stay inside the clip (`clip_length` ticks).
///
/// `Split` can give more notes than it gets. The other edits give one note for each note.
pub(super) fn edit_notes(notes: &[Note], edit: NoteEdit, clip_length: f64) -> Vec<Note> {
    match edit {
        NoteEdit::Legato => legato(notes, clip_length),
        NoteEdit::Split(at) => notes.iter().flat_map(|note| split(*note, at)).collect(),
        _ => notes
            .iter()
            .map(|note| edit_note(*note, edit, clip_length))
            .collect(),
    }
}

/// Give one note after an edit that changes each note alone.
fn edit_note(note: Note, edit: NoteEdit, clip_length: f64) -> Note {
    match edit {
        NoteEdit::Velocity(velocity) => Note {
            velocity: velocity.clamp(1, 127),
            ..note
        },
        NoteEdit::ScaleVelocity(factor) => Note {
            velocity: (f32::from(note.velocity) * factor)
                .round()
                .clamp(1.0, 127.0) as u8,
            ..note
        },
        NoteEdit::Chance(chance) => Note {
            chance: chance.clamp(1, FULL_CHANCE),
            ..note
        },
        NoteEdit::ScaleLength(factor) => Note {
            length: (note.length * factor)
                .min(clip_length - note.start)
                .max(MIN_NOTE_TICKS),
            ..note
        },
        NoteEdit::Transpose(semitones) => Note {
            pitch: (i32::from(note.pitch) + semitones).clamp(0, 127) as u8,
            ..note
        },
        NoteEdit::Legato | NoteEdit::Split(_) => note,
    }
}

/// Make each note end at the next later start in the group. The last notes
/// end at the clip end. Notes with the same start keep the same end.
fn legato(notes: &[Note], clip_length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| {
            let next = notes
                .iter()
                .map(|n| n.start)
                .filter(|start| *start > note.start)
                .fold(clip_length, f64::min);
            Note {
                length: (next - note.start).max(MIN_NOTE_TICKS),
                ..*note
            }
        })
        .collect()
}

/// Cut a note at a tick into two notes, or give the note if the tick is not inside it.
fn split(note: Note, at: f64) -> Vec<Note> {
    let end = note.start + note.length;
    if at <= note.start + MIN_NOTE_TICKS / 2.0 || at >= end - MIN_NOTE_TICKS / 2.0 {
        return vec![note];
    }
    vec![
        Note {
            length: at - note.start,
            ..note
        },
        Note {
            start: at,
            length: end - at,
            ..note
        },
    ]
}

/// The velocity of a digit key: 1 to 9 give 12 to 108 in steps of 12, 0 gives 127.
pub(super) fn digit_velocity(digit: u8) -> u8 {
    if digit == 0 { 127 } else { digit.min(9) * 12 }
}

/// Give the index of the note after (or before) `current` in time order, then
/// in pitch order. Without a current note, give the first (or the last) note.
pub(super) fn next_note(notes: &[Note], current: Option<&Note>, forward: bool) -> Option<usize> {
    let mut order: Vec<usize> = (0..notes.len()).collect();
    order.sort_by(|a, b| {
        let (a, b) = (&notes[*a], &notes[*b]);
        a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch))
    });
    let place = current.and_then(|c| order.iter().position(|i| notes[*i] == *c));
    let next = match (place, forward) {
        (None, true) => 0,
        (None, false) => order.len().checked_sub(1)?,
        (Some(place), true) => (place + 1) % order.len(),
        (Some(place), false) => (place + order.len() - 1) % order.len(),
    };
    order.get(next).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(start: f64, length: f64, pitch: u8) -> Note {
        Note {
            start,
            length,
            pitch,
            velocity: 100,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    }

    #[test]
    fn velocity_edits_stay_in_range() {
        let notes = [note(0.0, 240.0, 60)];
        assert_eq!(
            edit_notes(&notes, NoteEdit::Velocity(0), 3_840.0)[0].velocity,
            1
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::ScaleVelocity(1.5), 3_840.0)[0].velocity,
            127
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::ScaleVelocity(0.5), 3_840.0)[0].velocity,
            50
        );
    }

    #[test]
    fn chance_and_transpose_edits() {
        let notes = [note(0.0, 240.0, 120)];
        assert_eq!(
            edit_notes(&notes, NoteEdit::Chance(50), 3_840.0)[0].chance,
            50
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::Chance(0), 3_840.0)[0].chance,
            1
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::Transpose(12), 3_840.0)[0].pitch,
            127,
            "the pitch stops at 127"
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::Transpose(-12), 3_840.0)[0].pitch,
            108
        );
    }

    #[test]
    fn length_scale_keeps_notes_in_the_clip() {
        let notes = [note(0.0, 480.0, 60), note(3_600.0, 200.0, 60)];
        let longer = edit_notes(&notes, NoteEdit::ScaleLength(2.0), 3_840.0);
        assert_eq!(longer[0].length, 960.0);
        assert_eq!(longer[1].length, 240.0, "the note ends at the clip end");
        let shorter = edit_notes(&notes, NoteEdit::ScaleLength(0.5), 3_840.0);
        assert_eq!(shorter[0].length, 240.0);
    }

    #[test]
    fn legato_ends_each_note_at_the_next_start() {
        let notes = [
            note(0.0, 100.0, 60),
            note(0.0, 100.0, 64),
            note(960.0, 100.0, 62),
        ];
        let result = edit_notes(&notes, NoteEdit::Legato, 1_920.0);
        assert_eq!(result[0].length, 960.0);
        assert_eq!(result[1].length, 960.0, "a chord keeps one end");
        assert_eq!(
            result[2].length, 960.0,
            "the last note ends at the clip end"
        );
    }

    #[test]
    fn split_cuts_only_notes_that_cross_the_tick() {
        let notes = [note(0.0, 960.0, 60), note(960.0, 480.0, 62)];
        let result = edit_notes(&notes, NoteEdit::Split(480.0), 3_840.0);
        assert_eq!(
            result,
            [
                note(0.0, 480.0, 60),
                note(480.0, 480.0, 60),
                note(960.0, 480.0, 62)
            ]
        );
        assert_eq!(
            edit_notes(&notes, NoteEdit::Split(960.0), 3_840.0).len(),
            2,
            "a cut at a note edge changes nothing"
        );
    }

    #[test]
    fn digits_give_velocities_in_steps_of_twelve() {
        assert_eq!(digit_velocity(1), 12);
        assert_eq!(digit_velocity(9), 108);
        assert_eq!(digit_velocity(0), 127);
    }

    #[test]
    fn next_note_goes_in_time_then_pitch_order_and_wraps() {
        let notes = [
            note(960.0, 10.0, 60),
            note(0.0, 10.0, 64),
            note(0.0, 10.0, 62),
        ];
        assert_eq!(next_note(&notes, None, true), Some(2));
        assert_eq!(next_note(&notes, Some(&notes[2]), true), Some(1));
        assert_eq!(next_note(&notes, Some(&notes[0]), true), Some(2), "wrap");
        assert_eq!(
            next_note(&notes, Some(&notes[2]), false),
            Some(0),
            "wrap back"
        );
        assert_eq!(next_note(&notes, None, false), Some(0));
        assert_eq!(next_note(&[], None, true), None);
    }
}
