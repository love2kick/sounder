//! The steps of the undo history.

use super::Action;
use crate::controller::Controller;

/// Undo or redo with `action`. Give the text that tells what changed, or `None` for
/// an action that is no step in the undo history.
pub fn step_history(
    controller: &mut Controller,
    action: &Action,
) -> Result<Option<String>, String> {
    // The end of a try makes no redo step.
    let tries = controller.trying().is_some() && !matches!(action, Action::StepHistory(_));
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
        Action::UndoEdit(edit) if controller.last_edit() != Some(edit) => {
            return Err(
                "Another edit came after it. Take the edits back one by one (Ctrl+Z).".into(),
            );
        }
        Action::Undo | Action::UndoEdit(_) => undone(controller.undo()?),
        Action::Redo => redone(controller.redo()?),
        Action::StepHistory(steps) => match (steps, controller.step_history(steps)) {
            (_, 0) => return Ok(None),
            (-1, _) => undone(controller.redo_label().unwrap_or_default().to_owned()),
            (1, _) => redone(controller.undo_label().unwrap_or_default().to_owned()),
            (..=0, done) => format!("Undo: {done} steps. Ctrl+Shift+Z does them again."),
            (_, done) => format!("Redo: {done} steps. Ctrl+Z takes them back."),
        },
        _ => return Ok(None),
    };
    Ok(Some(text))
}
