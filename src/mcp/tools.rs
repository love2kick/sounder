//! The tools of the MCP server: names, descriptions and input types.
//!
//! The input types make the JSON schemas that agents see. Their doc comments
//! are the descriptions of the fields. Times in tools are in beats (quarter
//! notes) from the clip start or the song start. Track, device and clip
//! numbers are the numbers that `project_info` gives. Scene numbers start at 1.

use std::sync::Arc;

use rmcp::handler::server::common::schema_for_type;
use rmcp::model::Tool;
use schemars::JsonSchema;
use serde::Deserialize;

/// The most notes in one call of `notes_write`.
pub const MAX_NOTES: usize = 1_000;

/// The longest render in seconds.
pub const MAX_RENDER_SECONDS: f64 = 600.0;

/// The most session clips in one render.
pub const MAX_RENDER_CLIPS: usize = 64;

/// No input.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

/// A file path.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathArgs {
    /// The path. A relative path is in the project folder (or the agent folder of a new project).
    pub path: String,
}

/// The input of `project_save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    /// The new path of the project file (`.sounder`). Leave it out to save to the current file.
    pub path: Option<String>,
}

/// Play or stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PlayAction {
    /// Play the arrangement from the song position. The clips of the Session grid stop.
    Play,
    /// Stop.
    Stop,
}

/// The input of `transport`. Each field is optional: only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TransportArgs {
    /// Play or stop.
    pub action: Option<PlayAction>,
    /// The tempo in BPM (20 to 999).
    pub tempo: Option<f64>,
    /// The time signature, for example `4/4` or `6/8`.
    pub signature: Option<String>,
    /// Go to the start of this bar (1 is the first bar).
    pub bar: Option<u64>,
    /// The first bar of the loop.
    pub loop_start_bar: Option<u64>,
    /// The length of the loop in bars.
    pub loop_bars: Option<u64>,
    /// Turn the loop on or off.
    pub loop_enabled: Option<bool>,
    /// Turn the metronome on or off.
    pub metronome: Option<bool>,
}

/// The kind of a new track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    /// An audio track.
    Audio,
    /// A MIDI track with an instrument.
    Midi,
}

/// The input of `track_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackAddArgs {
    /// The kind of the track.
    pub kind: TrackKind,
    /// The instrument of a MIDI track: `synth` (the default), `classic`, `sampler`, `drums`,
    /// `rack`, `external` (a hardware synth on a MIDI port and an audio input), or a browser
    /// key such as `plugin:org.sounder.mono`.
    pub instrument: Option<String>,
    /// The name of the track.
    pub name: Option<String>,
    /// The track number that the new track goes next to, in the same group. On a group
    /// track it becomes the last track of the group. Without it, the track goes to the end.
    pub after: Option<u32>,
    /// With `after`: `false` puts the track after the group, in no group. The default is `true`.
    pub in_group: Option<bool>,
}

/// A track.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackArgs {
    /// The track number.
    pub track: u32,
}

/// The input of `track_preset_save`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackPresetSaveArgs {
    /// The track number.
    pub track: u32,
    /// The name of the preset. A user preset with the same name is replaced.
    pub name: String,
}

/// The input of `track_preset_load`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackPresetLoadArgs {
    /// The key of the track preset from `browser_search` (category `tracks`).
    pub key: String,
    /// The track number that the new track goes next to, in the same group. On a group
    /// track it becomes the last track of the group. Without it, the track goes to the end.
    pub after: Option<u32>,
}

/// The input of `bounce_range`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BounceRangeArgs {
    /// The track numbers.
    pub tracks: Vec<u32>,
    /// The range: bars, for example `5-8`, or `loop`.
    pub range: String,
    /// `true` puts the audio in the place of the clips of the range. `false`
    /// (the default) does not change the source, and the new track is muted.
    pub in_place: Option<bool>,
    /// Keep the note ends, the reverb and the delay after the range, at most
    /// 10 seconds (default `true`).
    pub tail: Option<bool>,
}

/// The input of `track_set`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackSetArgs {
    /// The track number.
    pub track: u32,
    /// The new name.
    pub name: Option<String>,
    /// Mute the track (or the drum pad).
    pub mute: Option<bool>,
    /// Solo the track (or the drum pad: then only the pads with a solo play).
    pub solo: Option<bool>,
    /// `mute` and `solo` are for this pad of the drum machine of the track (1 to 16),
    /// not for the track. Exports and renders follow them. No other field with it.
    pub pad: Option<usize>,
    /// Arm the track for recording.
    pub arm: Option<bool>,
    /// The volume in dB (-70 to 6).
    pub volume_db: Option<f32>,
    /// The pan from -1 (left) to 1 (right).
    pub pan: Option<f32>,
}

/// A clip: a timeline clip (`clip`) or a session slot (`track` and `scene`).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
}

/// The input of `clip_create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipCreateArgs {
    /// The MIDI track.
    pub track: u32,
    /// Put the clip in the session slot of this scene (1 is the first scene).
    pub scene: Option<usize>,
    /// Put the clip on the timeline at the start of this bar (1 is the first bar).
    pub bar: Option<u64>,
    /// The length in bars. The default is the length of the scene for a slot
    /// (4 for an empty scene), and 1 on the timeline.
    pub bars: Option<f64>,
    /// The name of the clip.
    pub name: Option<String>,
}

/// One note. Times are in beats (quarter notes) from the clip start.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteArgs {
    /// The MIDI note number (60 is C4, 36 is the first drum pad).
    pub pitch: u8,
    /// The start in beats from the clip start.
    pub start: f64,
    /// The length in beats.
    pub length: f64,
    /// The velocity from 1 to 127 (default 100).
    pub velocity: Option<u8>,
    /// The chance in percent (1 to 100) that the note plays at each pass (default 100).
    pub chance: Option<u8>,
    /// Mute the note.
    pub muted: Option<bool>,
    /// Drum machine only: the pitch change of this hit in semitones (-24 to 24, default 0).
    pub pitch_offset: Option<i8>,
    /// Drum machine only: the pan change of this hit (-100 left to 100 right, default 0).
    pub pan_offset: Option<i8>,
    /// Drum machine only: the decay change of this hit (-100 to 100, default 0): -50 is half the
    /// decay time, 50 is double, 100 is four times.
    pub decay_offset: Option<i8>,
}

/// How `notes_write` changes the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotesMode {
    /// Remove all notes, then add the given notes.
    #[default]
    Replace,
    /// Add the given notes to the notes of the clip.
    Add,
    /// Remove the notes with the given indices (from `notes_read`).
    Remove,
}

/// The input of `notes_write`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesWriteArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// How the notes change (default `replace`).
    #[serde(default)]
    pub mode: NotesMode,
    /// The notes to add (for `replace` and `add`). At most 1000.
    #[serde(default)]
    pub notes: Vec<NoteArgs>,
    /// The indices of the notes to remove (for `remove`).
    #[serde(default)]
    pub indices: Vec<usize>,
}

/// The input of `launch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LaunchArgs {
    /// The scene (1 is the first scene). Only `in_order` works without it.
    pub scene: Option<usize>,
    /// Launch only the slot of this track. Leave it out to launch the whole scene.
    pub track: Option<u32>,
    /// `true`: play the scenes in order, from `scene` on, or on from the scene that plays. Each
    /// scene plays its length and its repeats, and the last one stops the playback. `false`: end
    /// the order: the scene that plays goes on in a loop.
    pub in_order: Option<bool>,
}

/// The input of `stop_clips`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StopArgs {
    /// Stop only this track. Leave it out to stop all session clips.
    pub track: Option<u32>,
}

/// The input of `browser_search`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrowserArgs {
    /// Words that the name, the group or the tags must contain, for example `bass` or `reverb`.
    /// Empty gives all entries.
    #[serde(default)]
    pub query: String,
    /// Only this category: `instruments`, `midi_effects`, `audio_effects`, `plugins`,
    /// `presets`, `tracks` (track presets), `kits` or `samples`.
    pub category: Option<String>,
    /// The most entries in the result (default 50, at most 200).
    pub limit: Option<usize>,
}

/// What `candidates` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CandidatesAction {
    /// Show the list.
    List,
    /// Put items at the end of the list.
    Add,
    /// Take items out of the list.
    Remove,
    /// Take all items out of the list.
    Clear,
}

/// The input of `candidates`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CandidatesArgs {
    /// `list`, `add`, `remove` or `clear`.
    pub action: CandidatesAction,
    /// For `add` and `remove`: full paths of audio files, MIDI files, kits or presets.
    #[serde(default)]
    pub paths: Vec<String>,
    /// For `add` and `remove`: browser keys from `browser_search`, for example `preset:...`.
    #[serde(default)]
    pub keys: Vec<String>,
}

/// What `notes` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotesAction {
    /// Show the notes.
    List,
    /// Add a note.
    Add,
    /// Set a note to done.
    Done,
    /// Remove a note.
    Remove,
}

/// The input of `notes`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesArgs {
    /// `list`, `add`, `done` or `remove`.
    pub action: NotesAction,
    /// For `add`: the text, at most 500 characters. Line breaks become spaces.
    pub text: Option<String>,
    /// For `add`: the bar of the song that the note is about, from 1.
    pub bar: Option<u64>,
    /// For `add`: the track that the note is about.
    pub track: Option<u32>,
    /// For `done` and `remove`: the number of the note.
    pub note: Option<u32>,
}

/// The input of `device_add`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeviceAddArgs {
    /// The browser key of the item (from `browser_search`), for example `effect:reverb`,
    /// `effect:convolution`, `instrument:drums`, `instrument:external` or `preset:...`.
    pub key: String,
    /// The track. An instrument replaces the instrument of a MIDI track.
    pub track: Option<u32>,
    /// A return track (`r1`) or `master` instead of a track.
    pub channel: Option<String>,
    /// The position in the device chain (1 is the first). Leave it out for the end.
    pub position: Option<usize>,
    /// Put a sample into the session slot of this scene of `track`.
    pub scene: Option<usize>,
    /// Put a sample or an effect on this drum pad of `track` (1 is the first pad).
    pub pad: Option<usize>,
    /// Replace this device (hot-swap), or load a preset into it.
    pub replace_device: Option<u32>,
}

/// A device.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DeviceArgs {
    /// The device number.
    pub device: u32,
    /// For `device_bypass`: turn the bypass on (the device does nothing) or off.
    pub bypass: Option<bool>,
}

/// The owner of parameters: a device, or the instrument of a track.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParamsArgs {
    /// The device number.
    pub device: Option<u32>,
    /// The track of the instrument (when `device` is not given).
    pub track: Option<u32>,
}

