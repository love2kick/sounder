//! The notes of MIDI clips, the project scale and the MIDI files.

use std::path::PathBuf;

use sounder_engine::Quantization;
use sounder_model::ProjectScale;

use super::args::{
    BarPosition, joined_path, parse_bar_position, parse_clip_ref, parse_midi_value, parse_percent,
    parse_position, parse_quantization, parse_ticks, parse_velocity,
};
use super::note_tools::{parse_generator, parse_note_tool, parse_scale};
use super::{Access, Line, Subject};
use crate::controller::{self, ClipRef, Controller, Generator, NoteTool};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Notes (CLIP is a timeline clip like c3, or a slot TRACK:SCENE like 10:2;
POS is from the clip start: 1 is the clip start, 1.2 is its second beat):
  notes <CLIP>        Show the notes of a MIDI clip with their numbers.
  addnote <CLIP> <POS> <TICKS> <PITCH> [VEL]  Add a note. 960 ticks are one quarter note.
  delnote <CLIP> <N>  Remove note N.
  quantize <CLIP> <Q> [STRENGTH] [ends] [swing=S]  Move the notes to the grid Q (1/16, 1/8,
                      1/4, 1, 2, 4). STRENGTH is 0 to 100 % (default 100). `ends` also moves the
                      note ends. `swing=S` moves each second grid step later (0 to 100 %).
  legato <CLIP>       Make each note end at the start of the next note.
  humanize <CLIP> <TICKS> <VEL>  Move the notes by at most TICKS and change the velocities
                      by at most VEL, by chance.
  transform <CLIP> <TOOL> [ARGS] [notes=N,N]  Change the notes (all, or the numbers of `notes`).
                      Tools: scale <STEPS> (move in the project scale), invert, reverse,
                      stretch <FACTOR>, humanize <TICKS> <VEL> [LEN%], strum <TICKS> (negative: down),
                      arp <TICKS> up|down|updown|random, chop <PARTS>, join, ramp <FROM> <TO>,
                      spread <FACTOR> (under 1 compresses the velocities), length <TICKS>,
                      mute on|off, chance <PERCENT>, velrange <-127..127>.
                      For the drum machine: pitchoffset <-24..24> (semitones),
                      panoffset <-100..100>, decayoffset <-100..100> (-50 is half, 50 is double).
  generate <CLIP> <KIND> [ARGS] [from=POS] [to=POS] [add]  Fill the clip (or the range) with
                      new notes. The old notes in the range go away, except with `add`.
                      euclid <STEPS> <PULSES> <ROTATION> <PITCH> <STEP_TICKS>
                      chords <DEG,DEG,…> triad|seventh [inv=N] [oct=N] [len=TICKS]
                      melody <STEP_TICKS> <LOW> <HIGH> [rests=PERCENT] [seed=N]
                      bass <CHORD_CLIP> <STEP_TICKS> [oct=N]
  scale [<ROOT> <SCALE>|off]  Show or set the project scale, for example `scale a minor`.
  midiloop <CLIP> <START> <END>  Set the loop of a MIDI clip (positions from the clip start).
                      The end is the clip length.
  cropclip <CLIP>     Remove the part before the loop start of a MIDI clip.
  duploop <CLIP>      Copy the loop of a MIDI clip after its end: the loop gets twice as long.
  inserttime <CLIP> <POS> <TICKS>  Insert silence in a MIDI clip. `deletetime` removes time.
  exportmidi <CLIP> <PATH>  Write the clip as a standard MIDI file (.mid).
  exportsong <PATH>   Write the MIDI clips of the arrangement as one MIDI file (.mid):
                      one track for each MIDI track, with the tempo map.
";

