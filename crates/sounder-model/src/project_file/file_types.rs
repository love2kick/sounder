//! The types of a project file. The names, the order and the defaults of their fields are the file format.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sounder_core::warp::{WarpMarker, WarpMode};

use crate::automation::AutomationLane;
use crate::clip::ClipParams;
use crate::device::DeviceModel;
use crate::line_repeat::LineRepeat;
use crate::mapping::{KeyMapping, MidiMapping};
use crate::midi::{InstrumentKind, MidiArrangementClip, MidiClip, SampleWarp, SampleZone};
use crate::notes::{LastEdits, ProjectNote};
use crate::plugin::PluginRef;
use crate::project::{
    ChannelModel, MidiInputRoute, MidiOutputRoute, Monitor, ReturnModel, SendModel, TrackId,
};
use crate::rack::RackModel;
use crate::routing::TrackRouting;
use crate::session::{ClipLaunch, LaunchMode, Quantization, SceneModel};
use crate::song::{Groove, Locator, SignatureChange, TempoPoint};
use crate::timeline::ClipId;

use super::id::ProjectId;

/// The transport settings in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransportFile {
    /// The tempo in BPM.
    pub tempo: f64,
    /// The numerator of the time signature.
    pub numerator: u8,
    /// The denominator of the time signature.
    pub denominator: u8,
    /// The loop start in ticks.
    pub loop_start: f64,
    /// The loop end in ticks.
    pub loop_end: f64,
    /// Tells if the loop is on.
    pub loop_enabled: bool,
    /// Tells if the metronome is on.
    pub metronome: bool,
    /// The grid for clip launches.
    pub launch_quantization: Quantization,
}

/// A reference to audio in a file, with the clip settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioRef {
    /// The source file: relative to the project folder, or absolute.
    pub file: PathBuf,
    /// The sample rate of the frame values in `params`, in Hz.
    pub sample_rate: u32,
    /// The clip settings.
    pub params: ClipParams,
}

/// The content of a timeline clip in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ClipContentFile {
    /// An audio clip.
    Audio {
        /// The audio and the settings.
        audio: AudioRef,
        /// The original tempo in BPM if warp is on.
        warp: Option<f64>,
        /// The warp mode (version 8 and later).
        #[serde(default)]
        warp_mode: WarpMode,
        /// The warp markers (version 8 and later).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        markers: Vec<WarpMarker>,
        /// The transpose in semitones (version 8 and later).
        #[serde(default, skip_serializing_if = "is_zero")]
        transpose: f32,
    },
    /// A MIDI clip.
    Midi(MidiArrangementClip),
}

/// A timeline clip in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipFile {
    /// The clip ID.
    pub id: ClipId,
    /// The clip name.
    pub name: String,
    /// The color index, or `None` for the color of the track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    /// The content.
    pub content: ClipContentFile,
    /// The clip envelopes (version 15 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub envelopes: Vec<AutomationLane>,
}

/// A take lane in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TakeLaneFile {
    /// The lane name.
    pub name: String,
    /// The clips of the lane.
    pub clips: Vec<ClipFile>,
}

/// The content of a clip slot in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SlotContentFile {
    /// An audio clip.
    Audio(AudioRef),
    /// A MIDI clip.
    Midi(MidiClip),
}

/// A clip slot in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotFile {
    /// The slot name.
    pub name: String,
    /// The launch mode.
    pub mode: LaunchMode,
    /// The clip envelopes.
    #[serde(default)]
    pub envelopes: Vec<AutomationLane>,
    /// The launch settings (version 3 and later).
    #[serde(default, skip_serializing_if = "is_default_launch")]
    pub launch: ClipLaunch,
    /// The repeats of the clip on the grid of its line (version 57 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<LineRepeat>,
    /// The color index, or `None` for the color of the track.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    /// The content.
    pub content: SlotContentFile,
    /// The original tempo in BPM if warp is on (audio slots, version 11 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warp: Option<f64>,
    /// The warp mode (audio slots, version 11 and later).
    #[serde(default, skip_serializing_if = "is_default_mode")]
    pub warp_mode: WarpMode,
    /// The warp markers (audio slots, version 11 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<WarpMarker>,
    /// The transpose in semitones (audio slots, version 11 and later).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub transpose: f32,
}

/// The instrument of a MIDI track in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentFile {
    /// The kind of instrument.
    pub kind: InstrumentKind,
    /// The parameter values.
    pub params: Vec<f32>,
    /// The sample file of a sampler (versions 1 to 4): relative to the project
    /// folder, or absolute. Version 5 uses `samples`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<PathBuf>,
    /// The sample files (version 5 and later): one for a sampler, one for each
    /// drum machine pad. Relative to the project folder, or absolute.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub samples: Vec<Option<PathBuf>>,
    /// The external plugin of a plugin instrument.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRef>,
    /// The chains of an instrument rack (version 6 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rack: Option<Box<RackModel>>,
    /// The effect chain of each drum pad (version 6 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pad_chains: Vec<Vec<DeviceModel>>,
    /// The zones of a sampler (version 14 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<SampleZone>,
    /// The warp of each sample, in the order of `samples` (version 15 and
    /// later). An entry is `None` for a sample without warp.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sample_warps: Vec<Option<SampleWarp>>,
    /// The routes and the modulators of the Mod kit (version 17 and later).
    #[serde(default, skip_serializing_if = "sounder_modkit::ModPatch::is_empty")]
    pub mods: sounder_modkit::ModPatch,
    /// The user wavetables and the remap curves of Synth v2 (version 18 and later).
    #[serde(
        default,
        skip_serializing_if = "sounder_core::wave::WavePatch::is_empty"
    )]
    pub waves: sounder_core::wave::WavePatch,
    /// The voice route and the drawn filter responses of Synth v2 (version 20 and later).
    #[serde(
        default,
        skip_serializing_if = "sounder_core::route::RoutePatch::is_empty"
    )]
    pub route: sounder_core::route::RoutePatch,
    /// The modules and cables of a Sounder Patch instrument (version 21 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Box<sounder_patch::Patch>>,
    /// The A/B compare (see [`crate::compare`]). Older files have none.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::compare::in_file"
    )]
    pub compare: Option<crate::compare::Compare>,
}

