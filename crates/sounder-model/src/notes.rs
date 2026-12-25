//! The notes of a project: ideas that a person or an agent writes down, and the names
//! of the last edits.
//!
//! They are data of the project file, but not of [`crate::Project`]: the undo history
//! keeps copies of the project, and an undo must never take an idea away.

use serde::{Deserialize, Serialize};

use crate::project::TrackId;

/// The largest number of notes in a project.
pub const MAX_NOTES: usize = 200;

/// The largest number of characters in a note.
pub const MAX_NOTE_CHARS: usize = 500;

/// The number of edits that [`LastEdits`] keeps.
pub const MAX_LAST_EDITS: usize = 5;

/// A note of the project. It is not a note of a MIDI clip ([`crate::Note`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectNote {
    /// The number of the note, from 1. No other note of the project has it.
    pub id: u32,
    /// The text in one line (see [`note_text`]).
    pub text: String,
    /// Tells if the work of the note is done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub done: bool,
    /// The place in the song in ticks, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// The track, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<TrackId>,
    /// The time of the note in seconds since 1970-01-01 (UTC).
    #[serde(default)]
    pub time: u64,
    /// Tells if an agent made the note.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_agent: bool,
}

/// The names of the last edits before a save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastEdits {
    /// The time of the save in seconds since 1970-01-01 (UTC).
    pub time: u64,
    /// The names of the undo steps, the newest first (at most [`MAX_LAST_EDITS`]).
    pub names: Vec<String>,
}

/// Give a text in the form of a note: one line without spaces at its ends. A line break
/// and a tab are a space.
pub fn note_text(text: &str) -> String {
    let line: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    line.trim().to_owned()
}

/// Give the notes of a file with correct values. A file that a person changed can have
/// too many notes, too long texts or a number two times. `has_track` tells if the project
/// has a track. A note of a track that is gone loses the track: a later track can get its
/// number.
pub fn checked_notes(
    notes: Vec<ProjectNote>,
    has_track: impl Fn(TrackId) -> bool,
) -> Vec<ProjectNote> {
    let mut checked: Vec<ProjectNote> = Vec::with_capacity(notes.len().min(MAX_NOTES));
    let mut next = notes.iter().map(|n| n.id).max().unwrap_or(0);
    for mut note in notes {
        note.text = note_text(&note.text).chars().take(MAX_NOTE_CHARS).collect();
        if note.text.is_empty() {
            continue;
        }
        if checked.len() == MAX_NOTES {
            break;
        }
        if note.id == 0 || checked.iter().any(|n| n.id == note.id) {
            next = next.saturating_add(1);
            note.id = next;
        }
        note.position = note.position.filter(|p| p.is_finite() && *p >= 0.0);
        note.track = note.track.filter(|id| has_track(*id));
        checked.push(note);
    }
    checked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, text: &str) -> ProjectNote {
        ProjectNote {
            id,
            text: text.into(),
            done: false,
            position: Some(960.0),
            track: Some(TrackId(1)),
            time: 5,
            by_agent: false,
        }
    }

    #[test]
    fn a_note_is_one_line() {
        assert_eq!(
            note_text("  хэт\r\nслишком\tгромко \n"),
            "хэт  слишком громко"
        );
        assert_eq!(note_text(" \n\t "), "");
    }

    #[test]
    fn the_notes_of_a_file_get_correct_values() {
        let mut far = note(3, "far");
        far.position = Some(-1.0);
        far.track = Some(TrackId(9));
        let long = "ж".repeat(MAX_NOTE_CHARS + 1);
        let notes = vec![note(3, "a"), far, note(0, &long), note(8, " \n ")];
        let checked = checked_notes(notes, |id| id == TrackId(1));
        let ids: Vec<u32> = checked.iter().map(|n| n.id).collect();
        assert_eq!(ids, [3, 9, 10]);
        assert_eq!(checked[0], note(3, "a"));
        assert_eq!((checked[1].position, checked[1].track), (None, None));
        assert_eq!(checked[2].text.chars().count(), MAX_NOTE_CHARS);
        let many = (1..=MAX_NOTES as u32 + 5).map(|id| note(id, "x")).collect();
        assert_eq!(checked_notes(many, |_| true).len(), MAX_NOTES);
    }
}