/// A command of the notes in MIDI clips.
#[derive(Debug, Clone, PartialEq)]
pub enum NotesCommand {
    /// Show the notes of a MIDI clip.
    Notes(ClipRef),
    /// Add a note to a MIDI clip.
    AddNote {
        /// The clip.
        clip: ClipRef,
        /// The start from the clip start.
        start: BarPosition,
        /// The length in ticks.
        length: f64,
        /// The MIDI note number.
        pitch: u8,
        /// The velocity.
        velocity: u8,
    },
    /// Remove a note (index from 0) of a MIDI clip.
    DeleteNote(ClipRef, usize),
    /// Quantize the notes of a MIDI clip: grid, strength from 0 to 1, swing from 0 to 1, note ends too.
    Quantize(ClipRef, Quantization, f32, f32, bool),
    /// Make each note of a MIDI clip end at the next note.
    Legato(ClipRef),
    /// Move the notes of a MIDI clip by chance: at most the ticks, at most the velocity.
    Humanize(ClipRef, f64, u8),
    /// Change notes of a MIDI clip with a tool: all notes (`None`) or the
    /// notes with these indices (from 0).
    Transform(ClipRef, NoteTool, Option<Vec<usize>>),
    /// Fill a MIDI clip with generated notes: in the range (`None`: the whole
    /// clip), and with the old notes in the range kept (`true`) or removed.
    Generate(
        ClipRef,
        Generator,
        Option<BarPosition>,
        Option<BarPosition>,
        bool,
    ),
    /// Show the project scale (`None`), or set it (`Some(None)` is no scale).
    Scale(Option<Option<ProjectScale>>),
    /// Set the loop of a MIDI clip: start and end from the clip start.
    MidiLoop(ClipRef, BarPosition, BarPosition),
    /// Remove the part before the loop start of a MIDI clip.
    CropClip(ClipRef),
    /// Copy the loop of a MIDI clip after its end.
    DuplicateLoop(ClipRef),
    /// Insert silence (positive ticks) or delete time (negative) at a position of a MIDI clip.
    ShiftTime(ClipRef, BarPosition, f64),
    /// Write a MIDI clip as a MIDI file.
    ExportMidi(ClipRef, PathBuf),
    /// Write the MIDI clips of the arrangement as one MIDI file.
    ExportSong(PathBuf),
}

