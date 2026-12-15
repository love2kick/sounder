//! Effect devices in the device chain of a channel.
//!
//! A device is plain data here: its kind, its parameter values and its bypass
//! state. That is also the saved state of a device. The engine makes the
//! processing instance from it.
//!
//! A MIDI effect ([`DeviceKind::is_midi`]) changes the MIDI events of a MIDI
//! track before its instrument. In the device list of a track, the MIDI
//! effects come first.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::plugin::PluginRef;
use crate::rack::RackModel;

/// The ID of a device. Device IDs start at 1 and are not used again in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(pub u32);

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "d{}", self.0)
    }
}

/// The kind of an effect device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeviceKind {
    /// A four-band equalizer.
    Eq,
    /// A compressor with an optional lookahead.
    Compressor,
    /// A noise gate with hold and hysteresis.
    Gate,
    /// A delay (echo) with tempo sync.
    Delay,
    /// An algorithmic reverb.
    Reverb,
    /// A resonant filter.
    Filter,
    /// Gain, pan and stereo width.
    Utility,
    /// An external plugin. [`DeviceModel::plugin`] names it.
    Plugin,
    /// A MIDI effect: plays the held notes one after the other.
    Arpeggiator,
    /// A MIDI effect: adds notes at fixed intervals to each note.
    Chord,
    /// A MIDI effect: moves each note to the nearest note of a scale.
    Scale,
    /// A MIDI effect: gives each note a fixed length.
    NoteLength,
    /// A MIDI effect: changes the note velocities.
    Velocity,
    /// A MIDI effect: changes the note pitches by chance.
    Random,
    /// A rack of parallel audio effect chains. [`DeviceModel::rack`] has the chains.
    AudioRack,
    /// A rack of parallel MIDI effect chains. [`DeviceModel::rack`] has the chains.
    MidiRack,
}

impl DeviceKind {
    /// All built-in audio effects, in the order of the menu.
    pub const ALL: [Self; 7] = [
        Self::Eq,
        Self::Compressor,
        Self::Gate,
        Self::Delay,
        Self::Reverb,
        Self::Filter,
        Self::Utility,
    ];

    /// All built-in MIDI effects, in the order of the menu.
    pub const MIDI_EFFECTS: [Self; 6] = [
        Self::Arpeggiator,
        Self::Chord,
        Self::Scale,
        Self::NoteLength,
        Self::Velocity,
        Self::Random,
    ];

    /// Tell if the kind is a MIDI effect or a MIDI rack.
    pub fn is_midi(self) -> bool {
        self == Self::MidiRack || Self::MIDI_EFFECTS.contains(&self)
    }

    /// Tell if the kind takes a side-chain input.
    pub fn takes_sidechain(self) -> bool {
        matches!(self, Self::Compressor | Self::Gate)
    }

    /// Tell if the kind is a rack.
    pub fn is_rack(self) -> bool {
        matches!(self, Self::AudioRack | Self::MidiRack)
    }

    /// The lower-case name for commands.
    pub fn label(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Compressor => "compressor",
            Self::Gate => "gate",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
            Self::Filter => "filter",
            Self::Utility => "utility",
            Self::Plugin => "plugin",
            Self::Arpeggiator => "arp",
            Self::Chord => "chord",
            Self::Scale => "scale",
            Self::NoteLength => "length",
            Self::Velocity => "velocity",
            Self::Random => "random",
            Self::AudioRack => "audiorack",
            Self::MidiRack => "midirack",
        }
    }

    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::Eq => "EQ",
            Self::Compressor => "Compressor",
            Self::Gate => "Gate",
            Self::Delay => "Delay",
            Self::Reverb => "Reverb",
            Self::Filter => "Filter",
            Self::Utility => "Utility",
            Self::Plugin => "Plugin",
            Self::Arpeggiator => "Arpeggiator",
            Self::Chord => "Chord",
            Self::Scale => "Scale",
            Self::NoteLength => "Note length",
            Self::Velocity => "Velocity",
            Self::Random => "Random",
            Self::AudioRack => "Audio effect rack",
            Self::MidiRack => "MIDI effect rack",
        }
    }

    /// Read a lower-case name (see [`DeviceKind::label`]).
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .chain(Self::MIDI_EFFECTS)
            .chain([Self::AudioRack, Self::MidiRack])
            .find(|k| k.label() == text)
    }
}

/// An effect device in a device chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceModel {
    /// The device ID.
    pub id: DeviceId,
    /// The kind of device.
    pub kind: DeviceKind,
    /// The parameter values, in the index order of the device.
    pub params: Vec<f32>,
    /// Tells if the device is off: the signal goes around it.
    pub bypass: bool,
    /// The external plugin of a [`DeviceKind::Plugin`] device, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRef>,
    /// The chains of a rack, or `None` for other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack: Option<Box<RackModel>>,
    /// The side-chain input of a compressor or a gate, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidechain: Option<crate::routing::Sidechain>,
}

impl DeviceModel {
    /// The name for people: the plugin name or the kind name.
    pub fn name(&self) -> &str {
        self.plugin
            .as_ref()
            .map_or(self.kind.name(), |p| p.name.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_parse_their_labels() {
        for kind in DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS) {
            assert_eq!(DeviceKind::parse(kind.label()), Some(kind));
            assert_eq!(kind.is_midi(), DeviceKind::MIDI_EFFECTS.contains(&kind));
        }
        assert_eq!(DeviceKind::parse("chorus"), None);
        assert_eq!(DeviceId(3).to_string(), "d3");
    }
}
