//! The log of the tool calls for the agent panel, and the messages of an answer.

use std::time::Instant;

use sounder_model::HistoryMark;

use super::Agent;
use crate::controller::{Notice, NoticeKind};

/// The most lines in the agent log.
pub(super) const LOG_LINES: usize = 20;

/// One line of the agent log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// The tool name.
    pub tool: String,
    /// The result for people: "done" or the error text.
    pub result: String,
    /// Tells if the call failed.
    pub failed: bool,
    /// The time of the call.
    pub at: Instant,
    /// The project state before the call in the undo history, if the call
    /// made an undo step. Undo to this mark puts back the project before the call.
    pub undo_mark: Option<HistoryMark>,
}

impl Agent {
    pub(super) fn add_log(
        &mut self,
        tool: &str,
        result: Result<(), String>,
        undo_mark: Option<HistoryMark>,
    ) {
        self.calls += 1;
        if self.log.len() == LOG_LINES {
            self.log.pop_front();
        }
        self.log.push_back(LogLine {
            tool: tool.to_owned(),
            failed: result.is_err(),
            result: result.err().unwrap_or_else(|| "done".into()),
            at: Instant::now(),
            undo_mark,
        });
    }
}

/// Give the messages for an answer.
pub(super) fn messages(notices: &[Notice]) -> Vec<String> {
    notices
        .iter()
        .map(|n| match n.kind {
            NoticeKind::Info | NoticeKind::Log => n.text.clone(),
            NoticeKind::Error => format!("Error: {}", n.text),
        })
        .collect()
}