/// A track in a project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackFile {
    /// The track ID.
    pub id: TrackId,
    /// The track name.
    pub name: String,
    /// The color index, or `None` for the color of the position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    /// Tells if the track is a MIDI track (version 2 and later).
    #[serde(default)]
    pub midi: bool,
    /// The instrument of a MIDI track.
    #[serde(default)]
    pub instrument: Option<InstrumentFile>,
    /// Tells if the track records.
    #[serde(default)]
    pub armed: bool,
    /// Tells if the notes also go to the MIDI output (versions 1 to 3).
    /// [`migrate`](fn@super::migrate) changes it to `midi_output`.
    #[serde(default, skip_serializing)]
    pub midi_out: bool,
    /// The MIDI input route (version 4 and later).
    #[serde(default, skip_serializing_if = "is_default_input")]
    pub midi_input: MidiInputRoute,
    /// The monitor setting (version 4 and later).
    #[serde(default, skip_serializing_if = "is_default_monitor")]
    pub monitor: Monitor,
    /// The MIDI output route (version 4 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi_output: Option<MidiOutputRoute>,
    /// The mixer channel.
    pub channel: ChannelModel,
    /// The sends.
    #[serde(default)]
    pub sends: Vec<SendModel>,
    /// The effect devices.
    #[serde(default)]
    pub devices: Vec<DeviceModel>,
    /// The arrangement automation lanes.
    #[serde(default)]
    pub automation: Vec<AutomationLane>,
    /// The timeline clips.
    #[serde(default)]
    pub clips: Vec<ClipFile>,
    /// The clip slots, one for each scene.
    #[serde(default)]
    pub slots: Vec<Option<SlotFile>>,
    /// The routing settings (version 7 and later).
    #[serde(default, skip_serializing_if = "TrackRouting::is_default")]
    pub routing: TrackRouting,
    /// The take lanes (version 8 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takes: Vec<TakeLaneFile>,
    /// The height of the clip row in the Arrangement view in points
    /// (version 22 and later), or `None` for the default height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    /// Tells if the automation lanes show as one thin strip (version 30 and later).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lanes_folded: bool,
}

/// A project file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    /// Always [`FORMAT_NAME`](super::FORMAT_NAME).
    pub format: String,
    /// The format version.
    pub version: u32,
    /// The program that wrote the file, for example `Sounder 0.5.0`. Older
    /// files have none. Sounder does not read it: it is for people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_by: Option<String>,
    /// The ID of the project (version 58 and later), for the archive of its versions.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "ProjectId::read"
    )]
    pub id: Option<ProjectId>,
    /// The transport settings.
    pub transport: TransportFile,
    /// The master channel.
    pub master: ChannelModel,
    /// The effect devices of the master channel.
    #[serde(default)]
    pub master_devices: Vec<DeviceModel>,
    /// The return tracks.
    #[serde(default)]
    pub returns: Vec<ReturnModel>,
    /// The scenes.
    #[serde(default)]
    pub scenes: Vec<SceneModel>,
    /// The tracks.
    #[serde(default)]
    pub tracks: Vec<TrackFile>,
    /// The MIDI learn connections (version 4 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_map: Vec<MidiMapping>,
    /// The key mappings. Older files have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub key_map: Vec<KeyMapping>,
    /// The crossfader position (version 7 and later).
    #[serde(default, skip_serializing_if = "is_center")]
    pub crossfader: f32,
    /// The locators (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub locators: Vec<Locator>,
    /// The tempo points (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tempo_points: Vec<TempoPoint>,
    /// The time signature changes (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signature_changes: Vec<SignatureChange>,
    /// The groove pool (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grooves: Vec<Groove>,
    /// The automation of the master (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub master_automation: Vec<AutomationLane>,
    /// Tells if the lanes of the master show as one thin strip (version 30 and later).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub master_lanes_folded: bool,
    /// The project scale (version 10 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<crate::song::ProjectScale>,
    /// Tells if a loop recording keeps only the last pass. Older files: all passes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last_pass_only: bool,
    /// The number of the last "Capture MIDI" clip. Older files: 0.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub captures: u32,
    /// The collapsed boxes of the device panel. Older files: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collapsed: Vec<crate::song::CollapsedBox>,
    /// The original tracks of the frozen tracks, with the IDs of their frozen
    /// tracks. An unfreeze puts an original back. Older files: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<TrackFile>,
    /// The notes of the project (version 38 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<ProjectNote>,
    /// The names of the last edits before the save (version 38 and later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_edits: Option<LastEdits>,
}

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_default_mode(mode: &WarpMode) -> bool {
    *mode == WarpMode::default()
}

fn is_zero_count(value: &u32) -> bool {
    *value == 0
}

fn is_center(value: &f32) -> bool {
    *value == 0.0
}

fn is_default_input(route: &MidiInputRoute) -> bool {
    *route == MidiInputRoute::default()
}

fn is_default_monitor(monitor: &Monitor) -> bool {
    *monitor == Monitor::default()
}

/// Tell if launch settings have the default values: the file does not write them.
fn is_default_launch(launch: &ClipLaunch) -> bool {
    *launch == ClipLaunch::default()
}
