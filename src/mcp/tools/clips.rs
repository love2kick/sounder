//! The tools of the MIDI clips and their notes.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sounder_core::midi::OffsetKind;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_name;
use sounder_engine::TrackId;
use sounder_model::{MAX_BARS, Note};

use super::MAX_NOTES;
use crate::controller::{ClipRef, Controller};
use crate::mcp::args::{beats, clip_json, clip_ref, in_range, ticks};
use crate::mcp::music;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "clip_create",
            about: "Make an empty MIDI clip in a session slot (`scene`) or on the timeline (`bar`). Gives the clip.",
            answer: "`clip` (a timeline clip), or `track` and `scene` (a slot)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: ClipCreateArgs| clip_create(c, args)),
        },
        Tool {
            name: "notes_read",
            about: "Give the notes of a MIDI clip: index, pitch, note name, start and length in beats, velocity, chance, muted, and pitch_offset, pan_offset, decay_offset of drum hits.",
            answer: "`clip`, `length_beats`, `looped`, `loop_start_beat`, `notes` (list of `start`, `length`, `pitch`, `velocity`), `grid`",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Reads,
            body: Body::now(|_, c, args: ClipArgs| {
                let ClipArgs { clip, track, scene } = args;
                notes_read(c, clip_ref(c, clip, track, scene)?)
            }),
        },
        Tool {
            name: "notes_write",
            about: "Replace, add or remove notes of a MIDI clip. Times are in beats from the clip start. At most 1000 notes.",
            answer: "`clip`, `notes` (the count)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Edits,
            body: Body::now(|_, c, args: NotesWriteArgs| notes_write(c, args)),
        },
    ]
}

/// A clip: a timeline clip (`clip`) or a session slot (`track` and `scene`).
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
}

/// The input of `clip_create`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClipCreateArgs {
    /// The MIDI track.
    pub track: u32,
    /// Put the clip in the session slot of this scene (1 is the first scene).
    pub scene: Option<usize>,
    /// Put the clip on the timeline at the start of this bar (1 is the first bar).
    pub bar: Option<u64>,
    /// The length in bars. The default is the length of the scene for a slot
    /// (4 for an empty scene), and 1 on the timeline.
    pub bars: Option<f64>,
    /// The name of the clip.
    pub name: Option<String>,
}

/// One note. Times are in beats (quarter notes) from the clip start.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoteArgs {
    /// The MIDI note number (60 is C4, 36 is the first drum pad).
    pub pitch: u8,
    /// The start in beats from the clip start.
    pub start: f64,
    /// The length in beats.
    pub length: f64,
    /// The velocity from 1 to 127 (default 100).
    pub velocity: Option<u8>,
    /// The chance in percent (1 to 100) that the note plays at each pass (default 100).
    pub chance: Option<u8>,
    /// Mute the note.
    pub muted: Option<bool>,
    /// Drum machine only: the pitch change of this hit in semitones (-24 to 24, default 0).
    pub pitch_offset: Option<i8>,
    /// Drum machine only: the pan change of this hit (-100 left to 100 right, default 0).
    pub pan_offset: Option<i8>,
    /// Drum machine only: the decay change of this hit (-100 to 100, default 0): -50 is half the
    /// decay time, 50 is double, 100 is four times.
    pub decay_offset: Option<i8>,
}

/// How `notes_write` changes the notes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotesMode {
    /// Remove all notes, then add the given notes.
    #[default]
    Replace,
    /// Add the given notes to the notes of the clip.
    Add,
    /// Remove the notes with the given indices (from `notes_read`).
    Remove,
}

/// The input of `notes_write`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NotesWriteArgs {
    /// The number of a timeline clip.
    pub clip: Option<u32>,
    /// The track of a session slot.
    pub track: Option<u32>,
    /// The scene of a session slot (1 is the first scene).
    pub scene: Option<usize>,
    /// How the notes change (default `replace`).
    #[serde(default)]
    pub mode: NotesMode,
    /// The notes to add (for `replace` and `add`). At most 1000.
    #[serde(default)]
    pub notes: Vec<NoteArgs>,
    /// The indices of the notes to remove (for `remove`).
    #[serde(default)]
    pub indices: Vec<usize>,
}

