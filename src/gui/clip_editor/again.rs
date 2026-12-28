//! The note commands of the clip editor as values, so that "Again" (F4) can run
//! the last one for the notes of another clip.

use sounder_model::{MidiClip, Note, humanize_notes, quantize_notes};

use super::edits::{NoteEdit, edit_notes};
use super::note_commands::replace_notes;
use super::{ClipEditorUi, midi_tools};
use crate::controller::{ClipRef, NoteTool};
use crate::gui::actions::{Action, MidiClipAction};

/// A command that changes the selected notes, or all notes of the clip, with its values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NoteCommand {
    /// Move the notes to a grid.
    Quantize {
        /// The step of the grid in ticks.
        step: f64,
        /// The part of the way to the grid (0 to 1).
        strength: f32,
        /// The swing of the grid.
        swing: f32,
        /// Tells if the ends of the notes move too.
        ends: bool,
    },
    /// An edit that gives each note a new value.
    Edit(NoteEdit),
    /// A tool of the "Transform" menu.
    Tool(NoteTool),
    /// Move the notes and change their velocities by chance.
    Humanize {
        /// The largest time change in ticks.
        timing: f64,
        /// The largest velocity change.
        velocity: u8,
    },
}

impl NoteCommand {
    /// The command "Octave up".
    pub const OCTAVE_UP: Self = Self::Edit(NoteEdit::Transpose(12));

    /// The name of the command in the undo history.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Quantize { .. } => "Quantize",
            Self::Edit(edit) => edit.label(),
            Self::Tool(tool) => tool.label(),
            Self::Humanize { .. } => "Humanize",
        }
    }
}

/// Run `command` for the selected notes, or for all notes without a selection, and
/// keep it for "Again". Give the number of the notes that changed, or `None` for a
/// clip with no notes. `seed` gives the random amounts.
pub(super) fn run(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    command: NoteCommand,
    seed: u64,
    actions: &mut Vec<Action>,
) -> Option<usize> {
    let targets: Vec<Note> = if state.selection.is_empty() {
        midi.notes().to_vec()
    } else {
        state.selection.clone()
    };
    if targets.is_empty() {
        return None;
    }
    let length = midi.length();
    let changed = match command {
        NoteCommand::Quantize {
            step,
            strength,
            swing,
            ends,
        } => quantize_notes(&targets, step, strength, swing, ends, length),
        NoteCommand::Edit(edit) => edit_notes(&targets, edit, length),
        NoteCommand::Tool(tool) => tool.apply(&targets, midi_tools::tool_scale(state), seed),
        NoteCommand::Humanize { timing, velocity } => {
            humanize_notes(&targets, timing, velocity, seed, length)
        }
    };
    state.report.command = Some(command);
    if changed == targets {
        return Some(0);
    }
    let count = targets.iter().zip(&changed).filter(|(a, b)| a != b).count();
    let notes = replace_notes(midi.notes(), &targets, &changed);
    if !state.selection.is_empty() {
        state.selection = changed;
    }
    actions.push(MidiClipAction::SetNotes(clip, notes, command.label().into()).into());
    Some(count)
}

impl ClipEditorUi {
    /// Give the last note command once, for "Again".
    pub fn take_done(&mut self) -> Option<NoteCommand> {
        self.report.command.take()
    }

    /// Open `clip` and give the action that runs `command` for it, or `None` if it
    /// changes no note.
    pub fn again(
        &mut self,
        clip: ClipRef,
        midi: &MidiClip,
        command: NoteCommand,
        seed: u64,
    ) -> Option<Action> {
        self.open(clip);
        let mut actions = Vec::new();
        run(self, clip, midi, command, seed, &mut actions);
        actions.pop()
    }
}
