//! The tools that render the project or read an audio file.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::controller::Controller;
use crate::mcp::agent::Files;
use crate::mcp::paths::AgentPath;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};
use crate::mcp::{ears, variants};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "render",
            about: "Render the project to WAV files in the agent folder of the project and analyze them. You cannot hear: the analysis gives the peak, RMS, loudness (LUFS), true peak (dBTP), loudness range, frequency bands, transients, tempo (`tempo_bpm`, and `tempo_candidates`: the detected tempo and its half or double; with a project tempo that fits a candidate, `tempo_bpm` is that candidate) and main pitch. `detail` adds numbers over time (each bar, third octaves, true-peak places, stereo bands), `images` adds a spectrogram and a loudness picture, `views` picks the pictures (`spectrogram`, `loudness`, `low_end`: 20-300 Hz with note names to tell the kick from the bass, `stem_panel`: one small spectrogram per track on one time axis, to see which track sits where in time and frequency), `stems` adds one analysis for each track and return track, `track` renders one track alone. The spectrograms have a dB color scale (0 dB is a full-scale sine). The project does not change. At most 10 minutes. Sends progress messages when the request has a progress token, and stops when the request is cancelled.",
            answer: "`seconds`, `files` (list of `file`, `analysis`), `stems` (list of `name`, `kind`, `group`, `file`, `loudness_lufs`, `rms_dbfs`, `peak_dbfs`, `share_percent`, `under_100hz_percent`, `note`, `bands`), `stems_table`, `stems_note`, `detail`, `pictures` (list of `name`, `file`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: RenderArgs, progress| ears::render(c, args, progress)),
        },
        Tool {
            name: "analyze_file",
            about: "Analyze an audio file like `render` does, with the same `detail`, `images` and `views` options (no `stem_panel`). The integrated loudness needs 0.4 s of sound: for a one-shot (a drum hit) use `momentary_max_lufs` (the loudest 400 ms) and the peak, and `loudness_note` tells it.",
            answer: "`file`, `analysis` (`peak_dbfs`, `rms_dbfs`, `loudness_lufs`, `momentary_max_lufs`, `loudness_note`, `true_peak_dbtp`, `bands`, `under_100hz_percent`, `tempo_bpm`, `tempo_candidates`, `pitch_note`), `detail`, `pictures`",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: AnalyzeArgs, _| {
                let path = agent.files.path(c, &args.path)?;
                ears::analyze(c, path, &args)
            }),
        },
        Tool {
            name: "render_diff",
            about: "Render a range now and in a second state, and give the difference: loudness, true peak, peak, RMS, the 7 bands and the 31 third-octave bands in dB (now minus the other state), with a PNG picture of the difference spectrogram (orange: louder now, blue: quieter now, with a dB scale). The other state is the project some undo steps back (`undo_steps`) or with one device bypassed (`bypass_device`). Use it to see what an edit did to the sound. The project does not change.",
            answer: "`range`, `compared`, `now`, `other`, `difference`, `pictures`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: RenderDiffArgs, _| ears::render_diff(c, args)),
        },
        Tool {
            name: "render_variants",
            about: "Compare 2 to 6 tries of one change in one call, without a change of the project: a parameter value (`change: \"param\"`, for example 3 cutoff values), a preset, a device on or bypassed, a track volume (a fader level such as `-6 dB`, or a change such as `-3 dB change`), or a synth patch (`change: \"patch\"`, `values` are patches of `synth_patch_write`, for example the `patch` of each move of `timbre_compare`). Each variant renders on a copy of the project. Gives for each variant the loudness, true peak, the 7 bands, how much of the changed track is heard in the mix, and the difference to the current state, with one PNG picture of a spectrogram of each variant on one dB color scale. Only the tracks that the change reaches render for each variant: the rest renders one time and stays in a cache. A volume change on a track with volume automation moves the automation points by the same difference. The `note` tells when a change has no effect (a drum pad Decay with a sustain of 100 %, no audible difference in any variant). With `reference` (a sample in an allowed folder) each variant also gets the timbre distance of the changed track alone to the sample (`reference_distance`), and `closest` names the closest variant.",
            answer: "`range`, `change`, `now`, `variants` (list of `variant`, `label`, `loudness_lufs`, `true_peak_dbtp`, `peak_dbfs`, `bands_db`, `track_audible_percent`, `track_mark`, `track_drowns_in`, `vs_now`, `reference_distance`), `closest`, `table`, `note`, `pictures`",
            transport: Transport::Never,
            paths: &["reference", "values[].zones[].file"],
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: VariantsArgs, _| {
                render_variants(&mut agent.files, c, args)
            }),
        },
    ]
}

/// Prepare `render_variants`: check the files and the presets of the values and the reference.
fn render_variants(
    files: &mut Files,
    c: &mut Controller,
    mut args: VariantsArgs,
) -> Result<ears::Task, String> {
    for value in &mut args.values {
        files.check_zones(c, value)?;
    }
    let presets = match args.change {
        VariantChange::Preset => args
            .values
            .iter()
            .map(|key| {
                let key = key.as_str().ok_or("Give the preset keys as texts.")?;
                files.preset_path(c, key)
            })
            .collect::<Result<Vec<_>, String>>()?,
        _ => Vec::new(),
    };
    let reference = files.optional_path(c, args.reference.as_ref())?;
    variants::render_variants(c, args, presets, reference)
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
    pub path: AgentPath,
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
    pub reference: Option<AgentPath>,
    /// Also give one PNG picture with a spectrogram of each variant on one
    /// color scale (default true).
    pub images: Option<bool>,
    /// The width of the picture in pixels (400 to 2400, default 1200).
    pub image_width: Option<u32>,
    /// The height of each spectrogram in pixels (240 to 1400, default 320).
    pub image_height: Option<u32>,
}
