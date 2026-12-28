//! The MIDI clip that the editor shows in a frame.

use sounder_core::time::TimeSignature;
use sounder_engine::TrackId;
use sounder_model::{MidiClip, Note};

use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};

/// The MIDI clip in the editor with what each part of the editor needs of it.
#[derive(Clone, Copy)]
pub(super) struct OpenClip<'a> {
    /// The place of the clip in the project.
    pub(super) id: ClipRef,
    /// The track of the clip.
    pub(super) track: TrackId,
    /// The notes and the length.
    pub(super) midi: &'a MidiClip,
    /// The time signature at the clip start.
    pub(super) signature: TimeSignature,
}

impl<'a> OpenClip<'a> {
    /// Give the clip with the notes of the last edit in `actions`, or `None` without an edit.
    ///
    /// The edits apply after the frame. The later parts of the editor go on with these notes:
    /// two edits in one frame both stay, and the selection of the new notes stays.
    pub(super) fn edited(&self, actions: &[Action]) -> Option<MidiClip> {
        let notes = actions.iter().rev().find_map(|action| match action {
            Action::MidiClip(MidiClipAction::SetNotes(clip, notes, _)) if *clip == self.id => {
                Some(notes)
            }
            _ => None,
        })?;
        Some(self.midi.with_notes(notes.clone()))
    }

    /// Give the same clip with the content `midi`, or with its own content for `None`.
    pub(super) fn or<'b>(self, midi: Option<&'b MidiClip>) -> OpenClip<'b>
    where
        'a: 'b,
    {
        OpenClip {
            midi: midi.unwrap_or(self.midi),
            ..self
        }
    }

    /// Give the action that stores `notes` in the clip: one undo step with the name `label`.
    pub(super) fn set_notes(&self, notes: Vec<Note>, label: &str) -> Action {
        MidiClipAction::SetNotes(self.id, notes, label.into()).into()
    }
}
