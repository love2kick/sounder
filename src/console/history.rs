//! The undo history.

use super::{Access, Line, Subject};
use crate::controller::Controller;

/// The help lines of this subject.
pub(super) const HELP: &str = "  undo                Undo the last edit.
  redo                Do the last undone edit again.
";

/// The help line of the history list.
pub(super) const HELP_LIST: &str =
    "  history [STEPS]     Show the undo history, or go back (negative) or forward (positive).
";

/// A command of the undo history.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryCommand {
    /// Undo the last edit.
    Undo,
    /// Do the last undone edit again.
    Redo,
    /// Show the undo history (`None`), or go back or forward by the steps.
    History(Option<i32>),
}

impl Subject for HistoryCommand {
    const WORDS: &'static [&'static str] = &["undo", "redo", "history"];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("undo", []) => Self::Undo,
            ("redo", []) => Self::Redo,
            ("history", []) => Self::History(None),
            ("history", [steps]) => {
                Self::History(Some(steps.parse().map_err(|_| {
                    format!("`{steps}` is not a number of steps, for example -2.")
                })?))
            }
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Undo => controller.undo().map(|label| say!("Undo: {label}.")),
            Self::Redo => controller.redo().map(|label| say!("Redo: {label}.")),
            Self::History(None) => {
                let (undo, redo) = controller.history_labels();
                if undo.is_empty() && redo.is_empty() {
                    say!("The undo history is empty.");
                }
                // The number is the argument of `history` that goes to the state
                // before an undo step, or after a redo step.
                for (index, label) in undo.iter().enumerate() {
                    say!("{:>4}  {label}", index as i64 - undo.len() as i64);
                }
                say!("   ▶  (now)");
                for (index, label) in redo.iter().enumerate() {
                    say!("{:>+4}  {label} (redo)", index + 1);
                }
                Ok(())
            }
            Self::History(Some(steps)) => {
                let done = controller.step_history(steps);
                say!("{done} step(s).");
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Undo | Self::Redo | Self::History(_) => Access::Free,
        }
    }
}
