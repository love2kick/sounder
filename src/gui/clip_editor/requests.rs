//! What the window, the command palette and the menus ask of the editor.

use sounder_model::{AutomationOwner, AutomationTarget};

use super::{ClipEditorUi, NoteCommand};
use crate::controller::ClipRef;

/// The pitch at the center of the view for a clip without notes (C4).
const DEFAULT_PITCH: u8 = 60;

/// What the window tells the editor about the keys.
pub(super) struct Keyboard {
    /// Tells if the last click of the user was in the editor: the editor gets the keys.
    pub(super) focused: bool,
    /// Tells if the computer keyboard piano is on: then the editor leaves the letter keys.
    pub(super) piano: bool,
    /// The middle of the first octave of the computer keyboard piano.
    pub(super) pitch: u8,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            focused: false,
            piano: false,
            pitch: DEFAULT_PITCH,
        }
    }
}

/// What the editor tells the window after an edit.
#[derive(Default)]
pub(super) struct Report {
    /// A short result of the last edit for a toast, for example "Quantize: 12 notes moved".
    pub(super) message: Option<String>,
    /// The last note command, until the window takes it for "Again".
    pub(super) command: Option<NoteCommand>,
}

/// A command of the clip editor that the command palette can run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorCommand {
    /// Quantize the selected notes, or all notes.
    Quantize,
    /// Open the quantize settings.
    QuantizeSettings,
    /// Turn the step input on or off.
    StepInput,
    /// Turn the draw mode on or off.
    Draw,
    /// Open the "Generate…" window.
    Generate,
}

impl ClipEditorUi {
    /// Open a clip in the editor.
    pub fn open(&mut self, clip: ClipRef) {
        if self.clip != Some(clip) {
            self.clip = Some(clip);
            self.selection.clear();
            self.insert = 0.0;
        }
    }

    /// Give the keys to the editor (`true`) or to the other views.
    pub fn set_focus(&mut self, focused: bool) {
        self.keyboard.focused = focused;
    }

    /// Show the envelope of `target` if the editor shows the clip `owner`.
    pub fn show_envelope_of(&mut self, owner: AutomationOwner, target: AutomationTarget) {
        let shown = match (owner, self.clip) {
            (AutomationOwner::Slot(track, scene), Some(clip)) => {
                clip == ClipRef::Slot(track, scene)
            }
            (AutomationOwner::Clip(_, id), Some(clip)) => clip == ClipRef::Timeline(id),
            _ => false,
        };
        if shown {
            self.envelope.target = target;
        }
    }

    /// Tell the editor if the computer keyboard piano is on, and the note of
    /// its A key: a new clip shows the notes of the keys.
    pub fn set_piano(&mut self, on: bool, lowest: u8) {
        self.keyboard.piano = on;
        self.keyboard.pitch = (lowest + 6).min(127);
    }

    /// Tell if the editor shows a clip and has the keys. Then the global
    /// shortcuts leave [`OWN_KEYS`] to the editor.
    pub fn takes_keys(&self) -> bool {
        self.keyboard.focused && self.clip.is_some()
    }

    /// The clip in the editor, or `None`.
    pub fn clip(&self) -> Option<ClipRef> {
        self.clip
    }

    /// The name of the tool that changes what a click does, for the status
    /// bar: "Step input" or "Draw". `None` for the normal tool.
    pub fn tool(&self) -> Option<&'static str> {
        if self.clip.is_none() {
            None
        } else if self.steps.on {
            Some("Step input")
        } else if self.draw {
            Some("Draw")
        } else {
            None
        }
    }

    /// Run a command of the command palette.
    pub fn run(&mut self, command: EditorCommand) {
        match command {
            EditorCommand::Quantize => self.quantize.request = true,
            EditorCommand::QuantizeSettings => self.quantize.window = true,
            EditorCommand::StepInput => self.steps.on = !self.steps.on,
            EditorCommand::Draw => self.draw = !self.draw,
            EditorCommand::Generate => self.generate.open = true,
        }
    }

    /// Give the result of the last edit once, for a toast.
    pub fn take_message(&mut self) -> Option<String> {
        self.report.message.take()
    }
}

#[cfg(test)]
mod tests;
