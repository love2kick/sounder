//! The user wavetables of a Synth v2.

use std::path::PathBuf;

use sounder_engine::TrackId;
use sounder_model::ClipId;

use super::ConsoleCommand;
use super::args::{parse_clip, parse_number, parse_points, parse_track, quoted_words};
use crate::console;
use crate::controller::{self, Controller};

/// A change of the user wavetables of a Synth v2 (console `wavetable`).
/// The oscillators count from 0.
#[derive(Debug, Clone, PartialEq)]
pub enum WavetableCommand {
    /// Show the tables and the remap curves.
    List,
    /// Import a WAV file as the table of an oscillator in a form.
    Import(usize, PathBuf, sounder_dsp::wavebank::TableForm),
    /// Make the table of an oscillator from an audio clip in a form.
    Clip(usize, ClipId, sounder_dsp::wavebank::TableForm),
    /// Remove the table of an oscillator.
    Clear(usize),
    /// Set the remap curve of an oscillator (no points: none).
    Remap(usize, Vec<[f32; 2]>),
    /// Put a factory table on an oscillator, or list the names (`None`).
    Factory(usize, Option<String>),
    /// Apply an editor edit to the table of an oscillator.
    Edit(usize, sounder_dsp::wavedit::WaveEdit),
    /// Morph between key frames (from 0, `None`: all frames) into a number
    /// of frames (`None`: the same number).
    Morph(
        usize,
        Option<Vec<usize>>,
        Option<usize>,
        sounder_dsp::wavedit::MorphMode,
    ),
}

/// Read the words after `wavetable`.
pub(super) fn parse_wavetable(rest: &str) -> Result<ConsoleCommand, String> {
    use sounder_dsp::wavebank::TableForm;
    let message = "Type `wavetable <TRACK>`, `wavetable <TRACK> <OSC> import <PATH>`, \
                   `wavetable <TRACK> <OSC> clip <CLIP>`, `wavetable <TRACK> <OSC> clear` \
                   `wavetable <TRACK> <OSC> remap <X:Y,...>|off`, `factory`, `formula`, \
                   `morph`, `normalize`, `dc`, `frame` or `stretch`.";
    let words = quoted_words(rest)?;
    let osc = |text: &str| match text.parse::<usize>() {
        Ok(n @ 1..=3) => Ok(n - 1),
        _ => Err(format!("`{text}` is not an oscillator. Type 1, 2 or 3.")),
    };
    let form = |options: &[String]| -> Result<TableForm, String> {
        match options {
            [] => Ok(TableForm::Auto),
            [option] => match option.split_once('=') {
                Some(("frames", n)) => Ok(TableForm::Frames(parse_number(n)?)),
                Some(("cut", n)) => Ok(TableForm::Cut(parse_number(n)?)),
                _ => Err(format!("`{option}` is not a form. Type frames=N or cut=N.")),
            },
            _ => Err("Give one form: frames=N or cut=N.".into()),
        }
    };
    let (track, command) = match words.as_slice() {
        [track] => (track, WavetableCommand::List),
        [track, n, import, path, options @ ..] if import == "import" => (
            track,
            WavetableCommand::Import(osc(n)?, PathBuf::from(path), form(options)?),
        ),
        [track, n, clip, id, options @ ..] if clip == "clip" => (
            track,
            WavetableCommand::Clip(osc(n)?, parse_clip(id)?, form(options)?),
        ),
        [track, n, clear] if clear == "clear" => (track, WavetableCommand::Clear(osc(n)?)),
        [track, n, factory, name @ ..] if factory == "factory" => (
            track,
            WavetableCommand::Factory(osc(n)?, (!name.is_empty()).then(|| name.join(" "))),
        ),
        [track, n, word, rest @ ..] if WAVE_EDITS.contains(&word.as_str()) => {
            (track, parse_wave_edit(osc(n)?, word, rest)?)
        }
        [track, n, remap, points] if remap == "remap" => (
            track,
            WavetableCommand::Remap(osc(n)?, parse_points(points)?),
        ),
        _ => return Err(message.into()),
    };
    Ok(ConsoleCommand::Wavetable(parse_track(track)?, command))
}

/// The words of the editor edits of the console `wavetable`.
const WAVE_EDITS: [&str; 6] = ["formula", "morph", "normalize", "dc", "frame", "stretch"];

