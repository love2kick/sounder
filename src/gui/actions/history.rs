//! The steps of the undo history.

use crate::controller::Controller;

/// A step in the undo history.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryAction {
    /// Undo the last edit.
    Undo,
    /// Undo the edit with this number (`Controller::last_edit`), if it is the last one.
    UndoEdit(u64),
    /// Do the last undone edit again.
    Redo,
    /// Go back (negative) or forward (positive) in the undo history.
    Step(i32),
}

impl HistoryAction {
    /// Do the step in the controller.
    pub(super) fn apply(&self, controller: &mut Controller) -> Result<(), String> {
        step_history(controller, self).map(|_| ())
    }
}

/// Undo or redo with `action`. Give the text that tells what changed, or `None` if no
/// step was possible.
pub fn step_history(
    controller: &mut Controller,
    action: &HistoryAction,
) -> Result<Option<String>, String> {
    // The end of a try makes no redo step.
    let tries = controller.trying().is_some() && !matches!(action, HistoryAction::Step(_));
    let undone = |label: String| {
        let redo = if tries {
            ""
        } else {
            " Ctrl+Shift+Z does it again."
        };
        format!("Undo: {label}.{redo}")
    };
    let redone = |label: String| format!("Redo: {label}. Ctrl+Z takes it back.");
    let text = match *action {
        HistoryAction::UndoEdit(edit) if controller.last_edit() != Some(edit) => {
            return Err(
                "Another edit came after it. Take the edits back one by one (Ctrl+Z).".into(),
            );
        }
        HistoryAction::Undo | HistoryAction::UndoEdit(_) => undone(controller.undo()?),
        HistoryAction::Redo => redone(controller.redo()?),
        HistoryAction::Step(steps) => match (steps, controller.step_history(steps)) {
            (_, 0) => return Ok(None),
            (-1, _) => undone(controller.redo_label().unwrap_or_default().to_owned()),
            (1, _) => redone(controller.undo_label().unwrap_or_default().to_owned()),
            (..=0, done) => format!("Undo: {done} steps. Ctrl+Shift+Z does them again."),
            (_, done) => format!("Redo: {done} steps. Ctrl+Z takes them back."),
        },
    };
    Ok(Some(text))
}
