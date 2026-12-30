//! The command palette (Ctrl+Shift+P): a text field and the matching commands.
//!
//! Up and Down select a command, Enter runs it, Esc closes the palette. A
//! console command puts its name into the field: type the arguments, then
//! Enter runs the line. A text that starts with `>` is a console line.

use eframe::egui::{self, Align, Key, Layout, RichText, Ui};

use super::commands::{self, Command, Run};
use super::shortcuts::system_keys;

/// The number of commands that the list shows.
const ROWS: usize = 14;

/// The width of the palette in points.
const WIDTH: f32 = 600.0;

/// What the user chose in the palette.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    /// Run a command of the list.
    Run(Run),
    /// Run a console line.
    Console {
        /// The line without the `>`.
        line: String,
        /// Tells if an agent typed a part of the line or pressed Enter.
        by_agent: bool,
    },
}

/// The state of the palette.
#[derive(Debug, Default)]
pub struct PaletteUi {
    open: bool,
    query: String,
    /// Tells if an agent typed a part of the text.
    by_agent: bool,
    /// The index of the selected row in the filtered list.
    row: usize,
    /// Tells if the text field gets the focus and the cursor goes to the end.
    focus: bool,
}

impl PaletteUi {
    /// Open the palette with an empty text, or close it.
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.query.clear();
        self.by_agent = false;
        self.row = 0;
        self.focus = self.open;
    }

    /// Make the palette state. With `open` (`SOUNDER_WINDOWS=palette` for the
    /// screenshots of the live checks), the palette is open at the start.
    pub fn from_env(open: bool) -> Self {
        let mut palette = Self::default();
        if open {
            palette.toggle();
            palette.query = std::env::var("SOUNDER_PALETTE").unwrap_or_default();
        }
        palette
    }

    /// Tell if the palette is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Show the palette. Give the choice of the user, or `None`. `agent` tells that the input
    /// of this frame can come from the window tools of an agent.
    pub fn show(&mut self, ctx: &egui::Context, list: &[Command], agent: bool) -> Option<Choice> {
        if !self.open {
            return None;
        }
        let console_line = self
            .query
            .trim_start()
            .strip_prefix('>')
            .map(|line| line.trim().to_owned());
        let found = match console_line {
            Some(_) => Vec::new(),
            None => commands::filter(list, &self.query),
        };
        let (up, down, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                i.consume_key(egui::Modifiers::NONE, Key::Escape),
            )
        });
        if down {
            self.row = (self.row + 1).min(found.len().saturating_sub(1));
        }
        if up {
            self.row = self.row.saturating_sub(1);
        }
        self.row = self.row.min(found.len().saturating_sub(1));
        let mut clicked = None;
        let mut open = true;
        egui::Window::new("Commands")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .fixed_size([WIDTH, 0.0])
            .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Type a command, for example \"quantize\" or \"> tempo 120\"")
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut self.focus) {
                    edit.request_focus();
                    move_cursor_to_end(ui, &edit, self.query.chars().count());
                }
                if edit.changed() {
                    self.row = 0;
                    self.by_agent = !self.query.is_empty() && (self.by_agent || agent);
                }
                ui.separator();
                if let Some(line) = &console_line {
                    ui.label(format!("Enter runs the console line \"{line}\"."));
                    ui.weak("The answer of the console opens in a window.");
                    return;
                }
                if found.is_empty() {
                    ui.weak("No command has these words.");
                    return;
                }
                let first = self.row.saturating_sub(ROWS - 1);
                for (row, &index) in found.iter().enumerate().skip(first).take(ROWS) {
                    if command_row(ui, &list[index], row == self.row) {
                        clicked = Some(index);
                    }
                }
                if found.len() > ROWS {
                    ui.weak(format!("{} more. Type more words.", found.len() - ROWS));
                }
            });
        if escape {
            open = false;
        }
        let chosen = clicked.or_else(|| enter.then(|| found.get(self.row).copied()).flatten());
        let choice = match (console_line, chosen) {
            (Some(line), _) if enter && !line.is_empty() => Some(Choice::Console {
                line,
                by_agent: self.by_agent || agent,
            }),
            (None, Some(index)) => match &list[index].run {
                // A console command needs its arguments: the palette stays open.
                Run::Console(name) => {
                    self.query = format!("> {name} ");
                    self.by_agent |= agent;
                    self.focus = true;
                    None
                }
                run => Some(Choice::Run(run.clone())),
            },
            _ => None,
        };
        if choice.is_some() || !open {
            self.open = false;
            self.query.clear();
        }
        choice
    }
}

/// Show one command: the name, the group and the keys. Give `true` on a click.
fn command_row(ui: &mut Ui, command: &Command, selected: bool) -> bool {
    // The keys and the group first, from the right: a long name (a console
    // command with its help text) is cut, and the window keeps its width.
    let response = ui
        .with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.monospace(system_keys(command.keys));
            ui.label(RichText::new(&command.group).weak().small());
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Button::selectable(selected, &command.name).truncate())
                    .on_hover_text(&command.name)
            })
            .inner
        })
        .inner;
    if selected {
        response.scroll_to_me(None);
    }
    response.clicked()
}

/// Put the text cursor of a text field at the end of its text.
fn move_cursor_to_end(ui: &Ui, edit: &egui::Response, chars: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit.id) {
        let cursor = egui::text::CCursor::new(chars);
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
        state.store(ui.ctx(), edit.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_opens_with_an_empty_text() {
        let mut palette = PaletteUi {
            query: "old".into(),
            ..PaletteUi::default()
        };
        palette.toggle();
        assert!(palette.is_open());
        assert!(palette.query.is_empty());
        assert!(palette.focus);
        palette.toggle();
        assert!(!palette.is_open());
    }
}
