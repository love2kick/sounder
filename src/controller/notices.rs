//! The messages for the user.

use super::Controller;

/// The largest number of notices that the controller keeps.
const MAX_NOTICES: usize = 100;

/// The kind of a message for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// Information, for example a loaded file.
    Info,
    /// A result that no person waits for, for example the plugin scan of the
    /// start. It goes to the "Messages" window only.
    Log,
    /// An error, for example a file that cannot be decoded.
    Error,
}

/// A message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The kind of the message.
    pub kind: NoticeKind,
    /// The text of the message.
    pub text: String,
}

impl Controller {
    /// Add an information message for the window about the start, for example the project that opened.
    pub fn start_notice(&mut self, text: String) {
        self.notice(NoticeKind::Info, text);
    }

    /// Add an error message about the start, for example a missing folder of the program.
    pub fn start_problem(&mut self, text: String) {
        self.notice(NoticeKind::Error, text);
    }

    /// Give the messages for the user since the last call.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// Add a message for the user. An agent gets the messages of its call too.
    pub(crate) fn notice(&mut self, kind: NoticeKind, text: String) {
        if self.notices.len() >= MAX_NOTICES {
            self.notices.remove(0);
        }
        self.notices.push(Notice { kind, text });
    }
}
