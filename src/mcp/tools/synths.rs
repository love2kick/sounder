//! The tools of the full state of a synth.

use schemars::JsonSchema;
use serde::Deserialize;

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
