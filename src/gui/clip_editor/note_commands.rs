//! The commands that change the notes of the clip: add, remove, paste, duplicate, delete.

use sounder_model::{MidiClip, Note};

use super::again::NoteCommand;
use super::edits::NoteEdit;
use super::open_clip::OpenClip;
use super::{ClipEditorUi, again};
use crate::gui::actions::Action;

/// The velocity of a new note before the user sets one.
const NEW_VELOCITY: u8 = 100;

/// What a new note gets from the last work of the user.
pub(super) struct NewNote {
    /// The last velocity that the user set.
    pub(super) velocity: u8,
    /// The last length that the user set, or `None` for one grid step.
    pub(super) length: Option<f64>,
}

impl Default for NewNote {
    fn default() -> Self {
        Self {
            velocity: NEW_VELOCITY,
            length: None,
        }
    }
}

/// Select the notes of a pitch (a click on a key). With `add`, add them to the selection.
pub(super) fn select_pitch(state: &mut ClipEditorUi, midi: &MidiClip, pitch: u8, add: bool) {
    if !add {
        state.selection.clear();
    }
    for note in midi.notes().iter().filter(|n| n.pitch == pitch) {
        if !state.selection.contains(note) {
            state.selection.push(*note);
        }
    }
}

/// Add a note to the clip and select it.
pub(super) fn add_note(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    note: Note,
    actions: &mut Vec<Action>,
) {
    let note = Note {
        pitch: state.scale.entry_pitch(note.pitch),
        ..note
    };
    let mut notes = clip.midi.notes().to_vec();
    notes.push(note);
    state.selection = vec![note];
    actions.push(clip.set_notes(notes, "Add note"));
}

/// Remove one note from the clip.
pub(super) fn remove_note(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    note: &Note,
    actions: &mut Vec<Action>,
) {
    let notes: Vec<Note> = clip
        .midi
        .notes()
        .iter()
        .filter(|n| *n != note)
        .copied()
        .collect();
    state.selection.retain(|n| n != note);
    actions.push(clip.set_notes(notes, "Delete note"));
}

/// Paste the notes of the clipboard at the insert position.
pub(super) fn paste(state: &mut ClipEditorUi, clip: OpenClip<'_>, actions: &mut Vec<Action>) {
    if state.clipboard.is_empty() {
        return;
    }
    let pasted: Vec<Note> = state
        .clipboard
        .iter()
        .map(|n| Note {
            start: n.start + state.insert,
            ..*n
        })
        .collect();
    let pasted = as_stored(clip.midi, pasted);
    if pasted.is_empty() {
        return;
    }
    let span = state
        .clipboard
        .iter()
        .map(|n| n.start + n.length)
        .fold(0.0, f64::max);
    // The next paste goes after this one, not on top of it.
    state.insert += span;
    let mut notes = clip.midi.notes().to_vec();
    notes.extend(&pasted);
    state.selection = pasted;
    actions.push(clip.set_notes(notes, "Paste notes"));
}

/// Give the notes as the clip `midi` stores them: without the notes after
/// the clip end, and with the notes over the end cut at the end. A selection
/// must hold the stored notes, or Delete and the moves do not find them.
fn as_stored(midi: &MidiClip, notes: Vec<Note>) -> Vec<Note> {
    MidiClip::new(notes, midi.length(), midi.looped)
        .notes()
        .to_vec()
}

/// Delete the selected notes.
pub(super) fn delete_selection(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let notes: Vec<Note> = clip
        .midi
        .notes()
        .iter()
        .filter(|n| !state.selection.contains(n))
        .copied()
        .collect();
    state.selection.clear();
    actions.push(clip.set_notes(notes, "Delete notes"));
}

/// Put a copy of the selected notes after the selection, on the grid.
pub(super) fn duplicate_selection(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    if state.selection.is_empty() {
        return;
    }
    let first = state
        .selection
        .iter()
        .map(|n| n.start)
        .fold(f64::MAX, f64::min);
    let end = state
        .selection
        .iter()
        .map(|n| n.start + n.length)
        .fold(0.0, f64::max);
    let span = match state.step(clip.signature) {
        Some(step) => ((end - first) / step).ceil().max(1.0) * step,
        None => end - first,
    };
    let copies: Vec<Note> = state
        .selection
        .iter()
        .map(|n| Note {
            start: n.start + span,
            ..*n
        })
        .collect();
    let copies = as_stored(clip.midi, copies);
    if copies.is_empty() {
        return;
    }
    let mut notes = clip.midi.notes().to_vec();
    notes.extend(&copies);
    state.selection = copies;
    actions.push(clip.set_notes(notes, "Duplicate notes"));
}

/// Give `notes` with each note of `old` replaced by the note at the same index in `new`.
pub(super) fn replace_notes(notes: &[Note], old: &[Note], new: &[Note]) -> Vec<Note> {
    let mut result: Vec<Note> = notes.iter().filter(|n| !old.contains(n)).copied().collect();
    result.extend_from_slice(new);
    result
}

/// Apply an edit to the selected notes, or to all notes without a selection.
pub(super) fn apply_edit(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    edit: NoteEdit,
    actions: &mut Vec<Action>,
) {
    let done = again::run(
        state,
        clip.id,
        clip.midi,
        NoteCommand::Edit(edit),
        0,
        actions,
    );
    if let NoteEdit::Velocity(velocity) = edit
        && done.is_some_and(|count| count > 0)
    {
        state.new_note.velocity = velocity;
    }
}

#[cfg(test)]
mod tests;
