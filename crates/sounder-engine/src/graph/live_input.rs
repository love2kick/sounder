//! The live MIDI input: which tracks hear the keys, and the messages of a block.

use sounder_core::midi::{BEND_CENTER, ControlKind, MidiEvent};
use sounder_model::TrackId;

use super::note_bit;

/// The track that the live MIDI input plays without the arm: the keys track.
///
/// The computer keyboard and the MIDI input devices play this track and the
/// armed tracks. While a track records into a slot, the live input goes to that
/// track in place of the keys track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeysInput {
    /// The keys track, or `None`.
    pub track: Option<TrackId>,
    /// Tells if the keys track records the arrangement take and the overdub
    /// like an armed track. Else its notes go only to "Capture MIDI".
    pub records: bool,
    /// The slot (scene index) of the keys track whose clip gets the notes
    /// while it plays, or `None`.
    pub overdub_slot: Option<usize>,
}

/// The live MIDI input of one track.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct LiveInput {
    /// Tells if the track takes the live input: it is armed, the keys track,
    /// or it records into a slot.
    pub(super) takes: bool,
    /// Tells if the track plays the live input.
    pub(super) plays: bool,
    /// The live notes that did not end yet: bit `n` is pitch `n`.
    pub(super) held: u128,
    /// Tells if the sustain pedal of the live input is down.
    pub(super) pedal: bool,
    /// Tells if the pitch bend of the live input is not in the center.
    pub(super) bend: bool,
}

/// The controller of the sustain pedal.
pub(super) const SUSTAIN_PEDAL: ControlKind = ControlKind::Cc(64);

impl LiveInput {
    /// Keep what `event` leaves behind: a held note, the pedal or the pitch bend.
    pub(super) fn follow(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn { pitch, velocity } if velocity > 0 => self.held |= note_bit(pitch),
            MidiEvent::NoteOn { pitch, .. } | MidiEvent::NoteOff { pitch, .. } => {
                self.held &= !note_bit(pitch);
            }
            MidiEvent::Control { kind, value } if kind == SUSTAIN_PEDAL => {
                self.pedal = value >= 64;
            }
            MidiEvent::Control {
                kind: ControlKind::PitchBend,
                value,
            } => self.bend = value != BEND_CENTER,
            MidiEvent::Control { .. } => {}
        }
    }
}
