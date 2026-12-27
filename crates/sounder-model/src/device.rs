//! Effect devices in the device chain of a channel.
//!
//! A device is plain data here: its kind, its parameter values and its bypass
//! state. That is also the saved state of a device. The engine makes the
//! processing instance from it.
//!
//! A MIDI effect ([`DeviceKind::is_midi`]) changes the MIDI events of a MIDI
//! track before its instrument. In the device list of a track, the MIDI
//! effects come first.

use std::borrow::Cow;

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::automation::AutomationTarget;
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
    /// Shows the loudness (LUFS), the loudness range and the true peak of the signal.
    Loudness,
    /// A reverb from an impulse response: a file ([`DeviceModel::impulse`]) or a factory space.
    Convolution,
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
    /// A modulator: an LFO moves its targets (see [`DeviceModel::modulation`]).
    Lfo,
    /// A modulator: the level of the input or of the side-chain moves its targets.
    EnvelopeFollower,
    /// A modulator: a sequence of step values moves its targets.
    StepModulator,
    /// A modulator: random values move its targets.
    RandomModulator,
    /// A modular patch: the user builds the effect from modules.
    /// [`DeviceModel::patch`] has the patch.
    Patch,
    /// A clipper: cuts the peaks at a ceiling (version 24 and later).
    Clipper,
    /// Plays the last bars with a position curve: tape stop, half-time,
    /// stutter, reverse (version 24 and later).
    TimeShaper,
    /// A distortion with up to four bands (version 33 and later).
    Distortion,
}

impl DeviceKind {
    /// All built-in audio effects and the modulators, in the order of the menu.
    pub const ALL: [Self; 33] = [
        Self::Eq,
        Self::Filter,
        Self::AutoFilter,
        Self::Compressor,
        Self::Glue,
        Self::Multiband,
        Self::Limiter,
        Self::Gate,
        Self::Clipper,
        Self::Saturator,
        Self::Overdrive,
        Self::Distortion,
        Self::Redux,
        Self::Chorus,
        Self::Phaser,
        Self::AutoPan,
        Self::Delay,
        Self::FilterDelay,
        Self::GrainDelay,
        Self::BeatRepeat,
        Self::TimeShaper,
        Self::Reverb,
        Self::Convolution,
        Self::Vocoder,
        Self::Patch,
        Self::Utility,
        Self::Spectrum,
        Self::Tuner,
        Self::Loudness,
        Self::Lfo,
        Self::EnvelopeFollower,
        Self::StepModulator,
        Self::RandomModulator,
    ];

