//! The tool `preset_preview`: one note or a chord of a preset.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_name;
use sounder_model::{InstrumentModel, Note};

use super::describe_sound::describe;
use crate::controller::{Controller, PREVIEW_TEMPO, PresetFacts};
use crate::mcp::analysis;
use crate::mcp::ears::{Export, Pictures, Task, folder, next_call, rate_of, request};
use crate::mcp::tools::presets::PreviewArgs;
use crate::project_io::{ExportContent, ExportRange};

/// The folder of the preset previews in the agent folder.
const PREVIEW_FOLDER: &str = "Previews";

/// Give the notes of a preview: one note, a triad on it, and the clip length.
pub fn preview_notes(note: u8, chord: bool, beats: f64) -> (Vec<Note>, f64) {
    let q = f64::from(TICKS_PER_QUARTER);
    let length = beats * q;
    let mut notes = vec![Note::new(0.0, length, note, 100)];
    if chord {
        notes.push(Note::new(0.0, length, note.saturating_add(4).min(127), 100));
        notes.push(Note::new(0.0, length, note.saturating_add(7).min(127), 100));
    }
    // The clip runs one bar longer for the release.
    (notes, length + 4.0 * q)
}

/// Give the note of a preview from the name and the tags of a preset: C2
/// (36, the first drum pad) for drums and basses, C4 for the rest.
pub fn preview_note(name: &str, tags: &[String], drums: bool) -> u8 {
    let words: String = format!("{} {}", name, tags.join(" ")).to_lowercase();
    let low = [
        "kick", "snare", "clap", "hat", "tom", "drum", "perc", "bass", "sub", "reese", "808",
    ];
    if drums || low.iter().any(|w| words.contains(w)) {
        36
    } else {
        60
    }
}

/// A preset preview that is ready to render.
pub(in crate::mcp) struct Preview {
    /// The render of the preview project.
    pub(in crate::mcp) export: Export,
    /// The note that plays.
    pub(in crate::mcp) note: u8,
    /// The length of the note in seconds.
    pub(in crate::mcp) note_seconds: f64,
    /// The facts of the preset.
    pub(in crate::mcp) facts: PresetFacts,
    /// The instrument with the values of the preset.
    pub(in crate::mcp) instrument: Option<InstrumentModel>,
}

/// Prepare the render of one note (or a major triad with `chord`) of
/// `beats` beats (default 1) of the instrument preset `path`. The note
/// is `note`, else the default of the preset (see [`preview_note`]).
///
/// # Errors
///
/// Gives a message for a preset of an effect or an incorrect input.
pub(in crate::mcp) fn prepare_preview(
    c: &mut Controller,
    path: &Path,
    note: Option<u8>,
    chord: bool,
    beats: Option<f64>,
) -> Result<Preview, String> {
    let beats = beats.unwrap_or(1.0);
    if !(0.25..=8.0).contains(&beats) {
        return Err("`length_beats` must be 0.25 to 8.".into());
    }
    let preset = crate::presets::read(path)?;
    let first = match note {
        Some(n) if n <= 127 => n,
        Some(_) => return Err("`note` must be 0 to 127.".into()),
        None => preview_note(&preset.name, &preset.tags, false),
    };
    let (notes, length) = preview_notes(first, chord, beats);
    let (project, settings, facts) = c.preset_project(path, notes, length)?;
    let note = note.unwrap_or_else(|| preview_note(&facts.name, &facts.tags, facts.drums));
    let instrument = project.tracks().first().and_then(|t| t.instrument.clone());
    let dir = folder(c, PREVIEW_FOLDER)?;
    crate::mcp::ears::files::remove_old_files(&dir, "preview-", ".wav", 10);
    let file = dir.join(format!(
        "preview-{}-{}.wav",
        crate::mcp::paths::unix_seconds(),
        next_call()
    ));
    let export: Export = Box::new(c.export_task_of(
        project,
        settings,
        request(file, ExportRange::Bars(1, 2), 1.0, ExportContent::Mix),
        Arc::default(),
    ));
    Ok(Preview {
        export,
        note,
        note_seconds: beats * 60.0 / PREVIEW_TEMPO,
        facts,
        instrument,
    })
}

/// Prepare `preset_preview`: render one note (or a chord) of an instrument
/// preset in a project of its own and describe the sound.
///
/// # Errors
///
/// Gives a message for a preset of an effect or an incorrect input.
pub fn preset_preview(
    c: &mut Controller,
    path: PathBuf,
    args: &PreviewArgs,
) -> Result<Task, String> {
    let Preview {
        export,
        note,
        note_seconds,
        facts,
        ..
    } = prepare_preview(c, &path, args.note, args.chord, args.length_beats)?;
    let options = c.import_options(rate_of(c));
    let description = crate::presets::description(&path);
    let (chord, beats) = (args.chord, args.length_beats.unwrap_or(1.0));
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary
            .files
            .first()
            .ok_or("The render gave no file.")?
            .clone();
        let buffer = analysis::read_file(&file, &options)?;
        let sound = describe(&buffer, note, note_seconds);
        Ok((
            json!({
                "preset": facts.name,
                "device": facts.plugin_id,
                "tags": facts.tags,
                "description": description,
                "played": { "note": note_name(note), "chord": chord, "beats": beats },
                "file": file,
                "sound": sound,
                "silent": if sound.is_none() {
                    Some(facts.silent.unwrap_or_else(|| "The preview is silent.".to_owned()))
                } else {
                    None
                },
            }),
            Pictures::new(),
        ))
    }))
}
