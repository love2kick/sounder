//! The key presses that the window puts into its next frame.

use eframe::egui::{self, Key};

/// The key presses for the next frame, and the copy key of this one.
#[derive(Default)]
pub(in crate::gui) struct KeyQueue {
    /// The key presses of an Edit menu item for the next frame: the place
    /// that has the edit keys handles them as if the user pressed them.
    next: Vec<egui::Event>,
    /// Tells if Ctrl+C or Ctrl+X came in this frame: the frame then puts a
    /// text on the system clipboard, so the next Ctrl+V comes as a key.
    copy: bool,
}

impl KeyQueue {
    /// Press keys in the next frame.
    pub(in crate::gui) fn press(&mut self, keys: impl IntoIterator<Item = egui::Event>) {
        self.next.extend(keys);
    }

    /// Put the waiting key presses at the end of the input of a frame.
    pub(super) fn move_into(&mut self, events: &mut Vec<egui::Event>) {
        events.append(&mut self.next);
    }

    /// Look for a copy key in the input of a frame.
    pub(super) fn watch_copy(&mut self, events: &[egui::Event]) {
        self.copy |= events.iter().any(|event| {
            matches!(event, egui::Event::Key { key: Key::C | Key::X, pressed: true, modifiers, .. }
                if modifiers.command)
        });
    }

    /// Tell if a copy key came, and forget it.
    pub(super) fn take_copy(&mut self) -> bool {
        std::mem::take(&mut self.copy)
    }
}
