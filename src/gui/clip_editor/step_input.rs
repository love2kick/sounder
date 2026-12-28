//! The step input: notes from the keyboard go in at the insert marker.

use sounder_core::midi::MidiEvent;
use sounder_engine::TrackId;
use sounder_model::Note;

use super::ClipEditorUi;
use super::open_clip::OpenClip;
use crate::controller::Controller;
use crate::gui::actions::Action;

/// The state of the step input.
#[derive(Default)]
pub(super) struct StepInput {
    /// Tells if the step input is on.
    pub(super) on: bool,
    /// The number of the last step event that the editor read.
    seen: u64,
    /// The keys that are down.
    held: Vec<u8>,
    /// The notes of the next step (pitch and velocity).
    chord: Vec<(u8, u8)>,
}

impl StepInput {
    /// Keep the keys that are down and the notes of the next step.
    fn hold(&mut self, played: &[MidiEvent]) {
        for event in played {
            match *event {
                MidiEvent::NoteOn { pitch, velocity } => {
                    self.held.push(pitch);
                    if !self.chord.iter().any(|(p, _)| *p == pitch) {
                        self.chord.push((pitch, velocity));
                    }
                }
                MidiEvent::NoteOff { pitch, .. } => self.held.retain(|p| *p != pitch),
                MidiEvent::Control { .. } => {}
            }
        }
    }
}

/// The step input: while the transport stops and "Step" is on, the notes
/// that the keys track and the armed tracks play go in at the insert marker
/// (only the notes of the clip track when the keys play it). When all keys are
/// up, the chord goes into the clip and the marker moves one grid step.
pub(super) fn step_input(
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    actions: &mut Vec<Action>,
) {
    let step = state.new_length(clip.signature);
    let events: Vec<(u64, TrackId, MidiEvent)> = controller.step_events(state.steps.seen).collect();
    if let Some((last, ..)) = events.last() {
        state.steps.seen = *last;
    }
    if !state.steps.on || controller.settings().playing {
        state.steps.held.clear();
        state.steps.chord.clear();
        return;
    }
    // The notes of the clip track, or of all played tracks when the keys do
    // not play the clip track: the user can play into a clip of another track.
    let own = controller.live_tracks().contains(&clip.track);
    let played: Vec<MidiEvent> = events
        .into_iter()
        .filter(|(_, from, _)| !own || *from == clip.track)
        .map(|(.., event)| event)
        .collect();
    state.steps.hold(&played);
    if state.steps.held.is_empty() && !state.steps.chord.is_empty() {
        let start = state.insert;
        let chord = std::mem::take(&mut state.steps.chord);
        if start + 1.0 > clip.midi.length() {
            return;
        }
        let new: Vec<Note> = chord
            .into_iter()
            .map(|(pitch, velocity)| {
                Note::new(start, step.min(clip.midi.length() - start), pitch, velocity)
            })
            .collect();
        let mut notes = clip.midi.notes().to_vec();
        notes.extend(new.iter().copied());
        // A drag of notes goes on with its own notes.
        if state.drags.notes.is_none() {
            state.selection = new;
        }
        state.insert = start + step;
        actions.push(clip.set_notes(notes, "Step input"));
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
    clip: OpenClip<'_>,
    keys: StepKeys,
    actions: &mut Vec<Action>,
) {
    let step = state.new_length(clip.signature);
    if keys.rest {
        state.insert = (state.insert + step).min(clip.midi.length());
    }
    if keys.left {
        state.insert = (state.insert - step).max(0.0);
        state.selection.clear();
    }
    if keys.back {
        let start = (state.insert - step).max(0.0);
        let notes: Vec<Note> = clip
            .midi
            .notes()
            .iter()
            .filter(|n| !(n.start >= start - 0.5 && n.start < state.insert - 0.5))
            .copied()
            .collect();
        state.insert = start;
        state.selection.clear();
        if notes.len() != clip.midi.notes().len() {
            actions.push(clip.set_notes(notes, "Step back"));
        }
    }
}

#[cfg(test)]
mod tests;
