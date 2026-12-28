//! The tools that compare with references of the user.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::controller::Controller;
use crate::mcp::agent::Files;
use crate::mcp::paths::AgentPath;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};
use crate::mcp::{checks, ears, profile, timbre};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "reference_compare",
            about: "Compare the project with a reference track (an audio file of the user in an allowed folder): loudness, loudness range, true peak, tempo, key, stereo width and the tone balance in third octaves without the loudness, with a PNG picture of both tone curves. The project does not change.",
            answer: "`reference`, `project`, `difference` (`loudness_lu`, `bands_db`, `third_octaves_db`, `stereo`), `pictures`",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: ReferenceArgs, _| {
                let path = agent.files.path(c, &args.path)?;
                checks::reference_compare(c, path, &args)
            }),
        },
        Tool {
            name: "timbre_compare",
            about: "Compare the sound of a track (its render alone) or of an instrument preset (one note) with a reference sample in an allowed folder: brightness (spectral centroid), attack (rise time of the notes), noise (spectral flatness), stereo width, the spectral envelope (MFCC distance, loudness-free) and the tone balance in third octaves, in words (\"Lead sync is darker and softer than the reference\") with the parameters of the track or the preset that most likely close the gap (filter cutoff, drive, attack, noise, unison), and a PNG picture of both tone curves. For the synth of a track it also gives concrete `moves` with values: patches of `synth_patch_write` (parameters, the effect chain of Synth v2) and `mod_route` calls (a kit envelope on the cutoff), and a ready `try` call of `render_variants` with the moves as variants and the sample as `reference`. The project does not change.",
            answer: "`subject` and `reference` (each `name`, `centroid_hz`, `attack_ms`, `flatness`, `width_percent`, `pitch`, `loudness_lufs`), `difference` (`brightness_percent`, `attack_ms`, `flatness`, `width_percent`, `mfcc_distance`, `bands_db`), `words`, `suggestions` (list of `param`, `device`, `track`, `now`, `direction`, `reason`), `moves` (list of `what`, `reason`, `tool`, `args`, `patch`), `try` (a `render_variants` call), `pictures`",
            transport: Transport::Never,
            paths: &["path"],
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: TimbreArgs, _| {
                timbre_compare(&mut agent.files, c, &args)
            }),
        },
        Tool {
            name: "profile_build",
            about: "Make a genre profile from 3 to 10 reference tracks of the user (audio files in allowed folders, at most 256 MB each): for each section (intro, drop, break, outro, found from the loudness of the bars) the loudness, the loudness range, the share of the length, the tone balance in third octaves and 7 bands, the stereo width in 3 bands, the punch of the hits and the events per second, and for the whole tracks the tempo, loudness, loudness range and true peak, each as the mean, the lowest and the highest value of the references. The profile is a small JSON file in the agent folder of Sounder. The audio is not copied and does not leave the computer. The project does not change.",
            answer: "`profile`, `file`, `bytes`, `references` (list of `file`, `seconds`, `tempo_bpm`, `loudness_lufs`, `sections`), `table`",
            transport: Transport::Never,
            paths: &["paths[]", "folder"],
            effect: Effect::Listens,
            body: Body::worker(|agent, c, args: ProfileBuildArgs, _| {
                profile_build(&agent.files, c, &args)
            }),
        },
        Tool {
            name: "profile_compare",
            about: "Render the song and compare it with a profile of `profile_build`, section by section (intro, drop, break, outro, found in the same way from the loudness of the bars): the values outside the range of the references, the biggest difference first, each with a text (\"Drop: quieter by 2.3 LU\") and a hint, and a PNG picture of the loudness of each bar against the range of each section and of the tone curves of each section (the references: grey mean and range, the song: orange). Use it for \"make it sound more like the references\". The project does not change.",
            answer: "`profile`, `references`, `range`, `song` (`seconds`, `tempo_bpm`, `loudness_lufs`, `sections` (list of `kind`, `bars`, `from_seconds`, `to_seconds`, `locators`)), `differences` (list of `section`, `measure`, `song`, `references_mean`, `references_min`, `references_max`, `difference`, `unit`, `text`, `hint`), `table`, `note`, `pictures`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: ProfileCompareArgs, _| {
                profile::profile_compare(c, &args)
            }),
        },
    ]
}

/// Prepare `timbre_compare`: check the file and the preset.
fn timbre_compare(
    files: &mut Files,
    c: &mut Controller,
    args: &TimbreArgs,
) -> Result<ears::Task, String> {
    let path = files.path(c, &args.path)?;
    let preset = match &args.preset {
        Some(key) => Some(files.preset_path(c, key)?),
        None => None,
    };
    timbre::timbre_compare(c, path, preset, args)
}

/// Prepare `profile_build`: check each file, also the files of a folder.
fn profile_build(
    files: &Files,
    c: &mut Controller,
    args: &ProfileBuildArgs,
) -> Result<ears::Task, String> {
    let paths = match (&args.paths, &args.folder) {
        (Some(paths), None) => paths
            .iter()
            .map(|path| files.path(c, path))
            .collect::<Result<Vec<_>, String>>()?,
        (None, Some(folder)) => profile::audio_files(&files.path(c, folder)?)?
            .iter()
            // A link in an allowed folder can point out of it.
            .map(|file| files.path(c, &file.to_string_lossy().as_ref().into()))
            .collect::<Result<Vec<_>, String>>()?,
        _ => return Err("Give one of `paths` and `folder`.".into()),
    };
    profile::profile_build(c, &args.name, paths)
}

/// The input of `reference_compare`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceArgs {
    /// The reference audio file in an allowed folder. A relative path is in
    /// the project folder.
    pub path: AgentPath,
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
    pub path: AgentPath,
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

/// The input of `profile_build`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileBuildArgs {
    /// The name of the profile: 1 to 64 letters, digits, spaces, `-` or `_`.
    /// A profile with the same name is replaced.
    pub name: String,
    /// The reference audio files (3 to 10) in allowed folders (give `paths` or `folder`).
    pub paths: Option<Vec<AgentPath>>,
    /// An allowed folder with 3 to 10 audio files: all of them are the
    /// references (give `paths` or `folder`).
    pub folder: Option<AgentPath>,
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
