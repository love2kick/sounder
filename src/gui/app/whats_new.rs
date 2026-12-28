//! The window "What's new" and the check for a new version.

use eframe::egui::{self, Key};

use super::SounderApp;
use super::startup::window_from_env;
use crate::gui::info::Hint;
use crate::settings::Settings;
use crate::updates::UpdateChoices;

/// The "What's new" text: the first line names the version, each other line is one change.
pub(in crate::gui) const WHATS_NEW: &str = include_str!("../whats_new.txt");

/// The lines of the "What's new" window before "More…".
pub(in crate::gui) const WHATS_NEW_SHORT: usize = 5;

/// The state of the window "What's new".
pub(in crate::gui) struct WhatsNew {
    /// Tells if the window is open.
    pub(in crate::gui) open: bool,
    /// Tells if the window shows all lines, not only the first ones.
    all: bool,
}

impl WhatsNew {
    /// Make the window. After an update it is open and shows the first lines.
    pub(super) fn at_start(saved: &Settings) -> Self {
        // The very first start (no title seen yet) shows no list of changes:
        // the demo and the info line are the welcome.
        let seen = &saved.whats_new_seen;
        let open = window_from_env("whats_new")
            || (!seen.is_empty()
                && *seen != whats_new_title()
                && std::env::var_os("SOUNDER_SCREENSHOT").is_none());
        Self { open, all: false }
    }

    /// Show the open window. Tell if the user closed it.
    fn show(&mut self, ctx: &egui::Context) -> bool {
        let all = self.all;
        let mut more = false;
        let mut open = true;
        let mut ok = ctx.input(|i| i.key_pressed(Key::Escape));
        // The window fits in the main window: the list scrolls, the OK button stays.
        let height = (ctx.content_rect().height() - 80.0).max(160.0);
        egui::Window::new("What's new")
            .open(&mut open)
            .collapsible(false)
            .default_width(520.0)
            .max_height(height)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.heading(whats_new_title());
                egui::ScrollArea::vertical()
                    .max_height(height - 90.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let lines = WHATS_NEW.lines().skip(1).filter(|l| !l.trim().is_empty());
                        let count = if all { usize::MAX } else { WHATS_NEW_SHORT };
                        for line in lines.take(count) {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("•");
                                ui.label(line);
                            });
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    ok |= ui.button("OK").clicked();
                    if !all {
                        more = ui
                            .button("More…")
                            .hint("Show all changes. Help (F1) → \"What's new\" shows them later.")
                            .clicked();
                    }
                });
            });
        self.all |= more;
        let closed = !open || ok;
        if closed {
            self.open = false;
            self.all = false;
        }
        closed
    }
}

impl SounderApp {
    /// Show the "What's new" window. Closing it keeps its title in the settings.
    pub(super) fn whats_new_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.help.whats_new) {
            self.whats_new = WhatsNew {
                open: true,
                all: true,
            };
        }
        if self.settings.saved().whats_new_seen.is_empty() {
            let title = whats_new_title().to_owned();
            self.update_settings(move |s| s.whats_new_seen = title.clone());
        }
        if self.whats_new.open && self.whats_new.show(ctx) {
            let title = whats_new_title().to_owned();
            if self.settings.saved().whats_new_seen != title {
                self.update_settings(move |s| s.whats_new_seen = title.clone());
            }
        }
    }

    /// Show the question or the line about a new version in the `view`, and keep the answers
    /// of the user in the settings.
    pub(super) fn show_updates(&mut self, ctx: &egui::Context, view: egui::Rect) {
        let mut choices = self.settings.saved().updates.clone();
        self.updates.show(ctx, view, &mut choices);
        self.keep_update_choices(choices);
    }

    /// Write changed choices about new versions into the settings.
    pub(super) fn keep_update_choices(&mut self, choices: UpdateChoices) {
        if choices != self.settings.saved().updates {
            self.update_settings(move |s| s.updates = choices.clone());
        }
    }
}

/// Give the first line of the "What's new" text: its title and version.
pub(in crate::gui) fn whats_new_title() -> &'static str {
    WHATS_NEW.lines().next().unwrap_or_default().trim()
}
