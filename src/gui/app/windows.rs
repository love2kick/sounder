//! The windows of the application that have no module of their own.

use eframe::egui::{self, Key};

use super::SounderApp;
use super::edit_keys::text_field_focused;
use super::startup::{window_from_env, window_size_from_env};
use super::tabs_view::keys_place;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::actions::{Action, BrowserAction};
use crate::gui::file::FileRequest;
use crate::gui::{
    again, browser, commands, monitor, notes, pack_window, palette, shortcut_sheet, updates,
    versions, window_state,
};
use crate::settings::DetailTab;

/// The floating windows with no other state, and the one that Escape closes.
#[derive(Default)]
pub(in crate::gui) struct FloatingWindows {
    /// Tells if the window "Messages" is open.
    pub(super) messages: bool,
    /// Tells if the window of the MIDI connections and key mappings is open.
    pub(super) mappings: bool,
    /// Tells if the undo history window is open.
    pub(in crate::gui) history: bool,
    /// Tells if the MIDI window is open.
    pub(in crate::gui) midi: bool,
    /// The floating window that Escape closes, or `None`.
    focus: Option<&'static str>,
    /// The floating windows that were open in the last frame.
    open: Vec<&'static str>,
}

impl FloatingWindows {
    /// Open the windows that `SOUNDER_WINDOWS` names.
    pub(super) fn from_env() -> Self {
        Self {
            messages: window_from_env("messages"),
            mappings: window_from_env("mappings"),
            history: window_from_env("history"),
            ..Self::default()
        }
    }

    /// Tell if the window with the title `title` has the focus.
    pub(super) fn has_focus(&self, title: &str) -> bool {
        self.focus == Some(title)
    }

    /// Give the focus to the window that opened last, or that got the last click.
    /// `open` has the titles of the open windows.
    fn follow_focus(&mut self, ctx: &egui::Context, open: &[&'static str]) {
        if let Some(new) = open.iter().find(|title| !self.open.contains(title)) {
            self.focus = Some(new);
        }
        let press = ctx.input(|i| {
            i.pointer
                .primary_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        // "Undo" in a message is an answer to the window: its keys must not go to a view.
        let toast = egui::Id::unique("toast");
        if let Some(position) = press
            && let layer = ctx.layer_id_at(position)
            && layer.is_none_or(|l| l.id != toast)
        {
            self.focus = open
                .iter()
                .copied()
                .find(|title| layer.is_some_and(|l| l.id == window_id(title)));
        }
        self.focus = self.focus.filter(|title| open.contains(title));
    }
}

impl SounderApp {
    /// Give the open flag of the floating window with the title `title`.
    fn window_flag(&mut self, title: &str) -> Option<&mut bool> {
        match title {
            "Help" => Some(&mut self.help.open),
            shortcut_sheet::TITLE => Some(&mut self.sheet.open),
            "Messages" => Some(&mut self.windows.messages),
            "Settings" => Some(&mut self.settings.open),
            "Undo history" => Some(&mut self.windows.history),
            notes::TITLE => Some(&mut self.notes.open),
            monitor::TITLE => Some(&mut self.monitor.open),
            updates::TITLE => Some(&mut self.updates.notes_open),
            "Mappings" => Some(&mut self.windows.mappings),
            versions::TITLE => Some(&mut self.file.versions.open),
            pack_window::TITLE => Some(&mut self.file.pack.open),
            "MIDI" => Some(&mut self.windows.midi),
            _ => None,
        }
    }

    /// Close the floating window with the focus on Escape. The focus is on
    /// the window that opened last, or that got the last click. A click
    /// outside the floating windows takes the focus away from them.
    pub(super) fn escape_closes_window(&mut self, ctx: &egui::Context) {
        let open = self.open_windows();
        self.windows.follow_focus(ctx, &open);
        if let Some(title) = self.windows.focus
            && !text_field_focused(ctx)
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
            && let Some(flag) = self.window_flag(title)
        {
            *flag = false;
            self.windows.focus = None;
        }
        self.windows.open = self.open_windows();
    }

    /// Give the titles of the open floating windows.
    fn open_windows(&mut self) -> Vec<&'static str> {
        FLOATING_WINDOWS
            .into_iter()
            .filter(|title| self.window_flag(title).is_some_and(|open| *open))
            .collect()
    }

    /// Show the browser in its own window. Closing the window puts the
    /// browser back at the left of the main window.
    pub(super) fn browser_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let saved = self.settings.saved().browser_window_state;
        let enabled = window_size_from_env().is_none();
        let watch = self
            .browser_watch
            .get_or_insert_with(|| window_state::WindowWatch::new(enabled, saved, false));
        // The builder stays the same while the window is open: another
        // builder would resize the window.
        let builder = window_state::builder("Sounder browser");
        let builder = match watch.opened() {
            Some(state) => window_state::restore(builder, &state, window_state::BROWSER_SIZE),
            None => builder.with_inner_size(window_state::BROWSER_SIZE),
        };
        let settings = self.settings.saved();
        let (track, channel) = (self.selection.track(), self.devices.channel());
        let browser = &mut self.browser;
        let mut save = None;
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("sounder browser window"),
            builder,
            |ui, _| {
                // The window has its own keys: the list always has them there.
                browser.set_keys(true);
                egui::CentralPanel::default().show(ui, |ui| {
                    let shown = browser::Shown {
                        controller,
                        settings,
                        track,
                        channel,
                        window: true,
                    };
                    browser::show(ui, browser, &shown, actions);
                });
                save = watch.update(ui.ctx());
                if ui.input(|i| i.viewport().close_requested()) {
                    save = save.or_else(|| watch.take_unsaved());
                    actions.push(BrowserAction::OwnWindow(false).into());
                }
            },
        );
        if let Some(state) = save {
            self.update_settings(move |s| s.browser_window_state = Some(state));
        }
    }

