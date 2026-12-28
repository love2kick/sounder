//! The tools that transform and generate notes, and the project scale.

use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_core::midi::OffsetKind;
use sounder_dsp::param::note_name;
use sounder_model::Note;
use sounder_model::generate::{ChordKind, Chords, Euclid, Melody};
use sounder_model::transform::ArpOrder;

use crate::console;
use crate::controller::{Controller, Generator, NoteTool};
use crate::mcp::args::{beats, clip_ref, in_range, ticks};
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "notes_transform",
            about: "Change the notes of a MIDI clip, all or the given indices: transpose in the scale, invert, reverse, stretch, humanize, strum, arpeggiate, chop, join, velocity ramp or spread, length, mute, chance, velocity range, drum_offset (pitch, pan, decay of drum hits). Gives the changed notes.",
            answer: "`tool`, `changed` (list of notes)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: NotesTransformArgs| notes_transform(c, args)),
        },
        Tool {
            name: "notes_generate",
            about: "Fill a MIDI clip, or a range of it, with new notes: a Euclidean rhythm, chords or a melody in the project scale, or a bass line from the chords of another clip. Gives the new notes.",
            answer: "`generator`, `new_notes` (list of notes)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: NotesGenerateArgs| notes_generate(c, args)),
        },
        Tool {
            name: "scale_set",
            about: "Set the project scale (root and scale) or remove it. The scale tools and generators use it.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ScaleArgs| scale_set(c, args)),
        },
    ]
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

/// Give notes as JSON with times in beats.
fn notes_json(notes: &[Note]) -> Vec<Value> {
    notes
        .iter()
        .map(|n| {
            json!({
                "pitch": n.pitch,
                "note": note_name(n.pitch),
                "start": beats(n.start),
                "length": beats(n.length),
                "velocity": n.velocity,
            })
        })
        .collect()
}

/// Give the note tool of a transform.
fn note_tool(transform: Transform) -> Result<NoteTool, String> {
    let positive = |what: &str, beats_value: f64| {
        (beats_value > 0.0 && beats_value <= 64.0)
            .then(|| ticks(beats_value))
            .ok_or_else(|| format!("`{what}` must be more than 0 and at most 64 beats."))
    };
    Ok(match transform {
        Transform::TransposeInScale { steps } => {
            NoteTool::TransposeInScale(in_range("steps", steps, -48..=48)?)
        }
        Transform::Invert => NoteTool::Invert,
        Transform::Reverse => NoteTool::Reverse,
        Transform::Stretch { factor } => {
            NoteTool::Stretch(in_range("factor", factor, 0.0625..=16.0)?)
        }
        Transform::Humanize {
            timing_beats,
            velocity,
            length_percent,
        } => NoteTool::Humanize {
            timing: ticks(in_range("timing_beats", timing_beats, 0.0..=4.0)?),
            velocity: in_range("velocity", velocity, 0..=127)?,
            length: in_range("length_percent", length_percent.unwrap_or(0.0), 0.0..=100.0)? / 100.0,
        },
        Transform::Strum { beats } => NoteTool::Strum(ticks(in_range("beats", beats, -4.0..=4.0)?)),
        Transform::Arpeggiate { step_beats, order } => NoteTool::Arpeggiate(
            positive("step_beats", step_beats)?,
            match order {
                ArpDirection::Up => ArpOrder::Up,
                ArpDirection::Down => ArpOrder::Down,
                ArpDirection::UpDown => ArpOrder::UpDown,
                ArpDirection::Random => ArpOrder::Random(1),
            },
        ),
        Transform::Chop { parts } => NoteTool::Chop(in_range("parts", parts, 2..=64)?),
        Transform::Join => NoteTool::Join,
        Transform::VelocityRamp { from, to } => NoteTool::VelocityRamp(
            in_range("from", from, 1..=127)?,
            in_range("to", to, 1..=127)?,
        ),
        Transform::VelocitySpread { factor } => {
            NoteTool::VelocitySpread(in_range("factor", factor, 0.0..=4.0)?)
        }
        Transform::Length { beats } => NoteTool::SetLength(positive("beats", beats)?),
        Transform::Mute { muted } => NoteTool::Mute(muted),
        Transform::Chance { percent } => NoteTool::Chance(in_range("percent", percent, 1..=100)?),
        Transform::VelocityRange { range } => NoteTool::VelocityRange(range),
        Transform::DrumOffset { field, value } => {
            let kind = match field {
                OffsetField::Pitch => OffsetKind::Pitch,
                OffsetField::Pan => OffsetKind::Pan,
                OffsetField::Decay => OffsetKind::Decay,
            };
            NoteTool::Offset(kind, in_range("value", value, -kind.max()..=kind.max())?)
        }
    })
}

