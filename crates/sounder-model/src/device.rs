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
    /// A lookahead peak limiter.
    Limiter,
    /// A bus compressor with an auto release.
    Glue,
    /// A three-band compressor.
    Multiband,
    /// A wave shaper with drive.
    Saturator,
    /// A band-pass overdrive.
    Overdrive,
    /// A bit depth and sample rate reduction.
    Redux,
    /// A filter that an LFO and an envelope move.
    AutoFilter,
    /// An LFO that changes the level of each side.
    AutoPan,
    /// A chorus, ensemble and vibrato effect.
    Chorus,
    /// A phaser and flanger.
    Phaser,
    /// Repeats short parts of the input on the tempo grid.
    BeatRepeat,
    /// A delay with pitch-shifted grains.
    GrainDelay,
    /// Three delay lines with band-pass filters.
    FilterDelay,
    /// A vocoder with a side-chain carrier.
    Vocoder,
    /// Shows the spectrum of the signal.
    Spectrum,
    /// Shows the pitch of the signal.
    Tuner,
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
    pub const ALL: [Self; 23] = [
        Self::Eq,
        Self::Filter,
        Self::AutoFilter,
        Self::Compressor,
        Self::Glue,
        Self::Multiband,
        Self::Limiter,
        Self::Gate,
        Self::Saturator,
        Self::Overdrive,
        Self::Redux,
        Self::Chorus,
        Self::Phaser,
        Self::AutoPan,
        Self::Delay,
        Self::FilterDelay,
        Self::GrainDelay,
        Self::BeatRepeat,
        Self::Reverb,
        Self::Vocoder,
        Self::Utility,
        Self::Spectrum,
        Self::Tuner,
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

    /// Tell if the kind takes a side-chain input. A plugin can take one: the
    /// plugin host tells if the plugin has a side-chain input bus.
    pub fn takes_sidechain(self) -> bool {
        matches!(
            self,
            Self::Compressor | Self::Gate | Self::Glue | Self::Vocoder | Self::Plugin
        )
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
            Self::Limiter => "limiter",
            Self::Glue => "glue",
            Self::Multiband => "multiband",
            Self::Saturator => "saturator",
            Self::Overdrive => "overdrive",
            Self::Redux => "redux",
            Self::AutoFilter => "autofilter",
            Self::AutoPan => "autopan",
            Self::Chorus => "chorus",
            Self::Phaser => "phaser",
            Self::BeatRepeat => "beatrepeat",
            Self::GrainDelay => "graindelay",
            Self::FilterDelay => "filterdelay",
            Self::Vocoder => "vocoder",
            Self::Spectrum => "spectrum",
            Self::Tuner => "tuner",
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
            Self::Limiter => "Limiter",
            Self::Glue => "Glue compressor",
            Self::Multiband => "Multiband dynamics",
            Self::Saturator => "Saturator",
            Self::Overdrive => "Overdrive",
            Self::Redux => "Redux",
            Self::AutoFilter => "Auto filter",
            Self::AutoPan => "Auto pan",
            Self::Chorus => "Chorus-ensemble",
            Self::Phaser => "Phaser-flanger",
            Self::BeatRepeat => "Beat repeat",
            Self::GrainDelay => "Grain delay",
            Self::FilterDelay => "Filter delay",
            Self::Vocoder => "Vocoder",
            Self::Spectrum => "Spectrum",
            Self::Tuner => "Tuner",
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
    /// The side-chain input of a device that takes one (see [`DeviceKind::takes_sidechain`]), or `None`.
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
        assert_eq!(DeviceKind::parse("flute"), None);
        assert_eq!(DeviceId(3).to_string(), "d3");
    }
}