    /// Show the Help window. A click on a key runs its shortcut.
    pub(super) fn help_window(
        &mut self,
        ctx: &egui::Context,
        controller: &Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let mut choices = self.settings.saved().updates.clone();
        let shortcut = self.help.show(ctx, &mut self.updates, &mut choices);
        self.keep_update_choices(choices);
        if let Some(shortcut) = shortcut {
            self.shortcut(ctx, shortcut, controller, actions, file_request);
        }
    }

    /// Show the cheat sheet of the keys. The group of the active view comes first.
    pub(super) fn sheet_window(&mut self, ctx: &egui::Context) {
        let place = keys_place(self.active_tab());
        self.sheet.show(ctx, place);
    }

    /// Show the command palette and run the command that the user chose.
    pub(super) fn palette(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        actions: &mut Vec<Action>,
        file_request: &mut Option<FileRequest>,
    ) {
        let list = if self.palette.is_open() {
            let selection = commands::Selection {
                clip: self.editor.clip(),
                timeline_clip: self.arrangement.selected_clip(),
                track: self.selection.track(),
                device: self.devices.selected_device(),
            };
            let mut list = commands::all(controller, selection);
            self.again.show_in(&mut list);
            list
        } else {
            Vec::new()
        };
        match self.palette.show(ctx, &list, self.agent_input) {
            Some(palette::Choice::Run(commands::Run::Shortcut(shortcut))) => {
                self.shortcut(ctx, shortcut, controller, actions, file_request);
            }
            Some(palette::Choice::Run(commands::Run::Action(action))) => actions.push(action),
            Some(palette::Choice::Run(commands::Run::Editor(command))) => {
                self.editor.run(command);
                self.show_detail(DetailTab::Clip);
            }
            Some(palette::Choice::Console { line, by_agent }) => {
                let edit = controller.last_edit();
                let result = self.run_console_line(controller, &line, by_agent);
                if result.is_ok() && !by_agent && controller.last_edit() != edit {
                    let label = controller.undo_label().unwrap_or_default();
                    if let Some(repeat) = again::repeat_of_line(&line, label) {
                        self.again.keep(repeat);
                    }
                }
                match result {
                    Ok(answer) if !answer.trim().is_empty() => {
                        self.console_answer = Some((line, answer));
                    }
                    Ok(_) => self.add_notice(Notice {
                        kind: NoticeKind::Info,
                        text: format!("Console: {line}"),
                    }),
                    Err(text) => self.add_error(text),
                }
            }
            Some(palette::Choice::Run(commands::Run::Console(_))) | None => {}
        }
    }

    /// Run a console line of the window. A line of an agent gets the checks of its tools.
    ///
    /// # Errors
    ///
    /// Gives the message of a refused line or of a command that failed.
    pub(super) fn run_console_line(
        &self,
        controller: &mut Controller,
        line: &str,
        by_agent: bool,
    ) -> Result<String, String> {
        if by_agent {
            self.agents.agent().run_window_line(controller, line)
        } else {
            crate::console_app::run_window_line(controller, line)
        }
    }

    /// Show the printed answer of the last console line of the palette.
    pub(super) fn console_window(&mut self, ctx: &egui::Context) {
        let Some((line, answer)) = &self.console_answer else {
            return;
        };
        let mut open = true;
        egui::Window::new(format!("> {line}"))
            .id(egui::Id::unique("console answer"))
            .open(&mut open)
            .default_size([560.0, 320.0])
            .show(ctx, |ui| {
                egui::ScrollArea::both().show(ui, |ui| {
                    ui.label(egui::RichText::new(answer).monospace());
                });
            });
        if !open {
            self.console_answer = None;
        }
    }

    /// Show the "Messages" window while it is open.
    pub(super) fn log_window(&mut self, ctx: &egui::Context) {
        let mut open = self.windows.messages;
        self.log.window(ctx, &mut open);
        self.windows.messages = open;
    }
}

/// The titles of the floating windows that Escape closes.
const FLOATING_WINDOWS: [&str; 12] = [
    "Help",
    shortcut_sheet::TITLE,
    "Messages",
    "Settings",
    "Undo history",
    notes::TITLE,
    monitor::TITLE,
    updates::TITLE,
    versions::TITLE,
    pack_window::TITLE,
    "Mappings",
    "MIDI",
];

/// Give the ID of the area of the floating window `title`, as `egui::Window` makes it.
pub(in crate::gui) fn window_id(title: &str) -> egui::Id {
    egui::Id::unique(Some(title))
}
