//! MIDI learn and key mapping: connections from MIDI controllers and from
//! computer keys to values of the project.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize};

use crate::device::DeviceId;
use crate::midi_source::MidiSource;
use crate::program_button::ProgramButton;
use crate::project::{ChannelTarget, ReturnId, TrackId, TrackModel};

/// A value that MIDI learn can connect to a MIDI controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LearnTarget {
    /// The volume of a mixer channel.
    Volume(ChannelTarget),
    /// The pan of a mixer channel.
    Pan(ChannelTarget),
    /// The level of a send from a track to a return track.
    Send(TrackId, ReturnId),
    /// The mute of a mixer channel. Values from 64 mute.
    Mute(ChannelTarget),
    /// The solo of a mixer channel. Values from 64 solo.
    Solo(ChannelTarget),
    /// A parameter of the instrument of a track (track, parameter index).
    Instrument(TrackId, usize),
    /// A parameter of an effect device (device, parameter index).
    Device(DeviceId, usize),
    /// A button that launches a scene (scene index). The controller value is the launch velocity.
    LaunchScene(usize),
    /// A button that launches the selected scene.
    LaunchSelectedScene,
    /// A button that selects the scene above.
    SceneUp,
    /// A button that selects the scene below.
    SceneDown,
    /// The crossfader position.
    Crossfader,
    /// A button that jumps to the next locator.
    NextLocator,
    /// A button that jumps to the locator before the play position.
    PreviousLocator,
    /// A button that launches the clip slot of a track (track, scene index).
    LaunchSlot(TrackId, usize),
    /// A button of the program: play, stop, record and others. Its mapping holds for all projects.
    Program(ProgramButton),
}

impl LearnTarget {
    /// Tell if the target is a part of a track: its channel, its instrument or one of its devices.
    pub fn belongs_to(self, track: &TrackModel) -> bool {
        match self {
            Self::Volume(target) | Self::Pan(target) | Self::Mute(target) | Self::Solo(target) => {
                target == ChannelTarget::Track(track.id)
            }
            Self::Instrument(id, _) | Self::Send(id, _) => id == track.id,
            Self::Device(device, _) => track.devices.iter().any(|d| d.id == device),
            Self::LaunchSlot(id, _) => id == track.id,
            Self::LaunchScene(_)
            | Self::LaunchSelectedScene
            | Self::SceneUp
            | Self::SceneDown
            | Self::Crossfader
            | Self::NextLocator
            | Self::PreviousLocator
            | Self::Program(_) => false,
        }
    }

    /// Tell if the target is a button: it acts at a press of its source, not at each value.
    pub fn is_button(self) -> bool {
        matches!(
            self,
            Self::LaunchScene(_)
                | Self::LaunchSelectedScene
                | Self::SceneUp
                | Self::SceneDown
                | Self::NextLocator
                | Self::PreviousLocator
                | Self::LaunchSlot(..)
                | Self::Program(_)
        )
    }

    /// Tell if the target is a button of the program. The settings keep its mappings, not the
    /// project file.
    pub fn is_program(self) -> bool {
        matches!(self, Self::Program(_))
    }

    /// The effect device of the target, or `None`.
    pub fn device(self) -> Option<DeviceId> {
        match self {
            Self::Device(id, _) => Some(id),
            _ => None,
        }
    }
}

impl fmt::Display for LearnTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Volume(target) => write!(f, "volume of {target}"),
            Self::Pan(target) => write!(f, "pan of {target}"),
            Self::Send(track, ret) => write!(f, "send of track {track} to {ret}"),
            Self::Mute(target) => write!(f, "mute of {target}"),
            Self::Solo(target) => write!(f, "solo of {target}"),
            Self::Instrument(track, index) => write!(f, "parameter {} of track {track}", index + 1),
            Self::Device(device, index) => write!(f, "parameter {} of device {device}", index + 1),
            Self::LaunchScene(scene) => write!(f, "launch of scene {}", scene + 1),
            Self::LaunchSelectedScene => write!(f, "launch of the selected scene"),
            Self::SceneUp => write!(f, "scene selection up"),
            Self::SceneDown => write!(f, "scene selection down"),
            Self::Crossfader => write!(f, "crossfader"),
            Self::NextLocator => write!(f, "jump to the next locator"),
            Self::PreviousLocator => write!(f, "jump to the previous locator"),
            Self::LaunchSlot(track, scene) => {
                write!(f, "launch of slot {} of track {track}", scene + 1)
            }
            Self::Program(button) => write!(f, "button \"{button}\""),
        }
    }
}

/// A MIDI learn connection: a part of a MIDI device and its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "MidiMappingFile")]
pub struct MidiMapping {
    /// The controller, the note or the transport message.
    pub source: MidiSource,
    /// The value that the source changes.
    pub target: LearnTarget,
}

impl MidiMapping {
    /// Connect a controller (channel from 0 to 15, controller number from 0 to 127).
    pub fn control(channel: u8, controller: u8, target: LearnTarget) -> Self {
        Self {
            source: MidiSource::Control(channel, controller),
            target,
        }
    }
}

/// A MIDI learn connection as a file has it. Before version 58 it had only a channel and a
/// controller number.
#[derive(Deserialize)]
struct MidiMappingFile {
    #[serde(default, deserialize_with = "some_source")]
    source: Option<MidiSource>,
    #[serde(default)]
    channel: u8,
    #[serde(default)]
    controller: u8,
    target: LearnTarget,
}

impl From<MidiMappingFile> for MidiMapping {
    fn from(file: MidiMappingFile) -> Self {
        let old = MidiSource::Control(file.channel, file.controller);
        Self {
            source: file.source.unwrap_or(old).checked(),
            target: file.target,
        }
    }
}

/// Read a source that the file has without `Some`.
fn some_source<'de, D: Deserializer<'de>>(file: D) -> Result<Option<MidiSource>, D::Error> {
    MidiSource::deserialize(file).map(Some)
}

/// A key mapping: a computer key and its target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyMapping {
    /// The name of the key, as `egui` names it, for example `Q` or `F5`.
    pub key: String,
    /// The value that the key changes.
    pub target: LearnTarget,
}