/// The input of `param_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParamSetArgs {
    /// The device number.
    pub device: Option<u32>,
    /// The track of the instrument (when `device` is not given).
    pub track: Option<u32>,
    /// The parameter name (for example `Cutoff`) or number (1 is the first).
    pub param: String,
    /// The value: a number in the unit of the parameter, or a text with the unit,
    /// for example `800 Hz`, `-6 dB` or `Saw`. An amount such as `Mix` is 0 to 1 as
    /// a number (0.5). As a text, `50 %`, `50` and `0.5` are 50 %, and `1` is 100 %.
    pub value: serde_json::Value,
}

/// One automation point.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PointArgs {
    /// The time in beats from the song start (or the clip start for a slot or a clip owner).
    pub beat: f64,
    /// The value in the unit of the target: a gain for volume (or a text `-6db`),
    /// -1 to 1 for pan, 0 or 1 for mute, the parameter unit for a device or
    /// instrument parameter (or the texts of `param_set`: `200 Hz`, a step name).
    pub value: serde_json::Value,
}

/// The input of `automation_read` and `automation_write`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AutomationArgs {
    /// The owner: a track number (`3`), a session slot (`3:2`), the clip envelopes of a
    /// timeline clip (`3:c5`), a return track (`r1`) or `master`.
    pub owner: String,
    /// The target: `volume`, `pan`, `mute`, `xfade`, `send:r1`, `d3:2` (device 3, parameter 2)
    /// or `inst:4` (instrument parameter 4).
    pub target: String,
    /// For `automation_write`: the points to add.
    #[serde(default)]
    pub points: Vec<PointArgs>,
    /// For `automation_write`: remove the old points first.
    #[serde(default)]
    pub replace: bool,
    /// For `automation_write`: write a shape into a range, in place of `points`.
    pub shape: Option<ShapeArgs>,
}

/// A shape for `automation_write`. It replaces the points of its range. The
/// values outside the range do not change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShapeArgs {
    /// The kind of the shape.
    pub kind: ShapeKind,
    /// The start of the range in beats (0 is the start of the song or the clip).
    pub from: f64,
    /// The end of the range in beats.
    pub to: f64,
    /// The length of one cycle in beats, for example 1 for one cycle on each
    /// beat (the default). A ramp has no cycle.
    pub cycle: Option<f64>,
    /// The low value: a number, or a text as in `points`. Without it: the lowest
    /// value of the lane in the range, or the bottom of the scale on a flat lane.
    pub low: Option<serde_json::Value>,
    /// The high value. Without it: the highest value of the lane in the range.
    pub high: Option<serde_json::Value>,
}

/// The kind of an automation shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    /// One line from low to high over the range.
    RampUp,
    /// One line from high to low over the range.
    RampDown,
    /// Up in each cycle, then a jump back.
    Saw,
    /// Up in the first half of each cycle, down in the second half.
    Triangle,
    /// A sine that starts in the middle.
    Sine,
    /// High in the first half of each cycle, low in the second half.
    Square,
    /// Low at the start of each cycle, back to high after three quarters: side-chain pumping.
    Pump,
}

/// The input of `modulation_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModulationArgs {
    /// The modulator: the number of a device of the kind LFO, envelope follower,
    /// step modulator or random modulator.
    pub device: u32,
    /// The target on the channel of the modulator: `volume`, `pan`, `send:r1`,
    /// `d3:2` (device 3, parameter 2, also a rack macro) or `inst:4` (instrument parameter 4).
    pub target: String,
    /// The amount from -1 to 1: the part of the knob range that the full output
    /// moves. Leave it out to remove the target.
    pub amount: Option<f64>,
    /// `true`: the parameter moves to both sides of its value. `false`: only to the side of the
    /// amount. Leave it out to keep the directions of the target (a new target has the
    /// ones of the modulator).
    pub bipolar: Option<bool>,
}

/// What a render plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RenderContent {
    /// The mix of the arrangement (the timeline).
    #[default]
    Mix,
    /// One file for each clip of the Session view.
    SessionClips,
}

/// Which stems a render gives: `false`, `true` (the tracks into the master
/// and the return tracks) or `"leaf"` (each track that is not a group).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum StemsArg {
    /// No stems, or the tracks that play into the master.
    Flag(bool),
    /// Each track that is not a group, also inside a group.
    Mode(StemsMode),
}

/// The text values of [`StemsArg`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StemsMode {
    /// Each track that is not a group, also inside a group.
    Leaf,
}

impl Default for StemsArg {
    fn default() -> Self {
        Self::Flag(false)
    }
}

impl StemsArg {
    /// Tell if the render gives stems.
    pub fn on(self) -> bool {
        self != Self::Flag(false)
    }

    /// Tell if the stems are the tracks inside the groups.
    pub fn leaf(self) -> bool {
        self == Self::Mode(StemsMode::Leaf)
    }
}

/// A picture of `render` and `analyze_file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// The spectrogram: 20 Hz to 20 kHz on a log axis, with a dB color scale.
    Spectrogram,
    /// The waveform with the momentary and the short-term loudness.
    Loudness,
    /// The low end: 20 to 300 Hz on a linear axis with finer frequency
    /// steps and the note names of the bass range. A kick shows as a short
    /// vertical mark on each hit, a bass as a line on its note.
    LowEnd,
    /// One small spectrogram for each stem under each other, on the time
    /// axis and the color scale of the mix, with the names: which track
    /// sits where in time and frequency. `render` only. It renders the
    /// stems (`"leaf"` when `stems` is not given).
    StemPanel,
}

/// The pictures of `images: true` without `views`.
pub const DEFAULT_VIEWS: [View; 2] = [View::Spectrogram, View::Loudness];

/// The input of `render`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderArgs {
    /// `all` (the arrangement), `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// What plays (default `mix`).
    #[serde(default)]
    pub content: RenderContent,
    /// The tail after the range in seconds (0 to 10, default 2).
    pub tail_seconds: Option<f64>,
    /// Render only this track (its signal after its devices, volume and
    /// sends, without the master effects) instead of the mix.
    pub track: Option<u32>,
    /// Also render each track and each return track alone (a stem) and give
    /// their analysis and a table: loudness, RMS, peak, share of the mix,
    /// bands. `true` gives the tracks that play into the master (a group is
    /// one stem), `"leaf"` gives each track inside a group alone (before the
    /// devices of the group). The project does not change (no solo).
    #[serde(default)]
    pub stems: StemsArg,
    /// Also give the fine numbers over time: the 31 third-octave bands, the
    /// numbers of each bar (loudness, centroid, crest factor, transients),
    /// the places of the highest true peaks, the stereo width in 3 bands
    /// and a mono check of the low end.
    #[serde(default)]
    pub detail: bool,
    /// Also give two PNG pictures (the files are in the agent folder): a
    /// spectrogram and the waveform with the loudness curve, with the bar
    /// numbers and the locators.
    #[serde(default)]
    pub images: bool,
    /// The PNG pictures to give instead of the two of `images` (no `images`
    /// necessary): `spectrogram`, `loudness`, `low_end`, `stem_panel`. The
    /// pictures come in this order, the stem panel last.
    pub views: Option<Vec<View>>,
    /// The width of the pictures in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of the pictures in pixels (240 to 1400, default 520; for
    /// `stem_panel` default 72 for each stem, 1400 at most).
    pub image_height: Option<u32>,
}

/// The input of `analyze_file`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnalyzeArgs {
    /// The path. A relative path is in the project folder (or the agent folder of a new project).
    pub path: String,
    /// The bar of the project where the file starts, for the bar numbers (default 1).
    pub start_bar: Option<u64>,
    /// Also give the fine numbers over time (see `render`).
    #[serde(default)]
    pub detail: bool,
    /// Also give the spectrogram and the loudness picture (see `render`).
    #[serde(default)]
    pub images: bool,
    /// The PNG pictures to give instead of the two of `images`:
    /// `spectrogram`, `loudness`, `low_end` (see `render`).
    pub views: Option<Vec<View>>,
    /// The width of the pictures in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of the pictures in pixels (240 to 1400, default 520).
    pub image_height: Option<u32>,
}

/// The input of `render_diff`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderDiffArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The tail after the range in seconds (0 to 10, default 0).
    pub tail_seconds: Option<f64>,
    /// Compare with the project this many undo steps back (1 is the state
    /// before the last edit).
    pub undo_steps: Option<u32>,
    /// Compare with the project with this device bypassed (or on, if it is
    /// bypassed now).
    pub bypass_device: Option<u32>,
    /// Also give a PNG picture of the difference spectrogram (now minus the
    /// other state: orange is louder now, blue is quieter now). Default true.
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of the picture in pixels (240 to 1400, default 520).
    pub image_height: Option<u32>,
}

/// The input of `arrangement_map`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MapArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// Also give the map as a PNG picture (default true).
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
}

/// The input of `music_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MusicCheckArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// Also render each pitched MIDI track alone and give the chords and the
    /// key of the audio next to the chords of the notes (default true).
    /// `false` reads only the notes, with no render.
    pub audio: Option<bool>,
}

/// The input of `pattern_view`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatternArgs {
    /// The MIDI track.
    pub track: u32,
    /// Bars such as `5-8`, `loop` or `all` (default: 4 bars from the first clip).
    pub range: Option<String>,
    /// The grid step: `1/4`, `1/8`, `1/16` (the default) or `1/32`.
    pub step: Option<String>,
}

/// The input of `masking`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaskingArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The track of the kick for the side-chain check (default: the track
    /// with "kick" in its name).
    pub kick_track: Option<u32>,
}

/// The input of `mix_audit`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MixAuditArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The track to ask about: the summary gives its answer first (not a group).
    pub track: Option<u32>,
}

/// The input of `rhythm_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RhythmArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The tracks to check (default: each drum track, by its drum machine
    /// or a name such as Kick, Snare or Hats).
    pub tracks: Option<Vec<u32>>,
}

/// The input of `repetition_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RepetitionArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// Also give a PNG picture with the columns of the song map (default true).
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
}

/// The change of `render_variants`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VariantChange {
    /// A parameter of `device` or of the instrument of `track` (`param`),
    /// with one value for each variant.
    Param,
    /// A preset of `device` or of the instrument of `track`, with one
    /// preset key (`preset:...`) for each variant.
    Preset,
    /// `device` on and bypassed: two variants, no `values`.
    Bypass,
    /// The volume of `track` in dB, with one value for each variant.
    Volume,
    /// A change of the synth of `track` (or the Sounder Patch effect
    /// `device`), with one `synth_patch_write` patch for each variant, for
    /// example the `patch` of each move of `timbre_compare`.
    Patch,
}

