//! The tools that compare with references of the user.

use schemars::JsonSchema;
use serde::Deserialize;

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
