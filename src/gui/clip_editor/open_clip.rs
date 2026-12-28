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

impl OpenClip<'_> {
    /// Give the action that stores `notes` in the clip: one undo step with the name `label`.
    pub(super) fn set_notes(&self, notes: Vec<Note>, label: &str) -> Action {
        MidiClipAction::SetNotes(self.id, notes, label.into()).into()
    }
}
