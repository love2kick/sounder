//! The project file: a project as RON text.
//!
//! The file keeps the model: the tracks, the timeline clips, the clip slots,
//! the scenes, the MIDI clips, the devices, the automation, the mixer and the
//! transport settings. It does not keep engine state, caches or the undo
//! history.
//!
//! Audio is not in the file. Each audio clip keeps the path of its source
//! file: relative to the project folder if the file is in that folder, else
//! absolute. [`ProjectFile::into_project`] gives clips with placeholder audio
//! ([`ClipSource::placeholder`]). The application imports the files after the
//! load and puts the audio into the clips.
//!
//! `version` is [`FORMAT_VERSION`]. A file of a newer version gives an error.
//! A file of an older version goes through [`migrate`] after the parse.
//!
//! Versions:
//!
//! 1. The first version. A track with an instrument is a MIDI track.
//! 2. Each track has a `midi` flag: a MIDI track can have no instrument.
//!    Tracks have an optional `color`.
//! 3. Scenes have an optional color, tempo, time signature and follow action.
//!    Clip slots have launch settings (`launch`): launch grid, legato,
//!    velocity and follow action. All new fields have defaults.
//! 4. Tracks have a MIDI input route (`midi_input`), a monitor setting
//!    (`monitor`) and a MIDI output route (`midi_output`) instead of the
//!    `midi_out` flag. MIDI clips have controller values (`controls`). The
//!    file has the MIDI learn connections (`midi_map`).
//! 5. The instrument kind `Drums`. Instruments have a list of sample files
//!    (`samples`, one for each drum pad) instead of one `sample`.
//! 6. Racks: devices of the kinds `AudioRack` and `MidiRack` and the
//!    instrument kind `Rack` have chains (`rack`). Drum machine pads have
//!    effect chains (`pad_chains`). The pad output "Return N" of version 5
//!    becomes a pad chain with a copy of the devices of return track N.
//! 7. Routing: tracks have optional routing settings (`routing`: group,
//!    output, audio input, track delay, crossfader assignment). Devices have
//!    an optional side-chain input (`sidechain`). The file has the crossfader
//!    position (`crossfader`). All new fields have defaults.
//! 8. Audio editing: audio clips have a warp mode (`warp_mode`), warp markers
//!    (`markers`), a transpose (`transpose`), and the settings `reverse` and
//!    `seam_fade` (the crossfade at the loop seam). Tracks have take lanes
//!    (`takes`) and the channels of the audio input (`routing.external`).
//!    A file of an older version gets the default seam fade of 4 ms and the
//!    warp mode Tones (the only mode before).
//! 9. Arrangement: locators (`locators`), tempo points (`tempo_points`),
//!    time signature changes (`signature_changes`), the groove pool
//!    (`grooves`), the automation of the master (`master_automation`) and
//!    of return tracks (`automation` of each return track), and a curve for
//!    each automation point (`curve`). All new fields have defaults.
//! 10. MIDI editing: notes have a mute (`muted`), a velocity range
//!     (`velocity_range`) and a release velocity (`release_velocity`). MIDI
//!     clips have a loop start (`loop_start`), and the controller values
//!     can belong to one note (`NoteBend`, `NoteSlide`, MPE). MIDI input
//!     routes have an MPE switch (`mpe`). The file has the project scale
//!     (`scale`). All new fields have defaults.
//! 11. Session clips follow the tempo: audio slots have the warp settings of
//!     timeline clips (`warp`, `warp_mode`, `markers`, `transpose`). A slot
//!     of an older file has no warp. All new fields have defaults.
//! 12. Modulators: devices of the kinds `Lfo`, `EnvelopeFollower`,
//!     `StepModulator` and `RandomModulator`, with a list of targets
//!     (`modulation`: a target and an amount). A device of an older file has
//!     no targets. All new fields have defaults.
//! 13. Solo safe: mixer channels have a `solo_safe` switch. A channel of an
//!     older file is not solo safe. The new field has a default.
//! 14. Instruments and hardware: samplers have zones (`zones`: a sample, the
//!     keys, the root, the velocities and a round-robin group), the
//!     instrument kind `External`, MIDI input routes from another track
//!     (`midi_input.track`), and the device kind `Convolution` with an
//!     impulse file (`impulse`). All new fields have defaults.
//! 15. The loop user: sampler samples can follow the tempo (`sample_warps`:
//!     the original tempo and the warp mode of each sample), and timeline
//!     clips have clip envelopes (`envelopes`). All new fields have defaults.
//! 16. Frozen tracks: the file keeps the original tracks of the frozen
//!     tracks (`frozen`). The new field has a default.
//! 17. The Mod kit: instruments have the routes and the modulators of the
//!     Mod kit (`mods`). An instrument of an older file has none. The new
//!     field has a default.
//! 18. Wavetables: instruments have the user wavetables and the remap
//!     curves of the oscillators of Synth v2 (`waves`). The samples of a
//!     table are Base64 text in the file. An instrument of an older file
//!     has none. The new field has a default.
//! 19. Factory wavetables: an unedited factory table has its name and the
//!     maker version (`factory`) instead of the samples. The load makes the
//!     samples again. Tables with samples load as before.
//! 20. Voice routes: instruments have the voice route and the drawn filter
//!     responses of Synth v2 (`route`). An instrument of an older file has
//!     none: the fixed flow. The new field has a default.
//! 21. Sounder Patch: an instrument of the kind `Patch` and an effect device
//!     of the kind `Patch` have their modules and cables (`patch`). Older
//!     files have none. The new fields have defaults.
//! 22. Track heights: tracks have the height of their clip row in the
//!     Arrangement view (`height`). A track of an older file has the default
//!     height. The new field has a default.
//! 23. Wavetable recipes: a table of a formula or of harmonic levels
//!     (`wavetable_make`) has its recipe and the recipe version (`recipe`)
//!     instead of the samples. The load makes the samples again. Tables with
//!     samples (an older file, an imported file, an edited table) load as
//!     before. No migration step: the new field has a default.
//! 24. The device kinds `Clipper` and `TimeShaper`. An older file has none.
//! 25. Note offsets: a note has the pitch, pan and decay change of a drum
//!     hit (`offsets`). A note of an older file has none.
//! 26. Drum pad mutes: a drum machine has a mute and a solo for each pad,
//!     after its other parameters (`params`). The pads of an older file have
//!     none: all pads play.
//! 27. Length of a scene in bars (`bars`). A scene of an older file has none:
//!     it is as long as its longest clip.
//! 28. Repeats of a scene in the song (`repeats`). A scene of an older file
//!     plays one time.
//! 29. The target `Send` in the MIDI connections and the key mappings. An
//!     older file has none.
//! 30. Folded automation lanes: the lanes of a track or a return track
//!     (`lanes_folded`) and of the master (`master_lanes_folded`) show as
//!     one strip. The lanes of an older file show. The new fields have defaults.
//! 31. Drum pads: the end of the sample and the pitch envelope, after the
//!     solos. The pads of an older file have the defaults: the same sound.
//! 32. EQ with 8 free points: the parameters 12 to 41 of the EQ. The four
//!     bands of an older file are the points 1 to 4, with the same sound. An
//!     EQ whose frequency a modulator, a MIDI controller or a key moves keeps its old
//!     frequency ranges (`old_ranges`).
//! 33. The device kind Distortion. An older file does not change.
//! 34. Distortion: the gate, the dynamics, the feedback and the width of each
//!     band, 32 values after the other parameters. A Distortion of an older file
//!     has the defaults: all of them are off, with the same sound.
//! 35. Reverb: the type and 11 values for the new types, after the 5 old ones.
//!     A Reverb of an older file has the defaults: the type Classic, with the
//!     same sound.
//! 36. Delay: 11 values for the time of the right side and the functions of
//!     the loop, after the 7 old ones. A Delay of an older file has the
//!     defaults: all of them are off, with the same sound.
//! 37. The number and the color of each modulator (`modulator`). An older file
//!     gets them in the order of the chain, with the same sound.
//! 38. The notes of the project (`notes`) and the names of the last edits
//!     before the save (`last_edits`). An older file has none. The new fields
//!     have defaults.
//! 39. Convolution reverb: 13 values for the shape of the impulse and for the
//!     tone, the width and the ducking of the wet sound, after the 4 old ones. A
//!     Convolution reverb of an older file has the defaults, with the same sound.
//! 40. Compressor: the detector, the auto release and the two cuts of the side-chain
//!     filter. Glue compressor: the knee, the detector and the two cuts. Each device
//!     has 4 values after the 8 old ones, with the same sound by default.
//! 41. Multiband compressor: the parts of the times, the threshold and the ratio of
//!     the compression up for each band, its limit and its floor, and the amount: 15
//!     values after the 14 old ones, with the same sound by default.
//! 42. Gate: the low cut and the high cut of the side-chain filter, after the 6 old
//!     values, with the same sound by default.
//! 43. Saturator: four more curves, the tone before and after the curve, the DC filter
//!     and the 8 points of the free curve, 11 values after the 4 old ones. Redux: the
//!     high cuts before and after the steps and the dither, 3 values after the 4 old
//!     ones. The sound is the same by default. A saturator whose curve a modulator, a MIDI
//!     controller or a key moves keeps its old curves (`old_ranges`).
//! 44. Filter and Auto filter: three more types (two combs and the vowels), and the slope and
//!     the drive after the 4 and the 12 old values. The sound is the same by default. A device
//!     whose type a modulator, a MIDI controller or a key moves keeps its old types (`old_ranges`).
//! 45. Chorus-ensemble: the voices, the shape and the spread after the 7 old values.
//!     Phaser-flanger: the shape of the LFO after the 9 old ones. Auto pan: the shape Drawn, and the
//!     line, the soft edges and 16 points after the 6 old values. The sound is the same by default. A
//!     device whose mode, stages or shape something moves (also an automation lane or a
//!     macro) keeps its old jumps (`old_ranges`), and an auto pan its 7 shapes. The others fade.
//! 46. Grain delay: the number of grains, the random pitch, the reverse grains and the spread
//!     after the 7 old values. Filter delay: the type and the quality of each filter after the 19
//!     old values. The sound is the same by default.
//! 47. A chain of an instrument rack can have a Sounder Patch: its ID, its patch and its samples.
//! 48. Beat repeat: the variation, the triplets, the hold and a filter after the 9 old values. Time
//!     shaper: the lines and the repeats of the drawn curve, and a volume curve after the 40 old
//!     values. The sound is the same by default.
//! 49. A target of a modulator can have its own polarity (`bipolar`).
//! 50. Vocoder: the formant shift, the spread, the consonants, the gate, the freeze and the 32
//!     points of the band gains after the 9 old values, with the same sound by default. A vocoder
//!     whose carrier, number of bands or range something moves keeps its old jumps (`old_ranges`).
//! 51. LFO modulator: a drawn shape, softening, starts by notes, a delay and a fade after the 5 old
//!     values. Envelope follower: a floor and two cuts. Step modulator: swing, starts by notes and
//!     32 steps. Random modulator: the source, the chance and the range of its values, softening.
//!     The sound is the same by default. An LFO whose shape, or a step modulator whose length, a
//!     modulator, a MIDI controller or a key moves keeps its old range (`old_ranges`).
//! 52. Utility: the choice and the polarity of the sides, mono bass and a DC filter. Spectrum
//!     analyzer: its first values. Loudness meter: a peak limit, the start with the song and the
//!     history. The sound is the same by default.
//! 53. MIDI effects: a pattern and hold of the arpeggiator, five voices with velocities and a strum
//!     of the chord, own keys of the scale, a time for the note length, a curve of the velocity, an
//!     interval grid and late notes of the random pitch. The notes are the same by default.
//! 54. Distortion: the oversampling (2x or 4x) after the 83 old values. The sound is the same by
//!     default: 2x, as before.
//! 55. Instruments and chain instruments: the other side and the letter of the A/B compare. An older
//!     file has none.
//! 56. Gate: each peak over the closing level starts the hold time again. A gate of an older file
//!     keeps its old hold time, which adds up over the peaks (`old_ranges`).

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sounder_core::buffer::AudioBuffer;

use crate::automation::{AutomationLane, AutomationTarget};
use crate::clip::{ClipModel, ClipParams, ClipSource};
use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::line_repeat::LineRepeat;
use crate::mapping::{KeyMapping, LearnTarget, MidiMapping};
use crate::midi::{
    InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, SampleWarp, SampleZone,
    SamplerSample,
};
use crate::notes::{LastEdits, MAX_LAST_EDITS, ProjectNote, checked_notes};
use crate::plugin::PluginRef;
use crate::project::{
    ChannelModel, MidiInputRoute, MidiOutputRoute, Monitor, Project, ReturnModel, SendModel,
    TrackId, TrackModel,
};
use crate::rack::{RackModel, all_device_ids, visit_devices_mut};
use crate::routing::TrackRouting;
use crate::session::{ClipLaunch, LaunchMode, Quantization, SceneModel, SlotClip, SlotModel};
use crate::song::{Groove, Locator, SignatureChange, TempoPoint};
use crate::takes::TakeLane;
use crate::timeline::{AudioTimelineClip, ClipId, TimelineClip, TimelineContent};
use sounder_core::warp::{WarpMarker, WarpMode};

mod old_jumps;
mod old_modulators;
#[cfg(test)]
mod version_52;
#[cfg(test)]
mod version_53;
#[cfg(test)]
mod version_54;
#[cfg(test)]
mod version_55;
#[cfg(test)]
mod version_56;
#[cfg(test)]
mod version_57;

/// The file name extension of a project file.
pub const PROJECT_EXTENSION: &str = "sounder";

/// The format name at the start of each project file.
pub const FORMAT_NAME: &str = "sounder-project";

/// The version of the file format that this build writes.
pub const FORMAT_VERSION: u32 = 57;

/// The depth of the values that the text puts on separate lines.
const TEXT_DEPTH: usize = 5;

/// The sample rate of a placeholder sampler sample. A load replaces the sample.
const PLACEHOLDER_RATE: u32 = 48_000;

/// An error of a project file.
#[derive(Debug, thiserror::Error)]
pub enum ProjectFileError {
    /// A file operation failed.
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    /// The text is not a correct project file.
    #[error("the file is not a correct project file: {0}")]
    Parse(String),
    /// The file is not a Sounder project.
    #[error("the file is not a Sounder project")]
    Format,
    /// A newer Sounder wrote the file.
    #[error("the file has format version {found}, this Sounder reads version {supported} or older")]
    Version {
        /// The version in the file.
        found: u32,
        /// The newest version that this build reads.
        supported: u32,
    },
    /// A number is `NaN` or infinite. Sounder does not write such numbers, so
    /// the file is damaged or was changed by hand.
    #[error(
        "line {0} has a number that is not finite (NaN or inf). \
         Change it to a number and open the file again"
    )]
    NotFinite(usize),
}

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

fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

fn is_default_mode(mode: &WarpMode) -> bool {
    *mode == WarpMode::default()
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
    /// [`migrate`] changes it to `midi_output`.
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
    /// Always [`FORMAT_NAME`].
    pub format: String,
    /// The format version.
    pub version: u32,
    /// The program that wrote the file, for example `Sounder 0.5.0`. Older
    /// files have none. Sounder does not read it: it is for people.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_by: Option<String>,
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

/// The format name and the version: the first fields of each project file.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

/// A project from a file, with the audio files to import.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    /// The project. Its audio clips and sampler samples have placeholder audio.
    pub project: Project,
    /// The transport settings.
    pub transport: TransportFile,
    /// The audio files of the timeline clips and the clip slots, each one time.
    pub files: Vec<PathBuf>,
    /// The sample files of the samplers and drum machines: the track, the
    /// sample index (the pad) and the file.
    pub samples: Vec<(TrackId, usize, PathBuf)>,
    /// The MIDI learn connections.
    pub midi_map: Vec<MidiMapping>,
    /// The key mappings.
    pub key_map: Vec<KeyMapping>,
    /// The notes of the project.
    pub notes: Vec<ProjectNote>,
    /// The names of the last edits before the save, or `None`.
    pub last_edits: Option<LastEdits>,
}

