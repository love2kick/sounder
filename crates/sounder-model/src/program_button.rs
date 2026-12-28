//! The buttons of the program that MIDI learn and the key map can connect.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A button of the program: it belongs to no track and to no project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProgramButton {
    /// Play from stop.
    Play,
    /// Stop, or go to the start if already stopped.
    Stop,
    /// Play from stop, and stop while the song plays.
    PlayStop,
    /// Start or end a recording.
    Record,
    /// Go back to the start of the song.
    ToStart,
    /// Turn the loop on or off.
    Loop,
    /// Turn the metronome on or off.
    Metronome,
    /// One tap of tap tempo.
    TapTempo,
    /// Undo the last edit.
    Undo,
    /// Select the track above.
    PreviousTrack,
    /// Select the track below.
    NextTrack,
}

impl ProgramButton {
    /// All buttons, in the order of the lists.
    pub const ALL: [Self; 11] = [
        Self::Play,
        Self::Stop,
        Self::PlayStop,
        Self::Record,
        Self::ToStart,
        Self::Loop,
        Self::Metronome,
        Self::TapTempo,
        Self::Undo,
        Self::PreviousTrack,
        Self::NextTrack,
    ];

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Stop => "Stop",
            Self::PlayStop => "Play / Stop",
            Self::Record => "Record",
            Self::ToStart => "Back to the start",
            Self::Loop => "Loop",
            Self::Metronome => "Metronome",
            Self::TapTempo => "Tap tempo",
            Self::Undo => "Undo",
            Self::PreviousTrack => "Previous track",
            Self::NextTrack => "Next track",
        }
    }
}

impl fmt::Display for ProgramButton {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