/// The input of `render_variants`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VariantsArgs {
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The tail after the range in seconds (0 to 10, default 0).
    pub tail_seconds: Option<f64>,
    /// What changes from variant to variant.
    pub change: VariantChange,
    /// The device of a `param`, `preset` or `bypass` change.
    pub device: Option<u32>,
    /// The track: the instrument of a `param` or `preset` change, or the
    /// track of a `volume` change.
    pub track: Option<u32>,
    /// The parameter name (for example `Cutoff`) or number of a `param` change.
    pub param: Option<String>,
    /// 2 to 6 values, one for each variant: parameter values (a number in
    /// the unit of the parameter, or a text such as `800 Hz`), preset keys,
    /// volumes in dB (the fader level, not a change: a number or a text such
    /// as `-6 dB`, or a change from the current level such as `-3 dB change`
    /// or `+2 dB change`), or patches of `synth_patch_write` (objects, with
    /// an optional `label`).
    #[serde(default)]
    pub values: Vec<serde_json::Value>,
    /// A reference sample (an audio file in an allowed folder): each variant
    /// also gets the timbre distance of the changed track alone to it
    /// (`reference_distance`, see `timbre_compare`).
    pub reference: Option<String>,
    /// Also give one PNG picture with a spectrogram of each variant on one
    /// color scale (default true).
    pub images: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of each spectrogram in pixels (240 to 1400, default 320).
    pub image_height: Option<u32>,
}

/// The input of `sound_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SoundCheckArgs {
    /// The MIDI track.
    pub track: u32,
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
}

/// The input of `reference_compare`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceArgs {
    /// The reference audio file in an allowed folder. A relative path is in
    /// the project folder.
    pub path: String,
    /// The range of the project: `all`, `loop` or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// Also give a PNG picture of both tone curves (default true).
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of the picture in pixels (240 to 1400, default 520).
    pub image_height: Option<u32>,
}

/// The input of `timbre_compare`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TimbreArgs {
    /// The reference sample: an audio file in an allowed folder. A relative
    /// path is in the project folder.
    pub path: String,
    /// The track to compare: its render alone in `range` (give `track` or `preset`).
    pub track: Option<u32>,
    /// An instrument preset to compare (`preset:...` from `browser_search`):
    /// one note of it like `preset_preview` (give `track` or `preset`).
    pub preset: Option<String>,
    /// The range of a track: `all`, `loop` or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// The MIDI note of a preset (default: 36 for basses, 60 for the rest).
    /// Use the note of the sample for a fair compare.
    pub note: Option<u8>,
    /// The length of the note of a preset in beats at 120 BPM (0.25 to 8, default 1).
    pub length_beats: Option<f64>,
    /// Also give a PNG picture of both tone curves (default true).
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of the picture in pixels (240 to 1400, default 520).
    pub image_height: Option<u32>,
}

/// The input of `synth_patch_read`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SynthReadArgs {
    /// The track whose instrument to read (give `track` or `device`).
    pub track: Option<u32>,
    /// A Sounder Patch effect device to read (give `track` or `device`).
    pub device: Option<u32>,
    /// Give only the parameters that differ from their defaults (default false).
    pub only_changed: Option<bool>,
    /// Also give the samples of the user wavetables (2048 for each frame, default false).
    pub samples: Option<bool>,
}

/// The input of `synth_patch_write`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SynthWriteArgs {
    /// The track whose instrument to change (give `track` or `device`).
    pub track: Option<u32>,
    /// A Sounder Patch effect device to change (give `track` or `device`).
    pub device: Option<u32>,
    /// The new state: any parts of the shape of `synth_patch_read` (`params`,
    /// `fx_chain`, `mods`, `waves`, `fm_routing`, `route`, `sequencer`, `zones`,
    /// `patch`, `patch_params`). Only
    /// the given parts and parameters change. `params` can be an object
    /// `{"Filter 1 cutoff": "800 Hz"}`.
    pub patch: serde_json::Value,
    /// Check the patch and give the changes, but change nothing (default false).
    pub dry_run: Option<bool>,
}

/// What `mod_route` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModAction {
    /// Add a route from `source` to `target`.
    Add,
    /// Change the route `route`, or the route from `source` to `target`.
    Change,
    /// Remove the route `route`, or the route from `source` to `target`.
    Remove,
}

/// The input of `mod_route`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ModRouteArgs {
    /// The track with a Synth v2, Supernova or Mono.
    pub track: u32,
    /// `add` (the default), `change` or `remove`.
    pub action: Option<ModAction>,
    /// The number of the route to change or remove (1 is the first).
    pub route: Option<u32>,
    /// The source by name, for example `LFO 3`, `Env 4`, `Velocity`, `Mod wheel`, `Macro 1`.
    pub source: Option<String>,
    /// The target: a parameter name such as `Filter 1 cutoff`, or `route N`
    /// for the amount of route N.
    pub target: Option<String>,
    /// The amount from -1 to 1 of the target range (default 0.5 for a new route).
    pub amount: Option<f64>,
    /// Move the target to both sides of its knob value.
    pub bipolar: Option<bool>,
    /// The curve of the source value from -1 to 1 (0 is a straight line).
    pub curve: Option<f64>,
    /// The aux source that scales the route, or `off`.
    pub aux: Option<String>,
    /// Turn the route on or off.
    pub on: Option<bool>,
    /// Settings of the source when it is a kit LFO, envelope or lane, for
    /// example `{"rate": 0.3, "shape": "sine"}` (LFO: rate, sync, phase,
    /// delay, rise, mode, shape, points), `{"attack": 0.01, "decay": 0.4}`
    /// (envelope: delay, attack, hold, decay, sustain, release and curves) or
    /// `{"steps": "0,1,0.5"}` (lane). The shape of `synth_patch_read` is also
    /// correct: `mode: "Free"`, `points` as a list of `{x, y, curve, step}`
    /// and a full LFO object of `mods.lfos`.
    pub settings: Option<serde_json::Map<String, serde_json::Value>>,
}

/// The morph between key frames of `wavetable_make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MorphArg {
    /// A crossfade of the samples.
    Crossfade,
    /// A crossfade of the level and the phase of each harmonic.
    Spectral,
}

/// The input of `wavetable_make`. Give one source: `formula`, `harmonics`,
/// `factory`, `clip` or `path`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WavetableArgs {
    /// The track with a Synth v2 or a Supernova.
    pub track: u32,
    /// The oscillator 1 to 3 (Supernova: 1). It plays the new table.
    pub osc: u8,
    /// A formula of `x` (the phase, 0 to 1) and `y` (the frame position, 0
    /// to 1), for example `sin(2*pi*x)*(1-y) + (2*x-1)*y`. Functions: sin cos
    /// tan abs sign floor min max pow exp log sqrt select, names pi e rand.
    pub formula: Option<String>,
    /// Harmonic levels: one list for each frame, the level of harmonic 1, 2,
    /// 3 and so on (1 to 256 levels). With `morph` or more `frames` than
    /// lists, the lists are key frames.
    pub harmonics: Option<Vec<Vec<f32>>>,
    /// The name of a factory wavetable, for example `Basic Shapes`.
    pub factory: Option<String>,
    /// An audio clip of the project (the timeline clip number).
    pub clip: Option<u32>,
    /// An audio file in an allowed folder (a wavetable WAV or a sample).
    pub path: Option<String>,
    /// The number of frames of a formula table (default 64, 1 for a formula
    /// without `y`) or of a harmonic table after the morph (default 64 with `morph`).
    pub frames: Option<u32>,
    /// The morph between the harmonic key frames (default `spectral` when
    /// `frames` is more than the lists).
    pub morph: Option<MorphArg>,
    /// The start of the part of `clip` in seconds from the clip start (default 0).
    pub start_seconds: Option<f64>,
    /// The length of the part of `clip` in seconds (at most 20).
    pub seconds: Option<f64>,
    /// Audio of `clip` or `path`: frames of this number of samples (256 to 4096).
    pub frame_size: Option<u32>,
    /// Audio of `clip` or `path`: a sample with a pitch, cut into this number of one-cycle frames.
    pub cut: Option<u32>,
    /// The name of the new table (formula and harmonics).
    pub name: Option<String>,
}

/// The input of `profile_build`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileBuildArgs {
    /// The name of the profile: 1 to 64 letters, digits, spaces, `-` or `_`.
    /// A profile with the same name is replaced.
    pub name: String,
    /// The reference audio files (3 to 10) in allowed folders (give `paths` or `folder`).
    pub paths: Option<Vec<String>>,
    /// An allowed folder with 3 to 10 audio files: all of them are the
    /// references (give `paths` or `folder`).
    pub folder: Option<String>,
}

/// The input of `profile_compare`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileCompareArgs {
    /// The name of a profile from `profile_build`.
    pub profile: String,
    /// The range of the song: `all`, `loop` or bars such as `5-8` (default `all`).
    pub range: Option<String>,
    /// Also give a PNG picture of the loudness of each bar and the tone
    /// curves of each section (default true).
    pub image: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
}

/// The input of `preset_info`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PresetArgs {
    /// The browser key of the preset (`preset:...` from `browser_search`).
    pub preset: String,
}

/// The input of `preset_preview`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewArgs {
    /// The browser key of an instrument preset (`preset:...` from `browser_search`).
    pub preset: String,
    /// The MIDI note (default: 36 for drums and basses, 60 for the rest).
    pub note: Option<u8>,
    /// Play a major triad on the note instead of one note.
    #[serde(default)]
    pub chord: bool,
    /// The length of the note in beats at 120 BPM (0.25 to 8, default 1).
    pub length_beats: Option<f64>,
}

/// The input of `screenshot`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScreenshotArgs {
    /// Show this view first: `session`, `arrangement` or `mixer`.
    pub view: Option<String>,
}

/// A place in the window: a widget by its label, or a point.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiPlace {
    /// A text of the widget label (case is ignored). `ui_find` gives the labels.
    pub label: Option<String>,
    /// Which widget when more labels have the text, from 0 (default: an exact label first, else the first).
    pub index: Option<usize>,
    /// The x position in points from the left of the window (with `y`, instead of `label`).
    pub x: Option<f32>,
    /// The y position in points from the top of the window.
    pub y: Option<f32>,
}

/// The input of `ui_find`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiFindArgs {
    /// A text of the labels to find (case is ignored). Empty: all widgets with a label.
    #[serde(default)]
    pub label: String,
}

