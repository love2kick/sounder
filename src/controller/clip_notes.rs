//! The notes and the controller values of a MIDI clip: replace, quantize, legato and humanize,
//! and the preview of a note. Each edit is one undo step.

use std::sync::Arc;

use sounder_core::midi::ControlPoint;
use sounder_engine::{Command, TrackId};
use sounder_model::{
    ClipId, MidiClip, Note, Quantization, SlotClip, TimelineContent, humanize_notes, legato_notes,
    quantize_notes,
};

use super::Controller;

/// A MIDI clip that the piano roll edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClipRef {
    /// A clip on the timeline.
    Timeline(ClipId),
    /// The clip of a slot (track, scene index).
    Slot(TrackId, usize),
}

impl Controller {
    /// The track and the MIDI clip of a clip reference, or `None`.
    pub fn midi_clip(&self, clip: ClipRef) -> Option<(TrackId, Arc<MidiClip>)> {
        match clip {
            ClipRef::Timeline(id) => {
                let (track, timeline) = self.project.clip(id)?;
                match &timeline.content {
                    TimelineContent::Midi(midi) => Some((track, Arc::clone(&midi.clip))),
                    TimelineContent::Audio(_) => None,
                }
            }
            ClipRef::Slot(track, scene) => {
                let clip = self.project.slot(track, scene)?.clip.midi()?;
                Some((track, Arc::clone(clip)))
            }
        }
    }

    /// Replace the notes of a MIDI clip. The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_notes(
        &mut self,
        clip: ClipRef,
        notes: Vec<Note>,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_notes(notes), label);
        Ok(())
    }

    /// Replace the controller values of a MIDI clip. The edit is one undo step named `label`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn set_controls(
        &mut self,
        clip: ClipRef,
        controls: Vec<ControlPoint>,
        label: &str,
    ) -> Result<(), String> {
        let (_, old) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        self.replace_midi_clip(clip, old.with_controls(controls), label);
        Ok(())
    }

    /// Put a new version of a MIDI clip in its place. A slot clip that plays continues with it.
    pub(super) fn replace_midi_clip(&mut self, clip: ClipRef, new: MidiClip, label: &str) {
        let new = Arc::new(new);
        self.checkpoint(label, None);
        match clip {
            ClipRef::Timeline(id) => {
                self.project.change_clip(id, |timeline| {
                    if let TimelineContent::Midi(midi) = &mut timeline.content {
                        midi.clip = Arc::clone(&new);
                    }
                });
                self.rebuild_graph();
            }
            ClipRef::Slot(track, scene) => {
                if let Some(slot) = self.project.slot_mut(track, scene) {
                    slot.clip = SlotClip::Midi(new);
                }
                self.rebuild_graph_with_edits(&[(track, scene)]);
            }
        }
    }

    /// Quantize all notes of a MIDI clip. `strength` and `swing` are from 0 to 1.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or the grid is `none`.
    pub fn quantize_clip(
        &mut self,
        clip: ClipRef,
        grid: Quantization,
        strength: f32,
        swing: f32,
        ends: bool,
    ) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let step = grid
            .ticks(self.settings.time_signature)
            .ok_or("Select a grid for the quantization.")?;
        let notes = quantize_notes(midi.notes(), step, strength, swing, ends, midi.length());
        self.set_notes(clip, notes, "Quantize")
    }

    /// Make each note of a MIDI clip end at the start of the next note.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn legato_clip(&mut self, clip: ClipRef) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let notes = legato_notes(midi.notes(), midi.length());
        self.set_notes(clip, notes, "Legato")
    }

    /// Move the notes of a MIDI clip by at most `timing` ticks and change
    /// their velocities by at most `velocity`, by chance.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip.
    pub fn humanize_clip(
        &mut self,
        clip: ClipRef,
        timing: f64,
        velocity: u8,
    ) -> Result<(), String> {
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        // Each humanize gives other random amounts.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |time| time.as_nanos() as u64);
        let notes = humanize_notes(midi.notes(), timing, velocity, seed, midi.length());
        self.set_notes(clip, notes, "Humanize")
    }

    /// Play a note on the instrument of a track, or end it (velocity 0).
    pub fn preview_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        self.send(Command::TrackNote(track, pitch.min(127), velocity.min(127)));
    }
}