impl ProjectFile {
    /// Make the file data of a project.
    ///
    /// `base` is the project folder: paths of files in it become relative.
    /// Gives also a message for each part that the file cannot keep (an audio
    /// clip without a source file).
    pub fn new(
        project: &Project,
        transport: TransportFile,
        base: Option<&Path>,
    ) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let audio_ref = |file: &Path, clip: &ClipModel| AudioRef {
            file: relative_path(file, base),
            sample_rate: clip.sample_rate,
            params: clip.params,
        };
        let mut tracks: Vec<TrackFile> = project
            .tracks()
            .iter()
            .chain(project.frozen_originals())
            .map(|track| {
                let clips = track
                    .clips
                    .iter()
                    .filter_map(|clip| clip_file(clip, base, &mut warnings))
                    .collect();
                let takes = track
                    .takes
                    .iter()
                    .map(|lane| TakeLaneFile {
                        name: lane.name.clone(),
                        clips: lane
                            .clips
                            .iter()
                            .filter_map(|clip| clip_file(clip, base, &mut warnings))
                            .collect(),
                    })
                    .collect();
                let slots = track
                    .slots
                    .iter()
                    .map(|slot| {
                        let slot = slot.as_ref()?;
                        let content = match (&slot.clip, &slot.file) {
                            (SlotClip::Midi(clip), _) => SlotContentFile::Midi(MidiClip::clone(clip)),
                            (SlotClip::Audio(audio), Some(file)) => SlotContentFile::Audio(audio_ref(file, &audio.clip)),
                            (SlotClip::Audio(_), None) => {
                                warnings.push(format!(
                                    "Slot {} of track {} has no source file. The project file does not keep it.",
                                    slot.name, track.id
                                ));
                                return None;
                            }
                        };
                        Some(SlotFile {
                            name: slot.name.clone(),
                            mode: slot.mode,
                            envelopes: slot.envelopes.clone(),
                            launch: slot.launch,
                            line: slot.line,
                            color: slot.color,
                            content,
                            warp: slot.clip.audio().and_then(|a| a.warp),
                            warp_mode: slot.clip.audio().map(|a| a.warp_mode).unwrap_or_default(),
                            markers: slot.clip.audio().map(|a| a.markers.clone()).unwrap_or_default(),
                            transpose: slot.clip.audio().map_or(0.0, |a| a.transpose),
                        })
                    })
                    .collect();
                TrackFile {
                    id: track.id,
                    name: track.name.clone(),
                    color: track.color,
                    midi: track.midi,
                    instrument: track.instrument.as_ref().map(|instrument| InstrumentFile {
                        kind: instrument.kind,
                        params: instrument.params.clone(),
                        sample: None,
                        samples: instrument
                            .samples
                            .iter()
                            .map(|sample| {
                                sample
                                    .as_ref()
                                    .and_then(|s| s.file.as_deref())
                                    .map(|file| relative_path(file, base))
                            })
                            .collect(),
                        plugin: plugin_paths(instrument.plugin.clone(), |f| relative_path(f, base)),
                        rack: rack_paths(instrument.rack.clone(), |f| relative_path(f, base)),
                        pad_chains: instrument.pad_chains.clone(),
                        zones: instrument.zones.clone(),
                        sample_warps: if instrument.samples.iter().flatten().any(|s| s.warp.is_some())
                        {
                            instrument
                                .samples
                                .iter()
                                .map(|s| s.as_ref().and_then(|s| s.warp))
                                .collect()
                        } else {
                            Vec::new()
                        },
                        mods: instrument.mods.clone(),
                        waves: instrument.waves.clone(),
                        route: instrument.route.clone(),
                        patch: instrument.patch.clone(),
                        compare: (instrument.compare.clone())
                            .map(|c| c.with_paths(|f| relative_path(f, base))),
                    }),
                    armed: track.armed,
                    midi_out: false,
                    midi_input: track.midi_input.clone(),
                    monitor: track.monitor,
                    midi_output: track.midi_output.clone(),
                    channel: track.channel,
                    sends: track.sends.clone(),
                    devices: track.devices.clone(),
                    automation: track.automation.clone(),
                    clips,
                    slots,
                    routing: track.routing.clone(),
                    takes,
                    height: track.height,
                    lanes_folded: track.lanes_folded,
                }
            })
            .collect();
        let frozen = tracks.split_off(project.tracks().len());
        let file = Self {
            format: FORMAT_NAME.to_owned(),
            version: FORMAT_VERSION,
            saved_by: Some(format!("Sounder {}", env!("CARGO_PKG_VERSION"))),
            transport,
            master: *project.master(),
            master_devices: project
                .devices(crate::project::ChannelTarget::Master)
                .unwrap_or_default()
                .to_vec(),
            returns: project.returns().to_vec(),
            scenes: project.scenes().to_vec(),
            tracks,
            midi_map: Vec::new(),
            key_map: Vec::new(),
            crossfader: project.crossfader(),
            locators: project.song().locators.clone(),
            tempo_points: project.song().tempo.clone(),
            signature_changes: project.song().signatures.clone(),
            grooves: project.song().grooves.clone(),
            master_automation: project.song().master_automation.clone(),
            master_lanes_folded: project.song().master_lanes_folded,
            scale: project.song().scale,
            last_pass_only: project.song().last_pass_only,
            captures: project.song().captures,
            collapsed: project.song().collapsed.clone(),
            frozen,
            notes: Vec::new(),
            last_edits: None,
        };
        (file, warnings)
    }

    /// Give the file as RON text.
    ///
    /// # Errors
    ///
    /// Gives an error if a value cannot be written, for example a number that is not finite.
    pub fn to_text(&self) -> Result<String, ProjectFileError> {
        // Deeper values (parameter lists, notes, points) stay on one line: the file is shorter.
        // The same line ends on each system.
        let config = ron::ser::PrettyConfig::new()
            .new_line("\n")
            .indentor("  ".to_owned())
            .depth_limit(TEXT_DEPTH);
        ron::ser::to_string_pretty(self, config).map_err(|e| ProjectFileError::Parse(e.to_string()))
    }

    /// Read a file from RON text.
    ///
    /// # Errors
    ///
    /// Gives an error if the text is not a Sounder project, or if a newer
    /// version of Sounder wrote it.
    pub fn from_text(text: &str) -> Result<Self, ProjectFileError> {
        // A value that is not finite can stop the audio engine or the window.
        if let Some(line) = non_finite_line(text) {
            return Err(ProjectFileError::NotFinite(line));
        }
        let header: Header =
            ron::from_str(text).map_err(|e| ProjectFileError::Parse(e.to_string()))?;
        if header.format != FORMAT_NAME {
            return Err(ProjectFileError::Format);
        }
        if header.version > FORMAT_VERSION {
            return Err(ProjectFileError::Version {
                found: header.version,
                supported: FORMAT_VERSION,
            });
        }
        let mut file: Self =
            ron::from_str(text).map_err(|e| ProjectFileError::Parse(e.to_string()))?;
        migrate(&mut file)?;
        Ok(file)
    }

    /// Make the project. `base` is the project folder for the relative paths.
    ///
    /// The audio clips and the sampler samples get placeholder audio. The
    /// result lists the files to import.
    pub fn into_project(self, base: Option<&Path>) -> LoadedProject {
        let mut files: Vec<PathBuf> = Vec::new();
        let mut samples = Vec::new();
        let mut audio_clip = |audio: AudioRef| {
            let file = resolve_path(&audio.file, base);
            if !files.contains(&file) {
                files.push(file.clone());
            }
            let clip = ClipModel {
                source: ClipSource::placeholder(audio.sample_rate),
                sample_rate: audio.sample_rate,
                params: audio.params,
            };
            (file, clip)
        };
        let track_count = self.tracks.len();
        let mut tracks: Vec<TrackModel> = self
            .tracks
            .into_iter()
            .chain(self.frozen)
            .map(|track| {
                let mut clip_model = |clip: ClipFile| {
                    let (file, content) = match clip.content {
                        ClipContentFile::Midi(midi) => (None, TimelineContent::Midi(midi)),
                        ClipContentFile::Audio {
                            audio,
                            warp,
                            warp_mode,
                            markers,
                            transpose,
                        } => {
                            let (file, model) = audio_clip(audio);
                            let content = TimelineContent::Audio(AudioTimelineClip {
                                warp,
                                warp_mode,
                                markers,
                                transpose,
                                ..AudioTimelineClip::new(model)
                            });
                            (Some(file), content)
                        }
                    };
                    TimelineClip {
                        id: clip.id,
                        name: clip.name,
                        file,
                        content,
                        color: clip.color,
                        envelopes: clip.envelopes,
                    }
                };
                let clips = track.clips.into_iter().map(&mut clip_model).collect();
                let takes = track
                    .takes
                    .into_iter()
                    .map(|lane| TakeLane {
                        name: lane.name,
                        clips: lane.clips.into_iter().map(&mut clip_model).collect(),
                    })
                    .collect();
                let slots = track
                    .slots
                    .into_iter()
                    .map(|slot| {
                        slot.map(|slot| {
                            let (file, clip) = match slot.content {
                                SlotContentFile::Midi(clip) => {
                                    (None, SlotClip::Midi(Arc::new(clip)))
                                }
                                SlotContentFile::Audio(audio) => {
                                    let (file, model) = audio_clip(audio);
                                    let audio = AudioTimelineClip {
                                        warp: slot.warp,
                                        warp_mode: slot.warp_mode,
                                        markers: slot.markers,
                                        transpose: slot.transpose,
                                        ..AudioTimelineClip::new(model)
                                    };
                                    (Some(file), SlotClip::Audio(audio))
                                }
                            };
                            SlotModel {
                                name: slot.name,
                                file,
                                clip,
                                mode: slot.mode,
                                envelopes: slot.envelopes,
                                launch: slot.launch,
                                line: slot.line,
                                color: slot.color,
                            }
                        })
                    })
                    .collect();
                let instrument = track.instrument.map(|instrument| {
                    let warps = &instrument.sample_warps;
                    let samples_of_track = instrument
                        .samples
                        .into_iter()
                        .enumerate()
                        .map(|(index, file)| {
                            file.map(|file| {
                                let file = resolve_path(&file, base);
                                samples.push((track.id, index, file.clone()));
                                SamplerSample {
                                    warp: warps.get(index).copied().flatten(),
                                    ..SamplerSample::new(
                                        Arc::new(AudioBuffer::new(PLACEHOLDER_RATE, Vec::new())),
                                        Some(file),
                                    )
                                }
                            })
                        })
                        .collect();
                    InstrumentModel {
                        kind: instrument.kind,
                        params: instrument.params,
                        samples: samples_of_track,
                        plugin: plugin_paths(instrument.plugin, |f| resolve_path(f, base)),
                        rack: rack_paths(instrument.rack, |f| resolve_path(f, base)).map(
                            |mut rack| {
                                rack.normalize_patches();
                                rack
                            },
                        ),
                        pad_chains: instrument.pad_chains,
                        zones: instrument.zones,
                        mods: instrument.mods.normalized(),
                        waves: instrument.waves.normalized(),
                        route: instrument.route.normalized(),
                        patch: instrument.patch.map(|p| Box::new(p.normalized())),
                        compare: (instrument.compare)
                            .map(|c| c.with_paths(|f| resolve_path(f, base))),
                    }
                });
                TrackModel {
                    id: track.id,
                    name: track.name,
                    color: track.color,
                    clips,
                    midi: track.midi,
                    instrument,
                    armed: track.armed,
                    midi_input: track.midi_input,
                    monitor: track.monitor,
                    midi_output: track.midi_output,
                    slots,
                    channel: track.channel,
                    sends: track.sends,
                    devices: track.devices,
                    automation: track.automation,
                    routing: track.routing,
                    takes,
                    height: track.height.and_then(crate::project::clamp_track_height),
                    lanes_folded: track.lanes_folded,
                }
            })
            .collect();
        // Each table of the file loads on its own: equal tables share one copy.
        sounder_core::wave::share_tables(
            tracks
                .iter_mut()
                .filter_map(|t| t.instrument.as_mut())
                .map(|i| &mut i.waves),
        );
        let frozen = tracks.split_off(track_count);
        // The originals were mapped last. Their samples load at an unfreeze:
        // the frozen track with the same ID has no sampler.
        let frozen_samples: usize = frozen
            .iter()
            .filter_map(|t| t.instrument.as_ref())
            .map(|i| i.samples.iter().flatten().count())
            .sum();
        samples.truncate(samples.len() - frozen_samples);
        let mut project = Project::from_parts_with_frozen(
            tracks,
            frozen,
            self.returns,
            self.scenes,
            self.master,
            self.master_devices,
        );
        project.set_crossfader(self.crossfader);
        let song = project.song_mut();
        song.locators = self.locators;
        song.tempo = self.tempo_points;
        song.signatures = self.signature_changes;
        song.grooves = self.grooves;
        song.master_automation = self.master_automation;
        song.master_lanes_folded = self.master_lanes_folded;
        song.last_pass_only = self.last_pass_only;
        song.captures = self.captures;
        song.collapsed = self.collapsed;
        song.scale = self.scale;
        song.sort();
        let notes = checked_notes(self.notes, |id| project.track(id).is_some());
        let last_edits = self.last_edits.map(|mut last| {
            last.names.truncate(MAX_LAST_EDITS);
            last
        });
        LoadedProject {
            project,
            transport: self.transport,
            files,
            samples,
            midi_map: self.midi_map,
            key_map: self.key_map,
            notes,
            last_edits,
        }
    }
}

