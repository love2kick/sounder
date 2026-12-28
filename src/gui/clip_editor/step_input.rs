//! The step input: notes from the keyboard go in at the insert marker.

use sounder_core::midi::MidiEvent;
use sounder_engine::TrackId;
use sounder_model::{MidiClip, Note};

use super::ClipEditorUi;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, MidiClipAction};

/// The step input: while the transport stops and "Step" is on, the notes
/// that the keys track and the armed tracks play go in at the insert marker
/// (only the notes of the clip track when the keys play it). When all keys are
/// up, the chord goes into the clip and the marker moves one grid step.
pub(super) fn step_input(
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    track: TrackId,
    midi: &MidiClip,
    step: f64,
    actions: &mut Vec<Action>,
) {
    let events: Vec<(u64, TrackId, MidiEvent)> = controller.step_events(state.step_seen).collect();
    if let Some((last, ..)) = events.last() {
        state.step_seen = *last;
    }
    if !state.step_input || controller.settings().playing {
        state.step_held.clear();
        state.step_chord.clear();
        return;
    }
    // The notes of the clip track, or of all played tracks when the keys do
    // not play the clip track: the user can play into a clip of another track.
    let own = controller.live_tracks().contains(&track);
    let played: Vec<MidiEvent> = events
        .into_iter()
        .filter(|(_, from, _)| !own || *from == track)
        .map(|(.., event)| event)
        .collect();
    hold_step_notes(state, &played);
    if state.step_held.is_empty() && !state.step_chord.is_empty() {
        let start = state.insert;
        let chord = std::mem::take(&mut state.step_chord);
        if start + 1.0 > midi.length() {
            return;
        }
        let new: Vec<Note> = chord
            .into_iter()
            .map(|(pitch, velocity)| {
                Note::new(start, step.min(midi.length() - start), pitch, velocity)
            })
            .collect();
        let mut notes = midi.notes().to_vec();
        notes.extend(new.iter().copied());
        state.selection = new;
        state.insert = start + step;
        actions.push(MidiClipAction::SetNotes(clip, notes, "Step input".into()).into());
    }
}

/// Keep the keys that are down and the notes of the next step.
fn hold_step_notes(state: &mut ClipEditorUi, played: &[MidiEvent]) {
    for event in played {
        match *event {
            MidiEvent::NoteOn { pitch, velocity } => {
                state.step_held.push(pitch);
                if !state.step_chord.iter().any(|(p, _)| *p == pitch) {
                    state.step_chord.push((pitch, velocity));
                }
            }
            MidiEvent::NoteOff { pitch, .. } => state.step_held.retain(|p| *p != pitch),
            MidiEvent::Control { .. } => {}
        }
    }
}

/// The keys of the step input that were pressed in this frame.
#[derive(Clone, Copy, Default)]
pub(super) struct StepKeys {
    /// Right: a rest, the marker moves one step.
    pub rest: bool,
    /// Left: the marker moves one step back and the notes stay.
    pub left: bool,
    /// Backspace: the marker moves one step back and the notes there go.
    pub back: bool,
}

/// Apply the step input keys to the insert marker and the notes.
pub(super) fn step_keys(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    step: f64,
    keys: StepKeys,
    actions: &mut Vec<Action>,
) {
    if keys.rest {
        state.insert = (state.insert + step).min(midi.length());
    }
    if keys.left {
        state.insert = (state.insert - step).max(0.0);
        state.selection.clear();
    }
    if keys.back {
        let start = (state.insert - step).max(0.0);
        let notes: Vec<Note> = midi
            .notes()
            .iter()
            .filter(|n| !(n.start >= start - 0.5 && n.start < state.insert - 0.5))
            .copied()
            .collect();
        state.insert = start;
        state.selection.clear();
        if notes.len() != midi.notes().len() {
            actions.push(MidiClipAction::SetNotes(clip, notes, "Step back".into()).into());
        }
    }
}

#[cfg(test)]
mod tests;
