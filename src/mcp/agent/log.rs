//! The log of the tool calls for the agent panel, and the messages of an answer.

use std::collections::VecDeque;
use std::time::Instant;

use sounder_model::HistoryMark;

use crate::controller::{Notice, NoticeKind};

/// The most lines in the agent log.
pub(super) const LOG_LINES: usize = 20;

/// The time after the last call in which an agent counts as connected, in seconds.
const CONNECTED_SECONDS: u64 = 120;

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

/// The tool calls since the start: their number, the last ones and the agent program.
#[derive(Default)]
pub(super) struct CallLog {
    lines: VecDeque<LogLine>,
    /// The number of tool calls since the start. The log keeps only the last ones.
    count: usize,
    last: Option<Instant>,
    /// The agent program from the last call, or `None`.
    client: Option<String>,
}

impl CallLog {
    /// Note that a call of the agent program `client` came.
    pub(super) fn call_came(&mut self, client: Option<&String>) {
        self.last = Some(Instant::now());
        if let Some(client) = client {
            self.client = Some(client.clone());
        }
    }

    /// Add the line of a call.
    pub(super) fn add(
        &mut self,
        tool: &str,
        result: Result<(), String>,
        undo_mark: Option<HistoryMark>,
    ) {
        self.count += 1;
        if self.lines.len() == LOG_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(LogLine {
            tool: tool.to_owned(),
            failed: result.is_err(),
            result: result.err().unwrap_or_else(|| "done".into()),
            at: Instant::now(),
            undo_mark,
        });
    }

    /// The last lines, the oldest first.
    pub(super) fn lines(&self) -> impl Iterator<Item = &LogLine> {
        self.lines.iter()
    }

    /// The number of tool calls since the start.
    pub(super) fn count(&self) -> usize {
        self.count
    }

    /// The name of the agent program from the MCP handshake, or `None`.
    pub(super) fn client(&self) -> Option<&str> {
        self.client.as_deref()
    }

    /// The time of the last call, or `None`.
    pub(super) fn last(&self) -> Option<Instant> {
        self.last
    }

    /// Tell if a call came in the last two minutes.
    pub(super) fn connected(&self) -> bool {
        self.last
            .is_some_and(|at| at.elapsed().as_secs() < CONNECTED_SECONDS)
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
