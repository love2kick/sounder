//! The tools that render the project or read an audio file.

use schemars::JsonSchema;
use serde::Deserialize;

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