pub(in crate::mcp) fn clip_create(
    c: &mut Controller,
    args: ClipCreateArgs,
) -> Result<Value, String> {
    let track = TrackId(args.track);
    // A clip in a slot gets the length of its scene.
    let bars = args.bars.unwrap_or_else(|| {
        (args.scene.and_then(|scene| scene.checked_sub(1)))
            .map_or(1.0, |scene| f64::from(c.line_bars(scene)))
    });
    if !(bars > 0.0 && bars <= MAX_BARS as f64) {
        return Err(format!(
            "`bars` must be more than 0 and {MAX_BARS} or less."
        ));
    }
    if args.bar.is_some_and(|bar| bar > MAX_BARS) {
        return Err(format!("`bar` must be {MAX_BARS} or less."));
    }
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let length = bars * bar_ticks;
    let clip = match (args.scene, args.bar) {
        (Some(scene), None) if scene >= 1 => {
            let scene = scene - 1;
            if scene >= c.project().scenes().len() {
                return Err(format!(
                    "The project has {} scenes. Add one with the console command `addscene`.",
                    c.project().scenes().len()
                ));
            }
            c.insert_midi_clip(track, scene, Some(1))?;
            let clip = ClipRef::Slot(track, scene);
            c.set_midi_clip_length(clip, bars * c.line_bar_ticks(scene))?;
            clip
        }
        (None, Some(bar)) if bar >= 1 => {
            let at = (bar - 1) as f64 * bar_ticks;
            ClipRef::Timeline(c.insert_timeline_midi_clip(track, at, length)?)
        }
        _ => return Err("Give `scene` (1 or more) or `bar` (1 or more), not both.".into()),
    };
    if let Some(name) = &args.name {
        c.rename_clip(clip, name)?;
    }
    Ok(clip_json(clip))
}

pub(in crate::mcp) fn notes_read(c: &Controller, clip: ClipRef) -> Result<Value, String> {
    let (owner, midi) = c
        .midi_clip(clip)
        .ok_or("The clip does not exist or is not a MIDI clip.")?;
    let notes: Vec<Value> = midi
        .notes()
        .iter()
        .enumerate()
        .map(|(index, n)| {
            let mut note = json!({
                "index": index,
                "pitch": n.pitch,
                "note": note_name(n.pitch),
                "start": beats(n.start),
                "length": beats(n.length),
                "velocity": n.velocity,
                "chance": n.chance,
                "muted": n.muted,
            });
            for kind in OffsetKind::ALL
                .into_iter()
                .filter(|k| n.offsets.get(*k) != 0)
            {
                let key = format!("{}_offset", kind.name().to_lowercase());
                note[key] = json!(n.offsets.get(kind));
            }
            note
        })
        .collect();
    let drums = c
        .project()
        .track(owner)
        .and_then(|t| t.instrument.as_ref())
        .is_some_and(|i| i.kind == sounder_model::InstrumentKind::Drums);
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let length = midi.length().min(8.0 * bar_ticks);
    Ok(json!({
        "clip": clip_json(clip),
        "length_beats": beats(midi.length()),
        "loop_start_beat": beats(midi.loop_start()),
        "looped": midi.looped,
        "notes": notes,
        "grid": music::grid(midi.notes(), drums, length, bar_ticks, f64::from(TICKS_PER_QUARTER) / 4.0),
    }))
}

pub(in crate::mcp) fn notes_write(
    c: &mut Controller,
    args: NotesWriteArgs,
) -> Result<Value, String> {
    let clip = clip_ref(c, args.clip, args.track, args.scene)?;
    if args.notes.len() > MAX_NOTES {
        return Err(format!("At most {MAX_NOTES} notes in one call."));
    }
    let (_, midi) = c
        .midi_clip(clip)
        .ok_or("The clip does not exist or is not a MIDI clip.")?;
    let new = args.notes.iter().map(note).collect::<Result<Vec<_>, _>>()?;
    let notes = match args.mode {
        NotesMode::Replace => new,
        NotesMode::Add => midi.notes().iter().copied().chain(new).collect(),
        NotesMode::Remove => {
            if let Some(index) = args.indices.iter().find(|i| **i >= midi.notes().len()) {
                return Err(format!("The clip has no note with the index {index}."));
            }
            midi.notes()
                .iter()
                .enumerate()
                .filter(|(i, _)| !args.indices.contains(i))
                .map(|(_, n)| *n)
                .collect()
        }
    };
    let count = notes.len();
    c.set_notes(clip, notes, "Notes")?;
    Ok(json!({ "clip": clip_json(clip), "notes": count }))
}

/// Make a note from the input.
pub(in crate::mcp) fn note(args: &NoteArgs) -> Result<Note, String> {
    let velocity = args.velocity.unwrap_or(100);
    let chance = args.chance.unwrap_or(100);
    if args.pitch > 127 || !(1..=127).contains(&velocity) || !(1..=100).contains(&chance) {
        return Err(format!(
            "Note {}: the pitch must be 0 to 127, the velocity 1 to 127 and the chance 1 to 100.",
            args.pitch
        ));
    }
    if !args.start.is_finite() || args.start < 0.0 || !args.length.is_finite() || args.length <= 0.0
    {
        return Err(format!(
            "Note {}: the start must be 0 or more and the length more than 0 beats.",
            args.pitch
        ));
    }
    let mut note = Note::new(ticks(args.start), ticks(args.length), args.pitch, velocity);
    note.chance = chance;
    note.muted = args.muted.unwrap_or(false);
    for (kind, value) in [
        (OffsetKind::Pitch, args.pitch_offset),
        (OffsetKind::Pan, args.pan_offset),
        (OffsetKind::Decay, args.decay_offset),
    ] {
        let value = in_range(
            &format!("{}_offset", kind.name().to_lowercase()),
            value.unwrap_or(0),
            -kind.max()..=kind.max(),
        )?;
        note.offsets = note.offsets.with(kind, value);
    }
    Ok(note)
}
