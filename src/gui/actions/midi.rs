//! The keys, the MIDI ports, MIDI learn and the key mappings.

use sounder_engine::TrackId;

use crate::controller::{Controller, LearnTarget};

/// The keys, the MIDI ports, MIDI learn and the key mappings.
#[derive(Debug, Clone, PartialEq)]
pub enum MidiAction {
    /// Start a note on the keys track and the armed tracks (pitch, velocity).
    NoteOn(u8, u8),
    /// End a note on the keys track and the armed tracks.
    NoteOff(u8),
    /// Start a note on the instrument of a track (track, pitch, velocity), or end it (velocity 0).
    PreviewNote(TrackId, u8, u8),
    /// Let the person hear the note of an edit (track, pitch, velocity), or end it (velocity 0).
    /// It is silent while the transport runs.
    HearEdit(TrackId, u8, u8),
    /// Open (`true`) or close a MIDI input port by its ID.
    InputPort(String, bool),
    /// Open (`true`) or close a MIDI output port by its ID.
    OutputPort(String, bool),
    /// Send the MIDI clock to an output port (by name), or stop it.
    ClockOutput(String, bool),
    /// Follow the MIDI clock of an input port (by name), or stop the follow.
    ClockFollow(Option<String>),
    /// Wait for a MIDI controller for a target.
    Learn(LearnTarget),
    /// Stop the wait of MIDI learn.
    CancelLearn,
    /// Turn the map mode on or off: a click on a control starts its MIDI learn.
    SetMapMode(bool),
    /// Remove the MIDI controller connection of a target.
    ForgetLearn(LearnTarget),
    /// Wait for a computer key for a target.
    LearnKey(LearnTarget),
    /// Remove the key mapping of a target.
    ForgetKey(LearnTarget),
    /// A press of a mapped key, or of a key for a waiting key mapping (the key name).
    PressKey(String),
}

impl MidiAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::NoteOn(pitch, velocity) => controller.play_note(pitch, velocity),
            Self::NoteOff(pitch) => controller.release_note(pitch),
            Self::InputPort(id, true) => controller.open_midi_input(&id)?,
            Self::InputPort(id, false) => controller.close_midi_input(&id),
            Self::OutputPort(id, true) => controller.open_midi_output(&id)?,
            Self::OutputPort(id, false) => controller.close_midi_output(&id),
            Self::ClockOutput(port, on) => controller.set_clock_output(&port, on),
            Self::ClockFollow(port) => controller.set_clock_follow(port),
            Self::Learn(target) => controller.start_learn(target),
            Self::CancelLearn => controller.cancel_learn(),
            Self::SetMapMode(on) => controller.set_map_mode(on),
            Self::ForgetLearn(target) => controller.forget_learn(target),
            Self::LearnKey(target) => controller.start_key_learn(target),
            Self::ForgetKey(target) => controller.forget_key(target),
            Self::PressKey(key) => {
                controller.press_key(&key);
            }
            Self::PreviewNote(track, pitch, velocity) => {
                controller.preview_note(track, pitch, velocity);
            }
            Self::HearEdit(track, pitch, velocity) => {
                controller.hear_edited_note(track, pitch, velocity);
            }
        }
        Ok(())
    }
}