/// Give the file data of a timeline clip, or `None` with a warning for an
/// audio clip without a source file.
fn clip_file(
    clip: &TimelineClip,
    base: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Option<ClipFile> {
    let content = match &clip.content {
        TimelineContent::Midi(midi) => ClipContentFile::Midi(midi.clone()),
        TimelineContent::Audio(audio) => {
            let Some(file) = &clip.file else {
                warnings.push(format!(
                    "Clip {} ({}) has no source file. The project file does not keep it.",
                    clip.id, clip.name
                ));
                return None;
            };
            ClipContentFile::Audio {
                audio: AudioRef {
                    file: relative_path(file, base),
                    sample_rate: audio.clip.sample_rate,
                    params: audio.clip.params,
                },
                warp: audio.warp,
                warp_mode: audio.warp_mode,
                markers: audio.markers.clone(),
                transpose: audio.transpose,
            }
        }
    };
    Some(ClipFile {
        id: clip.id,
        name: clip.name.clone(),
        color: clip.color,
        content,
        envelopes: clip.envelopes.clone(),
    })
}

/// Give the line (from 1) of the first `NaN` or `inf` outside the strings of
/// a RON text, or `None`.
fn non_finite_line(text: &str) -> Option<usize> {
    let mut line = 1;
    let mut in_string = false;
    let mut escape = false;
    let mut word = String::new();
    for c in text.chars().chain(std::iter::once('\n')) {
        if c == '\n' {
            line += 1;
        }
        if in_string {
            in_string = escape || c != '"';
            escape = !escape && c == '\\';
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if word == "NaN" || word == "inf" {
            return Some(line - usize::from(c == '\n'));
        }
        word.clear();
        in_string = c == '"';
    }
    None
}

/// Change a file of an older format version to the current version.
///
/// Each step changes one version to the next. The new fields have serde
/// defaults, so a step only sets values that depend on other fields.
///
/// # Errors
///
/// Gives an error for a version that no Sounder wrote (0).
pub fn migrate(file: &mut ProjectFile) -> Result<(), ProjectFileError> {
    if file.version == 0 {
        return Err(ProjectFileError::Version {
            found: 0,
            supported: FORMAT_VERSION,
        });
    }
    if file.version == 1 {
        for track in &mut file.tracks {
            track.midi = track.instrument.is_some();
        }
    }
    if file.version < 4 {
        for track in &mut file.tracks {
            if std::mem::take(&mut track.midi_out) {
                track.midi_output = Some(MidiOutputRoute::default());
            }
        }
    }
    if file.version < 5 {
        for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
            if let Some(sample) = instrument.sample.take() {
                instrument.samples = vec![Some(sample)];
            }
        }
    }
    if file.version < 8 {
        set_version_8_defaults(file);
    }
    if file.version < 6 {
        pad_outputs_to_chains(file);
    }
    if file.version < 25 {
        // Before phase 130 the selection of a MIDI track armed it: the arm of
        // such a file is not a wish of the user. An audio track has its arm
        // only from its button.
        for track in file.tracks.iter_mut().filter(|t| t.midi) {
            track.armed = false;
        }
    }
    if file.version < 26 {
        // An automation lane needs the value of its parameter when it stops.
        // The frozen tracks keep their originals.
        for instrument in file
            .tracks
            .iter_mut()
            .chain(&mut file.frozen)
            .filter_map(|t| t.instrument.as_mut())
            .filter(|i| i.kind == InstrumentKind::Drums && i.params.len() == DRUM_PARAMS_25)
        {
            let mutes = 2 * crate::midi::DRUM_PADS;
            instrument.params.resize(DRUM_PARAMS_25 + mutes, 0.0);
        }
    }
    if file.version < 31 {
        // As in version 26: a lane needs the value of its parameter.
        for instrument in file
            .tracks
            .iter_mut()
            .chain(&mut file.frozen)
            .filter_map(|t| t.instrument.as_mut())
            .filter(|i| i.kind == InstrumentKind::Drums && i.params.len() == DRUM_PARAMS_30)
        {
            for _ in 0..crate::midi::DRUM_PADS {
                instrument.params.extend(NEW_PAD_DEFAULTS_31);
            }
        }
    }
    if file.version < 32 {
        keep_old_ranges(file, DeviceKind::Eq, &EQ_FREQUENCIES_31);
    }
    if file.version < 43 {
        keep_old_ranges(file, DeviceKind::Saturator, &[SATURATOR_CURVE]);
    }
    if file.version < 44 {
        keep_old_ranges(file, DeviceKind::Filter, &[FILTER_TYPE]);
        keep_old_ranges(file, DeviceKind::AutoFilter, &[FILTER_TYPE]);
    }
    if file.version < 45 {
        old_jumps::keep_old_jumps(file, &old_jumps::JUMPS_44);
    }
    if file.version < 50 {
        old_jumps::keep_old_jumps(file, &old_jumps::JUMPS_49);
    }
    if file.version < 51 {
        old_modulators::keep_old_lists(file);
    }
    if file.version < 56 {
        visit_file_devices(file, &mut |device| {
            device.old_ranges |= device.kind == DeviceKind::Gate;
        });
    }
    file.version = FORMAT_VERSION;
    Ok(())
}

/// The frequency parameters of an EQ before version 32: the four bands.
const EQ_FREQUENCIES_31: [usize; 4] = [0, 2, 5, 8];

/// The parameter of the curve of a saturator. Version 43 gives it more steps.
const SATURATOR_CURVE: usize = 1;

/// The parameter of the type of a filter and of an auto filter. Version 44 gives it more steps.
const FILTER_TYPE: usize = 0;

/// Keep the old parameter ranges of each device of a `kind` if a modulator, a
/// MIDI controller or a mapped computer key moves one of the parameters
/// `indices`. All move a value as a part of its range, so the wider range of the
/// new version would change the sound.
fn keep_old_ranges(file: &mut ProjectFile, kind: DeviceKind, indices: &[usize]) {
    let mut moved = controlled_parameters(file);
    moved.retain(|(_, index)| indices.contains(index));
    visit_file_devices(file, &mut |device| {
        if device.kind == kind {
            device.old_ranges = moved.iter().any(|(id, _)| *id == device.id);
        }
    });
}

/// Give the device parameters that a modulator, a MIDI controller or a mapped
/// computer key moves.
fn controlled_parameters(file: &mut ProjectFile) -> Vec<(DeviceId, usize)> {
    let mut moved = Vec::new();
    let controllers = file.midi_map.iter().map(|mapping| mapping.target);
    let keys = file.key_map.iter().map(|mapping| mapping.target);
    for target in controllers.chain(keys) {
        if let LearnTarget::Device(id, index) = target {
            moved.push((id, index));
        }
    }
    visit_file_devices(file, &mut |device| {
        for route in &device.modulation {
            if let AutomationTarget::Device(id, index) = route.target {
                moved.push((id, index));
            }
        }
    });
    moved
}

/// Call `visit` for each device of a file: in the tracks, the frozen tracks,
/// the returns, the master, the racks and the drum pads.
fn visit_file_devices(file: &mut ProjectFile, visit: &mut impl FnMut(&mut DeviceModel)) {
    for track in file.tracks.iter_mut().chain(&mut file.frozen) {
        visit_devices_mut(&mut track.devices, visit);
        if let Some(instrument) = &mut track.instrument {
            for chain in &mut instrument.pad_chains {
                visit_devices_mut(chain, visit);
            }
            for chain in instrument.rack.iter_mut().flat_map(|rack| &mut rack.chains) {
                visit_devices_mut(&mut chain.devices, visit);
            }
        }
    }
    for list in file.returns.iter_mut().map(|r| &mut r.devices) {
        visit_devices_mut(list, visit);
    }
    visit_devices_mut(&mut file.master_devices, visit);
}

/// Give the audio clips of a file before version 8 the default seam fade and
/// the warp mode Tones, the only warp mode before version 8.
fn set_version_8_defaults(file: &mut ProjectFile) {
    for track in &mut file.tracks {
        for clip in &mut track.clips {
            if let ClipContentFile::Audio {
                audio, warp_mode, ..
            } = &mut clip.content
            {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
                *warp_mode = WarpMode::Tones;
            }
        }
        for slot in track.slots.iter_mut().flatten() {
            if let SlotContentFile::Audio(audio) = &mut slot.content {
                audio.params.seam_fade = ClipParams::default_fade(audio.sample_rate as f32);
            }
        }
    }
}

/// The drum machine pad parameter of the output in versions 1 to 5 (see `sounder_dsp::drums`).
const PAD_OUTPUT: usize = 17;

/// The number of parameters of one drum machine pad before version 31.
const PAD_PARAMS: usize = 23;

/// The number of drum machine parameters before version 26: the pads and the
/// output volume. Then a mute and a solo for each pad follow.
const DRUM_PARAMS_25: usize = crate::midi::DRUM_PADS * PAD_PARAMS + 1;

/// The number of drum machine parameters in the versions 26 to 30.
const DRUM_PARAMS_30: usize = DRUM_PARAMS_25 + 2 * crate::midi::DRUM_PADS;

/// The defaults of the pad parameters of version 31: the end of the sample,
/// the amount in semitones and the time in seconds of the pitch envelope.
const NEW_PAD_DEFAULTS_31: [f32; 3] = [1.0, 0.0, 0.1];

/// Change the pad outputs to return tracks (version 5) to pad chains.
///
/// A pad that played to return track N gets a copy of the devices of that
/// return track as its pad chain, with new device IDs. Its output becomes
/// the pad chain (value 1).
fn pad_outputs_to_chains(file: &mut ProjectFile) {
    let mut ids = Vec::new();
    for list in file
        .tracks
        .iter()
        .flat_map(|t| &t.devices)
        .chain(file.returns.iter().flat_map(|r| &r.devices))
        .chain(&file.master_devices)
    {
        all_device_ids(std::slice::from_ref(list), &mut ids);
    }
    let mut next = ids.iter().map(|id| id.0).max().unwrap_or(0) + 1;
    let returns: Vec<Vec<DeviceModel>> = file.returns.iter().map(|r| r.devices.clone()).collect();
    for instrument in file.tracks.iter_mut().filter_map(|t| t.instrument.as_mut()) {
        if instrument.kind != InstrumentKind::Drums {
            continue;
        }
        for pad in 0..crate::midi::DRUM_PADS {
            let Some(value) = instrument.params.get_mut(pad * PAD_PARAMS + PAD_OUTPUT) else {
                continue;
            };
            let output = value.round() as usize;
            if output == 0 {
                continue;
            }
            *value = 1.0;
            let mut chain = returns.get(output - 1).cloned().unwrap_or_default();
            visit_devices_mut(&mut chain, &mut |device| {
                device.id = crate::device::DeviceId(next);
                next += 1;
            });
            if instrument.pad_chains.len() <= pad {
                instrument.pad_chains.resize_with(pad + 1, Vec::new);
            }
            instrument.pad_chains[pad] = chain;
        }
    }
}

/// Tell if launch settings have the default values: the file does not write them.
fn is_default_launch(launch: &ClipLaunch) -> bool {
    *launch == ClipLaunch::default()
}

/// Give the path of `file` for a project file in the folder `base`.
///
/// A file in `base` (or in a folder below it) gets a relative path. A file
/// that shares a folder under the root with `base` (on Windows: the same
/// drive and a folder) gets a relative path with `..`: the project and its
/// files can move together to another computer (D96). A relative path has the
/// separator `/` on each system. Other files get an absolute path. Without `base`, all paths are absolute.
pub fn relative_path(file: &Path, base: Option<&Path>) -> PathBuf {
    let file = normalize(&std::path::absolute(file).unwrap_or_else(|_| file.to_owned()));
    let Some(base) = base else {
        return file;
    };
    let base = normalize(&std::path::absolute(base).unwrap_or_else(|_| base.to_owned()));
    let (file_parts, base_parts): (Vec<_>, Vec<_>) =
        (file.components().collect(), base.components().collect());
    let shared = file_parts
        .iter()
        .zip(&base_parts)
        .take_while(|(a, b)| a == b)
        .count();
    // The root alone (or a drive alone) is no shared folder.
    let folders = file_parts[..shared]
        .iter()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if folders == 0 {
        return file;
    }
    // With `/` on each system: Windows reads it too, but Linux and macOS do
    // not read the `\` of Windows.
    let parents = base_parts[shared..].iter().map(|_| Component::ParentDir);
    let parts: Vec<_> = parents
        .chain(file_parts[shared..].iter().copied())
        .map(Component::as_os_str)
        .collect();
    parts.join(OsStr::new("/")).into()
}

/// Give `plugin` with the sample file paths of its state (the zones of
/// Workstation, see [`sounder_core::zones`]) changed by `change`.
fn plugin_paths(plugin: Option<PluginRef>, change: impl Fn(&Path) -> PathBuf) -> Option<PluginRef> {
    plugin.map(|mut plugin| {
        if let Some(state) = plugin
            .state
            .as_deref()
            .and_then(|state| sounder_core::zones::map_state_paths(state, &change))
        {
            plugin.state = Some(state);
        }
        plugin
    })
}

/// Give `rack` with the sample file paths of the plugin states of its chain
/// instruments changed by `change` (see [`plugin_paths`]), also in the other
/// side of an A/B compare.
fn rack_paths(
    rack: Option<Box<RackModel>>,
    change: impl Fn(&Path) -> PathBuf,
) -> Option<Box<RackModel>> {
    rack.map(|mut rack| {
        for instrument in rack.chains.iter_mut().filter_map(|c| c.instrument.as_mut()) {
            instrument.plugin = plugin_paths(instrument.plugin.take(), &change);
            instrument.compare = (instrument.compare.take()).map(|c| c.with_paths(&change));
        }
        rack
    })
}

/// Give the full path of a path from a project file in the folder `base`,
/// without `.` and `..` parts.
pub fn resolve_path(file: &Path, base: Option<&Path>) -> PathBuf {
    match base {
        Some(base) if file.is_relative() => normalize(&base.join(file)),
        _ => file.to_owned(),
    }
}

/// Remove the `.` parts of a path and each `..` part with the folder before
/// it, without a look at the disk. A `..` at the root stays at the root.
fn normalize(path: &Path) -> PathBuf {
    let mut parts: Vec<Component> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match parts.last() {
                Some(Component::Normal(_)) => {
                    parts.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => parts.push(part),
            },
            _ => parts.push(part),
        }
    }
    parts.iter().collect()
}

