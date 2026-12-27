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
mod tests;