/// The input of `ui_click`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiClickArgs {
    /// The widget or the point to click.
    pub target: UiPlace,
    /// `left` (default), `right` or `middle`.
    pub button: Option<String>,
    /// Click two times (a double-click).
    #[serde(default)]
    pub double: bool,
    /// The keys to hold: `ctrl`, `shift`, `alt`.
    #[serde(default)]
    pub modifiers: Vec<String>,
}

/// The input of `ui_drag`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiDragArgs {
    /// Where the drag starts.
    pub from: UiPlace,
    /// Where the drag ends.
    pub to: UiPlace,
    /// The keys to hold: `ctrl`, `shift`, `alt`.
    #[serde(default)]
    pub modifiers: Vec<String>,
}

/// The input of `ui_key`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UiKeyArgs {
    /// A key with its modifiers, for example `Space`, `Ctrl+D`, `Ctrl+Shift+P`, `F1`, `ArrowDown`.
    pub key: Option<String>,
    /// A text to type into the widget with the keyboard focus (after the key).
    pub text: Option<String>,
}

/// The input of `console`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsoleArgs {
    /// One console command line, for example `transform 2:1 strum 30` or `generate c4 euclid 16 5 0 36`.
    pub line: String,
}

/// The order of an arpeggio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArpDirection {
    /// From the lowest note up.
    Up,
    /// From the highest note down.
    Down,
    /// Up, then down.
    UpDown,
    /// A random order.
    Random,
}

/// A change of notes. Times are in beats (quarter notes).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Transform {
    /// Move the notes by `steps` notes of the project scale (negative: down).
    TransposeInScale {
        /// The number of scale steps.
        steps: i32,
    },
    /// Mirror the pitches around the middle of the notes.
    Invert,
    /// Reverse the notes in time.
    Reverse,
    /// Multiply the times (from the first note) and the lengths by `factor`, for example 2 or 0.5.
    Stretch {
        /// The factor (0.0625 to 16).
        factor: f64,
    },
    /// Random changes of time, velocity and length.
    Humanize {
        /// The largest time change in beats.
        timing_beats: f64,
        /// The largest velocity change (0 to 127).
        velocity: u8,
        /// The largest length change in percent of the length (0 to 100, default 0).
        length_percent: Option<f64>,
    },
    /// Play the notes of each chord one after the other (negative: from the top down).
    Strum {
        /// The time between two notes of a chord in beats.
        beats: f64,
    },
    /// Make arpeggios of the chords.
    Arpeggiate {
        /// The length of one arpeggio step in beats.
        step_beats: f64,
        /// The order of the notes.
        order: ArpDirection,
    },
    /// Cut each note into `parts` equal notes.
    Chop {
        /// The number of parts (2 to 64).
        parts: usize,
    },
    /// Join touching notes of the same pitch.
    Join,
    /// Velocities in a line from `from` to `to` (a crescendo or a decrescendo).
    VelocityRamp {
        /// The velocity of the first note (1 to 127).
        from: u8,
        /// The velocity of the last note (1 to 127).
        to: u8,
    },
    /// Move the velocities toward their mean (factor under 1) or away from it (over 1).
    VelocitySpread {
        /// The factor (0 to 4).
        factor: f64,
    },
    /// Give all notes one length.
    Length {
        /// The length in beats.
        beats: f64,
    },
    /// Mute the notes or play them again.
    Mute {
        /// `true` mutes, `false` plays the notes again.
        muted: bool,
    },
    /// Set the chance that each note plays.
    Chance {
        /// The chance in percent (1 to 100).
        percent: u8,
    },
    /// Set the random velocity range of each play (-127 to 127).
    VelocityRange {
        /// The range (0 is no random change).
        range: i8,
    },
    /// Set the pitch, pan or decay change of drum hits. Only the drum machine uses it.
    DrumOffset {
        /// What to change.
        field: OffsetField,
        /// The value: semitones from -24 to 24, or -100 to 100 for pan and decay (0 for no change).
        value: i8,
    },
}

/// The value of a drum hit that `drum_offset` changes.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OffsetField {
    /// The pitch in semitones.
    Pitch,
    /// The pan.
    Pan,
    /// The decay time: -50 is half, 50 is double.
    Decay,
}

/// The input of `notes_transform`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesTransformArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// The indices of the notes to change (from `notes_read`). Leave it out for all notes.
    pub indices: Option<Vec<usize>>,
    /// The change.
    pub transform: Transform,
}

/// The kind of a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChordType {
    /// Three notes: root, third and fifth of the scale.
    #[default]
    Triad,
    /// Four notes: a triad and the seventh of the scale.
    Seventh,
}

/// A generator of notes. Times are in beats (quarter notes).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Generate {
    /// A Euclidean rhythm: `pulses` hits spread over `steps` steps.
    Euclid {
        /// The number of steps of one cycle (1 to 64).
        steps: usize,
        /// The number of hits in one cycle.
        pulses: usize,
        /// The rotation of the cycle in steps (default 0).
        rotation: Option<usize>,
        /// The MIDI note of the hits (36 is the first drum pad).
        pitch: u8,
        /// The length of one step in beats (default 0.25, a 1/16 note).
        step_beats: Option<f64>,
    },
    /// A chord progression in the project scale, one chord after the other.
    Chords {
        /// The scale degrees of the chords from 1 (the root of the scale), for example `[1, 6, 4, 5]`.
        degrees: Vec<u8>,
        /// The kind of the chords (default `triad`).
        #[serde(default)]
        chord: ChordType,
        /// The inversion: 0 is the root position (default 0).
        inversion: Option<u8>,
        /// The octave of the scale root (4 is the octave of C4, default 4).
        octave: Option<u8>,
        /// The length of each chord in beats (default 4, one bar of 4/4).
        length_beats: Option<f64>,
    },
    /// A random melody in the project scale.
    Melody {
        /// The length of one note in beats (default 0.5).
        step_beats: Option<f64>,
        /// The lowest MIDI note (default 60).
        low: Option<u8>,
        /// The highest MIDI note (default 72).
        high: Option<u8>,
        /// The part of the steps without a note in percent (0 to 100, default 20).
        rests_percent: Option<f64>,
        /// The seed of the random numbers: the same seed gives the same melody (default 1).
        seed: Option<u64>,
    },
    /// A bass line on the lowest notes of the chords of another MIDI clip.
    Bass {
        /// The number of the timeline clip with the chords.
        chords_clip: Option<u32>,
        /// The track of the session slot with the chords.
        chords_track: Option<u32>,
        /// The scene of the session slot with the chords.
        chords_scene: Option<usize>,
        /// The length of one bass note in beats (default 1).
        step_beats: Option<f64>,
        /// The number of octaves under the chords (default 1).
        octaves: Option<u8>,
    },
}

/// The input of `notes_generate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesGenerateArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// The start of the range in beats from the clip start (default 0).
    pub from_beat: Option<f64>,
    /// The end of the range in beats from the clip start (default: the clip end).
    pub to_beat: Option<f64>,
    /// Keep the old notes in the range (default `false`: they go away).
    #[serde(default)]
    pub add: bool,
    /// The generator.
    pub generate: Generate,
}

/// The input of `scale_set`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScaleArgs {
    /// The root note: `C`, `C#`, `D`, … `B`. Leave out `root` and `scale` for no scale.
    pub root: Option<String>,
    /// The scale, for example `major`, `minor` or `harmonic minor`.
    pub scale: Option<String>,
}

/// The input of `scene_set`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SceneSetArgs {
    /// The scene (1 is the first scene).
    pub scene: usize,
    /// A new name.
    pub name: Option<String>,
    /// The tempo in BPM that a launch of the scene sets, or 0 for none.
    pub tempo: Option<f64>,
    /// The time signature that a launch of the scene sets, like `3/4`, or `off`.
    pub signature: Option<String>,
    /// The length of the scene in bars (1 to 128): new clips and recordings get it. 0: the
    /// length of its longest clip (the default). It cuts no clip.
    pub bars: Option<u32>,
    /// How many times the scene plays in order and in the song (1 to 32).
    pub repeats: Option<u32>,
}

/// The input of `sampler_warp`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SamplerWarpArgs {
    /// The MIDI track with the sampler.
    pub track: u32,
    /// The sample (1 is the first sample, the default).
    pub sample: Option<usize>,
    /// `true`: the sample follows the project tempo with its own tempo (from
    /// the file name, the beat or the length). `false`: it plays at its own speed.
    pub on: Option<bool>,
    /// The original tempo of the sample in BPM (turns warp on).
    pub bpm: Option<f64>,
    /// The warp mode.
    pub mode: Option<WarpModeArg>,
}

/// When a track plays its input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MonitorMode {
    /// Always, also when the track is not armed.
    In,
    /// Only when the track is armed, or when the keys play it (the selected
    /// MIDI track of the window).
    Auto,
    /// Never. An armed track records the input but does not play it.
    Off,
}

/// The input of `track_input`. Only the given fields change.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrackInputArgs {
    /// The track.
    pub track: u32,
    /// When the track plays its input.
    pub monitor: Option<MonitorMode>,
    /// `true`: an audio track records the master output (resampling). `false` stops it.
    pub resample_master: Option<bool>,
    /// A MIDI track plays the notes of this MIDI track, after its MIDI effects (two
    /// instruments from one keyboard). 0 plays the MIDI ports again.
    pub midi_from_track: Option<u32>,
}

/// The input of `chain_instrument`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainInstrumentArgs {
    /// The MIDI track with the instrument rack.
    pub track: u32,
    /// The chain (1 is the first chain).
    pub chain: usize,
    /// `synth`, `classic`, `sampler`, `none`, or a plugin ID from `browser_search`
    /// (for example `org.sounder.mono`).
    pub instrument: String,
}

/// The input of `clip_groove`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipGrooveArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// The groove of the groove pool (1 is the first). Leave it out to remove the groove.
    pub groove: Option<usize>,
    /// How much of the groove timing applies, in percent (default 100).
    pub timing_percent: Option<f32>,
    /// How much of the groove velocity applies, in percent (default 100).
    pub velocity_percent: Option<f32>,
}

/// The warp mode of an audio clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WarpModeArg {
    /// Cut at the transients. Good for drums.
    Beats,
    /// Keep the pitch. Good for a melody.
    Tones,
    /// Grains. Good for pads.
    Texture,
    /// Like a tape: the pitch follows the tempo.
    RePitch,
    /// A phase vocoder. Good for full mixes.
    Complex,
}

