//! What the window, the command palette and the menus ask of the editor.

use sounder_model::{AutomationOwner, AutomationTarget};

use super::ClipEditorUi;
use crate::controller::ClipRef;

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
        self.focused = focused;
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
            self.envelope_target = target;
        }
    }

    /// Tell the editor if the computer keyboard piano is on, and the note of
    /// its A key: a new clip shows the notes of the keys.
    pub fn set_piano(&mut self, on: bool, lowest: u8) {
        self.piano = on;
        self.keys_pitch = (lowest + 6).min(127);
    }

    /// Tell if the editor shows a clip and has the keys. Then the global
    /// shortcuts leave [`OWN_KEYS`] to the editor.
    pub fn takes_keys(&self) -> bool {
        self.focused && self.clip.is_some()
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
        } else if self.step_input {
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
            EditorCommand::Quantize => self.quantize_request = true,
            EditorCommand::QuantizeSettings => self.quantize_window = true,
            EditorCommand::StepInput => self.step_input = !self.step_input,
            EditorCommand::Draw => self.draw = !self.draw,
            EditorCommand::Generate => self.generate.open = true,
        }
    }

    /// Give the result of the last edit once, for a toast.
    pub fn take_message(&mut self) -> Option<String> {
        self.message.take()
    }
}

#[cfg(test)]
mod tests;
