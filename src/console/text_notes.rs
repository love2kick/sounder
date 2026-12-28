//! The text notes of the project.

use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "  note <TEXT>         Park an idea: add a text note to the project. With numbers only, `note` plays
                      a note (see MIDI).
  notes               Show the text notes of the project with their numbers, and the last work.
  notedone <N>        Set text note N to done.
  notedel <N>         Remove text note N.
";

/// A command of the text notes.
#[derive(Debug, Clone, PartialEq)]
pub enum TextNoteCommand {
    /// Add a text note to the project.
    AddTextNote(String),
    /// Show the text notes of the project.
    TextNotes,
    /// Set a text note to done.
    TextNoteDone(u32),
    /// Remove a text note.
    RemoveTextNote(u32),
}

impl Subject for TextNoteCommand {
    const WORDS: &'static [&'static str] = &["notes", "notedone", "notedel", "note"];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        // `note 60 100` plays a note of the keyboard: a text note has a word that is no number.
        if let Some(rest) = line.after("note")
            && rest
                .split_whitespace()
                .any(|word| word.parse::<f64>().is_err())
        {
            return Ok(Some(Self::AddTextNote(rest.trim().to_owned())));
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("notes", []) => Self::TextNotes,
            ("notedone", [number]) => Self::TextNoteDone(parse_text_note(number)?),
            ("notedel", [number]) => Self::RemoveTextNote(parse_text_note(number)?),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::AddTextNote(text) => add_text_note(controller, &text),
            Self::TextNotes => {
                views::print_text_notes(controller);
                Ok(())
            }
            Self::TextNoteDone(id) => {
                controller.set_note_done(id, true)?;
                say!("Note {id} is done.");
                Ok(())
            }
            Self::RemoveTextNote(id) => {
                controller.remove_note(id)?;
                say!("Note {id} removed.");
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::AddTextNote(_)
            | Self::TextNotes
            | Self::TextNoteDone(_)
            | Self::RemoveTextNote(_) => Access::Free,
        }
    }
}

/// Add a text note at the position of the song.
fn add_text_note(controller: &mut Controller, text: &str) -> Result<(), String> {
    // The start of the song is no place that a person chose.
    let position = controller.settings().position;
    let song = controller.source() == sounder_engine::Source::Arrangement;
    let stopped = (song && position > 0.0).then_some(position);
    let place = controller.note_place(stopped, None);
    let id = controller.add_note(text, place)?;
    say!("Note {id} added.");
    Ok(())
}

/// Read the number of a text note.
fn parse_text_note(text: &str) -> Result<u32, String> {
    let number = text.parse().ok().filter(|n| *n > 0);
    number.ok_or_else(|| format!("{text} is not a number from 1."))
}
