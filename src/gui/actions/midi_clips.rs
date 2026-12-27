//! The edits of the content of a MIDI clip.

use sounder_core::midi::ControlPoint;
use sounder_engine::TrackId;
use sounder_model::{GrooveAmounts, Note, StepSettings};

use crate::controller::{ClipRef, Controller};

/// An edit of the content of a MIDI clip.
#[derive(Debug, Clone, PartialEq)]
pub enum MidiClipAction {
    /// Make an empty MIDI clip on the timeline of a track (track, start tick,
    /// length in ticks), and open it in the clip editor.
    InsertOnTimeline(TrackId, f64, f64),
    /// Make clips of the notes that the keys and the armed tracks played with no recording.
    Capture,
    /// Replace the notes of a MIDI clip. The text names the undo step.
    SetNotes(ClipRef, Vec<Note>, String),
    /// Replace the controller values of a MIDI clip. The text names the undo step.
    SetControls(ClipRef, Vec<ControlPoint>, String),
    /// Replace the notes, the length and the step settings of a MIDI clip.
    SetSteps(ClipRef, Vec<Note>, f64, StepSettings, &'static str),
    /// Set the length of a MIDI clip in ticks.
    Length(ClipRef, f64),
    /// Set the loop of a MIDI clip: start and end in ticks.
    Loop(ClipRef, f64, f64),
    /// Remove the part before the loop start of a MIDI clip.
    Crop(ClipRef),
    /// Copy the loop of a MIDI clip after its end.
    DuplicateLoop(ClipRef),
    /// Insert silence (positive ticks) or delete time (negative) at a tick of a MIDI clip.
    ShiftTime(ClipRef, f64, f64),
    /// Fill a range of a MIDI clip (start and end in ticks) with generated
    /// notes. `true` removes the old notes in the range.
    Generate(ClipRef, crate::controller::Generator, f64, f64, bool),
    /// Give a MIDI clip a groove of the pool as its live groove (pool index), or `None`.
    LiveGroove(ClipRef, Option<usize>, GrooveAmounts),
}

impl MidiClipAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::SetSteps(clip, notes, length, steps, label) => {
                controller.set_steps(clip, notes, length, steps, label)?;
            }
            Self::SetNotes(clip, notes, label) => controller.set_notes(clip, notes, &label)?,
            Self::LiveGroove(clip, index, amounts) => {
                controller.set_live_groove(clip, index, amounts)?;
            }
            Self::Generate(clip, generator, start, end, replace) => {
                controller.generate_notes(clip, &generator, start, end, replace)?;
            }
            Self::Loop(clip, start, end) => controller.set_midi_clip_loop(clip, start, end)?,
            Self::Crop(clip) => controller.crop_midi_clip(clip)?,
            Self::DuplicateLoop(clip) => controller.duplicate_midi_loop(clip)?,
            Self::ShiftTime(clip, at, ticks) => controller.shift_midi_time(clip, at, ticks)?,
            Self::Length(clip, length) => controller.set_midi_clip_length(clip, length)?,
            Self::InsertOnTimeline(track, at, length) => {
                controller.insert_timeline_midi_clip(track, at, length)?;
            }
            Self::SetControls(clip, controls, label) => {
                controller.set_controls(clip, controls, &label)?;
            }
            Self::Capture => {
                controller.capture_midi()?;
            }
        }
        Ok(())
    }
}
