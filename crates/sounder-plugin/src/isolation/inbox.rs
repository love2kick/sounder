//! The lines that a plugin process writes, sorted for the UI thread of Sounder.

use std::io::{BufRead, BufReader};
use std::process::ChildStdout;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use super::protocol::{Reply, WindowMessage};
use crate::PluginError;
use crate::processor::ParamChange;

/// The answers and the messages of a plugin process that wait for the UI thread.
pub(super) struct Inbox {
    /// The answers with the ID of their request.
    replies: mpsc::Receiver<(u64, Reply)>,
    changes: Waiting<ParamChange>,
    window_messages: Waiting<WindowMessage>,
    /// Set by the reader thread when the plugin asks for a restart.
    restart: Arc<AtomicBool>,
}

/// The messages of one kind.
struct Waiting<T> {
    queue: mpsc::Receiver<T>,
    /// The messages that [`Self::is_empty`] took from the queue already.
    early: Vec<T>,
}

impl<T> Waiting<T> {
    fn new(queue: mpsc::Receiver<T>) -> Self {
        Self {
            queue,
            early: Vec::new(),
        }
    }

    fn is_empty(&mut self) -> bool {
        self.early.extend(self.queue.try_iter());
        self.early.is_empty()
    }

    fn take(&mut self) -> Vec<T> {
        let mut all = std::mem::take(&mut self.early);
        all.extend(self.queue.try_iter());
        all
    }
}

impl Inbox {
    /// Start the thread that reads `stdout` of the plugin process. The thread stops when the
    /// output closes.
    pub(super) fn read(stdout: ChildStdout) -> Self {
        let (reply_tx, replies) = mpsc::channel();
        let (change_tx, changes) = mpsc::channel();
        let (window_tx, window_messages) = mpsc::channel();
        let restart = Arc::new(AtomicBool::new(false));
        let restart_flag = Arc::clone(&restart);
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let sent = match ron::from_str::<(u64, Reply)>(&line) {
                    Ok((_, Reply::Change(change))) => change_tx.send(change).is_ok(),
                    Ok((_, Reply::Window(message))) => window_tx.send(message).is_ok(),
                    Ok((_, Reply::Restart)) => {
                        restart_flag.store(true, Ordering::Release);
                        true
                    }
                    Ok(answer) => reply_tx.send(answer).is_ok(),
                    Err(_) => true,
                };
                if !sent {
                    break;
                }
            }
        });
        Self {
            replies,
            changes: Waiting::new(changes),
            window_messages: Waiting::new(window_messages),
            restart,
        }
    }

    /// Wait at most `timeout` for the answer to request `id` (see [`wait_reply`]).
    pub(super) fn wait(
        &self,
        id: u64,
        timeout: Duration,
        other: impl FnMut(u64, Reply),
    ) -> Result<Reply, PluginError> {
        wait_reply(&self.replies, id, timeout, other)
    }

    /// Give the next answer that is here already.
    pub(super) fn next_reply(&self) -> Option<(u64, Reply)> {
        self.replies.try_recv().ok()
    }

    /// Tell if parameter changes or window messages wait.
    pub(super) fn has_news(&mut self) -> bool {
        // Both calls: each takes its messages out of the queue.
        let (changes, messages) = (self.changes.is_empty(), self.window_messages.is_empty());
        !changes || !messages
    }

    pub(super) fn take_changes(&mut self) -> Vec<ParamChange> {
        self.changes.take()
    }

    pub(super) fn take_window_messages(&mut self) -> Vec<WindowMessage> {
        self.window_messages.take()
    }

    /// Tell if the plugin asked for a restart since the last call.
    pub(super) fn take_restart(&self) -> bool {
        self.restart.swap(false, Ordering::AcqRel)
    }
}

/// Wait at most `timeout` for the answer to request `id`.
///
/// An answer to an older request came after the timeout of that request:
/// it goes to `other`, so each request gets its own answer.
pub(super) fn wait_reply(
    replies: &mpsc::Receiver<(u64, Reply)>,
    id: u64,
    timeout: Duration,
    mut other: impl FnMut(u64, Reply),
) -> Result<Reply, PluginError> {
    let end = Instant::now() + timeout;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match replies.recv_timeout(left) {
            Ok((answer, reply)) if answer == id => return Ok(reply),
            Ok((answer, reply)) => other(answer, reply),
            Err(_) => return Err(no_answer()),
        }
    }
}

pub(super) fn no_answer() -> PluginError {
    PluginError::Load("the plugin process does not answer".into())
}