impl Subject for NotesCommand {
    const WORDS: &'static [&'static str] = &[
        "notes",
        "transform",
        "generate",
        "scale",
        "midiloop",
        "cropclip",
        "duploop",
        "inserttime",
        "deletetime",
        "addnote",
        "delnote",
        "quantize",
        "legato",
        "humanize",
        "exportmidi",
        "exportsong",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("notes", [clip]) => Self::Notes(parse_clip_ref(clip)?),
            ("transform", [clip, tool, rest @ ..]) => parse_transform(clip, tool, rest)?,
            ("generate", [clip, kind, rest @ ..]) => parse_generate(clip, kind, rest)?,
            ("scale", []) => Self::Scale(None),
            ("scale", ["off"]) => Self::Scale(Some(None)),
            ("scale", [root, scale @ ..]) if !scale.is_empty() => {
                Self::Scale(Some(Some(parse_scale(root, &scale.join(" "))?)))
            }
            ("midiloop", [clip, start, end]) => Self::MidiLoop(
                parse_clip_ref(clip)?,
                parse_bar_position(start)?,
                parse_bar_position(end)?,
            ),
            ("cropclip", [clip]) => Self::CropClip(parse_clip_ref(clip)?),
            ("duploop", [clip]) => Self::DuplicateLoop(parse_clip_ref(clip)?),
            ("inserttime" | "deletetime", [clip, at, ticks]) => Self::ShiftTime(
                parse_clip_ref(clip)?,
                parse_bar_position(at)?,
                if line.name == "deletetime" {
                    -parse_ticks(ticks)?
                } else {
                    parse_ticks(ticks)?
                },
            ),
            ("addnote", [clip, start, length, pitch]) => Self::AddNote {
                clip: parse_clip_ref(clip)?,
                start: parse_bar_position(start)?,
                length: parse_ticks(length)?,
                pitch: parse_midi_value(pitch)?,
                velocity: 100,
            },
            ("addnote", [clip, start, length, pitch, velocity]) => Self::AddNote {
                clip: parse_clip_ref(clip)?,
                start: parse_bar_position(start)?,
                length: parse_ticks(length)?,
                pitch: parse_midi_value(pitch)?,
                velocity: parse_velocity(velocity)?,
            },
            ("delnote", [clip, number]) => {
                Self::DeleteNote(parse_clip_ref(clip)?, parse_position(number)?)
            }
            ("quantize", [clip, grid, rest @ ..]) if rest.len() <= 3 => {
                parse_quantize(clip, grid, rest)?
            }
            ("legato", [clip]) => Self::Legato(parse_clip_ref(clip)?),
            ("humanize", [clip, ticks, velocity]) => Self::Humanize(
                parse_clip_ref(clip)?,
                parse_ticks(ticks)?,
                parse_midi_value(velocity)?,
            ),
            ("exportmidi", [clip, path @ ..]) if !path.is_empty() => {
                Self::ExportMidi(parse_clip_ref(clip)?, joined_path(path))
            }
            ("exportsong", path) if !path.is_empty() => Self::ExportSong(joined_path(path)),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Notes(clip) => show_notes(controller, clip),
            Self::Transform(clip, tool, numbers) => transform(controller, clip, tool, numbers),
            Self::Generate(clip, generator, from, to, add) => {
                generate(controller, clip, &generator, from, to, add)
            }
            Self::Scale(None) => {
                match controller.project().song().scale {
                    Some(scale) => say!("Project scale: {}", scale.name()),
                    None => say!("The project has no scale. The tools use C major."),
                }
                Ok(())
            }
            Self::Scale(Some(scale)) => {
                controller.set_project_scale(scale);
                Ok(())
            }
            Self::MidiLoop(clip, start, end) => {
                let signature = controller.settings().time_signature;
                controller.set_midi_clip_loop(clip, start.ticks(signature), end.ticks(signature))
            }
            Self::CropClip(clip) => controller.crop_midi_clip(clip),
            Self::DuplicateLoop(clip) => controller.duplicate_midi_loop(clip),
            Self::ShiftTime(clip, at, ticks) => {
                let at = at.ticks(controller.settings().time_signature);
                controller.shift_midi_time(clip, at, ticks)
            }
            Self::AddNote {
                clip,
                start,
                length,
                pitch,
                velocity,
            } => {
                let note = sounder_model::Note {
                    start: start.ticks(controller.settings().time_signature),
                    length,
                    pitch,
                    velocity,
                    chance: sounder_model::FULL_CHANCE,
                    ..Default::default()
                };
                edit_notes(controller, clip, "Add note", |notes| {
                    notes.push(note);
                    Ok(())
                })
            }
            Self::DeleteNote(clip, index) => delete_note(controller, clip, index),
            Self::Quantize(clip, grid, strength, swing, ends) => {
                controller.quantize_clip(clip, grid, strength, swing, ends)
            }
            Self::Legato(clip) => controller.legato_clip(clip),
            Self::Humanize(clip, ticks, velocity) => {
                controller.humanize_clip(clip, ticks, velocity)
            }
            Self::ExportMidi(clip, path) => controller
                .export_midi_clip(clip, &path)
                .map(|path| say!("Saved {}.", path.display())),
            Self::ExportSong(path) => controller
                .export_arrangement_midi(&path)
                .map(|path| say!("Saved {}.", path.display())),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::ExportMidi(_, path) | Self::ExportSong(path) => Access::Paths(vec![path]),
            Self::Notes(_)
            | Self::AddNote { .. }
            | Self::DeleteNote(..)
            | Self::Quantize(..)
            | Self::Legato(_)
            | Self::Humanize(..)
            | Self::Transform(..)
            | Self::Generate(..)
            | Self::Scale(_)
            | Self::MidiLoop(..)
            | Self::CropClip(_)
            | Self::DuplicateLoop(_)
            | Self::ShiftTime(..) => Access::Free,
        }
    }
}

/// Remove a note of a MIDI clip.
fn delete_note(controller: &mut Controller, clip: ClipRef, index: usize) -> Result<(), String> {
    edit_notes(controller, clip, "Delete note", |notes| {
        if index >= notes.len() {
            return Err(format!("No note {}.", index + 1));
        }
        notes.remove(index);
        Ok(())
    })
}

/// Read the words of `transform`: a clip, a tool with its values and `notes=N,N`.
fn parse_transform(clip: &str, tool: &str, rest: &[&str]) -> Result<NotesCommand, String> {
    let (args, options) = split_options(rest);
    Ok(NotesCommand::Transform(
        parse_clip_ref(clip)?,
        parse_note_tool(tool, &args)?,
        options
            .iter()
            .find_map(|(key, value)| (*key == "notes").then_some(*value))
            .map(parse_note_numbers)
            .transpose()?,
    ))
}

