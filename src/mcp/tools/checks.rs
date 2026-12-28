//! The tools that check the music and the mix.

use schemars::JsonSchema;
use serde::Deserialize;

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

/// The input of `sound_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SoundCheckArgs {
    /// The MIDI track.
    pub track: u32,
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
}