/// The input of `clip_warp`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipWarpArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// `true` turns warp on with the tempo of the audio, `false` turns it off.
    pub warp: Option<bool>,
    /// The original tempo of the audio in BPM (20 to 999). Turns warp on.
    pub bpm: Option<f64>,
    /// The warp mode.
    pub mode: Option<WarpModeArg>,
    /// Turn warp on so that the content of the clip is this many bars long
    /// (the bar rule). Use it when the audio has no clear beat.
    pub bars: Option<f64>,
    /// Put the hits of a timeline clip on this grid with warp markers. Turns warp on.
    pub quantize: Option<AudioGridArg>,
    /// How far each hit moves to its grid step with `quantize`, from 0 to 100 %. The default is 100.
    pub strength: Option<f64>,
}

/// The grid of `clip_warp.quantize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
pub enum AudioGridArg {
    /// Quarter notes.
    #[serde(rename = "1/4")]
    Quarter,
    /// Eighth notes.
    #[serde(rename = "1/8")]
    Eighth,
    /// Sixteenth notes.
    #[serde(rename = "1/16")]
    Sixteenth,
    /// Thirty-second notes.
    #[serde(rename = "1/32")]
    ThirtySecond,
}

/// The input of `clip_stretch`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipStretchArgs {
    /// The number of a timeline clip.
    pub clip: u32,
    /// The new length as a factor of the old one: 0.5 is half as long (double speed).
    pub factor: f64,
}

/// The input of `section_move` and `section_duplicate`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionPlaceArgs {
    /// The number of the section in `project_info` (1 is the first section).
    pub section: usize,
    /// Put it before the section with this number. Without it, `section_move`
    /// uses the end of the song, and `section_duplicate` the place after the section.
    pub before: Option<usize>,
}

/// The input of `section_delete`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SectionArgs {
    /// The number of the section in `project_info` (1 is the first section).
    pub section: usize,
}

/// The input of `scenes_to_arrangement`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScenesToArrangementArgs {
    /// The scenes (1 is the first scene) in the order of the song. Leave it out for all scenes.
    pub scenes: Option<Vec<usize>>,
    /// Copy only the clips of these tracks, one pass each, without a locator and without the tempo
    /// of the scenes. Leave it out for full scenes.
    pub tracks: Option<Vec<u32>>,
    /// Put them at the start of this bar (1 is the first bar). Without it: at the end of the song.
    pub bar: Option<u64>,
    /// `true`: remove the full arrangement first (clips, take lanes, automation, locators, tempo
    /// map) and start at bar 1. `undo` brings it back, and `copy` of the answer is a project file
    /// with the state before.
    pub replace: Option<bool>,
}

/// The input of `plugin_restart`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PluginRestartArgs {
    /// The plugin device.
    pub device: Option<u32>,
    /// The track of a plugin instrument (when `device` is not given).
    pub track: Option<u32>,
    /// Start with the default values of the parameters, not with the last state.
    #[serde(default)]
    pub defaults: bool,
}

/// Give the definition of a tool with the schema of its input type `T`.
fn tool<T: JsonSchema + 'static>(name: &'static str, description: &'static str) -> Tool {
    let fields = ANSWER_FIELDS.iter().find(|(tool, _)| *tool == name).map_or(
        "a `summary` text only (`result` is empty)",
        |(_, fields)| fields,
    );
    Tool::new(
        name,
        format!("{description} Answer `result`: {fields}."),
        Arc::clone(&schema_for_type::<T>()),
    )
}

/// The main fields of the `result` of each tool that gives more than a
/// summary text. Each answer is `{"summary", "result", "messages"}`.
const ANSWER_FIELDS: [(&str, &str); 55] = [
    (
        "project_info",
        "`source`, `tempo`, `time_signature`, `loop`, `scale`, `tracks` (list with `kind` midi, audio or group, `devices`, `slots`, `clips`), `sections` (list of `section`, `name`, `start_beat`, `end_beat`), `scenes`, `returns`, `rendering`, `undo`",
    ),
    ("project_open", "the fields of `project_info`"),
    ("project_save", "`saved` (the path)"),
    (
        "track_add",
        "`track` (the number), `group` (the number of its group track, or null)",
    ),
    ("track_preset_save", "`key` (the browser key)"),
    (
        "track_preset_load",
        "`track` (the number), `group` (the number of its group track, or null)",
    ),
    (
        "clip_create",
        "`clip` (a timeline clip), or `track` and `scene` (a slot)",
    ),
    (
        "notes_read",
        "`clip`, `length_beats`, `looped`, `loop_start_beat`, `notes` (list of `start`, `length`, `pitch`, `velocity`), `grid`",
    ),
    ("notes_write", "`clip`, `notes` (the count)"),
    (
        "browser_search",
        "`items` (list of `key`, `name`, `category`)",
    ),
    (
        "candidates",
        "`items` (list of `key`, `name`, `in_browser`), `limit`",
    ),
    (
        "notes",
        "`items` (list of `note`, `text`, `done`, `bar`, `track`, `by_agent`), `added`, `last_edits`",
    ),
    (
        "device_add",
        "`new_devices` (list of `device`, `name`), `new_tracks`, `preset`, `note`",
    ),
    (
        "params_read",
        "`items` (list of `param`, `name`, `value`, `text`, `idle`)",
    ),
    ("param_set", "`param`, `name`, `value`, `text`, `idle`"),
    (
        "automation_read",
        "`target`, `value`, `value_text`, `points` (list of `beat`, `value`)",
    ),
    (
        "automation_write",
        "`target`, `value`, `value_text`, `points`",
    ),
    ("notes_transform", "`tool`, `changed` (list of notes)"),
    ("notes_generate", "`generator`, `new_notes` (list of notes)"),
    (
        "scene_set",
        "`scene`, `name`, `tempo`, `signature`, `bars`, `bars_auto`, `repeats`",
    ),
    ("sampler_warp", "`track`, `sample`, `warp` (`bpm`, `mode`)"),
    ("clip_warp", "`warp_bpm`, `quantized_hits`"),
    (
        "clip_stretch",
        "`clip`, `start_beat`, `end_beat`, `warp_bpm`, `warp_turned_on`",
    ),
    (
        "section_move",
        "`sections` (list of `section`, `name`, `start_beat`, `end_beat`)",
    ),
    ("section_duplicate", "`sections`"),
    ("section_delete", "`sections`"),
    (
        "scenes_to_arrangement",
        "`text`, `copy` (the project file from before a `replace`), `start_beat`, `end_beat`, `clips` (list of `clip`, `track`, `start_beat`, `end_beat`), `sections`",
    ),
    (
        "section_to_scene",
        "`text`, `scene`, `name`, `tempo`, `signature`, `bars`, `bars_auto`, `repeats`",
    ),
    (
        "render",
        "`seconds`, `files` (list of `file`, `analysis`), `stems` (list of `name`, `kind`, `group`, `file`, `loudness_lufs`, `rms_dbfs`, `peak_dbfs`, `share_percent`, `under_100hz_percent`, `note`, `bands`), `stems_table`, `stems_note`, `detail`, `pictures` (list of `name`, `file`)",
    ),
    (
        "analyze_file",
        "`file`, `analysis` (`peak_dbfs`, `rms_dbfs`, `loudness_lufs`, `momentary_max_lufs`, `loudness_note`, `true_peak_dbtp`, `bands`, `under_100hz_percent`, `tempo_bpm`, `tempo_candidates`, `pitch_note`), `detail`, `pictures`",
    ),
    (
        "render_diff",
        "`range`, `compared`, `now`, `other`, `difference`, `pictures`",
    ),
    (
        "render_variants",
        "`range`, `change`, `now`, `variants` (list of `variant`, `label`, `loudness_lufs`, `true_peak_dbtp`, `peak_dbfs`, `bands_db`, `track_audible_percent`, `track_mark`, `track_drowns_in`, `vs_now`, `reference_distance`), `closest`, `table`, `note`, `pictures`",
    ),
    (
        "mix_audit",
        "`range`, `parts` (list of `part`, `group`, `audible_percent`, `mark`, `loudness_share_percent`, `drowns_in`, `masked_by`, `text`), `ranking`, `table`, `note`",
    ),
    (
        "rhythm_check",
        "`range`, `beat` (`mean_ms`, `spread_ms`, `text`), `parts` (list of `part`, `hits`, `fx_hits`, `off_grid_hits`, `mean_ms`, `spread_ms`, `swing_percent`, `timing`, `punch_db`, `crest_db`, `attack_ms`, `punch`, `worst_hits`, `text`), `flams` (list of `parts`, `count`, `gap_ms`, `at`, `text`), `sidechain` (list of `part`, `source`, `depth_db`, `bars`, `text`), `table`, `note`",
    ),
    (
        "repetition_check",
        "`range`, `repeats` (list of `first_bar`, `last_bar`, `period_bars`, `similarity_percent`, `text`), `longest_stretch`, `long_stretches`, `moments` (list of `bar`, `section`, `novelty_percent`, `what`), `novelty` (list of `bar`, `percent`), `table`, `note`, `pictures`",
    ),
    (
        "arrangement_map",
        "`range`, `bars` (list of `bar`, `section`, `loudness_lufs`, `transients`, `punch_db`, `novelty_percent`, `notes`, `tracks`), `table`, `note`, `pictures`",
    ),
    (
        "music_check",
        "`key` (`name`, `correlation`, `best_fit`), `scale`, `clashes`, `out_of_scale`, `bass_outside_chord`, `unisons`, `ranges`, `bars`, `table`, `notices`, `unpitched_parts`, `audio` (`key`, `compared_bars`, `differing_bars`, `differences` (list of `bar`, `midi`, `audio`, `text`), `parts` (list of `part`, `fit_percent`, `shift_semitones`, `text`), `bars` (list of `bar`, `midi`, `audio`, `agree`), `table`)",
    ),
    (
        "pattern_view",
        "`track`, `name`, `range`, `first_bar`, `step`, `grid`, `legend`",
    ),
    (
        "masking",
        "`range`, `pairs` (list of `parts`, `band`, `overlap_percent`, `level_difference_db`, `text`), `shares`, `kick`, `ducking`",
    ),
    (
        "sound_check",
        "`track`, `range`, `checked`, `findings`, `notes`, `octave_errors`, `off_pitch`, `moving_pitch`, `long_releases`, `formant_notes`, `unclear_notes`, `drums`, `notices`",
    ),
    (
        "reference_compare",
        "`reference`, `project`, `difference` (`loudness_lu`, `bands_db`, `third_octaves_db`, `stereo`), `pictures`",
    ),
    (
        "timbre_compare",
        "`subject` and `reference` (each `name`, `centroid_hz`, `attack_ms`, `flatness`, `width_percent`, `pitch`, `loudness_lufs`), `difference` (`brightness_percent`, `attack_ms`, `flatness`, `width_percent`, `mfcc_distance`, `bands_db`), `words`, `suggestions` (list of `param`, `device`, `track`, `now`, `direction`, `reason`), `moves` (list of `what`, `reason`, `tool`, `args`, `patch`), `try` (a `render_variants` call), `pictures`",
    ),
    (
        "synth_patch_read",
        "`synth`, `track` or `device`, `params` (list of `param`, `name`, `section`, `value`, `text`, `unit`), `fx_chain` (list of `fx`, `on`, `params`), `mods` (`routes` (list of `source`, `target`, `amount`, `bipolar`, `curve`, `aux`, `on`, `text`), `lfos`, `envelopes`, `lanes`, `follower`), `kit`, `waves` (`oscillators`: list of `osc`, `table`, `remap`), `fm_routing` (`routing`, `algorithm`, `links`, `outputs`), `route` (`links`, `responses`), `sequencer` (`on`, `hold`, `lane`, `length`, `sync`, `retrigger`, `steps`: list of `note`, `gate`, `velocity`, `slide`, `accent`), `zones` (list of `zone`, `name`, `file`, `root`, `keys`, `velocities`, `tune`, `gain`, `loop`, `group`, `embedded_seconds`), `patch`, `patch_params`, `patch_errors`, `patch_warnings`",
    ),
    ("synth_patch_write", "`changes` (list of texts), `dry_run`"),
    (
        "mod_route",
        "`route` (the number), `routes` (list of texts), `mods`",
    ),
    (
        "wavetable_make",
        "`osc`, `table` (`name`, `factory`, `frames`), `wave`",
    ),
    (
        "profile_build",
        "`profile`, `file`, `bytes`, `references` (list of `file`, `seconds`, `tempo_bpm`, `loudness_lufs`, `sections`), `table`",
    ),
    (
        "profile_compare",
        "`profile`, `references`, `range`, `song` (`seconds`, `tempo_bpm`, `loudness_lufs`, `sections` (list of `kind`, `bars`, `from_seconds`, `to_seconds`, `locators`)), `differences` (list of `section`, `measure`, `song`, `references_mean`, `references_min`, `references_max`, `difference`, `unit`, `text`, `hint`), `table`, `note`, `pictures`",
    ),
    (
        "preset_info",
        "`name`, `device`, `factory`, `description`, `tags`, `changed` (list), `changed_count`",
    ),
    (
        "preset_preview",
        "`preset`, `device`, `description`, `tags`, `file`, `played`, `silent`, `sound`",
    ),
    ("screenshot", "empty: the picture follows the text"),
    (
        "ui_find",
        "`count`, `widgets` (list of `label`, `role`, `x`, `y`, `width`, `height`, `enabled`)",
    ),
    (
        "task_next",
        "`task`, `text`, `level`, `scope`, `template` (`task` is null without a task)",
    ),
    (
        "context_read",
        "`tracks` (the tracks of the scope), `now` (the live values)",
    ),
    ("console", "the text of the console in `summary`"),
];

