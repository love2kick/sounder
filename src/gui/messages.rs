//! The message log: the "Messages" window and the grouped list behind it.
//!
//! The same message (same kind and text) is one line with a count. A new copy
//! moves the line to the end. A filter shows only the errors.

use std::collections::VecDeque;

use eframe::egui::{self, RichText};

use super::theme::Palette;
use crate::controller::{Notice, NoticeKind};

/// The largest number of lines in the log.
const MAX_LINES: usize = 200;

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// The message.
    pub notice: Notice,
    /// How many times the message came.
    pub count: u32,
}

/// All messages for the user, the newest last.
#[derive(Debug, Default)]
pub struct Log {
    lines: VecDeque<Line>,
    /// Tells if the window shows only the errors.
    errors_only: bool,
}

impl Log {
    /// Add a message. The same message as an older line moves that line to the
    /// end and counts one more.
    pub fn push(&mut self, notice: Notice) {
        let count = match self.lines.iter().position(|line| line.notice == notice) {
            Some(index) => self.lines.remove(index).map_or(1, |line| line.count + 1),
            None => 1,
        };
        if self.lines.len() >= MAX_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(Line { notice, count });
    }

    /// The newest line for the status bar: not a line that only the window shows.
    pub fn last(&self) -> Option<&Line> {
        self.lines
            .iter()
            .rev()
            .find(|line| line.notice.kind != NoticeKind::Log)
    }

    /// The lines that the window shows, the oldest first.
    fn shown(&self) -> impl Iterator<Item = &Line> {
        self.lines
            .iter()
            .filter(|line| !self.errors_only || line.notice.kind == NoticeKind::Error)
    }

    /// Show the "Messages" window while `open` is true.
    pub fn window(&mut self, ctx: &egui::Context, open: &mut bool) {
        egui::Window::new("Messages")
            .open(open)
            .default_size([500.0, 300.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.errors_only, "Errors only");
                    let errors = self
                        .lines
                        .iter()
                        .filter(|line| line.notice.kind == NoticeKind::Error)
                        .count();
                    ui.weak(format!(
                        "{} · {}",
                        count_text(self.lines.len(), "message"),
                        count_text(errors, "error")
                    ));
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        let mut empty = true;
                        for line in self.shown() {
                            empty = false;
                            ui.label(line_text(line, &Palette::of_ui(ui)));
                        }
                        if empty {
                            ui.weak(if self.errors_only {
                                "No errors."
                            } else {
                                "No messages."
                            });
                        }
                    });
            });
    }
}

/// Give the text of a message: errors in the `error` color of `palette`.
pub fn notice_text(notice: &Notice, palette: &Palette) -> RichText {
    match notice.kind {
        NoticeKind::Info | NoticeKind::Log => RichText::new(&notice.text),
        NoticeKind::Error => RichText::new(&notice.text).color(palette.error),
    }
}

/// Give a count with its noun, for example "1 error" or "3 errors".
fn count_text(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// Give the text of a log line, with the count when the message came more than once.
fn line_text(line: &Line, palette: &Palette) -> RichText {
    if line.count > 1 {
        let notice = Notice {
            kind: line.notice.kind,
            text: format!("{} (×{})", line.notice.text, line.count),
        };
        notice_text(&notice, palette)
    } else {
        notice_text(&line.notice, palette)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice(kind: NoticeKind, text: &str) -> Notice {
        Notice {
            kind,
            text: text.into(),
        }
    }

    #[test]
    fn same_messages_make_one_line_with_a_count() {
        let mut log = Log::default();
        log.push(notice(
            NoticeKind::Error,
            "Track 3 is gone. Select another track.",
        ));
        log.push(notice(NoticeKind::Info, "Saved."));
        log.push(notice(
            NoticeKind::Error,
            "Track 3 is gone. Select another track.",
        ));
        assert_eq!(log.lines.len(), 2);
        let last = log.last().unwrap();
        assert_eq!(last.count, 2);
        assert_eq!(last.notice.kind, NoticeKind::Error);
        // The same text of another kind is another line.
        log.push(notice(
            NoticeKind::Info,
            "Track 3 is gone. Select another track.",
        ));
        assert_eq!(log.lines.len(), 3);
    }

    #[test]
    fn counts_have_the_right_noun() {
        assert_eq!(count_text(1, "message"), "1 message");
        assert_eq!(count_text(0, "error"), "0 errors");
    }

    #[test]
    fn a_log_line_does_not_go_to_the_status_bar() {
        let mut log = Log::default();
        log.push(notice(NoticeKind::Info, "Saved."));
        log.push(notice(NoticeKind::Log, "Plugin scan: 5 plugins."));
        assert_eq!(log.last().unwrap().notice.text, "Saved.");
        assert_eq!(log.shown().count(), 2);
    }

    #[test]
    fn the_filter_shows_only_errors() {
        let mut log = Log::default();
        log.push(notice(NoticeKind::Info, "Saved."));
        log.push(notice(NoticeKind::Error, "Cannot read a.wav: no file."));
        log.errors_only = true;
        let shown: Vec<_> = log.shown().map(|line| line.notice.text.as_str()).collect();
        assert_eq!(shown, ["Cannot read a.wav: no file."]);
    }

    #[test]
    fn the_log_keeps_the_newest_lines() {
        let mut log = Log::default();
        for index in 0..MAX_LINES + 5 {
            log.push(notice(NoticeKind::Info, &format!("Message {index}.")));
        }
        assert_eq!(log.lines.len(), MAX_LINES);
        assert_eq!(log.lines[0].notice.text, "Message 5.");
    }
}