/// Write `text` to `path` atomically: into a temporary file in the same
/// folder first, then a rename. A crash during the write never leaves a
/// half-written file at `path`.
///
/// # Errors
///
/// Gives an error if the folder does not exist or a file operation fails.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
    let result = (|| {
        let mut file = File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{AutomationOwner, AutomationPoint, AutomationTarget, Envelope};
    use crate::device::{DeviceId, DeviceKind};
    use crate::midi::Note;
    use crate::project::{ChannelTarget, ReturnId};
    use crate::session::{FollowAction, FollowKind};

    pub(super) fn transport() -> TransportFile {
        TransportFile {
            tempo: 128.0,
            numerator: 7,
            denominator: 8,
            loop_start: 960.0,
            loop_end: 7_680.0,
            loop_enabled: true,
            metronome: false,
            launch_quantization: Quantization::Quarter,
        }
    }

    fn audio_clip(frames: u64, start: f64) -> ClipModel {
        ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(
                44_100,
                vec![vec![0.0; frames as usize]],
            ))),
            sample_rate: 44_100,
            params: ClipParams {
                looped: true,
                loop_length: 3_840.0,
                loop_offset: 7,
                gain: 0.5,
                ..ClipParams::full(frames, start, 44_100.0)
            },
        }
    }

    fn midi_clip() -> MidiClip {
        let note = |start, pitch| Note {
            start,
            length: 240.0,
            pitch,
            velocity: 99,
            chance: crate::midi::FULL_CHANCE,
            ..Default::default()
        };
        let special = Note {
            muted: true,
            velocity_range: -20,
            release_velocity: 30,
            ..note(960.0, 67)
        };
        // An MPE note bend and slide belong to one note.
        let controls = vec![
            sounder_core::midi::ControlPoint {
                tick: 10.0,
                kind: sounder_core::midi::ControlKind::NoteBend(60),
                value: 9_000,
            },
            sounder_core::midi::ControlPoint {
                tick: 20.0,
                kind: sounder_core::midi::ControlKind::NoteSlide(64),
                value: 90,
            },
        ];
        MidiClip::new(vec![note(0.0, 60), note(480.0, 64), special], 3_840.0, true)
            .with_loop(960.0, 3_840.0)
            .with_controls(controls)
    }

    /// Make a project with each part of the model.
    fn full_project(base: &Path) -> Project {
        let mut project = Project::new();
        let fx = project.add_return("FX");
        project.add_device(
            ChannelTarget::Return(fx),
            DeviceKind::Reverb,
            vec![0.1, 0.2],
        );
        project.add_device(ChannelTarget::Master, DeviceKind::Eq, vec![1.0; 3]);
        project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.7;
        project.add_scene("Intro");
        project.add_scene("Full");
        {
            let full = project.scene_mut(1).unwrap();
            full.color = Some(4);
            full.tempo = Some(128.0);
            full.signature = Some((7, 8));
            full.follow = Some(FollowAction {
                linked: true,
                ..FollowAction::default()
            });
        }

        let drums = project.add_audio_track(
            "Drums",
            Some(base.join("audio/drums.wav")),
            audio_clip(1_000, 0.0),
        );
        project.set_send(drums, fx, 0.25, true);
        let eq = project
            .add_device(ChannelTarget::Track(drums), DeviceKind::Eq, vec![0.5; 4])
            .unwrap();
        project.device_mut(eq).unwrap().bypass = true;
        {
            let track = project.track_mut(drums).unwrap();
            track.channel.pan = -0.4;
            track.channel.mute = true;
            track.armed = true;
        }
        let lanes = project.lanes_mut(AutomationOwner::Track(drums)).unwrap();
        let mut lane = AutomationLane::new(AutomationTarget::Device(eq, 1));
        lane.envelope = Envelope::new(vec![
            AutomationPoint {
                tick: 0.0,
                value: 0.1,
                curve: 0.4,
            },
            AutomationPoint::new(960.0, 0.9),
        ]);
        lanes.push(lane);
        let mut master_lane = AutomationLane::new(AutomationTarget::Crossfader);
        master_lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, -1.0)]);
        project
            .lanes_mut(AutomationOwner::Master)
            .unwrap()
            .push(master_lane);
        project
            .lanes_mut(AutomationOwner::Return(fx))
            .unwrap()
            .push(AutomationLane::new(AutomationTarget::Pan));
        {
            let song = project.song_mut();
            song.locators.push(crate::Locator {
                tick: 3_840.0,
                name: "Verse".into(),
            });
            song.tempo.push(crate::TempoPoint {
                tick: 7_680.0,
                tempo: 90.0,
                ramp: true,
            });
            song.signatures.push(crate::SignatureChange {
                tick: 15_360.0,
                numerator: 3,
                denominator: 4,
            });
            song.grooves.push(crate::Groove::swing("Swing", 240.0, 0.6));
            song.scale = Some(crate::ProjectScale {
                root: 9,
                scale: sounder_core::midi::Scale::Minor,
            });
        }
        let slot = SlotModel {
            color: None,
            line: None,
            name: "loop".into(),
            file: Some(PathBuf::from("/elsewhere/loop.wav")),
            clip: SlotClip::Audio(audio_clip(500, 0.0).into()),
            mode: LaunchMode::Gate,
            envelopes: vec![AutomationLane::new(AutomationTarget::Volume)],
            launch: ClipLaunch {
                quantization: Some(Quantization::Quarter),
                legato: true,
                velocity: 0.5,
                follow: Some(FollowAction {
                    a: FollowKind::Other,
                    b: FollowKind::Stop,
                    chance_a: 0.75,
                    time: 1_920.0,
                    linked: false,
                }),
            },
        };
        project.set_slot(drums, 1, Some(slot));

        let synth = project.add_midi_track(
            "Synth",
            Some(InstrumentModel {
                kind: InstrumentKind::Sampler,
                params: vec![1.0, 2.0],
                samples: vec![Some(SamplerSample {
                    buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 10]])),
                    file: Some(base.join("samples/hit.wav")),
                    warp: None,
                    render: None,
                })],
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        let id = project.new_clip_id();
        project.insert_clip(
            synth,
            TimelineClip {
                color: None,
                id,
                name: "Chords".into(),
                file: None,
                content: TimelineContent::Midi(MidiArrangementClip {
                    clip: Arc::new(midi_clip()),
                    start: 3_840.0,
                    length: 7_680.0,
                    offset: 240.0,
                }),
                envelopes: Vec::new(),
            },
        );
        project.set_slot(
            synth,
            0,
            Some(SlotModel::new(
                "stab",
                None,
                SlotClip::Midi(Arc::new(midi_clip())),
            )),
        );
        project
    }

    /// D96: a file in a folder next to the project folder keeps a path with
    /// `..`: the project opens after a move of both folders.
    #[test]
    fn a_file_next_to_the_project_folder_has_a_relative_path() {
        let mut project = Project::new();
        project.add_audio_track(
            "Drums",
            Some(PathBuf::from("/music/audio/drums.wav")),
            audio_clip(1_000, 0.0),
        );
        let (file, _) = ProjectFile::new(&project, transport(), Some(Path::new("/music/song")));
        let text = file.to_text().unwrap();
        assert!(text.contains("\"../audio/drums.wav\""), "{text}");
        let moved = Path::new("/home/other/music/song");
        let loaded = ProjectFile::from_text(&text)
            .unwrap()
            .into_project(Some(moved));
        assert_eq!(
            loaded.files,
            [PathBuf::from("/home/other/music/audio/drums.wav")]
        );
    }

    /// Give the absolute path of `path`: on Windows with the drive.
    fn absolute(path: &str) -> PathBuf {
        std::path::absolute(path).unwrap()
    }

    #[test]
    fn full_project_round_trip_keeps_all_parts() {
        let base = Path::new("/projects/song");
        let project = full_project(base);
        let (file, warnings) = ProjectFile::new(&project, transport(), Some(base));
        assert!(warnings.is_empty(), "{warnings:?}");
        let text = file.to_text().unwrap();

        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read, file);
        let loaded = read.into_project(Some(base));
        assert_eq!(loaded.transport, transport());
        assert_eq!(
            loaded.files,
            [
                base.join("audio/drums.wav"),
                absolute("/elsewhere/loop.wav")
            ]
        );
        assert_eq!(
            loaded.samples,
            [(TrackId(2), 0, base.join("samples/hit.wav"))]
        );

        // The loaded project gives the same file again.
        let (again, _) = ProjectFile::new(&loaded.project, transport(), Some(base));
        assert_eq!(again, file);

        let project = loaded.project;
        assert_eq!(project.song().locators[0].name, "Verse");
        assert!(project.song().tempo[0].ramp);
        assert_eq!(project.song().signatures[0].numerator, 3);
        assert_eq!(project.song().grooves.len(), 1);
        assert_eq!(project.song().scale.unwrap().name(), "A minor");
        let midi = project
            .slot(TrackId(2), 0)
            .and_then(|s| s.clip.midi())
            .unwrap();
        assert_eq!(midi.loop_start(), 960.0);
        assert!(midi.notes()[2].muted);
        assert_eq!(midi.notes()[2].velocity_range, -20);
        assert_eq!(midi.notes()[2].release_velocity, 30);
        assert_eq!(
            midi.control_kinds(),
            [
                sounder_core::midi::ControlKind::NoteBend(60),
                sounder_core::midi::ControlKind::NoteSlide(64)
            ]
        );
        assert_eq!(project.song().master_automation.len(), 1);
        assert_eq!(project.returns()[0].automation.len(), 1);
        let drums = project.track(TrackId(1)).unwrap();
        assert_eq!(drums.automation[0].envelope.points()[0].curve, 0.4);
        let TimelineContent::Audio(audio) = &drums.clips[0].content else {
            panic!()
        };
        assert!(audio.clip.source.is_placeholder());
        assert_eq!(audio.clip.params.loop_offset, 7);
        assert!(drums.devices[0].bypass);
        assert_eq!(drums.sends[0].target, ReturnId(1));
        assert!(drums.armed);
        let slot = project.slot(TrackId(1), 1).unwrap();
        assert_eq!(slot.mode, LaunchMode::Gate);
        assert!(slot.launch.legato);
        assert_eq!(slot.launch.follow.unwrap().a, FollowKind::Other);
        assert_eq!(project.scenes().len(), 2);
        assert_eq!(project.scenes()[1].tempo, Some(128.0));
        assert_eq!(project.scenes()[1].signature, Some((7, 8)));
        assert!(project.scenes()[1].follow.unwrap().linked);
        assert_eq!(project.scenes()[0], SceneModel::new("Intro"));
        assert_eq!(project.master().volume, 0.7);
        // New IDs continue after the loaded IDs.
        let mut project = project;
        assert_eq!(project.add_track("new"), TrackId(3));
        assert_eq!(project.new_clip_id(), crate::timeline::ClipId(3));
        let device = project.add_device(ChannelTarget::Master, DeviceKind::Filter, vec![]);
        assert_eq!(device, Some(DeviceId(4)));
    }

    #[test]
    fn the_sample_zones_of_a_plugin_state_get_relative_paths() {
        use sounder_core::zones::{ZoneDef, ZoneMap, decode_zones, replace_zones};
        let base = &absolute("/music/song");
        let kick = absolute("/music/drums/kick.wav");
        let map = ZoneMap {
            zones: vec![ZoneDef {
                file: Some(kick.to_str().unwrap().into()),
                ..ZoneDef::default()
            }],
        };
        let state = replace_zones("sounder-synth 1\n", &map).into_bytes();
        let plugin = PluginRef {
            id: "org.sounder.workstation".into(),
            name: "Workstation".into(),
            vendor: "Sounder".into(),
            version: "1.0.0".into(),
            params: Vec::new(),
            state: Some(state.clone()),
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        };
        let mut project = Project::new();
        let track = project.add_midi_track(
            "Sampler",
            Some(InstrumentModel {
                kind: InstrumentKind::Plugin,
                params: Vec::new(),
                samples: Vec::new(),
                plugin: Some(plugin),
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        let (file, _) = ProjectFile::new(&project, transport(), Some(base));
        let saved = file.tracks[0].instrument.as_ref().unwrap();
        let saved = saved.plugin.as_ref().unwrap().state.as_deref().unwrap();
        let saved = decode_zones(std::str::from_utf8(saved).unwrap());
        assert_eq!(saved.zones[0].file.as_deref(), Some("../drums/kick.wav"));
        let loaded = ProjectFile::from_text(&file.to_text().unwrap())
            .unwrap()
            .into_project(Some(base))
            .project;
        let instrument = loaded.track(track).unwrap().instrument.as_ref().unwrap();
        assert_eq!(instrument.plugin.as_ref().unwrap().state, Some(state));
    }

    #[test]
    fn plugin_devices_and_instruments_keep_reference_and_state() {
        let plugin = PluginRef {
            id: "org.example.verb".into(),
            name: "Verb".into(),
            vendor: "Example".into(),
            version: "2.1".into(),
            params: vec![crate::PluginParam {
                id: 12,
                name: "Size".into(),
                min: 0.0,
                max: 1.0,
                default: 0.5,
                stepped: false,
                steps: Vec::new(),
                unit: String::new(),
                module: String::new(),
            }],
            state: Some(vec![9, 8, 7, 0, 255]),
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        };
        let mut project = Project::new();
        let track = project.add_midi_track(
            "Plugin synth",
            Some(InstrumentModel {
                kind: InstrumentKind::Plugin,
                params: vec![0.25],
                samples: Vec::new(),
                plugin: Some(plugin.clone()),
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        let device = project
            .add_plugin_device(ChannelTarget::Track(track), plugin.clone(), vec![0.75])
            .unwrap();
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        // The state is Base64 text in the file.
        assert!(text.contains("CQgHAP8="), "{text}");

        let loaded = ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None)
            .project;
        let read = loaded.device(device).unwrap();
        assert_eq!(read.kind, DeviceKind::Plugin);
        assert_eq!(read.plugin.as_ref(), Some(&plugin));
        assert_eq!(read.params, [0.75]);
        let instrument = loaded.track(track).unwrap().instrument.as_ref().unwrap();
        assert_eq!(instrument.kind, InstrumentKind::Plugin);
        assert_eq!(instrument.plugin.as_ref(), Some(&plugin));
        assert_eq!(instrument.name(), "Verb");
    }

    #[test]
    fn a_frozen_track_keeps_its_original_over_a_save_and_a_load() {
        let mut project = Project::new();
        let id = project.add_midi_track("Lead", None);
        let device = project
            .add_device(ChannelTarget::Track(id), DeviceKind::Eq, Vec::new())
            .unwrap();
        let original = project.track(id).unwrap().clone();
        // The frozen track: an audio track with the ID of the original.
        let mut frozen = original.clone();
        frozen.instrument = None;
        frozen.midi = false;
        frozen.devices.clear();
        frozen.clips.clear();
        project.replace_track(frozen);
        project.set_frozen_original(original);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        assert_eq!(file.tracks.len(), 1);
        assert_eq!(file.frozen.len(), 1);
        let text = file.to_text().unwrap();
        let mut loaded = ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None)
            .project;
        assert!(!loaded.track(id).unwrap().is_midi());
        let original = loaded.frozen_original(id).expect("the original");
        assert!(original.is_midi());
        assert_eq!(original.devices[0].id, device);
        // The next device ID comes after the devices of the original.
        let new = loaded
            .add_device(ChannelTarget::Track(id), DeviceKind::Eq, Vec::new())
            .unwrap();
        assert_ne!(new, device);
        // A version 15 file has no frozen tracks.
        let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 15");
        assert_eq!(
            ProjectFile::from_text(&old).unwrap().version,
            FORMAT_VERSION
        );
    }

    #[test]
    fn built_in_devices_write_no_plugin_field() {
        let mut project = Project::new();
        project.add_device(ChannelTarget::Master, DeviceKind::Eq, vec![0.0]);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        assert!(!file.to_text().unwrap().contains("plugin"));
    }

    #[test]
    fn paths_in_project_folder_are_relative() {
        let base = Path::new("/projects/song");
        assert_eq!(
            relative_path(&base.join("audio/a.wav"), Some(base)),
            PathBuf::from("audio/a.wav")
        );
        assert_eq!(
            relative_path(Path::new("/samples/b.wav"), Some(base)),
            absolute("/samples/b.wav")
        );
        assert_eq!(
            relative_path(Path::new("/samples/b.wav"), None),
            absolute("/samples/b.wav")
        );
        // D96: a file next to the project folder gets a path with `..`.
        assert_eq!(
            relative_path(Path::new("/projects/audio/kick.wav"), Some(base)),
            PathBuf::from("../audio/kick.wav")
        );
        assert_eq!(
            relative_path(Path::new("/projects/song/../audio/kick.wav"), Some(base)),
            PathBuf::from("../audio/kick.wav")
        );
        assert_eq!(
            resolve_path(Path::new("../audio/kick.wav"), Some(base)),
            PathBuf::from("/projects/audio/kick.wav")
        );
        assert_eq!(
            resolve_path(Path::new("./audio/../a.wav"), Some(base)),
            base.join("a.wav")
        );
        assert_eq!(
            resolve_path(Path::new("audio/a.wav"), Some(base)),
            base.join("audio/a.wav")
        );
        assert_eq!(
            resolve_path(Path::new("/x/a.wav"), Some(base)),
            PathBuf::from("/x/a.wav")
        );
    }

    #[test]
    fn clip_without_file_gives_warning() {
        let mut project = Project::new();
        let track = project.add_track("t");
        let id = project.new_clip_id();
        let clip = TimelineClip {
            color: None,
            id,
            name: "take".into(),
            file: None,
            content: TimelineContent::Audio(AudioTimelineClip::new(audio_clip(10, 0.0))),
            envelopes: Vec::new(),
        };
        project.insert_clip(track, clip);
        let (file, warnings) = ProjectFile::new(&project, transport(), None);
        assert_eq!(warnings.len(), 1);
        assert!(file.tracks[0].clips.is_empty());
    }

    #[test]
    fn audio_edits_and_takes_round_trip() {
        let mut project = Project::new();
        let track = project.add_track("t");
        let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
        audio.warp = Some(100.0);
        audio.warp_mode = WarpMode::Complex;
        audio.markers = vec![WarpMarker {
            frame: 24_000,
            tick: 960.0,
        }];
        audio.transpose = -3.0;
        audio.clip.params.reverse = true;
        let clip = TimelineClip {
            color: None,
            id: project.new_clip_id(),
            name: "a".into(),
            file: Some(PathBuf::from("/a.wav")),
            content: TimelineContent::Audio(audio),
            envelopes: Vec::new(),
        };
        project
            .add_take(track, std::slice::from_ref(&clip))
            .unwrap();
        project.insert_clip(track, clip);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let model = loaded.project.track(track).unwrap();
        let TimelineContent::Audio(read) = &model.clips[0].content else {
            panic!()
        };
        assert_eq!(read.warp_mode, WarpMode::Complex);
        assert_eq!(read.markers.len(), 1);
        assert_eq!(read.transpose, -3.0);
        assert!(read.clip.params.reverse);
        assert_eq!(model.takes.len(), 1);
        assert_eq!(model.takes[0].clips.len(), 1);
        // A new clip ID is after the take clips.
        let mut copy = loaded.project.clone();
        assert!(copy.new_clip_id().0 > model.takes[0].clips[0].id.0);
    }

    #[test]
    fn slot_warp_round_trips_and_version_10_slots_have_no_warp() {
        let mut project = Project::new();
        let track = project.add_track("t");
        project.add_scene("one");
        let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
        audio.warp = Some(100.0);
        audio.warp_mode = WarpMode::Complex;
        audio.markers = vec![WarpMarker {
            frame: 24_000,
            tick: 960.0,
        }];
        audio.transpose = 2.0;
        let slot = SlotModel::new(
            "loop",
            Some(PathBuf::from("/a.wav")),
            SlotClip::Audio(audio),
        );
        project.set_slot(track, 0, Some(slot)).unwrap();
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let read = loaded
            .project
            .slot(track, 0)
            .and_then(|s| s.clip.audio())
            .unwrap();
        assert_eq!(
            (read.warp, read.warp_mode),
            (Some(100.0), WarpMode::Complex)
        );
        assert_eq!((read.markers.len(), read.transpose), (1, 2.0));

        // A slot of a version 10 file has no warp fields: it gets no warp.
        let mut plain = Project::new();
        let track = plain.add_track("t");
        plain.add_scene("one");
        let slot = SlotModel::new(
            "loop",
            Some(PathBuf::from("/a.wav")),
            SlotClip::Audio(audio_clip(48_000, 0.0).into()),
        );
        plain.set_slot(track, 0, Some(slot)).unwrap();
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 10");
        assert!(!text.contains("warp"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        let audio = loaded
            .project
            .slot(track, 0)
            .and_then(|s| s.clip.audio())
            .unwrap();
        assert_eq!(audio.warp, None);
    }

    #[test]
    fn solo_safe_round_trips_and_version_12_channels_are_not_solo_safe() {
        let mut project = Project::new();
        let ret = project.add_return("A");
        project
            .channel_mut(ChannelTarget::Return(ret))
            .unwrap()
            .solo_safe = true;
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        assert!(loaded.project.returns()[0].channel.solo_safe);

        // A version 12 file has no solo safe field.
        let plain = Project::new();
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 12");
        assert!(!text.contains("solo_safe"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert!(!read.into_project(None).project.master().solo_safe);
    }

    #[test]
    fn sample_warps_and_clip_envelopes_round_trip_and_version_14_files_have_none() {
        let mut project = Project::new();
        let warp = SampleWarp {
            tempo: 92.0,
            mode: WarpMode::Beats,
        };
        let sampler = project.add_midi_track(
            "loop",
            Some(InstrumentModel {
                kind: InstrumentKind::Sampler,
                params: Vec::new(),
                samples: vec![Some(SamplerSample {
                    warp: Some(warp),
                    ..SamplerSample::new(
                        Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]])),
                        Some(PathBuf::from("/loops/break_92.wav")),
                    )
                })],
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        let clip = project
            .add_clip(
                sampler,
                "notes",
                None,
                TimelineContent::Midi(MidiArrangementClip {
                    clip: Arc::new(midi_clip()),
                    start: 0.0,
                    length: 3_840.0,
                    offset: 0.0,
                }),
            )
            .unwrap();
        let mut lane = AutomationLane::new(crate::automation::AutomationTarget::Volume);
        lane.envelope
            .insert(crate::automation::AutomationPoint::new(0.0, 0.5));
        project.change_clip(clip, |clip| clip.envelopes = vec![lane.clone()]);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let track = loaded.project.track(sampler).unwrap();
        assert_eq!(
            track.instrument.as_ref().unwrap().sample(0).unwrap().warp,
            Some(warp)
        );
        assert_eq!(loaded.project.clip(clip).unwrap().1.envelopes, vec![lane]);

        // A version 14 file has none of the new fields.
        let mut plain = Project::new();
        plain.add_midi_track("keys", None);
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 14");
        assert!(
            !text.contains("sample_warps") && !text.contains("envelopes"),
            "{text}"
        );
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        assert!(loaded.project.tracks()[0].clips.is_empty());
    }

    #[test]
    fn zones_routes_and_impulses_round_trip_and_version_13_files_have_none() {
        let mut project = Project::new();
        let source = project.add_midi_track("keys", None);
        let sampler = project.add_midi_track(
            "piano",
            Some(InstrumentModel {
                kind: InstrumentKind::Sampler,
                params: Vec::new(),
                samples: vec![Some(SamplerSample {
                    buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; 4]])),
                    file: Some(PathBuf::from("/samples/C3.wav")),
                    warp: None,
                    render: None,
                })],
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: vec![SampleZone {
                    sample: 0,
                    keys: (0, 72),
                    root: 60,
                    velocities: (1, 100),
                    group: 2,
                }],
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        project.set_midi_input_track(sampler, Some(source)).unwrap();
        let reverb = project
            .add_device(
                ChannelTarget::Track(sampler),
                DeviceKind::Convolution,
                Vec::new(),
            )
            .unwrap();
        project.device_mut(reverb).unwrap().impulse = Some(PathBuf::from("/ir/hall.wav"));
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let track = loaded.project.track(sampler).unwrap();
        assert_eq!(track.instrument.as_ref().unwrap().zones[0].keys, (0, 72));
        assert_eq!(track.instrument.as_ref().unwrap().zones[0].group, 2);
        assert_eq!(track.midi_input.track, Some(source));
        assert_eq!(
            loaded.project.device(reverb).unwrap().impulse,
            Some(PathBuf::from("/ir/hall.wav"))
        );

        // A version 13 file has none of the new fields.
        let mut plain = Project::new();
        plain.add_midi_track("keys", None);
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 13");
        assert!(
            !text.contains("zones") && !text.contains("impulse"),
            "{text}"
        );
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        assert_eq!(loaded.project.tracks()[0].midi_input.track, None);
    }

    #[test]
    fn patches_round_trip_and_version_20_files_have_none() {
        let mut project = Project::new();
        let track = project.add_midi_track(
            "modular",
            Some(InstrumentModel {
                kind: InstrumentKind::Patch,
                params: vec![0.25; 16],
                samples: Vec::new(),
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: Some(Box::new(sounder_patch::factory::subtractive())),
                compare: None,
            }),
        );
        let effect = project
            .add_device(
                ChannelTarget::Track(track),
                DeviceKind::Patch,
                vec![0.5; 16],
            )
            .unwrap();
        project.device_mut(effect).unwrap().patch =
            Some(Box::new(sounder_patch::factory::dub_delay()));
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let instrument = loaded
            .project
            .track(track)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap();
        assert_eq!(instrument.kind, InstrumentKind::Patch);
        assert_eq!(
            instrument.patch.as_deref(),
            Some(&sounder_patch::factory::subtractive())
        );
        assert_eq!(
            loaded.project.device(effect).unwrap().patch.as_deref(),
            Some(&sounder_patch::factory::dub_delay())
        );

        // A version 20 file has no patches.
        let mut plain = Project::new();
        plain.add_midi_track("keys", None);
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 20");
        assert!(!text.contains("patch"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
    }

    #[test]
    fn track_heights_round_trip_and_version_21_files_have_the_default() {
        let mut project = Project::new();
        let tall = project.add_track("tall");
        let plain = project.add_track("plain");
        let wrong = project.add_track("wrong");
        project.track_mut(tall).unwrap().height = Some(120.0);
        project.track_mut(wrong).unwrap().height = Some(900.0);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let height = |id| loaded.project.track(id).unwrap().height;
        assert_eq!(height(tall), Some(120.0));
        assert_eq!(height(plain), None);
        // A height out of the limits loads at the limit.
        assert_eq!(height(wrong), Some(crate::MAX_TRACK_HEIGHT));

        // A version 21 file has no heights.
        let mut plain = Project::new();
        plain.add_track("audio");
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 21");
        assert!(!text.contains("height"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(read.into_project(None).project.tracks()[0].height, None);
    }

    /// Before version 32 the bands of an EQ had smaller frequency ranges. An EQ
    /// keeps them if a modulator, a MIDI controller or a key moves a frequency.
    #[test]
    fn old_eq_ranges_stay_only_for_moved_frequencies_of_version_31_files() {
        let mut project = Project::new();
        let master = ChannelTarget::Master;
        let ids = [(); 5].map(|()| {
            project
                .add_device(master, DeviceKind::Eq, vec![90.0])
                .unwrap()
        });
        let lfo = project
            .add_device(master, DeviceKind::Lfo, Vec::new())
            .unwrap();
        let mut modulate = |id, index| {
            let target = AutomationTarget::Device(id, index);
            project.set_modulation(lfo, target, Some(0.3)).unwrap();
        };
        modulate(ids[0], 2);
        modulate(ids[1], 1);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(ids[2], 8),
        }];
        file.key_map = vec![KeyMapping {
            key: "F5".to_owned(),
            target: crate::LearnTarget::Device(ids[4], 0),
        }];
        let text = file.to_text().unwrap();
        let flags = |text: &str| {
            let read = ProjectFile::from_text(text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            let project = read.into_project(None).project;
            let flags = ids.map(|id| project.device(id).unwrap().old_ranges);
            (project, flags)
        };
        assert!(!text.contains("old_ranges"), "{text}");
        assert_eq!(flags(&text).1, [false; 5]);

        let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 31");
        let (loaded, old_flags) = flags(&old);
        assert_eq!(old_flags, [true, false, true, false, true]);
        assert_eq!(loaded.device(ids[0]).unwrap().params, [90.0]);
        // The new file keeps the ranges.
        let (file, _) = ProjectFile::new(&loaded, transport(), None);
        assert_eq!(flags(&file.to_text().unwrap()).1, old_flags);
    }

    /// Version 33 adds the device kind Distortion: a file of version 32 with
    /// an Overdrive opens with no change.
    #[test]
    fn a_distortion_round_trips_and_a_version_32_file_does_not_change() {
        let kinds = |kinds: &[DeviceKind]| {
            let mut project = Project::new();
            for kind in kinds {
                (project.add_device(ChannelTarget::Master, *kind, vec![3.0, 0.5])).unwrap();
            }
            let (file, _) = ProjectFile::new(&project, transport(), None);
            (project, file.to_text().unwrap())
        };
        let read = |text: &str| {
            let file = ProjectFile::from_text(text).unwrap();
            assert_eq!(file.version, FORMAT_VERSION);
            file.into_project(None).project
        };
        let (project, text) = kinds(&[DeviceKind::Overdrive, DeviceKind::Distortion]);
        assert_eq!(
            read(&text).devices(ChannelTarget::Master),
            project.devices(ChannelTarget::Master)
        );

        let (project, text) = kinds(&[DeviceKind::Overdrive, DeviceKind::Eq]);
        let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 32");
        assert_ne!(old, text);
        assert_eq!(
            read(&old).devices(ChannelTarget::Master),
            project.devices(ChannelTarget::Master)
        );
    }

    /// Version 34 adds 32 values to a distortion: one of version 33 keeps its
    /// 51 values. The engine and the first edit give the others their defaults.
    #[test]
    fn a_distortion_of_version_33_keeps_its_values() {
        let old_values: Vec<f32> = (0..51).map(|n| n as f32).collect();
        let mut project = Project::new();
        for values in [old_values.clone(), vec![0.5; 83]] {
            (project.add_device(ChannelTarget::Master, DeviceKind::Distortion, values)).unwrap();
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let old = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 33");
        assert_ne!(old, text);
        for text in [text, old] {
            let file = ProjectFile::from_text(&text).unwrap();
            assert_eq!(file.version, FORMAT_VERSION);
            let read = file.into_project(None).project;
            let devices = read.devices(ChannelTarget::Master).unwrap();
            assert_eq!(devices[0].params, old_values);
            assert_eq!(devices[1].params, [0.5; 83]);
        }
    }

    /// Version 35 adds the types of the reverb: one of version 34 keeps its 5
    /// values. The automation of Size, the modulator of Damping and the
    /// controller of Mix keep their place and their range.
    #[test]
    fn a_reverb_of_version_34_keeps_its_values_and_its_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = vec![0.8, 0.3, 1.0, 0.02, 0.4];
        let mut new_values = old_values.clone();
        new_values.extend([
            2.0, 3.5, 0.2, 0.7, 0.25, 0.0, 1.0, 250.0, 6e3, 20.0, 2e4, 0.5,
        ]);
        let mut project = Project::new();
        let [old, _] = [&old_values, &new_values].map(|values| {
            (project.add_device(master, DeviceKind::Reverb, values.clone())).unwrap()
        });
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let damping = AutomationTarget::Device(old, 1);
        project.set_modulation(lfo, damping, Some(0.3)).unwrap();
        let points = [(0.0, 0.2), (960.0, 0.9)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        let mut lane = AutomationLane::new(AutomationTarget::Device(old, 0));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(old, 4),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 34");
        assert_ne!(earlier, text);
        for text in [text, earlier] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let devices = read.devices(master).unwrap();
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!(devices[0].params, old_values);
            assert!(devices.iter().all(|device| !device.old_ranges));
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 36 adds the functions of the loop of the delay: one of version 35
    /// keeps its 7 values. The automation of Feedback, the modulator of Time
    /// and the controller of Mix keep their place and their range.
    #[test]
    fn a_delay_of_version_35_keeps_its_values_and_its_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = vec![0.0, 0.2, 0.6, 1.0, 200.0, 4e3, 0.4];
        let mut new_values = old_values.clone();
        new_values.extend([1.0, 1.5, 0.7, 1.0, 0.4, 0.3, 0.8, 0.5, 1.0, 1.0, 0.6]);
        let mut project = Project::new();
        let [old, _] = [&old_values, &new_values]
            .map(|values| (project.add_device(master, DeviceKind::Delay, values.clone())).unwrap());
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let time = AutomationTarget::Device(old, 1);
        project.set_modulation(lfo, time, Some(0.3)).unwrap();
        let points = [(0.0, 0.2), (960.0, 0.9)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        let mut lane = AutomationLane::new(AutomationTarget::Device(old, 2));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(old, 6),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 35");
        assert_ne!(earlier, text);
        for text in [text, earlier] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let devices = read.devices(master).unwrap();
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!(devices[0].params, old_values);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 39 adds the shape of the impulse and the tone to the convolution
    /// reverb: one of version 38 keeps its 4 values and its file. The automation of
    /// Wet, the modulator of Pre-delay and the controller of Dry keep their
    /// place and their range.
    #[test]
    fn a_convolution_reverb_of_version_38_keeps_its_values_and_its_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = vec![1.0, 40.0, 0.8, 0.5];
        let mut new_values = old_values.clone();
        new_values.extend([
            0.1, 0.6, 0.05, 0.3, 1.5, -6.0, 200.0, 3.0, 5e3, 80.0, 9e3, 0.7, 0.4,
        ]);
        let mut project = Project::new();
        let [old, _] = [&old_values, &new_values].map(|values| {
            (project.add_device(master, DeviceKind::Convolution, values.clone())).unwrap()
        });
        project.device_mut(old).unwrap().impulse = Some(PathBuf::from("/ir/hall.wav"));
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let pre_delay = AutomationTarget::Device(old, 1);
        project.set_modulation(lfo, pre_delay, Some(0.3)).unwrap();
        let points = [(0.0, 0.2), (960.0, 0.9)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        let mut lane = AutomationLane::new(AutomationTarget::Device(old, 3));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(old, 2),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 38");
        assert_ne!(earlier, text);
        for text in [text, earlier] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let devices = read.devices(master).unwrap();
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!(devices[0].params, old_values);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 40 adds four values to the compressor and to the glue compressor: a
    /// device of version 39 keeps its 8 values. The automation of the makeup,
    /// the modulator of the threshold and the controller of Mix keep their place.
    #[test]
    fn the_compressors_of_version_39_keep_their_values_and_their_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = [
            vec![-24.0, 3.0, 0.005, 0.2, 6.0, 6.0, 0.0, 0.8],
            vec![-18.0, 1.0, 3.0, 1.0, 4.0, 60.0, 1.0, 0.5],
        ];
        let new_values = [
            [1.0, 1.0, 150.0, 5e3].as_slice(),
            [12.0, 1.0, 80.0, 9e3].as_slice(),
        ];
        let mut project = Project::new();
        let kinds = [DeviceKind::Compressor, DeviceKind::Glue];
        let mut old = Vec::new();
        for (kind, values) in kinds.into_iter().zip(&old_values) {
            old.push(project.add_device(master, kind, values.clone()).unwrap());
        }
        for (n, kind) in kinds.into_iter().enumerate() {
            let values = [&old_values[n], new_values[n]].concat();
            project.add_device(master, kind, values).unwrap();
        }
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let mut midi_map = Vec::new();
        for id in old {
            let threshold = AutomationTarget::Device(id, 0);
            project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
            let points = [(0.0, 0.0), (960.0, 6.0)];
            let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
            let mut lane = AutomationLane::new(AutomationTarget::Device(id, 4));
            lane.envelope = Envelope::new(points.to_vec());
            project.song_mut().master_automation.push(lane);
            midi_map.push(MidiMapping {
                channel: 0,
                controller: 20 + midi_map.len() as u8,
                target: crate::LearnTarget::Device(id, 7),
            });
        }
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = midi_map;
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 39");
        assert_ne!(earlier, text);
        for text in [text, earlier] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let devices = read.devices(master).unwrap();
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!([0, 1].map(|n| devices[n].params.clone()), old_values);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 41 adds 15 values to the multiband compressor: a device of version
    /// 40 keeps its 14 values. The automation of Attack, the modulator of a
    /// threshold and the controller of Output keep their place.
    #[test]
    fn the_multiband_compressor_of_version_40_keeps_its_values_and_its_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = vec![
            300.0, 2e3, -40.0, 6.0, 3.0, -30.0, 2.0, -2.0, -45.0, 12.0, 1.0, 0.002, 0.08, -3.0,
        ];
        let new_values = [
            0.5, 2.0, -45.0, 4.0, 1.0, 1.0, -40.0, 2.0, 0.2, 0.4, -50.0, 3.0, 9.0, -65.0, 0.7,
        ];
        let mut project = Project::new();
        let kind = DeviceKind::Multiband;
        let id = (project.add_device(master, kind, old_values.clone())).unwrap();
        let all = [&old_values[..], &new_values].concat();
        project.add_device(master, kind, all).unwrap();
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let threshold = AutomationTarget::Device(id, 2);
        project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
        let mut lane = AutomationLane::new(AutomationTarget::Device(id, 11));
        let points = [(0.0, 0.01), (960.0, 0.05)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(id, 13),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 40");
        assert_ne!(earlier, text);
        for text in [text, earlier] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let devices = read.devices(master).unwrap();
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!(devices[0].params, old_values);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 42 adds two values to the gate: a gate of version 41 keeps its 6
    /// values. The automation of the range, the modulator of the threshold and
    /// the controller of the release keep their place.
    #[test]
    fn the_gate_of_version_41_keeps_its_values_and_its_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let old_values = vec![-30.0, 6.0, -40.0, 0.002, 0.03, 0.2];
        let mut project = Project::new();
        let id = (project.add_device(master, DeviceKind::Gate, old_values.clone())).unwrap();
        let all = [&old_values[..], &[150.0, 5e3]].concat();
        (project.add_device(master, DeviceKind::Gate, all)).unwrap();
        let lfo = (project.add_device(master, DeviceKind::Lfo, Vec::new())).unwrap();
        let threshold = AutomationTarget::Device(id, 0);
        project.set_modulation(lfo, threshold, Some(0.3)).unwrap();
        let mut lane = AutomationLane::new(AutomationTarget::Device(id, 2));
        let points = [(0.0, -80.0), (960.0, -10.0)];
        let points = points.map(|(tick, value)| AutomationPoint::new(tick, value));
        lane.envelope = Envelope::new(points.to_vec());
        project.song_mut().master_automation.push(lane);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(id, 5),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 41");
        assert_ne!(earlier, text);
        for (text, is_old) in [(text, false), (earlier, true)] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let mut devices = read.devices(master).unwrap().to_vec();
            // Version 56 marks the old gates.
            for gate in &mut devices[..2] {
                assert_eq!(std::mem::take(&mut gate.old_ranges), is_old);
            }
            assert_eq!(devices, project.devices(master).unwrap());
            assert_eq!(devices[0].params, old_values);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
        }
    }

    /// Version 43 adds 11 values to the saturator and 3 to the redux: the devices of
    /// version 42 keep their 4 values and their automation. A saturator whose curve
    /// something moves keeps the range of its 4 curves.
    #[test]
    fn the_saturator_and_the_redux_of_version_42_keep_their_values_and_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let mut project = Project::new();
        let mut add = |kind, params: &[f32]| project.add_device(master, kind, params.to_vec());
        let old_values = [12.0, 3.0, -6.0, 0.6];
        let saturators = [(); 4].map(|()| add(DeviceKind::Saturator, &old_values).unwrap());
        let redux = add(DeviceKind::Redux, &[6.0, 9_000.0, 0.2, 0.7]).unwrap();
        let lfo = add(DeviceKind::Lfo, &[]).unwrap();
        // The curve of the first one, the drive of the second one.
        for (id, index) in saturators.into_iter().zip([1, 0]) {
            let target = AutomationTarget::Device(id, index);
            project.set_modulation(lfo, target, Some(0.3)).unwrap();
        }
        for (id, index, value) in [(saturators[3], 1, 2.0), (redux, 0, 4.0)] {
            let mut lane = AutomationLane::new(AutomationTarget::Device(id, index));
            lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, value)]);
            project.song_mut().master_automation.push(lane);
        }
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::Device(saturators[2], 1),
        }];
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 42");
        assert_ne!(earlier, text);
        for (text, flags) in [(text, [false; 4]), (earlier, [true, false, true, false])] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            assert_eq!(read.midi_map, file.midi_map);
            let read = read.into_project(None).project;
            let device = |id| read.device(id).unwrap();
            assert_eq!(saturators.map(|id| device(id).old_ranges), flags);
            assert!(saturators.iter().all(|id| device(*id).params == old_values));
            assert_eq!(device(redux).params, [6.0, 9_000.0, 0.2, 0.7]);
            assert!(!device(redux).old_ranges);
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
            // The flag stays in the next file.
            let (again, _) = ProjectFile::new(&read, transport(), None);
            let again = ProjectFile::from_text(&again.to_text().unwrap()).unwrap();
            let again = again.into_project(None).project;
            assert_eq!(
                saturators.map(|id| again.device(id).unwrap().old_ranges),
                flags
            );
        }
    }

    /// Version 44 adds 2 values to the filter and to the auto filter: the devices of version 43
    /// keep their values and their automation. A device whose type something moves keeps
    /// the range of its 4 types.
    #[test]
    fn the_filters_of_version_43_keep_their_values_and_controls() {
        use crate::automation::AutomationLane;
        let master = ChannelTarget::Master;
        let mut project = Project::new();
        let mut add = |kind, params: &[f32]| project.add_device(master, kind, params.to_vec());
        let short = [3.0, 700.0, 0.4, 0.8];
        let long = [
            2.0, 700.0, 0.4, 2.0, 4.0, 3.0, 5.0, 90.0, -1.0, 0.02, 0.3, 0.8,
        ];
        let (filter, auto) = (DeviceKind::Filter, DeviceKind::AutoFilter);
        let filters = [(); 3].map(|()| add(filter, &short).unwrap());
        let autos = [(); 3].map(|()| add(auto, &long).unwrap());
        let lfo = add(DeviceKind::Lfo, &[]).unwrap();
        // The type of the first ones, the cutoff of the second ones.
        for [first, second, third] in [filters, autos] {
            for (id, index) in [(first, 0), (second, 1)] {
                let target = AutomationTarget::Device(id, index);
                project.set_modulation(lfo, target, Some(0.3)).unwrap();
            }
            let mut lane = AutomationLane::new(AutomationTarget::Device(third, 0));
            lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, 2.0)]);
            project.song_mut().master_automation.push(lane);
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 43");
        assert_ne!(earlier, text);
        for (text, is_kept) in [(text, false), (earlier, true)] {
            let read = ProjectFile::from_text(&text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            let read = read.into_project(None).project;
            for (ids, params) in [(filters, &short[..]), (autos, &long[..])] {
                let devices = ids.map(|id| read.device(id).unwrap());
                assert_eq!(devices.map(|d| d.old_ranges), [is_kept, false, false]);
                assert!(devices.iter().all(|device| device.params == params));
            }
            let lanes = &read.song().master_automation;
            assert_eq!(lanes, &project.song().master_automation);
            // The flag stays in the next file.
            let (again, _) = ProjectFile::new(&read, transport(), None);
            let again = ProjectFile::from_text(&again.to_text().unwrap()).unwrap();
            let again = again.into_project(None).project;
            assert_eq!(again.device(autos[0]).unwrap().old_ranges, is_kept);
        }
    }

    /// Version 46 adds 4 values to the grain delay and 6 to the filter delay: the devices of
    /// version 45 keep their values and their automation.
    #[test]
    fn the_delays_of_version_45_keep_their_values_and_controls() {
        let short = [2.0, 0.3, 0.1, 9.0, 7.0, 0.5, 0.4];
        let long: [f32; 19] = std::array::from_fn(|n| n as f32 / 20.0);
        assert_short_devices_stay(
            45,
            [
                (DeviceKind::GrainDelay, &short),
                (DeviceKind::FilterDelay, &long),
            ],
        );
    }

    /// Version 48 adds 6 values to beat repeat and 68 to the time shaper: the devices of
    /// version 47 keep their values and their automation.
    #[test]
    fn the_time_effects_of_version_47_keep_their_values_and_controls() {
        let repeat = [1.0, 3.0, 2.0, 7.0, 0.5, 0.25, 1.0, -6.0, 2.0];
        let shaper: [f32; 40] = std::array::from_fn(|n| n as f32 / 40.0);
        assert_short_devices_stay(
            47,
            [
                (DeviceKind::BeatRepeat, &repeat),
                (DeviceKind::TimeShaper, &shaper),
            ],
        );
    }

    /// Version 50 adds 39 values to the vocoder: a vocoder of version 49 keeps its values and its
    /// automation.
    #[test]
    fn the_vocoder_of_version_49_keeps_its_values_and_controls() {
        let values = [2.0, 3.0, 90.0, 9_000.0, 0.3, 0.01, 0.2, 6.0, 0.5];
        assert_short_devices_stay(49, [(DeviceKind::Vocoder, &values)]);
    }

    /// Check that a file of `version` keeps devices with less values than now, and the
    /// automation of their last value.
    fn assert_short_devices_stay<const N: usize>(version: u32, devices: [(DeviceKind, &[f32]); N]) {
        use crate::automation::AutomationLane;
        let mut project = Project::new();
        let ids = devices.map(|(kind, params)| {
            let id = project.add_device(ChannelTarget::Master, kind, params.to_vec());
            (id.unwrap(), params)
        });
        for (id, params) in ids {
            let target = AutomationTarget::Device(id, params.len() - 1);
            let mut lane = AutomationLane::new(target);
            lane.envelope = Envelope::new(vec![AutomationPoint::new(0.0, 0.5)]);
            project.song_mut().master_automation.push(lane);
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let earlier = text.replace(
            &format!("version: {FORMAT_VERSION}"),
            &format!("version: {version}"),
        );
        assert_ne!(earlier, text);
        let read = ProjectFile::from_text(&earlier).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let read = read.into_project(None).project;
        for (id, params) in ids {
            let device = read.device(id).unwrap();
            assert_eq!((&device.params[..], device.old_ranges), (params, false));
        }
        let lanes = &read.song().master_automation;
        assert_eq!(lanes, &project.song().master_automation);
    }

    #[test]
    fn folded_lanes_round_trip_and_version_29_files_show_their_lanes() {
        use crate::automation::AutomationLane;
        let lane = || vec![AutomationLane::new(AutomationTarget::Volume)];
        let mut project = Project::new();
        let track = project.add_track("track");
        let ret = project.add_return("return");
        let owners = [
            AutomationOwner::Track(track),
            AutomationOwner::Return(ret),
            AutomationOwner::Master,
        ];
        for owner in owners {
            *project.lanes_mut(owner).unwrap() = lane();
        }
        let text = |project: &Project| {
            let (file, _) = ProjectFile::new(project, transport(), None);
            file.to_text().unwrap()
        };
        let load = |text: &str| {
            let read = ProjectFile::from_text(text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            read.into_project(None).project
        };

        // A version 29 file has no folds: all lanes show.
        let old = text(&project).replace(&format!("version: {FORMAT_VERSION}"), "version: 29");
        assert!(!old.contains("lanes_folded"), "{old}");
        let old = load(&old);
        for owner in owners {
            assert!(!old.lanes_folded(owner), "{owner}");
            assert_eq!(old.lanes(owner).unwrap().len(), 1, "{owner}");
        }

        // Each channel keeps its own fold, and its lanes.
        for owner in owners {
            let mut folded = project.clone();
            assert!(folded.set_lanes_folded(owner, true));
            let read = load(&text(&folded));
            for other in owners {
                assert_eq!(read.lanes_folded(other), other == owner, "{owner} {other}");
                assert_eq!(read.lanes(other), project.lanes(other), "{other}");
            }
        }
        assert!(!project.set_lanes_folded(AutomationOwner::Slot(track, 0), true));

        // A copy of the track keeps the fold with the lanes. A preset has no lanes.
        project.set_lanes_folded(owners[0], true);
        let copy = project.duplicate_track(track).unwrap();
        assert!(project.lanes_folded(AutomationOwner::Track(copy)));
        let preset = project.track_preset(track).unwrap();
        assert!(!preset.tracks()[0].lanes_folded);
    }

    #[test]
    fn scene_lengths_round_trip_and_version_26_files_have_the_longest_clip() {
        let mut project = Project::new();
        project.add_scene("set");
        project.add_scene("auto");
        project.scene_mut(0).unwrap().bars = Some(8);
        let track = project.add_midi_track("bass", None);
        let clip =
            |bars: f64| SlotClip::Midi(Arc::new(MidiClip::new(vec![], bars * 3_840.0, true)));
        for (scene, bars) in [(0, 2.0), (1, 2.0)] {
            let slot = SlotModel {
                mode: LaunchMode::Trigger,
                ..SlotModel::new("loop", None, clip(bars))
            };
            project.set_slot(track, scene, Some(slot)).unwrap();
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let bars = |p: &Project| -> Vec<_> { p.scenes().iter().map(|s| s.bars).collect() };
        assert_eq!(bars(&loaded.project), [Some(8), None]);

        // A version 26 file has no lengths, and its clips keep their launch mode.
        project.scene_mut(0).unwrap().bars = None;
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 26");
        assert!(!text.contains("bars"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let old = read.into_project(None).project;
        assert_eq!(bars(&old), [None, None]);
        let length = |scene: usize| {
            let clip = old.slot(track, scene).unwrap().clip.midi().unwrap();
            old.scenes()[scene].length_bars(std::iter::once(clip.length() / 3_840.0))
        };
        assert_eq!((length(0), length(1)), (2, 2));
        assert_eq!(old.slot(track, 0).unwrap().mode, LaunchMode::Trigger);
    }

    /// Phase 143: a MIDI connection and a key mapping of a send. A version 28
    /// file has none and keeps its other connections.
    #[test]
    fn send_mappings_round_trip_and_version_28_files_keep_their_mappings() {
        let mut project = Project::new();
        let track = project.add_track("keys");
        let ret = project.add_return("Reverb");
        let mapping = |controller, target| MidiMapping {
            channel: 0,
            controller,
            target,
        };
        let volume = mapping(7, crate::LearnTarget::Volume(ChannelTarget::Track(track)));
        let send = crate::LearnTarget::Send(track, ret);
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![volume, mapping(20, send)];
        file.key_map = vec![KeyMapping {
            key: "Q".into(),
            target: send,
        }];
        let loaded = ProjectFile::from_text(&file.to_text().unwrap()).unwrap();
        assert_eq!(loaded.midi_map, file.midi_map);
        assert_eq!(loaded.key_map, file.key_map);

        (file.midi_map, file.key_map) = (vec![volume], Vec::new());
        let old =
            (file.to_text().unwrap()).replace(&format!("version: {FORMAT_VERSION}"), "version: 28");
        assert!(old.contains("version: 28"), "{old}");
        let loaded = ProjectFile::from_text(&old).unwrap();
        assert_eq!(loaded.version, FORMAT_VERSION);
        assert_eq!(loaded.midi_map, [volume]);
    }

    #[test]
    fn scene_repeats_round_trip_and_version_27_files_play_each_line_one_time() {
        let mut project = Project::new();
        project.add_scene("Verse");
        project.add_scene("Outro");
        project.scene_mut(0).unwrap().repeats = 2;
        let repeats = |p: &Project| -> Vec<_> { p.scenes().iter().map(|s| s.repeats).collect() };
        let text = |p: &Project| {
            let (file, _) = ProjectFile::new(p, transport(), None);
            file.to_text().unwrap()
        };
        let load = |text: &str| {
            let read = ProjectFile::from_text(text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            read.into_project(None).project
        };
        assert_eq!(repeats(&load(&text(&project))), [2, 1]);

        project.scene_mut(0).unwrap().repeats = 1;
        let old = text(&project).replace(&format!("version: {FORMAT_VERSION}"), "version: 27");
        assert!(!old.contains("repeats"), "{old}");
        assert_eq!(repeats(&load(&old)), [1, 1]);

        // An edited file with a wrong value.
        project.scene_mut(0).unwrap().repeats = 0;
        assert_eq!(load(&text(&project)).scenes()[0].repeat_count(), 1);
        project.scene_mut(0).unwrap().repeats = 9_999;
        let most = load(&text(&project)).scenes()[0].repeat_count();
        assert_eq!(most, crate::session::MAX_LINE_REPEATS);
    }

    #[test]
    fn version_24_keeps_the_new_effects_and_version_23_files_open() {
        let mut project = Project::new();
        let track = project.add_track("drums");
        let target = ChannelTarget::Track(track);
        for kind in [DeviceKind::Clipper, DeviceKind::TimeShaper] {
            project.add_device(target, kind, vec![0.5, 1.0]).unwrap();
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        assert!(
            text.contains(&format!("version: {FORMAT_VERSION}")),
            "{text}"
        );
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let devices = |project: &Project| project.devices(target).unwrap().to_vec();
        assert_eq!(devices(&loaded.project), devices(&project));

        // A version 23 file has none of them and opens without a change.
        let mut old = Project::new();
        let track = old.add_track("drums");
        let target = ChannelTarget::Track(track);
        old.add_device(target, DeviceKind::Saturator, vec![6.0]);
        let (file, _) = ProjectFile::new(&old, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 23");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None).project;
        assert_eq!(loaded.devices(target), old.devices(target));
    }

    #[test]
    fn note_offsets_round_trip_and_version_24_notes_have_none() {
        use sounder_core::midi::NoteOffsets;
        let plain = Note::new(0.0, 240.0, 36, 100);
        let changed = Note {
            start: 480.0,
            offsets: NoteOffsets {
                pitch: -12,
                pan: 0,
                decay: 50,
            },
            ..plain
        };
        let project = |notes: Vec<Note>| {
            let mut project = Project::new();
            let track = project.add_midi_track("drums", None);
            let clip = Arc::new(MidiClip::new(notes, 960.0, true));
            let id = project.new_clip_id();
            project.insert_clip(
                track,
                TimelineClip {
                    color: None,
                    id,
                    name: "beat".into(),
                    file: None,
                    content: TimelineContent::Midi(MidiArrangementClip {
                        clip,
                        start: 0.0,
                        length: 960.0,
                        offset: 0.0,
                    }),
                    envelopes: Vec::new(),
                },
            );
            project
        };
        let notes = |project: &Project| match &project.tracks()[0].clips[0].content {
            TimelineContent::Midi(clip) => clip.clip.notes().to_vec(),
            TimelineContent::Audio(_) => Vec::new(),
        };
        let (file, _) = ProjectFile::new(&project(vec![plain, changed]), transport(), None);
        let text = file.to_text().unwrap();
        assert_eq!(text.matches("offsets").count(), 1, "{text}");
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        assert_eq!(notes(&loaded.project), [plain, changed]);

        // A version 24 file has no offsets: each note plays as its pad.
        let (file, _) = ProjectFile::new(&project(vec![plain]), transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 24");
        assert!(!text.contains("offsets"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        assert_eq!(notes(&read.into_project(None).project), [plain]);
    }

    #[test]
    fn pad_mutes_round_trip_and_version_25_pads_all_play() {
        let project = |params: Vec<f32>| {
            let mut project = Project::new();
            let instrument = InstrumentModel {
                kind: InstrumentKind::Drums,
                params,
                samples: Vec::new(),
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            };
            let track = project.add_midi_track("drums", Some(instrument));
            // The original of a frozen track gets the new values too.
            let original = project.track(track).unwrap().clone();
            project.set_frozen_original(original);
            project
        };
        let load = |params: Vec<f32>, version: u32| {
            let (file, _) = ProjectFile::new(&project(params), transport(), None);
            let text = file.to_text().unwrap().replace(
                &format!("version: {FORMAT_VERSION}"),
                &format!("version: {version}"),
            );
            let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
            let of = |t: &TrackModel| t.instrument.as_ref().unwrap().params.clone();
            let track = of(&loaded.project.tracks()[0]);
            assert_eq!(track, of(&loaded.project.frozen_originals()[0]));
            track
        };
        let mut values = vec![0.5; DRUM_PARAMS_25];
        let mut expected = values.clone();
        expected.extend([0.0; 32]);
        expected.extend([1.0, 0.0, 0.1].repeat(16));
        assert_eq!(load(values.clone(), 25), expected);
        // Version 26 and later keep the mute of pad 1 and the solo of pad 16.
        values.extend([0.0; 32]);
        values[DRUM_PARAMS_25] = 1.0;
        values[DRUM_PARAMS_25 + 31] = 1.0;
        // Phase 163: a version 30 file plays each sample to its end, with no
        // pitch envelope.
        let mut expected = values.clone();
        expected.extend([1.0, 0.0, 0.1].repeat(16));
        assert_eq!(load(values, 30), expected);
        // The new version keeps the end of pad 1.
        expected[DRUM_PARAMS_30] = 0.25;
        assert_eq!(load(expected.clone(), FORMAT_VERSION), expected);
    }

    /// F-2: the selection of a MIDI track armed it before phase 130.
    #[test]
    fn a_version_24_file_drops_the_arm_of_its_midi_tracks() {
        let mut project = Project::new();
        let midi = project.add_midi_track("Chords", None);
        let audio = project.add_track("Vocal");
        for id in [midi, audio] {
            project.track_mut(id).unwrap().armed = true;
        }
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let armed = |text: &str| -> Vec<bool> {
            let project = ProjectFile::from_text(text)
                .unwrap()
                .into_project(None)
                .project;
            project.tracks().iter().map(|t| t.armed).collect()
        };
        assert_eq!(armed(&text), [true, true], "a new file keeps each arm");
        let version = |n: u32| {
            text.replace(
                &format!("version: {FORMAT_VERSION}"),
                &format!("version: {n}"),
            )
        };
        assert_eq!(armed(&version(24)), [false, true]);
        assert_eq!(armed(&version(3)), [false, true]);
    }

    #[test]
    fn recipe_tables_keep_the_recipe_and_version_22_tables_keep_their_samples() {
        use sounder_core::wave::{Recipe, TableData, WavePatch};
        let recipe = Recipe::Formula {
            text: "sin(2*pi*x) * (1 - y) + (2*x - 1) * y".into(),
            frames: 64,
        };
        let made = Arc::new(TableData::from_recipe("Growl", recipe).unwrap());
        let own = Arc::new(TableData::new("Own", made.samples().to_vec()).unwrap());
        let synth = |table: &Arc<TableData>| InstrumentModel {
            kind: InstrumentKind::Synth2,
            params: Vec::new(),
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: WavePatch {
                tables: [Some(Arc::clone(table)), None, None],
                ..WavePatch::default()
            },
            route: Default::default(),
            patch: None,
            compare: None,
        };
        let mut project = Project::new();
        let ids = [
            project.add_midi_track("a", Some(synth(&made))),
            project.add_midi_track("b", Some(synth(&made))),
            project.add_midi_track("c", Some(synth(&own))),
        ];
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        // Two recipes and one table of 64 frames as Base64 text.
        assert!(text.len() < 750_000, "{} bytes", text.len());
        assert_eq!(text.matches("recipe: Some((").count(), 2, "{text:.2000}");
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let table = |id| {
            let track = loaded.project.track(id).unwrap();
            Arc::clone(
                track.instrument.as_ref().unwrap().waves.tables[0]
                    .as_ref()
                    .unwrap(),
            )
        };
        assert_eq!(*table(ids[0]), *made);
        assert_eq!(table(ids[0]).samples(), made.samples());
        // Equal tables of the file share one copy after the load.
        assert!(Arc::ptr_eq(&table(ids[0]), &table(ids[1])));
        assert_eq!(*table(ids[2]), *own);

        // A version 22 file has tables with samples: they load as before.
        let mut old = Project::new();
        let id = old.add_midi_track("old", Some(synth(&own)));
        let (file, _) = ProjectFile::new(&old, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 22");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        let track = loaded.project.track(id).unwrap();
        let table = track.instrument.as_ref().unwrap().waves.tables[0]
            .as_ref()
            .unwrap();
        assert_eq!(**table, *own);
        assert!(table.recipe().is_none());
    }

    #[test]
    fn modulator_targets_round_trip_and_version_11_devices_have_none() {
        let mut project = Project::new();
        let track = project.add_track("t");
        let eq = project
            .add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0; 4])
            .unwrap();
        let lfo = project
            .add_device(ChannelTarget::Track(track), DeviceKind::Lfo, vec![0.0; 5])
            .unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Device(eq, 1), Some(0.25))
            .unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Volume, Some(-3.0))
            .unwrap();
        assert!(
            project
                .set_modulation(eq, AutomationTarget::Volume, Some(0.5))
                .is_err(),
            "an EQ is not a modulator"
        );
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let read = ProjectFile::from_text(&text).unwrap().into_project(None);
        let model = read.project.device(lfo).unwrap();
        assert_eq!(
            model.modulation,
            vec![
                crate::device::ModulationTarget::new(AutomationTarget::Device(eq, 1), 0.25),
                crate::device::ModulationTarget::new(AutomationTarget::Volume, -1.0),
            ]
        );

        // A version 11 file has no modulation fields: the devices get no targets.
        let mut plain = Project::new();
        let track = plain.add_track("t");
        plain.add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0; 4]);
        let (file, _) = ProjectFile::new(&plain, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 11");
        assert!(!text.contains("modulation"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        let devices = &loaded.project.tracks()[0].devices;
        assert!(devices[0].modulation.is_empty());
    }

    /// LS-15: the notes and the last edits are in the file. A version 37 file has none, and
    /// a file without them has the same text as before.
    #[test]
    fn notes_round_trip_and_version_37_files_have_none() {
        let mut project = Project::new();
        let track = project.add_track("Bass");
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        let plain = file.to_text().unwrap();
        assert!(!plain.contains("notes:") && !plain.contains("last_edits"));
        let old = plain.replace(&format!("version: {FORMAT_VERSION}"), "version: 37");
        assert_ne!(old, plain);
        let read = ProjectFile::from_text(&old).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        assert!(loaded.notes.is_empty() && loaded.last_edits.is_none());

        let note = ProjectNote {
            id: 1,
            text: "хэт \"inf\" слишком громко, NaN \\".into(),
            done: false,
            position: Some(122_880.0),
            track: Some(track),
            time: 1_766_617_800,
            by_agent: true,
        };
        let done = ProjectNote {
            id: 2,
            done: true,
            position: None,
            track: None,
            by_agent: false,
            ..note.clone()
        };
        file.notes = vec![note, done];
        file.last_edits = Some(LastEdits {
            time: 1_766_617_800,
            names: vec!["Quantize clip Amen".into(), "Move clip".into()],
        });
        let read = ProjectFile::from_text(&file.to_text().unwrap()).unwrap();
        assert_eq!(read, file);
        let loaded = read.into_project(None);
        assert_eq!(loaded.notes, file.notes);
        assert_eq!(loaded.last_edits, file.last_edits);
    }

    /// RP-9: the marks of the modulators are in the file. A version 36 file gets
    /// them in the order of the chain, also in racks, returns and the master.
    #[test]
    fn modulator_marks_round_trip_and_version_36_files_get_them_in_order() {
        let mut project = Project::new();
        let track = ChannelTarget::Track(project.add_track("t"));
        let ret = ChannelTarget::Return(project.add_return("r"));
        let mut ids = Vec::new();
        for kind in [DeviceKind::Lfo, DeviceKind::Lfo, DeviceKind::StepModulator] {
            ids.push(project.add_device(track, kind, vec![0.0; 4]).unwrap());
        }
        project
            .group_device(ids[0], DeviceKind::AudioRack, Vec::new())
            .unwrap();
        for channel in [ret, ChannelTarget::Master] {
            ids.push(
                project
                    .add_device(channel, DeviceKind::Lfo, Vec::new())
                    .unwrap(),
            );
        }
        let names = |project: &Project, ids: &[crate::DeviceId]| -> Vec<String> {
            let name = |id: &crate::DeviceId| project.device(*id).unwrap().name().into_owned();
            ids.iter().map(name).collect()
        };
        let load = |text: &str| {
            let read = ProjectFile::from_text(text).unwrap();
            assert_eq!(read.version, FORMAT_VERSION);
            read.into_project(None).project
        };
        project.remove_device(ids[2]);
        ids.remove(2);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let read = load(&file.to_text().unwrap());
        assert_eq!(names(&read, &ids), ["LFO 1", "LFO 2", "LFO 1", "LFO 1"]);
        for id in &ids {
            assert_eq!(read.device(*id), project.device(*id));
        }

        // The old file has no marks. The chain comes before the racks, as the old names did.
        let mut old = file;
        visit_file_devices(&mut old, &mut |device| device.modulator = None);
        let text = old
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 36");
        assert!(!text.contains("modulator:"), "{text}");
        let read = load(&text);
        assert_eq!(names(&read, &ids), ["LFO 2", "LFO 1", "LFO 1", "LFO 1"]);
        let colors = [ids[0], ids[1]].map(|id| read.device(id).unwrap().modulator.unwrap().color);
        assert_eq!(colors, [1, 0]);

        // Two equal marks in a damaged file: the older device keeps its mark.
        let mut twins = ProjectFile::new(&project, transport(), None).0;
        let mark = project.device(ids[0]).unwrap().modulator;
        visit_file_devices(&mut twins, &mut |device| {
            device.modulator = device.modulator.and(mark);
        });
        let read = load(&twins.to_text().unwrap());
        assert_eq!(names(&read, &ids[..2]), ["LFO 1", "LFO 2"]);
    }

    #[test]
    fn version_7_audio_clips_get_seam_fade_and_tones() {
        let mut project = Project::new();
        let track = project.add_track("t");
        let mut audio = AudioTimelineClip::new(audio_clip(48_000, 0.0));
        audio.warp = Some(100.0);
        audio.clip.params.seam_fade = 0;
        let clip = TimelineClip {
            color: None,
            id: project.new_clip_id(),
            name: "a".into(),
            file: Some(PathBuf::from("/a.wav")),
            content: TimelineContent::Audio(audio),
            envelopes: Vec::new(),
        };
        project.insert_clip(track, clip);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 7");
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let TimelineContent::Audio(read) = &loaded.project.track(track).unwrap().clips[0].content
        else {
            panic!()
        };
        assert_eq!(read.warp_mode, WarpMode::Tones);
        assert_eq!(read.clip.params.seam_fade, 176);
    }

    #[test]
    fn version_9_file_gets_version_10_defaults() {
        let mut project = Project::new();
        let track = project.add_midi_track("keys", None);
        project.add_scene("one");
        project.set_slot(
            track,
            0,
            Some(SlotModel::new(
                "clip",
                None,
                SlotClip::Midi(Arc::new(midi_clip())),
            )),
        );
        let (file, _) = ProjectFile::new(&project, transport(), None);
        // A file of version 9 has none of the new fields.
        let text = file
            .to_text()
            .unwrap()
            .replace(&format!("version: {FORMAT_VERSION}"), "version: 9")
            .replace(", muted: true", "")
            .replace(", velocity_range: -20", "")
            .replace(", release_velocity: 30", "")
            .replace(", loop_start: 960.0)", ")");
        assert!(!text.contains("muted"), "{text}");
        let read = ProjectFile::from_text(&text).unwrap();
        assert_eq!(read.version, FORMAT_VERSION);
        let loaded = read.into_project(None);
        let midi = loaded
            .project
            .slot(track, 0)
            .and_then(|s| s.clip.midi())
            .unwrap();
        assert_eq!(midi.loop_start(), 0.0);
        assert!(
            midi.notes()
                .iter()
                .all(|n| !n.muted && n.velocity_range == 0)
        );
        assert!(
            midi.notes()
                .iter()
                .all(|n| n.release_velocity == crate::DEFAULT_RELEASE)
        );
        assert_eq!(loaded.project.song().scale, None);
    }

    #[test]
    fn newer_version_and_other_format_give_errors() {
        let (file, _) = ProjectFile::new(&Project::new(), transport(), None);
        let text = file.to_text().unwrap();
        let newer = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 99");
        assert!(matches!(
            ProjectFile::from_text(&newer),
            Err(ProjectFileError::Version { found: 99, .. })
        ));
        let other = text.replace(FORMAT_NAME, "other");
        assert!(matches!(
            ProjectFile::from_text(&other),
            Err(ProjectFileError::Format)
        ));
        assert!(matches!(
            ProjectFile::from_text("not ron"),
            Err(ProjectFileError::Parse(_))
        ));
    }

    #[test]
    fn unknown_fields_are_ignored_and_missing_fields_get_defaults() {
        let text = format!(
            r#"(format: "{FORMAT_NAME}", version: 1, future_field: 3,
                transport: (tempo: 90.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: true, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [(id: 5, name: "a", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false))])"#
        );
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        assert_eq!(loaded.transport.tempo, 90.0);
        assert_eq!(loaded.project.tracks()[0].id, TrackId(5));
        assert!(loaded.files.is_empty());
    }

    #[test]
    fn version_3_midi_out_becomes_output_route() {
        let text = format!(
            r#"(format: "{FORMAT_NAME}", version: 3,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 1, name: "out", midi: true, midi_out: true,
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                    (id: 2, name: "quiet", midi: true,
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
        );
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let project = loaded.project;
        assert_eq!(
            project.track(TrackId(1)).unwrap().midi_output,
            Some(MidiOutputRoute::default())
        );
        assert_eq!(project.track(TrackId(2)).unwrap().midi_output, None);
        assert_eq!(project.track(TrackId(2)).unwrap().monitor, Monitor::Auto);
        assert!(loaded.midi_map.is_empty());
    }

    #[test]
    fn routes_and_midi_map_round_trip() {
        let mut project = Project::new();
        let id = project.add_midi_track("keys", None);
        let track = project.track_mut(id).unwrap();
        track.midi_input = MidiInputRoute {
            port: Some("Keyboard".into()),
            channel: Some(9),
            mpe: false,
            track: None,
        };
        track.monitor = Monitor::In;
        track.midi_output = Some(MidiOutputRoute {
            port: Some("Synth".into()),
            channel: 3,
            mpe: false,
        });
        let (mut file, _) = ProjectFile::new(&project, transport(), None);
        file.midi_map = vec![MidiMapping {
            channel: 0,
            controller: 20,
            target: crate::LearnTarget::LaunchScene(2),
        }];
        file.key_map = vec![KeyMapping {
            key: "Q".into(),
            target: crate::LearnTarget::LaunchSlot(id, 1),
        }];
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let track = loaded.project.track(id).unwrap();
        assert_eq!(track.midi_input.channel, Some(9));
        assert_eq!(track.monitor, Monitor::In);
        assert_eq!(track.midi_output.as_ref().unwrap().channel, 3);
        assert_eq!(loaded.midi_map, file.midi_map);
        assert_eq!(loaded.key_map, file.key_map);
    }

    #[test]
    fn record_settings_of_the_song_are_saved() {
        let mut project = Project::new();
        project.song_mut().last_pass_only = true;
        project.song_mut().captures = 7;
        project.song_mut().collapsed = vec![
            crate::song::CollapsedBox::Device(DeviceId(4)),
            crate::song::CollapsedBox::Instrument(TrackId(2)),
        ];
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        assert!(loaded.project.song().last_pass_only);
        assert_eq!(loaded.project.song().captures, 7);
        assert_eq!(loaded.project.song().collapsed, project.song().collapsed);
        // The defaults are not written.
        let (file, _) = ProjectFile::new(&Project::new(), transport(), None);
        let text = file.to_text().unwrap();
        assert!(!text.contains("last_pass_only") && !text.contains("captures"));
        assert!(!text.contains("collapsed"));
    }

    #[test]
    fn version_1_track_with_instrument_becomes_midi_track() {
        let text = format!(
            r#"(format: "{FORMAT_NAME}", version: 1,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 1, name: "audio", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                    (id: 2, name: "synth", instrument: Some((kind: Synth, params: [])),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
        );
        let file = ProjectFile::from_text(&text).unwrap();
        assert_eq!(file.version, FORMAT_VERSION);
        let project = file.into_project(None).project;
        assert!(!project.track(TrackId(1)).unwrap().is_midi());
        assert!(project.track(TrackId(2)).unwrap().is_midi());
        let zero = text.replace("version: 1", "version: 0");
        assert!(matches!(
            ProjectFile::from_text(&zero),
            Err(ProjectFileError::Version { found: 0, .. })
        ));
    }

    #[test]
    fn version_4_sampler_sample_moves_to_sample_list() {
        let text = format!(
            r#"(format: "{FORMAT_NAME}", version: 4,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                tracks: [
                    (id: 2, name: "sampler", midi: true,
                        instrument: Some((kind: Sampler, params: [], sample: Some("/s/hit.wav"))),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#
        );
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        assert_eq!(
            loaded.samples,
            [(TrackId(2), 0, PathBuf::from("/s/hit.wav"))]
        );
        let instrument = loaded
            .project
            .track(TrackId(2))
            .unwrap()
            .instrument
            .clone()
            .unwrap();
        assert_eq!(
            instrument.sample(0).and_then(|s| s.file.clone()),
            Some(PathBuf::from("/s/hit.wav"))
        );
    }

    #[test]
    fn midi_track_without_instrument_and_color_survive_save_and_load() {
        let mut project = Project::new();
        let track = project.add_midi_track("notes", None);
        project.track_mut(track).unwrap().color = Some(3);
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text).unwrap().into_project(None);
        let track = loaded.project.track(track).unwrap();
        assert!(track.is_midi());
        assert!(track.instrument.is_none());
        assert_eq!(track.color, Some(3));
    }

    #[test]
    fn version_5_pad_output_to_return_becomes_pad_chain() {
        // Pad 2 (index 1) played to return track 1, which has an EQ (device 4).
        let mut params = vec![0.0; 16 * PAD_PARAMS + 1];
        params[PAD_PARAMS + PAD_OUTPUT] = 1.0;
        let params: Vec<String> = params.iter().map(|v| format!("{v:?}")).collect();
        let text = format!(
            r#"(format: "{FORMAT_NAME}", version: 5,
                transport: (tempo: 120.0, numerator: 4, denominator: 4, loop_start: 0.0,
                    loop_end: 3840.0, loop_enabled: false, metronome: false, launch_quantization: Bar),
                master: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                returns: [(id: 1, name: "FX", channel: (volume: 1.0, pan: 0.0, mute: false, solo: false),
                    devices: [(id: 4, kind: Eq, params: [], bypass: false)])],
                tracks: [
                    (id: 2, name: "drums", midi: true,
                        instrument: Some((kind: Drums, params: [{}])),
                        channel: (volume: 1.0, pan: 0.0, mute: false, solo: false)),
                ])"#,
            params.join(", ")
        );
        let project = ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None)
            .project;
        let instrument = project
            .track(TrackId(2))
            .unwrap()
            .instrument
            .as_ref()
            .unwrap();
        assert_eq!(instrument.params[PAD_PARAMS + PAD_OUTPUT], 1.0);
        let chain = instrument.pad_chain(1);
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].kind, DeviceKind::Eq);
        // The copy has a new ID, and the return track keeps its EQ.
        assert_eq!(chain[0].id, DeviceId(5));
        assert_eq!(project.device(DeviceId(4)).unwrap().kind, DeviceKind::Eq);
        assert!(instrument.pad_chain(0).is_empty());
    }

    #[test]
    fn racks_and_pad_chains_survive_save_and_load() {
        use crate::rack::{ChainInstrument, MacroMap, MacroTarget, RackChain, RackModel, Zone};
        let mut project = Project::new();
        let track = project.add_audio_track(
            "audio",
            None,
            ClipModel {
                source: ClipSource::placeholder(48_000),
                sample_rate: 48_000,
                params: ClipParams::full(48_000, 0.0, 48_000.0),
            },
        );
        let rack = project
            .add_device(
                ChannelTarget::Track(track),
                DeviceKind::AudioRack,
                vec![0.5],
            )
            .unwrap();
        let eq = project
            .insert_device_model(
                crate::ChainRef::Channel(ChannelTarget::Track(track)),
                None,
                DeviceModel {
                    old_ranges: false,
                    modulation: Vec::new(),
                    modulator: None,
                    sidechain: None,
                    id: DeviceId(0),
                    kind: DeviceKind::Eq,
                    params: vec![1.0],
                    bypass: true,
                    plugin: None,
                    rack: None,
                    impulse: None,
                    patch: None,
                },
            )
            .unwrap();
        // Move the EQ into a chain of the rack.
        let eq_model = project.remove_device(eq).unwrap();
        project
            .device_mut(rack)
            .unwrap()
            .rack
            .as_mut()
            .unwrap()
            .chains = vec![RackChain::new("a")];
        let inner = project
            .insert_device_model(crate::ChainRef::Rack(rack, 0), None, eq_model)
            .unwrap();
        project
            .rack_mut(crate::RackOwner::Device(rack))
            .unwrap()
            .maps
            .push(MacroMap {
                index: 1,
                target: MacroTarget::Device(inner, 0),
                min: 2.0,
                max: 3.0,
            });
        let mut chain = RackChain::new("synth");
        chain.instrument = Some(ChainInstrument {
            kind: InstrumentKind::Synth,
            params: vec![0.1, 0.2],
            plugin: None,
            id: Some(DeviceId(77)),
            sample: Some(3),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        });
        chain.keys = Zone { low: 10, high: 20 };
        let synth = project.add_midi_track(
            "rack",
            Some(InstrumentModel {
                kind: InstrumentKind::Rack,
                params: vec![0.0; 10],
                samples: Vec::new(),
                plugin: None,
                rack: Some(Box::new(RackModel {
                    chains: vec![chain],
                    ..RackModel::default()
                })),
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        let (file, _) = ProjectFile::new(&project, transport(), None);
        let text = file.to_text().unwrap();
        let loaded = ProjectFile::from_text(&text)
            .unwrap()
            .into_project(None)
            .project;
        assert_eq!(
            loaded.device(rack).unwrap().rack,
            project.device(rack).unwrap().rack
        );
        assert!(loaded.device(inner).unwrap().bypass);
        assert_eq!(
            loaded
                .track(synth)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .rack,
            project
                .track(synth)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .rack
        );
        // A new device gets an ID after the IDs in the racks.
        let mut loaded = loaded;
        let next = loaded
            .add_device(ChannelTarget::Master, DeviceKind::Eq, vec![])
            .unwrap();
        assert!(next.0 > inner.0);
        // D34: the ID of a chain plugin instrument counts too.
        assert!(next.0 > 77, "{next} takes the ID of a chain instrument");
    }

    #[test]
    fn write_atomic_replaces_file_and_leaves_no_temp_file() {
        let dir = sounder_test_dir::TestDir::new("atomic");
        let path = dir.join("song.sounder");
        write_atomic(&path, "one").unwrap();
        write_atomic(&path, "two").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "two");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert!(write_atomic(&dir.join("missing/x.sounder"), "x").is_err());
    }
}