/// Read the words of `generate`: a clip, a generator with its values, `from=`, `to=` and `add`.
fn parse_generate(clip: &str, kind: &str, rest: &[&str]) -> Result<NotesCommand, String> {
    let (args, options) = split_options(rest);
    let option = |name: &str| {
        options
            .iter()
            .find_map(|(key, value)| (*key == name).then_some(*value))
    };
    Ok(NotesCommand::Generate(
        parse_clip_ref(clip)?,
        parse_generator(kind, &args, &options)?,
        option("from").map(parse_bar_position).transpose()?,
        option("to").map(parse_bar_position).transpose()?,
        args.contains(&"add"),
    ))
}

/// Read the words of `quantize`: a clip, a grid, a strength, `swing=` and `ends`.
fn parse_quantize(clip: &str, grid: &str, rest: &[&str]) -> Result<NotesCommand, String> {
    let ends = rest.contains(&"ends");
    let swing = match rest.iter().find_map(|word| word.strip_prefix("swing=")) {
        Some(value) => parse_percent(value)?,
        None => 0.0,
    };
    let strength = match rest
        .iter()
        .find(|word| **word != "ends" && !word.starts_with("swing="))
    {
        Some(value) => parse_percent(value)?,
        None => 1.0,
    };
    Ok(NotesCommand::Quantize(
        parse_clip_ref(clip)?,
        parse_quantization(grid)?,
        strength,
        swing,
        ends,
    ))
}

/// Split words into plain arguments and `key=value` options.
fn split_options<'a>(words: &[&'a str]) -> (Vec<&'a str>, Vec<(&'a str, &'a str)>) {
    let mut args = Vec::new();
    let mut options = Vec::new();
    for word in words {
        match word.split_once('=') {
            Some(option) => options.push(option),
            None => args.push(*word),
        }
    }
    (args, options)
}

/// Read note numbers from 1, separated by commas (`1,3,4`). Give indices from 0.
fn parse_note_numbers(value: &str) -> Result<Vec<usize>, String> {
    value.split(',').map(parse_position).collect()
}

/// Show the notes of a MIDI clip.
fn show_notes(controller: &Controller, clip: controller::ClipRef) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    views::print_notes(&midi, controller.settings().time_signature);
    Ok(())
}

/// Fill a MIDI clip from `from` to `to` (default: the whole clip) with generated notes.
fn generate(
    controller: &mut Controller,
    clip: controller::ClipRef,
    generator: &controller::Generator,
    from: Option<BarPosition>,
    to: Option<BarPosition>,
    add: bool,
) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let start = from.map_or(0.0, |p| p.ticks(signature));
    let end = to.map_or(midi.length(), |p| p.ticks(signature));
    let notes = controller.generate_notes(clip, generator, start, end, !add)?;
    say!("{} new notes.", notes.len());
    Ok(())
}

/// Change notes of a MIDI clip with a tool: all notes, or the notes with
/// the indices `numbers` (from 0).
fn transform(
    controller: &mut Controller,
    clip: controller::ClipRef,
    tool: controller::NoteTool,
    numbers: Option<Vec<usize>>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let group = numbers
        .map(|numbers| {
            numbers
                .into_iter()
                .map(|i| {
                    midi.notes()
                        .get(i)
                        .copied()
                        .ok_or_else(|| format!("No note {}.", i + 1))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    // Each call gives other random amounts.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |time| time.as_nanos() as u64);
    let changed = controller.apply_note_tool(clip, group.as_deref(), tool, seed)?;
    say!("{}: {} notes.", tool.label(), changed.len());
    Ok(())
}

/// Change the note list of a MIDI clip with `edit` and store it as one undo step.
fn edit_notes(
    controller: &mut Controller,
    clip: controller::ClipRef,
    label: &str,
    edit: impl FnOnce(&mut Vec<sounder_model::Note>) -> Result<(), String>,
) -> Result<(), String> {
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let mut notes = midi.notes().to_vec();
    edit(&mut notes)?;
    controller.set_notes(clip, notes, label)
}