/// Read an editor edit of oscillator `osc`: the word `word` and the words `rest` after it.
fn parse_wave_edit(osc: usize, word: &str, rest: &[String]) -> Result<WavetableCommand, String> {
    use sounder_dsp::wavedit::{Expr, FormulaFrames, MorphMode, WaveEdit};
    let frame_number = |text: &str| match parse_number::<usize>(text)? {
        0 => Err("Frames count from 1.".to_owned()),
        n => Ok(n - 1),
    };
    let edit = match (word, rest) {
        ("formula", [text, options @ ..]) => {
            let expr = Expr::parse(text).map_err(|e| format!("The formula has an error: {e}."))?;
            let frames = match options {
                [] => FormulaFrames::Table(if expr.uses_y() { 64 } else { 1 }),
                [option] => match option.split_once('=') {
                    Some(("frames", n)) => FormulaFrames::Table(parse_number(n)?),
                    Some(("frame", n)) => FormulaFrames::One(frame_number(n)?),
                    _ => return Err(format!("`{option}` is not frames=N or frame=N.")),
                },
                _ => return Err("Give one option: frames=N or frame=N.".into()),
            };
            WaveEdit::Formula {
                text: text.clone(),
                frames,
            }
        }
        ("morph", [mode, options @ ..]) => {
            let mode = match mode.as_str() {
                "crossfade" => MorphMode::Crossfade,
                "spectral" => MorphMode::Spectral,
                _ => {
                    return Err(format!(
                        "`{mode}` is not a morph. Type crossfade or spectral."
                    ));
                }
            };
            let (mut keys, mut frames) = (None, None);
            for option in options {
                match option.split_once('=') {
                    Some(("keys", list)) => {
                        keys = Some(
                            list.split(',')
                                .map(|n| frame_number(n.trim()))
                                .collect::<Result<_, _>>()?,
                        );
                    }
                    Some(("frames", n)) => frames = Some(parse_number(n)?),
                    _ => return Err(format!("`{option}` is not keys=N,N... or frames=N.")),
                }
            }
            return Ok(WavetableCommand::Morph(osc, keys, frames, mode));
        }
        ("normalize", []) => WaveEdit::Normalize,
        ("dc", []) => WaveEdit::RemoveDc,
        ("frame", [what, n]) => {
            let frame = frame_number(n)?;
            match what.as_str() {
                "add" => WaveEdit::AddFrame(frame),
                "copy" => WaveEdit::DuplicateFrame(frame),
                "remove" => WaveEdit::RemoveFrame(frame),
                _ => return Err(format!("`{what}` is not add, copy or remove.")),
            }
        }
        ("stretch", [amount]) => WaveEdit::Stretch(parse_number(amount)?),
        _ => {
            return Err(format!(
                "Type `wavetable <TRACK> <OSC> {word} ...` as the help shows."
            ));
        }
    };
    Ok(WavetableCommand::Edit(osc, edit))
}

/// Run a console `wavetable` command and show the tables of the track.
pub(crate) fn run_wavetable(
    controller: &mut Controller,
    track: TrackId,
    command: console::WavetableCommand,
) -> Result<(), String> {
    use console::WavetableCommand;
    use controller::mods::ModOwner;

    let owner = ModOwner::Track(track);
    match command {
        WavetableCommand::List => {}
        WavetableCommand::Import(osc, path, form) => {
            controller.import_wavetable(owner, osc, &path, form)?;
        }
        WavetableCommand::Clip(osc, clip, form) => {
            controller.wavetable_from_clip(owner, osc, clip, form)?;
        }
        WavetableCommand::Clear(osc) => controller.set_wavetable(owner, osc, None)?,
        WavetableCommand::Remap(osc, points) => controller.set_remap(owner, osc, points)?,
        WavetableCommand::Factory(osc, Some(name)) => {
            controller.factory_wavetable(owner, osc, &name)?;
        }
        WavetableCommand::Factory(_, None) => {
            for (name, group) in sounder_dsp::wavefactory::names() {
                say!("{group}: {name}");
            }
            return Ok(());
        }
        WavetableCommand::Edit(osc, edit) => controller.edit_wavetable(owner, osc, &edit)?,
        WavetableCommand::Morph(osc, keys, frames, mode) => {
            let count = controller.waves(owner)?.tables[osc]
                .as_ref()
                .map_or(1, |t| t.frame_count());
            let edit = sounder_dsp::wavedit::WaveEdit::Morph {
                keys: keys.unwrap_or_else(|| (0..count).collect()),
                frames: frames.unwrap_or(count),
                mode,
            };
            controller.edit_wavetable(owner, osc, &edit)?;
        }
    }
    let waves = controller.waves(owner)?;
    for (osc, (table, remap)) in waves.tables.iter().zip(&waves.remaps).enumerate() {
        let table = table.as_ref().map_or_else(
            || "no user table".to_owned(),
            |t| format!("table '{}', {} frame(s)", t.name, t.frame_count()),
        );
        let remap = if remap.is_empty() {
            String::new()
        } else {
            let points: Vec<String> = remap.iter().map(|[x, y]| format!("{x}:{y}")).collect();
            format!(", remap {}", points.join(","))
        };
        say!("Osc {}: {table}{remap}", osc + 1);
    }
    Ok(())
}
