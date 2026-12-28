//! The tools of the MCP server: names, descriptions and input types.
//!
//! The input types make the JSON schemas that agents see. Their doc comments
//! are the descriptions of the fields. Times in tools are in beats (quarter
//! notes) from the clip start or the song start. Track, device and clip
//! numbers are the numbers that `project_info` gives. Scene numbers start at 1.

pub(super) mod automation;
pub(super) mod browser;
pub(super) mod checks;
pub(super) mod clip_edits;
pub(super) mod clips;
pub(super) mod console;
pub(super) mod devices;
pub(super) mod note_tools;
pub(super) mod params;
pub(super) mod plugins;
pub(super) mod presets;
pub(super) mod project;
pub(super) mod project_info;
pub(super) mod references;
pub(super) mod render;
pub(super) mod scenes;
pub(super) mod sections;
pub(super) mod sources;
pub(super) mod synths;
pub(super) mod tasks;
pub(super) mod text_notes;
pub(super) mod tracks;
pub(super) mod window;

use std::sync::Arc;

use rmcp::handler::server::common::schema_for_type;
use rmcp::model::Tool;
use schemars::JsonSchema;

use super::args::NoArgs;
use automation::{AutomationArgs, ModulationArgs};
use browser::{BrowserArgs, CandidatesArgs};
use checks::{
    MapArgs, MaskingArgs, MixAuditArgs, MusicCheckArgs, PatternArgs, RepetitionArgs, RhythmArgs,
    SoundCheckArgs,
};
use clip_edits::{ClipGrooveArgs, ClipStretchArgs, ClipWarpArgs};
use clips::{ClipArgs, ClipCreateArgs, NotesWriteArgs};
use console::ConsoleArgs;
use devices::{DeviceAddArgs, DeviceArgs};
use note_tools::{NotesGenerateArgs, NotesTransformArgs, ScaleArgs};
use params::{ParamSetArgs, ParamsArgs};
use plugins::PluginRestartArgs;
use presets::{PresetArgs, PreviewArgs};
use project::{PathArgs, SaveArgs, TransportArgs};
use references::{ProfileBuildArgs, ProfileCompareArgs, ReferenceArgs, TimbreArgs};
use render::{AnalyzeArgs, RenderArgs, RenderDiffArgs, VariantsArgs};
use scenes::{LaunchArgs, SceneSetArgs, StopArgs};
use sections::{ScenesToArrangementArgs, SectionArgs, SectionPlaceArgs};
use sources::{ChainInstrumentArgs, SamplerWarpArgs, TrackInputArgs};
use synths::{ModRouteArgs, SynthReadArgs, SynthWriteArgs, WavetableArgs};
use tasks::{ContextArgs, TaskArgs, TaskDoneArgs, TaskNextArgs, TaskProgressArgs};
use text_notes::NotesArgs;
use tracks::{
    BounceRangeArgs, TrackAddArgs, TrackArgs, TrackPresetLoadArgs, TrackPresetSaveArgs,
    TrackSetArgs,
};
pub use window::{ScreenshotArgs, UiClickArgs, UiDragArgs, UiFindArgs, UiKeyArgs, UiPlace};

/// The most notes in one call of `notes_write`.
pub const MAX_NOTES: usize = 1_000;

/// The longest render in seconds.
pub const MAX_RENDER_SECONDS: f64 = 600.0;

/// The most session clips in one render.
pub const MAX_RENDER_CLIPS: usize = 64;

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
mod tests;
