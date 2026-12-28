//! The parts of a MIDI device that MIDI learn can connect: controllers, notes and transport messages.

use std::fmt;

use serde::{Deserialize, Serialize};
use sounder_core::midi::NOTE_NAMES;

/// The commands of a MIDI Machine Control (MMC) message that have a name.
const MACHINE_COMMANDS: [(u8, &str); 11] = [
    (0x01, "Stop"),
    (0x02, "Play"),
    (0x03, "Deferred play"),
    (0x04, "Fast forward"),
    (0x05, "Rewind"),
    (0x06, "Record"),
    (0x07, "Record exit"),
    (0x08, "Record pause"),
    (0x09, "Pause"),
    (0x0A, "Eject"),
    (0x44, "Locate"),
];

/// A knob, a fader or a button of a MIDI device, by the message that it sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MidiSource {
    /// A controller, CC (channel from 0 to 15, controller number from 0 to 127).
    Control(u8, u8),
    /// A note (channel from 0 to 15, pitch from 0 to 127).
    Note(u8, u8),
    /// A command of MIDI Machine Control (command number). The device number does not count.
    Machine(u8),
    /// The MIDI message Start.
    Start,
    /// The MIDI message Stop.
    Stop,
    /// The MIDI message Continue.
    Continue,
}

impl MidiSource {
    /// Read a MIDI Machine Control message: `F0 7F <device> 06 <command> … F7`.
    pub fn from_machine_control(bytes: &[u8]) -> Option<Self> {
        match bytes {
            [0xF0, 0x7F, _, 0x06, command @ 0x01..=0x7F, .., 0xF7] => Some(Self::Machine(*command)),
            _ => None,
        }
    }

    /// Tell if the source is only a button: it has no value for a knob or a fader.
    pub fn is_button(self) -> bool {
        !matches!(self, Self::Control(..))
    }

    /// Tell if the source sends a second message at the release.
    pub fn has_release(self) -> bool {
        matches!(self, Self::Control(..) | Self::Note(..))
    }

    /// Tell if the message starts, stops or pauses the song. A device that sends the MIDI
    /// clock sends such a message together with the clock message.
    pub fn moves_transport(self) -> bool {
        match self {
            Self::Machine(command) => matches!(command, 0x01..=0x03 | 0x09),
            Self::Start | Self::Stop | Self::Continue => true,
            Self::Control(..) | Self::Note(..) => false,
        }
    }

    /// The source with a channel and a number that MIDI has.
    #[must_use]
    pub fn checked(self) -> Self {
        match self {
            Self::Control(channel, number) => Self::Control(channel & 0x0F, number & 0x7F),
            Self::Note(channel, pitch) => Self::Note(channel & 0x0F, pitch & 0x7F),
            other => other,
        }
    }

    /// The name without the channel, for example `CC 74` or `Note C3`.
    pub fn name(self) -> String {
        match self {
            Self::Control(_, number) => format!("CC {number}"),
            Self::Note(_, pitch) => {
                let name = NOTE_NAMES[usize::from(pitch % 12)];
                format!("Note {name}{}", i32::from(pitch / 12) - 1)
            }
            Self::Machine(command) => MACHINE_COMMANDS
                .iter()
                .find(|(number, _)| *number == command)
                .map_or_else(
                    || format!("MMC {command}"),
                    |(_, name)| format!("MMC {name}"),
                ),
            Self::Start => "MIDI Start".to_owned(),
            Self::Stop => "MIDI Stop".to_owned(),
            Self::Continue => "MIDI Continue".to_owned(),
        }
    }
}

impl fmt::Display for MidiSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())?;
        match self {
            Self::Control(channel, _) | Self::Note(channel, _) => {
                write!(f, " (channel {})", channel + 1)
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_control_messages_give_their_command() {
        let read = MidiSource::from_machine_control;
        let play = [0xF0, 0x7F, 0x7F, 0x06, 0x02, 0xF7];
        assert_eq!(read(&play), Some(MidiSource::Machine(2)));
        // The device number does not count, and a command can have data.
        let locate = [0xF0, 0x7F, 0x03, 0x06, 0x44, 6, 1, 0x60, 0, 0, 0, 0, 0xF7];
        assert_eq!(read(&locate), Some(MidiSource::Machine(0x44)));
        assert_eq!(read(&[0xF0, 0x7E, 0x7F, 0x06, 0x02, 0xF7]), None);
        assert_eq!(read(&[0xF0, 0x7F, 0x7F, 0x06, 0xF7]), None);
        assert_eq!(read(&play[..5]), None);
        assert_eq!(read(&[]), None);
    }

    #[test]
    fn sources_have_names() {
        let name = |source: MidiSource| source.to_string();
        assert_eq!(name(MidiSource::Control(0, 20)), "CC 20 (channel 1)");
        assert_eq!(name(MidiSource::Note(9, 60)), "Note C4 (channel 10)");
        assert_eq!(name(MidiSource::Machine(6)), "MMC Record");
        assert_eq!(name(MidiSource::Machine(0x50)), "MMC 80");
        assert_eq!(name(MidiSource::Start), "MIDI Start");
        assert_eq!(MidiSource::Note(17, 200).checked(), MidiSource::Note(1, 72));
        assert!(MidiSource::Machine(1).moves_transport());
        assert!(!MidiSource::Machine(6).moves_transport());
    }
}