/// The input of `task_next`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskNextArgs {
    /// Wait at most this many seconds for a task of the person (0 to 50,
    /// default 20). Without a task the answer has `"task": null`: call again.
    pub wait_seconds: Option<f64>,
}

/// A task of the person.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskArgs {
    /// The task number from `task_next`.
    pub task: u32,
}

/// The input of `context_read`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextArgs {
    /// The task number. Leave it out for the task that you work on now.
    pub task: Option<u32>,
}

/// The input of `task_progress`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskProgressArgs {
    /// The task number.
    pub task: u32,
    /// One short line for the person, for example "Rendered the mix: -12.4 LUFS".
    pub text: String,
}

/// The input of `task_done`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskDoneArgs {
    /// The task number.
    pub task: u32,
    /// What you did or found, for the person: a few short sentences.
    pub report: String,
    /// Numbers before and after, for example `{"loudness_lufs": [-12.4, -14.0]}`.
    pub numbers: Option<serde_json::Map<String, serde_json::Value>>,
    /// Pictures from `render` or `analyze_file` (file names in the agent
    /// folder, for example `Pictures/picture-1-0-spectrogram.png`).
    pub pictures: Option<Vec<String>>,
}

/// Give the definitions of all tools, in a fixed order.
pub fn definitions() -> Vec<Tool> {
    vec![
        tool::<NoArgs>(
            "project_info",
            "Give the project as JSON: the `source` that plays (`arrangement` or `session`), tempo, time signature, loop, scale, tracks with their devices, slots and timeline clips, scenes, return tracks, the open control surfaces, the file and the undo history. Call it first.",
        ),
        tool::<NoArgs>(
            "project_new",
            "Start a new empty project. The old project closes without a save.",
        ),
        tool::<PathArgs>("project_open", "Open a project file (`.sounder`)."),
        tool::<SaveArgs>(
            "project_save",
            "Save the project. A new project without a path goes into the agent folder of Sounder.",
        ),
        tool::<NoArgs>(
            "undo",
            "Undo the last change. A tool call is one undo step.",
        ),
        tool::<NoArgs>("redo", "Do the last undone change again."),
        tool::<TransportArgs>(
            "transport",
            "Play or stop, and set the tempo, the time signature, the position, the loop and the metronome.",
        ),
        tool::<TrackAddArgs>(
            "track_add",
            "Add an audio or MIDI track at the end, or next to the track `after` in its group. \
             Gives the track number and its group.",
        ),
        tool::<TrackArgs>("track_remove", "Remove a track with its clips and devices."),
        tool::<TrackArgs>(
            "track_freeze",
            "Freeze a MIDI track to audio: the instrument and its effects render, the track becomes \
             an audio track, and each MIDI clip becomes an audio clip at the same start (the clip \
             and the tail of its sound, no silence). Session MIDI clips become audio slots. The \
             render runs in the background: `project_info` gives `rendering` while it runs and \
             `frozen` for the track after it. `track_unfreeze` gives the instrument back.",
        ),
        tool::<NoArgs>(
            "freeze_all",
            "Freeze each MIDI track to audio like `track_freeze`, with renders at the same time, \
             as one undo step. Read `rendering` in `project_info`.",
        ),
        tool::<TrackArgs>(
            "track_unfreeze",
            "Give a frozen track its instrument, effects and MIDI clips back. The edits of the \
             audio clips after the freeze go away.",
        ),
        tool::<TrackArgs>(
            "track_flatten",
            "Convert a track to audio for good, like `track_freeze` but with no way back to MIDI. \
             Runs in the background like `track_freeze`.",
        ),
        tool::<TrackArgs>(
            "track_bounce",
            "Render a track after its effects to a new audio track after it and mute the track. \
             Runs in the background like `track_freeze`.",
        ),
        tool::<TrackPresetSaveArgs>(
            "track_preset_save",
            "Save a track as a preset for other projects: the instrument, the devices, the color, \
             the volume, the pan, the sends and the routing, without clips and automation.",
        ),
        tool::<TrackPresetLoadArgs>(
            "track_preset_load",
            "Add the track of a track preset, factory or user. Sends and routing go to the tracks \
             with the same names. `messages` tells what this project does not have.",
        ),
        tool::<BounceRangeArgs>(
            "bounce_range",
            "Render a range of tracks after their effects, before the fader, to an audio track \
             below each track with the same fader, pan and sends, as one undo step. `in_place` \
             removes the clips of the range from the source, so the song sounds the same. Runs in \
             the background like `track_freeze`.",
        ),
        tool::<TrackSetArgs>(
            "track_set",
            "Change the name, mute, solo, arm, volume or pan of a track, or the mute and solo of a drum pad (`pad`).",
        ),
        tool::<ClipCreateArgs>(
            "clip_create",
            "Make an empty MIDI clip in a session slot (`scene`) or on the timeline (`bar`). Gives the clip.",
        ),
        tool::<ClipArgs>(
            "notes_read",
            "Give the notes of a MIDI clip: index, pitch, note name, start and length in beats, velocity, chance, muted, and pitch_offset, pan_offset, decay_offset of drum hits.",
        ),
        tool::<NotesWriteArgs>(
            "notes_write",
            "Replace, add or remove notes of a MIDI clip. Times are in beats from the clip start. At most 1000 notes.",
        ),
        tool::<LaunchArgs>(
            "launch",
            "Launch a scene, or the slot of one track in a scene, in the Session view, or play the scenes in order. Only the clips of the grid play then, in a loop: the arrangement is silent on all tracks until `transport` with `action: play`, or the console command `arrangement`.",
        ),
        tool::<StopArgs>(
            "stop_clips",
            "Stop the session clips of one track or of all tracks. The tracks are silent then: they do not go back to the arrangement.",
        ),
        tool::<BrowserArgs>(
            "browser_search",
            "Find instruments, effects, plugins, presets, track presets, kits and samples. Gives the keys for `device_add`.",
        ),
        tool::<CandidatesArgs>(
            "candidates",
            "Show or change the candidates: at most 32 browser items that wait for a choice of the person. Use it when the person asks for a few sounds, for example \"five kicks that fit this bass\": add them here and do not choose for the person. In the browser of the window, the person hears them one after the other (Shift+Right) and keeps one. It changes no project and makes no undo step. `in_browser` is false for a file outside the folders of the browser: it shows no row there. The person can add the folder in the browser.",
        ),
        tool::<NotesArgs>(
            "notes",
            "Show or change the text notes of the project: at most 200 ideas and open points of the person and of agents (not MIDI notes: see `notes_read`). Read them at the start of the work on a song. Use `add` to leave a finding that you do not fix now, for example \"the bass covers the kick\", with its `bar` and `track`. A note makes no undo step, and an undo changes no note. `done` sets a note to done. You cannot remove an open note of the person. `last_edits` has the names of the last edits before the last save.",
        ),
        tool::<DeviceAddArgs>(
            "device_add",
            "Add a browser item: an instrument, an effect, a preset, a kit or a sample, to a track, a return track, the master, a slot or a drum pad. Gives the new devices. A preset that goes into a device that exists (the instrument of `track`, or `replace_device`) gives `preset`: the device, the preset name and the changed parameters with the old and the new value (at most 20). A preset for another instrument goes to a new track: `preset` names the new track and the changes from the start values, and `note` tells it.",
        ),
        tool::<DeviceArgs>("device_remove", "Remove a device."),
        tool::<DeviceArgs>("device_bypass", "Turn the bypass of a device on or off."),
        tool::<ParamsArgs>(
            "params_read",
            "Give the parameters of a device or of the instrument of a track: number, name, value, text with unit, range and steps. `idle` tells why a parameter does nothing now (a band of a Distortion or a point of an EQ that is not there).",
        ),
        tool::<ParamSetArgs>(
            "param_set",
            "Set a parameter of a device or of the instrument of a track, by name or number, with a number or a text with the unit.",
        ),
        tool::<SynthReadArgs>(
            "synth_patch_read",
            "Give the full state of a synth as JSON: Synth v2, Supernova, Mono, Sketch, FM6, Workstation or Sounder Patch (`track`), or a Sounder Patch effect (`device`). It has each parameter with its name, unit and text value, the effect chain of Synth v2 in its order, the Mod kit routes by names (\"LFO 3\" → \"Filter 1 cutoff\") with the kit LFOs, envelopes and lanes, the user wavetables of the oscillators of Synth v2 and Supernova (name, factory or not, frames, and the samples only with `samples`), the operator routing of FM6 (an algorithm, or the matrix links by operator numbers and the outputs), the voice route by node names, the note sequencer of Mono (the steps of its note lane: semitones from the played key, gate, velocity, slide, accent), the sample zones of Workstation (file, root, key and velocity ranges, tune, gain, loop, round robin group), and the patch of a Sounder Patch (modules, cables, Core code, panel) with the module parameters by names. `patch_warnings` tells when a Granular module reads a sample that is silent in most of its length (its grains there are silent). Give any part of the same shape to `synth_patch_write`.",
        ),
        tool::<SynthWriteArgs>(
            "synth_patch_write",
            "Change the state of a synth with a JSON patch of the shape of `synth_patch_read`: the given parts and parameters change, the others stay. Sounder checks the whole patch first and gives each error with its path (for example `mods.routes[1].target: No parameter`): then nothing changes. All changes are one undo step. `dry_run` checks and lists the changes without a change. `zones` (Workstation) replaces all zones: each zone takes a WAV `file` in an allowed folder or keeps the sample of zone N of the read (`zone`). `sequencer` (Mono) sets the steps of the note lane (a new note lane if none) and `on`/`hold`.",
        ),
        tool::<ModRouteArgs>(
            "mod_route",
            "Add, change or remove one modulation route of the Mod kit of a Synth v2, Supernova, Mono, FM6 or Workstation by names: a source (\"LFO 3\", \"Env 4\", \"Velocity\", \"Macro 1\") to a target parameter (\"Filter 1 cutoff\") or the amount of another route (\"route 2\"), with the amount, bipolar, curve and aux. `settings` sets the kit LFO, envelope or lane of the source (rate, shape, attack...). A new kit modulator gets the default settings. One undo step.",
        ),
        tool::<WavetableArgs>(
            "wavetable_make",
            "Make a wavetable on oscillator 1, 2 or 3 of a Synth v2 (or the wavetable oscillator of a Supernova: oscillator 1) and make the oscillator play it: from a formula of x (phase) and y (frame position), from harmonic levels (one list for each frame, or key frames with a spectral or crossfade morph), from a factory table by name, or from audio (an audio clip of the project or a part of it, or a file in an allowed folder). One undo step. `Osc N shape` (Supernova: `Table position`) is the position in the table: a `mod_route` to it sweeps the frames.",
        ),
        tool::<ModulationArgs>(
            "modulation_set",
            "Make a parameter a target of a modulator, change its amount, or remove it. Add a modulator first with `device_add` and the key `effect:lfo`, `effect:follower`, `effect:steps` or `effect:randommod`. The envelope follower follows its input, or the side-chain of the device.",
        ),
        tool::<AutomationArgs>(
            "automation_read",
            "Give the target name, its value without automation (the fader or the knob) and the points of an automation lane in beats.",
        ),
        tool::<AutomationArgs>(
            "automation_write",
            "Add points to an automation lane, or replace its points. `shape` writes a ramp, saw, triangle, sine, square or pump (side-chain pumping) into a beat range as normal points.",
        ),
        tool::<NotesTransformArgs>(
            "notes_transform",
            "Change the notes of a MIDI clip, all or the given indices: transpose in the scale, invert, reverse, stretch, humanize, strum, arpeggiate, chop, join, velocity ramp or spread, length, mute, chance, velocity range, drum_offset (pitch, pan, decay of drum hits). Gives the changed notes.",
        ),
        tool::<NotesGenerateArgs>(
            "notes_generate",
            "Fill a MIDI clip, or a range of it, with new notes: a Euclidean rhythm, chords or a melody in the project scale, or a bass line from the chords of another clip. Gives the new notes.",
        ),
        tool::<ScaleArgs>(
            "scale_set",
            "Set the project scale (root and scale) or remove it. The scale tools and generators use it.",
        ),
        tool::<SceneSetArgs>(
            "scene_set",
            "Change a scene: its name, its length in bars, its repeats, and the tempo and the time signature that its launch sets.",
        ),
        tool::<SamplerWarpArgs>(
            "sampler_warp",
            "Make a sampler sample follow the project tempo with its pitch (warp), or play at its own speed.",
        ),
        tool::<TrackInputArgs>(
            "track_input",
            "Set when a track plays its input (monitor), let an armed audio track record the master output (resampling), or let a MIDI track play the notes of another MIDI track.",
        ),
        tool::<ChainInstrumentArgs>(
            "chain_instrument",
            "Set the instrument of a chain of an instrument rack: a built-in synth, the sampler, a plugin, or none.",
        ),
        tool::<ClipGrooveArgs>(
            "clip_groove",
            "Play a MIDI clip with a groove of the groove pool, or remove its groove. The notes do not change.",
        ),
        tool::<ClipWarpArgs>(
            "clip_warp",
            "Let an audio clip (a timeline clip or a session slot) follow the project tempo: turn warp on or off, set the original tempo of the audio or the length in bars, and the warp mode. `quantize` puts the hits of a timeline clip on a grid with warp markers. `project_info` gives the warp of each audio clip.",
        ),
        tool::<ClipStretchArgs>(
            "clip_stretch",
            "Stretch a timeline clip with its content: the notes, the clip envelopes and the loop of a MIDI clip, or the warp of an audio clip. An audio clip without warp gets warp. The start stays.",
        ),
        tool::<SectionPlaceArgs>(
            "section_move",
            "Move a section of the song before another section. A section goes from its locator to the next locator, the last one to the end of the song. Its clips, take lanes, automation, tempo points, time signatures and locators on all tracks move with it.",
        ),
        tool::<SectionPlaceArgs>(
            "section_duplicate",
            "Put a copy of a section of the song after it, or before another section. The later sections move later.",
        ),
        tool::<SectionArgs>(
            "section_delete",
            "Delete a section of the song with its time on all tracks. The later sections move earlier.",
        ),
        tool::<ScenesToArrangementArgs>(
            "scenes_to_arrangement",
            "Make the song from the scenes: copy them one after the other into the arrangement, each with its repeats, a locator with its name, its tempo and its time signature. The result sounds like the Session. Or copy only the clips of some tracks. One undo step.",
        ),
        tool::<SectionArgs>(
            "section_to_scene",
            "Make a new scene from a section of the song, with one clip for each track. The arrangement does not change.",
        ),
        tool::<PluginRestartArgs>(
            "plugin_restart",
            "Start a crashed plugin process again, with the last state or with the default values.",
        ),
        tool::<RenderArgs>(
            "render",
            "Render the project to WAV files in the agent folder of the project and analyze them. You cannot hear: the analysis gives the peak, RMS, loudness (LUFS), true peak (dBTP), loudness range, frequency bands, transients, tempo (`tempo_bpm`, and `tempo_candidates`: the detected tempo and its half or double; with a project tempo that fits a candidate, `tempo_bpm` is that candidate) and main pitch. `detail` adds numbers over time (each bar, third octaves, true-peak places, stereo bands), `images` adds a spectrogram and a loudness picture, `views` picks the pictures (`spectrogram`, `loudness`, `low_end`: 20-300 Hz with note names to tell the kick from the bass, `stem_panel`: one small spectrogram per track on one time axis, to see which track sits where in time and frequency), `stems` adds one analysis for each track and return track, `track` renders one track alone. The spectrograms have a dB color scale (0 dB is a full-scale sine). The project does not change. At most 10 minutes. Sends progress messages when the request has a progress token, and stops when the request is cancelled.",
        ),
        tool::<AnalyzeArgs>(
            "analyze_file",
            "Analyze an audio file like `render` does, with the same `detail`, `images` and `views` options (no `stem_panel`). The integrated loudness needs 0.4 s of sound: for a one-shot (a drum hit) use `momentary_max_lufs` (the loudest 400 ms) and the peak, and `loudness_note` tells it.",
        ),
        tool::<RenderDiffArgs>(
            "render_diff",
            "Render a range now and in a second state, and give the difference: loudness, true peak, peak, RMS, the 7 bands and the 31 third-octave bands in dB (now minus the other state), with a PNG picture of the difference spectrogram (orange: louder now, blue: quieter now, with a dB scale). The other state is the project some undo steps back (`undo_steps`) or with one device bypassed (`bypass_device`). Use it to see what an edit did to the sound. The project does not change.",
        ),
        tool::<VariantsArgs>(
            "render_variants",
            "Compare 2 to 6 tries of one change in one call, without a change of the project: a parameter value (`change: \"param\"`, for example 3 cutoff values), a preset, a device on or bypassed, a track volume (a fader level such as `-6 dB`, or a change such as `-3 dB change`), or a synth patch (`change: \"patch\"`, `values` are patches of `synth_patch_write`, for example the `patch` of each move of `timbre_compare`). Each variant renders on a copy of the project. Gives for each variant the loudness, true peak, the 7 bands, how much of the changed track is heard in the mix, and the difference to the current state, with one PNG picture of a spectrogram of each variant on one dB color scale. Only the tracks that the change reaches render for each variant: the rest renders one time and stays in a cache. A volume change on a track with volume automation moves the automation points by the same difference. The `note` tells when a change has no effect (a drum pad Decay with a sustain of 100 %, no audible difference in any variant). With `reference` (a sample in an allowed folder) each variant also gets the timbre distance of the changed track alone to the sample (`reference_distance`), and `closest` names the closest variant.",
        ),
        tool::<MixAuditArgs>(
            "mix_audit",
            "Tell for each track (also inside a group) if it is heard in the mix: its audible share (its loudness in the mix against its loudness alone, from a partial loudness model in critical bands), a mark (not heard, low, good, too loud), the band where it drowns and the track that covers it there, and a ranking of the most masked parts. `track` puts the answer for one track in the summary (\"can the arpeggio be heard?\"). The project does not change.",
        ),
        tool::<RhythmArgs>(
            "rhythm_check",
            "Render each drum part alone and check the groove: the timing of the hits against the 1/16 grid (mean and spread in ms: \"the beat drags\"), the swing, the punch of the hits (the first 30 ms against the body, the crest factor, the attack time: \"the snare has no punch\"), flams (two notes or two parts under 15 ms apart; parts whose notes start together are a layer, not a flam; a written 1/32 note or roll counts from its note), and the side-chain depth of each ducked track in each bar. FX hits (`fx_hits`: the end of a build such as a reverse cymbal or a riser, a slow swell, or a hit with no note of its MIDI part, such as the tail of an impact) are not in the timing and make no flams. The project does not change.",
        ),
        tool::<RepetitionArgs>(
            "repetition_check",
            "Render the mix and find the bars that repeat (audio and MIDI similarity: \"bars 41-56 repeat every 2 bars at 87 %\"), the longest stretch without a change (no part comes in or stops, no new note pattern, no automation: \"nothing changes for 16 bars\"), the moments that bring something new, and the novelty of each bar, as a table and a PNG picture with the columns of the song map. The project does not change.",
        ),
        tool::<MapArgs>(
            "arrangement_map",
            "Give the map of the song: for each bar the section (locator), the loudness, the transients, the punch of the hits, the novelty (see `rhythm_check` and `repetition_check`), the MIDI notes and the tracks that play, as a table and as a PNG picture with a row for each track. The project does not change.",
        ),
        tool::<MusicCheckArgs>(
            "music_check",
            "Check the MIDI parts of a range like a musician reads a score: the chord of each bar, the key that the notes fit, the notes out of the scale, clashes between two parts (minor second, minor ninth, a tritone outside the chord), bass notes on a beat that are not in the chord, two parts on the same pitch (masking), the range of each part and the notes in each bar. `audio` (default true) also renders each pitched MIDI track alone and gives the chord of each bar and the key from the audio (a chroma without overtones) next to the chords of the notes, the bars where they differ (\"bar 19: the MIDI says C# major, the audio sounds like D# major\") and each part that sounds shifted from its notes (a preset with another pitch). A chord and its relative seventh chord with the same notes agree. The project scale is the key when it holds the notes and fits nearly as well as the best key (`best_fit`). A Mono with its note sequencer counts with the notes of its steps, not the held keys (`notices`). A part with no clear pitch in its render (a fit under 40 %: speech shots, noise, a granular cloud) is not in the key, chord and clash checks (`unpitched_parts`). `audio: false` reads only the notes. The project does not change.",
        ),
        tool::<PatternArgs>(
            "pattern_view",
            "Give the notes of one MIDI track as a text grid: one row for each pitch (drum pads by name), one column for each step, a digit 1 to 9 for a note start with its velocity, `-` for a held note, `.` for silence, `|` at each bar.",
        ),
        tool::<MaskingArgs>(
            "masking",
            "Render each track alone and find the parts that sound in the same frequency band at the same time (they mask each other), with the overlap and the level difference, and check the side-chain: how much each part ducks on the kick. The project does not change.",
        ),
        tool::<SoundCheckArgs>(
            "sound_check",
            "Render one MIDI track alone and compare its sound with its notes: notes that sound in another octave, notes off pitch, a pitch that moves in a note (glide, pitch envelope), releases that fill the rest before the next note, drum notes that give no sound. When the harmonics fit the written note better than the detected pitch (a formant or a strong overtone), the note counts as written (`formant_notes`). A note with no single clear pitch (noise, an interval of two oscillators, an inharmonic sound) is not judged (`unclear_notes`): use `music_check` for the chords of its audio. A detuned stack (a supersaw) with the written pitch class as its strongest counts as written (`pitch_class_notes`), without an octave check. A Mono with its note sequencer is checked with the notes of its steps, not the held keys. The notes at the two ends of a slide are not judged (`notices`). For a silent render of a Granular module on a sample with long silence, `notices` tells the cause. The project does not change.",
        ),
        tool::<ReferenceArgs>(
            "reference_compare",
            "Compare the project with a reference track (an audio file of the user in an allowed folder): loudness, loudness range, true peak, tempo, key, stereo width and the tone balance in third octaves without the loudness, with a PNG picture of both tone curves. The project does not change.",
        ),
        tool::<TimbreArgs>(
            "timbre_compare",
            "Compare the sound of a track (its render alone) or of an instrument preset (one note) with a reference sample in an allowed folder: brightness (spectral centroid), attack (rise time of the notes), noise (spectral flatness), stereo width, the spectral envelope (MFCC distance, loudness-free) and the tone balance in third octaves, in words (\"Lead sync is darker and softer than the reference\") with the parameters of the track or the preset that most likely close the gap (filter cutoff, drive, attack, noise, unison), and a PNG picture of both tone curves. For the synth of a track it also gives concrete `moves` with values: patches of `synth_patch_write` (parameters, the effect chain of Synth v2) and `mod_route` calls (a kit envelope on the cutoff), and a ready `try` call of `render_variants` with the moves as variants and the sample as `reference`. The project does not change.",
        ),
        tool::<ProfileBuildArgs>(
            "profile_build",
            "Make a genre profile from 3 to 10 reference tracks of the user (audio files in allowed folders, at most 256 MB each): for each section (intro, drop, break, outro, found from the loudness of the bars) the loudness, the loudness range, the share of the length, the tone balance in third octaves and 7 bands, the stereo width in 3 bands, the punch of the hits and the events per second, and for the whole tracks the tempo, loudness, loudness range and true peak, each as the mean, the lowest and the highest value of the references. The profile is a small JSON file in the agent folder of Sounder. The audio is not copied and does not leave the computer. The project does not change.",
        ),
        tool::<ProfileCompareArgs>(
            "profile_compare",
            "Render the song and compare it with a profile of `profile_build`, section by section (intro, drop, break, outro, found in the same way from the loudness of the bars): the values outside the range of the references, the biggest difference first, each with a text (\"Drop: quieter by 2.3 LU\") and a hint, and a PNG picture of the loudness of each bar against the range of each section and of the tone curves of each section (the references: grey mean and range, the song: orange). Use it for \"make it sound more like the references\". The project does not change.",
        ),
        tool::<PresetArgs>(
            "preset_info",
            "Give the facts of a preset without a render: the device, the tags, a description of the sound or the effect, and for built-in devices the parameters that differ from the defaults.",
        ),
        tool::<PreviewArgs>(
            "preset_preview",
            "Render one note (or a chord) of an instrument preset in a project of its own and describe the sound in numbers and words: loudness, brightness (spectral centroid), tonal or noisy (flatness), attack, sustain, length of the tail, the pitch that sounds, pitch movement and stereo width. Use it to compare presets before `device_add`. The project does not change.",
        ),
        tool::<ScreenshotArgs>(
            "screenshot",
            "Give a PNG picture of the Sounder window. Only when Sounder runs with its window.",
        ),
        tool::<UiFindArgs>(
            "ui_find",
            "Find widgets of the Sounder window by their label: gives the label, the kind, the place (x, y, width, height in points) and if the widget is enabled. Only when Sounder runs with its window.",
        ),
        tool::<UiClickArgs>(
            "ui_click",
            "Click a widget of the window (by its label) or a point, like a person with the mouse. Use `screenshot` or `project_info` to see the result. Only when Sounder runs with its window.",
        ),
        tool::<UiDragArgs>(
            "ui_drag",
            "Drag with the mouse from one widget or point of the window to another, for example a browser item to a track. Only when Sounder runs with its window.",
        ),
        tool::<UiKeyArgs>(
            "ui_key",
            "Press a key with its modifiers in the window, or type a text into the focused field. Only when Sounder runs with its window.",
        ),
        tool::<TaskNextArgs>(
            "task_next",
            "Companion mode: take the next task that the person asks in the Sounder window (\"Ask the agent\"). Waits up to `wait_seconds` for a task. A task has a text, a level (read_only, suggest or apply), a scope (the tracks you can change) and the context. Work on it with the other tools, give progress with `task_progress` and end it with `task_done`. Call task_next again for the next task.",
        ),
        tool::<ContextArgs>(
            "context_read",
            "Companion mode: give the context of a task: the thing the person asked about (a track, a clip, a device, a time range, a file or the master), the scope, the tracks of the scope, and the tempo, the key and the master loudness at the ask and now.",
        ),
        tool::<TaskProgressArgs>(
            "task_progress",
            "Companion mode: show one progress line of a task to the person in the agent panel.",
        ),
        tool::<TaskDoneArgs>(
            "task_done",
            "Companion mode: end a task with a report for the person (text, numbers before and after, pictures of the agent folder). An apply task becomes one undo step. A suggest task leaves a proposal that the person keeps or throws away.",
        ),
        tool::<TaskArgs>(
            "proposal_begin",
            "Companion mode: open a proposal for a suggest task before the first edit. The first edit opens it too. All edits of the task are then one undo step that the person can listen to as A (original) and B (proposal).",
        ),
        tool::<TaskArgs>(
            "proposal_commit",
            "Companion mode: a suggest task cannot commit its proposal: the person keeps or throws it away. Gives the reason.",
        ),
        tool::<TaskArgs>(
            "proposal_drop",
            "Companion mode: throw away your own proposal of a running suggest task: the project is as before it. Use it to start again.",
        ),
        tool::<ConsoleArgs>(
            "console",
            "Run one console command of Sounder (see the resource sounder://console-help). It has all functions, for example `transform`, `generate`, `scale`, `quantize`, `send`, `scene`, `follow`. Commands that read files can use only the allowed folders. `export` answers when the file is done, with progress messages. An MP3 export gives the loudness and the true peak of the decoded MP3, and a warning with a `margin=` value when the encoder put the true peak over -1 dBTP and over the mix. `export lufs=-9 tp=-1` brings the file to a loudness with one gain under a true peak limit and tells how much is missing. Gives the printed answer and the messages.",
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_schemas_are_objects() {
        let tools = definitions();
        let mut names: Vec<_> = tools.iter().map(|t| t.name.clone()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), tools.len());
        for tool in &tools {
            assert_eq!(
                tool.input_schema.get("type").and_then(|t| t.as_str()),
                Some("object"),
                "{}",
                tool.name
            );
        }
    }

    /// The tool schemas are a contract with the agents: a change must be on purpose.
    /// After a planned change, write the new snapshot with
    /// `SOUNDER_UPDATE_SNAPSHOT=1 cargo test tool_schemas_match_snapshot`.
    #[test]
    fn tool_schemas_match_snapshot() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp/tools.snapshot.json");
        let text = serde_json::to_string_pretty(&definitions()).unwrap() + "\n";
        if std::env::var_os("SOUNDER_UPDATE_SNAPSHOT").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        let snapshot = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            snapshot == text,
            "The tool schemas changed. Check the change, then update {} (see the test doc).",
            path.display()
        );
    }
}