    /// The modulators, in the order of the menu.
    pub const MODULATORS: [Self; 4] = [
        Self::Lfo,
        Self::EnvelopeFollower,
        Self::StepModulator,
        Self::RandomModulator,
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
            Self::Compressor
                | Self::Gate
                | Self::Glue
                | Self::Vocoder
                | Self::Plugin
                | Self::EnvelopeFollower
        )
    }

    /// Tell if the kind is a modulator: it lets the audio pass and moves its targets.
    pub fn is_modulator(self) -> bool {
        Self::MODULATORS.contains(&self)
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
            Self::Clipper => "clipper",
            Self::Saturator => "saturator",
            Self::Overdrive => "overdrive",
            Self::Distortion => "distortion",
            Self::Redux => "redux",
            Self::AutoFilter => "autofilter",
            Self::AutoPan => "autopan",
            Self::Chorus => "chorus",
            Self::Phaser => "phaser",
            Self::BeatRepeat => "beatrepeat",
            Self::TimeShaper => "timeshaper",
            Self::GrainDelay => "graindelay",
            Self::FilterDelay => "filterdelay",
            Self::Vocoder => "vocoder",
            Self::Spectrum => "spectrum",
            Self::Tuner => "tuner",
            Self::Loudness => "loudness",
            Self::Convolution => "convolution",
            Self::Plugin => "plugin",
            Self::Arpeggiator => "arp",
            Self::Chord => "chord",
            Self::Scale => "scale",
            Self::NoteLength => "length",
            Self::Velocity => "velocity",
            Self::Random => "random",
            Self::AudioRack => "audiorack",
            Self::MidiRack => "midirack",
            Self::Lfo => "lfo",
            Self::EnvelopeFollower => "follower",
            Self::StepModulator => "steps",
            Self::RandomModulator => "randommod",
            // Not `patch`: the instrument has that label, and the presets of
            // a built-in device are in a folder of its label.
            Self::Patch => "patchfx",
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
            Self::Clipper => "Clipper",
            Self::Saturator => "Saturator",
            Self::Overdrive => "Overdrive",
            Self::Distortion => "Distortion",
            Self::Redux => "Redux",
            Self::AutoFilter => "Auto filter",
            Self::AutoPan => "Auto pan",
            Self::Chorus => "Chorus-ensemble",
            Self::Phaser => "Phaser-flanger",
            Self::BeatRepeat => "Beat repeat",
            Self::TimeShaper => "Time shaper",
            Self::GrainDelay => "Grain delay",
            Self::FilterDelay => "Filter delay",
            Self::Vocoder => "Vocoder",
            Self::Spectrum => "Spectrum",
            Self::Tuner => "Tuner",
            Self::Loudness => "Loudness meter",
            Self::Convolution => "Convolution reverb",
            Self::Plugin => "Plugin",
            Self::Arpeggiator => "Arpeggiator",
            Self::Chord => "Chord",
            Self::Scale => "Scale",
            Self::NoteLength => "Note length",
            Self::Velocity => "Velocity",
            Self::Random => "Random",
            Self::AudioRack => "Audio effect rack",
            Self::MidiRack => "MIDI effect rack",
            Self::Lfo => "LFO",
            Self::EnvelopeFollower => "Envelope follower",
            Self::StepModulator => "Step modulator",
            Self::RandomModulator => "Random modulator",
            Self::Patch => "Sounder Patch",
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
    /// The targets of a modulator (see [`DeviceKind::is_modulator`]). Empty for other kinds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modulation: Vec<ModulationTarget>,
    /// The number and the color place of a modulator (version 37 and later),
    /// or `None` for other kinds. The project sets it (see [`ModulatorMark`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modulator: Option<ModulatorMark>,
    /// The impulse response file of a convolution reverb (version 14 and
    /// later), or `None` for the factory space of its "Space" parameter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impulse: Option<std::path::PathBuf>,
    /// The modules and cables of a Sounder Patch effect (version 21 and
    /// later), or `None` for the other kinds (a patch effect without one
    /// plays the default patch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Box<sounder_patch::Patch>>,
    /// Tells if the frequencies of an EQ keep their ranges of the versions 1
    /// to 31, or the curve of a saturator its four steps of the versions 1 to
    /// 42, or the type of a filter and of an auto filter its four steps of the
    /// versions 1 to 43. `migrate` sets it for a device whose parameter a modulator, a
    /// MIDI controller or a computer key moves: all move a value as a part of its range.
    /// A chorus, a phaser and an auto pan of the versions 1 to 44 whose mode, stages or shape
    /// something moves have it too: these jump and do not fade. The same is true for a vocoder of
    /// the versions 1 to 49 whose carrier, number of bands or range something moves.
    /// Each gate of the versions 1 to 55 has it: its hold time adds up over the peaks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub old_ranges: bool,
}

/// What tells a modulator from the others of its channel. Both values stay
/// when another modulator moves or goes away: they do not follow the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulatorMark {
    /// The number in the name, from 1: "LFO 2". No two modulators of one kind
    /// in a channel share it.
    pub number: u32,
    /// The place in the color order, from 0. No two modulators of a channel
    /// share it.
    pub color: u32,
}

/// One target of a modulator: a parameter of the same channel and an amount.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModulationTarget {
    /// The parameter: the volume, the pan, a send, a device or instrument
    /// parameter, or a rack macro (a parameter of the rack device).
    pub target: AutomationTarget,
    /// The amount from -1 to 1: the part of the control range that the
    /// modulator output 1 adds to the value.
    pub amount: f32,
    /// The polarity: `true` moves the parameter to both sides of its value, `false`
    /// to one side only. `None` takes the output as the modulator gives it (all
    /// files before phase 185).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bipolar: Option<bool>,
}

impl ModulationTarget {
    /// The lowest and the highest amount.
    pub const RANGE: (f32, f32) = (-1.0, 1.0);

    /// Make a target with the amount clamped to [`Self::RANGE`]. A value that
    /// is not finite gives 0.
    pub fn new(target: AutomationTarget, amount: f32) -> Self {
        let amount = if amount.is_finite() {
            amount.clamp(Self::RANGE.0, Self::RANGE.1)
        } else {
            0.0
        };
        Self {
            target,
            amount,
            bipolar: None,
        }
    }

    /// Give the output of the modulator for this target: `output` with the polarity
    /// of the target. `is_bipolar` tells if the modulator gives -1 to 1 (else 0 to 1).
    pub fn shaped(&self, output: f32, is_bipolar: bool) -> f32 {
        match self.bipolar {
            Some(true) if !is_bipolar => 2.0 * output - 1.0,
            Some(false) if is_bipolar => 0.5 + 0.5 * output,
            _ => output,
        }
    }
}

impl DeviceModel {
    /// The name for people: the plugin name or the kind name. A modulator has
    /// its number too: "LFO 2".
    pub fn name(&self) -> Cow<'_, str> {
        match (&self.plugin, self.modulator) {
            (Some(plugin), _) => Cow::Borrowed(&plugin.name),
            (None, Some(mark)) => format!("{} {}", self.kind.name(), mark.number).into(),
            (None, None) => Cow::Borrowed(self.kind.name()),
        }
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
