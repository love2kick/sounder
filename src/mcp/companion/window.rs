//! The window tools during a task: a click or a key has no check of its edit, so it needs a
//! task with the level "Apply" for the whole project, or no task.

use super::{Companion, LISTENS_TO_ORIGINAL, Level, Side, TaskState, stopped_text};

impl Companion {
    /// Check if a window tool can act like the mouse or the keys now.
    ///
    /// # Errors
    ///
    /// Gives a message after a stop of the person, while a proposal is open, and during a task
    /// that is read only, that makes a proposal, or that is for a part of the project.
    pub(in crate::mcp) fn check_window_input(&self, tool: &str) -> Result<(), String> {
        if let Some(id) = self.stopped {
            return Err(stopped_text(id));
        }
        if let Some(proposal) = &self.proposal {
            if proposal.side == Side::Original {
                return Err(LISTENS_TO_ORIGINAL.into());
            }
            return Err(format!(
                "The proposal of task {} waits for the answer of the person, and `{tool}` can \
                 change the project next to it. Wait until the person keeps the proposal or \
                 throws it away. While the task runs, the normal tools still work.",
                proposal.task
            ));
        }
        let running = self.active.and_then(|id| self.task(id));
        let Some(task) = running.filter(|task| task.state == TaskState::Running) else {
            return Ok(());
        };
        if task.level == Level::ReadOnly {
            return Err(format!(
                "Task {} is read only, and `{tool}` can change the project, so it does not run. \
                 Give your answer in task_done.",
                task.id
            ));
        }
        if task.level == Level::Suggest {
            return Err(format!(
                "All edits of task {} become one proposal, and Sounder cannot put an edit of \
                 `{tool}` into it. Use the normal tools, for example track_set, notes_write, \
                 device_add or param_set.",
                task.id
            ));
        }
        if task.scope.tracks.is_some() || !task.scope.buses {
            return Err(format!(
                "Task {} is only for a part of the project ({}), and Sounder cannot check this \
                 for `{tool}`. Use the normal tools, for example track_set, notes_write, \
                 device_add or param_set.",
                task.id, task.scope.label
            ));
        }
        Ok(())
    }
}