pub(in crate::mcp) fn notes_transform(
    c: &mut Controller,
    args: NotesTransformArgs,
) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let tool = note_tool(args.transform)?;
    let (_, midi) = c.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
    let group = args
        .indices
        .map(|indices| {
            indices
                .into_iter()
                .map(|i| {
                    midi.notes()
                        .get(i)
                        .copied()
                        .ok_or_else(|| format!("The clip has no note with index {i}."))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64);
    let changed = c.apply_note_tool(clip, group.as_deref(), tool, seed)?;
    Ok(json!({ "tool": tool.label(), "changed": notes_json(&changed) }))
}

/// Give the generator of a `notes_generate` input.
fn generator(c: &Controller, generate: Generate) -> Result<Generator, String> {
    let step = |what: &str, value: Option<f64>, default: f64| {
        let value = value.unwrap_or(default);
        (value > 0.0 && value <= 64.0)
            .then(|| ticks(value))
            .ok_or_else(|| format!("`{what}` must be more than 0 and at most 64 beats."))
    };
    Ok(match generate {
        Generate::Euclid {
            steps,
            pulses,
            rotation,
            pitch,
            step_beats,
        } => Generator::Euclid(Euclid {
            steps: in_range("steps", steps, 1..=64)?,
            pulses: in_range("pulses", pulses, 0..=steps)?,
            rotation: rotation.unwrap_or(0),
            pitch: in_range("pitch", pitch, 0..=127)?,
            step: step("step_beats", step_beats, 0.25)?,
        }),
        Generate::Chords {
            degrees,
            chord,
            inversion,
            octave,
            length_beats,
        } => {
            if degrees.is_empty() || degrees.iter().any(|d| !(1..=14).contains(d)) {
                return Err("Give one or more `degrees` from 1 to 14.".into());
            }
            Generator::Chords(Chords {
                degrees,
                kind: match chord {
                    ChordType::Triad => ChordKind::Triad,
                    ChordType::Seventh => ChordKind::Seventh,
                },
                inversion: in_range("inversion", inversion.unwrap_or(0), 0..=3)?,
                octave: in_range("octave", octave.unwrap_or(4), 0..=8)?,
                length: step("length_beats", length_beats, 4.0)?,
            })
        }
        Generate::Melody {
            step_beats,
            low,
            high,
            rests_percent,
            seed,
        } => {
            let low = in_range("low", low.unwrap_or(60), 0..=127)?;
            Generator::Melody(Melody {
                step: step("step_beats", step_beats, 0.5)?,
                low,
                high: in_range("high", high.unwrap_or(72), low..=127)?,
                rests: in_range("rests_percent", rests_percent.unwrap_or(20.0), 0.0..=100.0)?
                    / 100.0,
                seed: seed.unwrap_or(1),
            })
        }
        Generate::Bass {
            chords_clip,
            chords_track,
            chords_scene,
            step_beats,
            octaves,
        } => Generator::Bass {
            source: clip_ref(c, chords_clip, chords_track, chords_scene)?,
            step: step("step_beats", step_beats, 1.0)?,
            octaves: in_range("octaves", octaves.unwrap_or(1), 0..=4)?,
        },
    })
}

pub(in crate::mcp) fn notes_generate(
    c: &mut Controller,
    args: NotesGenerateArgs,
) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    let generator = generator(c, args.generate)?;
    let (_, midi) = c.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
    let start = args.from_beat.map_or(0.0, ticks);
    let end = args.to_beat.map_or(midi.length(), ticks);
    if start < 0.0 {
        return Err("`from_beat` must be 0 or more.".into());
    }
    let notes = c.generate_notes(clip, &generator, start, end, !args.add)?;
    Ok(json!({ "generator": generator.label(), "new_notes": notes_json(&notes) }))
}

pub(in crate::mcp) fn scale_set(c: &mut Controller, args: ScaleArgs) -> Result<Value, String> {
    let scale = match (args.root, args.scale) {
        (None, None) => None,
        (Some(root), Some(scale)) => Some(console::parse_scale(&root, &scale)?),
        _ => return Err("Give `root` and `scale`, or neither for no scale.".into()),
    };
    c.set_project_scale(scale);
    Ok(json!(scale.map_or_else(
        || "The project has no scale.".to_owned(),
        |s| format!("Project scale: {}.", s.name())
    )))
}
