//! The MIDI input, the MIDI output and the monitor setting of a track.

use serde::{Deserialize, Serialize};

use super::ids::TrackId;

/// The MIDI input of a track: the port and the channel that it plays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiInputRoute {
    /// The port name, or `None` for all open input ports.
    pub port: Option<String>,
    /// The channel from 0 to 15, or `None` for all channels.
    pub channel: Option<u8>,
    /// Tells if the input is an MPE controller (lower zone): channel 1 is
    /// the master channel, each note comes on its own channel from 2 to 16.
    /// The pitch bend, the CC 74 and the pressure of a note channel belong
    /// to its note. The channel setting is ignored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mpe: bool,
    /// The source track of the MIDI (version 14 and later), or `None` for the
    /// MIDI ports. The track plays the notes of the source track after its
    /// MIDI effects, and no port input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<TrackId>,
}

impl MidiInputRoute {
    /// Tell if a message from the port `port` on the channel `channel` goes to the track.
    pub fn accepts(&self, port: &str, channel: u8) -> bool {
        self.track.is_none()
            && self.port.as_deref().is_none_or(|p| p == port)
            && (self.mpe || self.channel.is_none_or(|c| c == channel))
    }
}

/// The MIDI output of a track: the port and the channel of its MIDI events.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MidiOutputRoute {
    /// The port name, or `None` for all open output ports.
    pub port: Option<String>,
    /// The channel from 0 to 15.
    pub channel: u8,
    /// Tells if the output is MPE (lower zone): channel 1 is the master
    /// channel, each note goes out on its own channel from 2 to 16 with its
    /// bend, slide (CC 74) and pressure. The channel setting is ignored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mpe: bool,
}

/// When a MIDI track plays its MIDI input.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Monitor {
    /// Always: the track plays the input also when it is not armed.
    In,
    /// Only when the track is armed.
    #[default]
    Auto,
    /// Never. An armed track records the input but does not play it.
    Off,
}

impl Monitor {
    /// All values, in the order of the buttons.
    pub const ALL: [Self; 3] = [Self::In, Self::Auto, Self::Off];

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::In => "in",
            Self::Auto => "auto",
            Self::Off => "off",
        }
    }

    /// Read a lower-case name (see [`Monitor::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.label() == text)
    }

    /// Tell if a track with this setting plays its input. `armed` is the arm of the track.
    pub fn plays(self, armed: bool) -> bool {
        match self {
            Self::In => true,
            Self::Auto => armed,
            Self::Off => false,
        }
    }
}
