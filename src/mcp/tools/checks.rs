//! The tools that check the music and the mix.

use schemars::JsonSchema;
use serde::Deserialize;

use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};
use crate::mcp::{audit, checks, ears, harmony, music, repetition, rhythm};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "mix_audit",
            about: "Tell for each track (also inside a group) if it is heard in the mix: its audible share (its loudness in the mix against its loudness alone, from a partial loudness model in critical bands), a mark (not heard, low, good, too loud), the band where it drowns and the track that covers it there, and a ranking of the most masked parts. `track` puts the answer for one track in the summary (\"can the arpeggio be heard?\"). The project does not change.",
            answer: "`range`, `parts` (list of `part`, `group`, `audible_percent`, `mark`, `loudness_share_percent`, `drowns_in`, `masked_by`, `text`), `not_in_mix` (list of `part`, `reason`), `ranking`, `table`, `note`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: MixAuditArgs, _| audit::mix_audit(c, args)),
        },
        Tool {
            name: "rhythm_check",
            about: "Render each drum part alone and check the groove: the timing of the hits against the 1/16 grid (mean and spread in ms: \"the beat drags\"), the swing, the punch of the hits (the first 30 ms against the body, the crest factor, the attack time: \"the snare has no punch\"), flams (two notes or two parts under 15 ms apart; parts whose notes start together are a layer, not a flam; a written 1/32 note or roll counts from its note), and the side-chain depth of each ducked track in each bar. FX hits (`fx_hits`: the end of a build such as a reverse cymbal or a riser, a slow swell, or a hit with no note of its MIDI part, such as the tail of an impact) are not in the timing and make no flams. The project does not change.",
            answer: "`range`, `beat` (`mean_ms`, `spread_ms`, `text`), `parts` (list of `part`, `hits`, `fx_hits`, `off_grid_hits`, `mean_ms`, `spread_ms`, `swing_percent`, `timing`, `punch_db`, `crest_db`, `attack_ms`, `punch`, `worst_hits`, `text`), `flams` (list of `parts`, `count`, `gap_ms`, `at`, `text`), `sidechain` (list of `part`, `source`, `depth_db`, `bars`, `text`), `table`, `note`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: RhythmArgs, _| rhythm::rhythm_check(c, args)),
        },
        Tool {
            name: "repetition_check",
            about: "Render the mix and find the bars that repeat (audio and MIDI similarity: \"bars 41-56 repeat every 2 bars at 87 %\"), the longest stretch without a change (no part comes in or stops, no new note pattern, no automation: \"nothing changes for 16 bars\"), the moments that bring something new, and the novelty of each bar, as a table and a PNG picture with the columns of the song map. The project does not change.",
            answer: "`range`, `repeats` (list of `first_bar`, `last_bar`, `period_bars`, `similarity_percent`, `text`), `longest_stretch`, `long_stretches`, `moments` (list of `bar`, `section`, `novelty_percent`, `what`), `novelty` (list of `bar`, `percent`), `table`, `note`, `pictures`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: RepetitionArgs, _| {
                repetition::repetition_check(c, args)
            }),
        },
        Tool {
            name: "arrangement_map",
            about: "Give the map of the song: for each bar the section (locator), the loudness, the transients, the punch of the hits, the novelty (see `rhythm_check` and `repetition_check`), the MIDI notes and the tracks that play, as a table and as a PNG picture with a row for each track. The project does not change.",
            answer: "`range`, `bars` (list of `bar`, `section`, `loudness_lufs`, `transients`, `punch_db`, `novelty_percent`, `notes`, `tracks`), `table`, `note`, `pictures`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: MapArgs, progress| {
                ears::arrangement_map(c, args, progress)
            }),
        },
        Tool {
            name: "music_check",
            about: "Check the MIDI parts of a range like a musician reads a score: the chord of each bar, the key that the notes fit, the notes out of the scale, clashes between two parts (minor second, minor ninth, a tritone outside the chord), bass notes on a beat that are not in the chord, two parts on the same pitch (masking), the range of each part and the notes in each bar. `audio` (default true) also renders each pitched MIDI track alone and gives the chord of each bar and the key from the audio (a chroma without overtones) next to the chords of the notes, the bars where they differ (\"bar 19: the MIDI says C# major, the audio sounds like D# major\") and each part that sounds shifted from its notes (a preset with another pitch). A chord and its relative seventh chord with the same notes agree. The project scale is the key when it holds the notes and fits nearly as well as the best key (`best_fit`). A Mono with its note sequencer counts with the notes of its steps, not the held keys (`notices`). A part with no clear pitch in its render (a fit under 40 %: speech shots, noise, a granular cloud) is not in the key, chord and clash checks (`unpitched_parts`). `audio: false` reads only the notes. The project does not change.",
            answer: "`key` (`name`, `correlation`, `best_fit`), `scale`, `clashes`, `out_of_scale`, `bass_outside_chord`, `unisons`, `ranges`, `bars`, `table`, `notices`, `unpitched_parts`, `audio` (`key`, `compared_bars`, `differing_bars`, `differences` (list of `bar`, `midi`, `audio`, `text`), `parts` (list of `part`, `fit_percent`, `shift_semitones`, `text`), `bars` (list of `bar`, `midi`, `audio`, `agree`), `table`)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: MusicCheckArgs, _| harmony::music_check(c, args)),
        },
        Tool {
            name: "pattern_view",
            about: "Give the notes of one MIDI track as a text grid: one row for each pitch (drum pads by name), one column for each step, a digit 1 to 9 for a note start with its velocity, `-` for a held note, `.` for silence, `|` at each bar.",
            answer: "`track`, `name`, `range`, `first_bar`, `step`, `grid`, `legend`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::now(|_, c, args: PatternArgs| {
                music::pattern_tool(c, args.track, args.range.as_deref(), args.step.as_deref())
            }),
        },
        Tool {
            name: "masking",
            about: "Render each track alone and find the parts that sound in the same frequency band at the same time (they mask each other), with the overlap and the level difference, and check the side-chain: how much each part ducks on the kick. The project does not change.",
            answer: "`range`, `pairs` (list of `parts`, `band`, `overlap_percent`, `level_difference_db`, `text`), `shares`, `kick`, `ducking`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: MaskingArgs, _| checks::masking(c, args)),
        },
        Tool {
            name: "sound_check",
            about: "Render one MIDI track alone and compare its sound with its notes: notes that sound in another octave, notes off pitch, a pitch that moves in a note (glide, pitch envelope), releases that fill the rest before the next note, drum notes that give no sound. When the harmonics fit the written note better than the detected pitch (a formant or a strong overtone), the note counts as written (`formant_notes`). A note with no single clear pitch (noise, an interval of two oscillators, an inharmonic sound) is not judged (`unclear_notes`): use `music_check` for the chords of its audio. A detuned stack (a supersaw) with the written pitch class as its strongest counts as written (`pitch_class_notes`), without an octave check. A Mono with its note sequencer is checked with the notes of its steps, not the held keys. The notes at the two ends of a slide are not judged (`notices`). For a silent render of a Granular module on a sample with long silence, `notices` tells the cause. The project does not change.",
            answer: "`track`, `range`, `checked`, `findings`, `notes`, `octave_errors`, `off_pitch`, `moving_pitch`, `long_releases`, `formant_notes`, `unclear_notes`, `drums`, `notices`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Listens,
            body: Body::worker(|_, c, args: SoundCheckArgs, _| checks::sound_check(c, args)),
        },
    ]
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

/// The input of `sound_check`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SoundCheckArgs {
    /// The MIDI track.
    pub track: u32,
    /// `all`, `loop`, or bars such as `5-8` (default `all`).
    pub range: Option<String>,
}
