//! The tools of the full state of a synth.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::mcp::paths::AgentPath;
use crate::mcp::synth;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "synth_patch_read",
            about: "Give the full state of a synth as JSON: Synth v2, Supernova, Mono, MDRC, Sketch, FM6, Workstation or Sounder Patch (`track`), or a Sounder Patch effect (`device`). It has each parameter with its name, unit and text value, the effect chain of Synth v2 in its order, the Mod kit routes by names (\"LFO 3\" → \"Filter 1 cutoff\") with the kit LFOs, envelopes and lanes, the user wavetables of the oscillators of Synth v2 and Supernova (name, factory or not, frames, and the samples only with `samples`), the operator routing of FM6 (an algorithm, or the matrix links by operator numbers and the outputs), the voice route by node names, the note sequencer of Mono (the steps of its note lane: semitones from the played key, gate, velocity, slide, accent), the sample zones of Workstation (file, root, key and velocity ranges, tune, gain, loop, round robin group), the frame tables of MDRC (`frame_tables`: wave, pitch, pulse and cutoff steps on the frames of the frame clock), and the patch of a Sounder Patch (modules, cables, Core code, panel) with the module parameters by names. `patch_warnings` tells when a Granular module reads a sample that is silent in most of its length (its grains there are silent). Give any part of the same shape to `synth_patch_write`.",
            answer: "`synth`, `track` or `device`, `params` (list of `param`, `name`, `section`, `value`, `text`, `unit`), `fx_chain` (list of `fx`, `on`, `params`), `mods` (`routes` (list of `source`, `target`, `amount`, `bipolar`, `curve`, `aux`, `on`, `text`), `lfos`, `envelopes`, `lanes`, `follower`), `kit`, `waves` (`oscillators`: list of `osc`, `table`, `remap`), `fm_routing` (`routing`, `algorithm`, `links`, `outputs`), `route` (`links`, `responses`), `sequencer` (`on`, `hold`, `lane`, `length`, `sync`, `retrigger`, `steps`: list of `note`, `gate`, `velocity`, `slide`, `accent`), `zones` (list of `zone`, `name`, `file`, `root`, `keys`, `velocities`, `tune`, `gain`, `loop`, `group`, `embedded_seconds`), `frame_tables` (`wave`, `pitch`, `pulse`, `cutoff`: each with `steps`, `speed`, `loop`, `release`, `oscillators`), `patch`, `patch_params`, `patch_errors`, `patch_warnings`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|_, c, args: SynthReadArgs| synth::read(c, &args)),
        },
        Tool {
            name: "synth_patch_write",
            about: "Change the state of a synth with a JSON patch of the shape of `synth_patch_read`: the given parts and parameters change, the others stay. Sounder checks the whole patch first and gives each error with its path (for example `mods.routes[1].target: No parameter`): then nothing changes. All changes are one undo step. `dry_run` checks and lists the changes without a change. `zones` (Workstation) replaces all zones: each zone takes a WAV `file` in an allowed folder or keeps the sample of zone N of the read (`zone`). `sequencer` (Mono) sets the steps of the note lane (a new note lane if none) and `on`/`hold`. `frame_tables` (MDRC) changes the named tables and fields: `steps` is a list of texts, for wave `T`, `S`, `P`, `N` or several letters, `-` (no wave) or `.` (the knob), then `r`, `y`, `t` (ring, sync, test); for pitch `+7` (semitones), `=36` (a fixed key) or `k1` to `k8` (held keys, voice mode Mono); for pulse (0 to 4095) and cutoff (0 to 2047) `=2048` (set) or `+24*40` (add 24 at each of 40 moves). `speed` is the frames of a move (1 to 16), `loop` and `release` are step numbers from 1 or null, `oscillators` a list of 1 to 3, and no steps turn a table off.",
            answer: "`changes` (list of texts), `dry_run`",
            transport: Transport::Never,
            paths: &["patch.zones[].file"],
            effect: Effect::EditsSynth,
            body: Body::now(|agent, c, args: SynthWriteArgs| {
                let mut args = args;
                agent.files.check_zones(c, &mut args.patch)?;
                synth::write(c, &args)
            }),
        },
        Tool {
            name: "mod_route",
            about: "Add, change or remove one modulation route of the Mod kit of a Synth v2, Supernova, Mono, MDRC, FM6 or Workstation by names: a source (\"LFO 3\", \"Env 4\", \"Velocity\", \"Macro 1\") to a target parameter (\"Filter 1 cutoff\") or the amount of another route (\"route 2\"), with the amount, bipolar, curve and aux. `settings` sets the kit LFO, envelope or lane of the source (rate, shape, attack...). A new kit modulator gets the default settings. One undo step.",
            answer: "`route` (the number), `routes` (list of texts), `mods`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::EditsSynth,
            body: Body::now(|_, c, args: ModRouteArgs| synth::mod_route(c, &args)),
        },
        Tool {
            name: "wavetable_make",
            about: "Make a wavetable on oscillator 1, 2 or 3 of a Synth v2 (or the wavetable oscillator of a Supernova: oscillator 1) and make the oscillator play it: from a formula of x (phase) and y (frame position), from harmonic levels (one list for each frame, or key frames with a spectral or crossfade morph), from a factory table by name, or from audio (an audio clip of the project or a part of it, or a file in an allowed folder). One undo step. `Osc N shape` (Supernova: `Table position`) is the position in the table: a `mod_route` to it sweeps the frames.",
            answer: "`osc`, `table` (`name`, `factory`, `frames`), `wave`",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::EditsSynth,
            body: Body::now(|agent, c, args: WavetableArgs| {
                let file = agent.files.optional_path(c, args.path.as_ref())?;
                synth::wavetable_make(c, &args, file)
            }),
        },
    ]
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
    /// `frame_tables`, `patch`, `patch_params`). Only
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
    /// The track with a synth with a Mod kit.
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
    pub path: Option<AgentPath>,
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
