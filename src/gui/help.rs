//! The Help window (F1): the keys of each part of the window in tabs, a search
//! field and the console commands.
//!
//! The keys of a global shortcut are a button: a click runs the shortcut.

use eframe::egui::{self, Ui};

use super::commands;
use super::shortcuts::{self, Shortcut, system_keys};
use super::ui_driver::person_only;
use super::updates::UpdatesUi;
use crate::updates::UpdateChoices;

/// The tab with all keys.
const ALL: &str = "All";
/// The tab of the global shortcuts.
const GLOBAL: &str = "Global";
/// The tab of the console commands.
const CONSOLE: &str = "Console";

/// The widest column of the key lists in points: longer texts wrap.
const HELP_TEXT_WIDTH: f32 = 380.0;

/// The state of the Help window.
#[derive(Debug)]
pub struct HelpUi {
    /// Tells if the window is open.
    pub open: bool,
    /// Tells if the user asked for the "What's new" window.
    pub whats_new: bool,
    tab: &'static str,
    search: String,
}

impl Default for HelpUi {
    fn default() -> Self {
        Self {
            open: false,
            whats_new: false,
            tab: ALL,
            search: String::new(),
        }
    }
}

/// Give the tabs: all, global, the places of the local keys in their order, console.
pub fn tabs() -> Vec<&'static str> {
    let mut tabs = vec![ALL, GLOBAL];
    for line in shortcuts::local() {
        if !tabs.contains(&line.place) {
            tabs.push(line.place);
        }
    }
    tabs.push(CONSOLE);
    tabs
}

/// Tell if each word of `search` is in one of the texts.
fn matches(search: &str, texts: &[&str]) -> bool {
    let all = texts.join(" ").to_lowercase();
    search
        .to_lowercase()
        .split_whitespace()
        .all(|word| all.contains(word))
}

impl HelpUi {
    /// Make the state of a window that is open (`true`) or closed.
    pub fn with_open(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }

    /// Open the window at the tab of a place, for example "Arrangement". An
    /// unknown place opens the tab with all keys.
    pub fn open_at(&mut self, place: &str) {
        self.open = true;
        self.search.clear();
        self.tab = tabs().into_iter().find(|tab| *tab == place).unwrap_or(ALL);
    }

    /// Show the window. Give the shortcut of a key button that the user clicked. "Check now"
    /// uses `updates` and changes `choices`.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        updates: &mut UpdatesUi,
        choices: &mut UpdateChoices,
    ) -> Option<Shortcut> {
        let mut open = self.open;
        let mut run = None;
        // At the right side at half the width: the work area at the left stays free.
        let screen = ctx.content_rect();
        egui::Window::new("Help")
            .open(&mut open)
            .default_pos(egui::pos2(screen.center().x, screen.top() + 64.0))
            .default_size([screen.width() / 2.0 - 16.0, screen.height() - 160.0])
            .max_width(screen.width() / 2.0 - 8.0)
            .constrain(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.weak(format!("Sounder {}", env!("CARGO_PKG_VERSION")));
                    person_only(ui, |ui| updates.check_row(ui, choices));
                });
                ui.horizontal_wrapped(|ui| {
                    for tab in tabs() {
                        ui.selectable_value(&mut self.tab, tab, tab);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Search");
                    ui.text_edit_singleline(&mut self.search);
                });
                ui.separator();
                // Both directions: a long line must not make the window wider than the screen.
                egui::ScrollArea::both().show(ui, |ui| {
                    if self.tab == ALL || self.tab == GLOBAL {
                        run = self.global_keys(ui);
                    }
                    if self.tab != GLOBAL && self.tab != CONSOLE {
                        self.local_keys(ui);
                    }
                    if self.tab == ALL || self.tab == CONSOLE {
                        self.console(ui);
                    }
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(system_keys(
                            "Ctrl+Shift+P finds and runs any command. The user guide is in \
                             docs/user-guide.md.",
                        ));
                        self.whats_new |= ui.button("What's new").clicked();
                    });
                });
            });
        self.open = open && run.is_none();
        run
    }

    /// Show the global shortcuts. A click on the keys runs the shortcut.
    fn global_keys(&self, ui: &mut Ui) -> Option<Shortcut> {
        let mut run = None;
        egui::Grid::new("help global")
            .striped(true)
            .max_col_width(HELP_TEXT_WIDTH)
            .show(ui, |ui| {
                for binding in shortcuts::listed() {
                    let keys = system_keys(binding.keys);
                    if !matches(&self.search, &[&keys, binding.label, binding.text, GLOBAL]) {
                        continue;
                    }
                    if ui
                        .button(egui::RichText::new(keys).monospace())
                        .on_hover_text("Click to run")
                        .clicked()
                    {
                        run = Some(binding.action);
                    }
                    ui.label(binding.text);
                    ui.end_row();
                }
            });
        run
    }

    /// Show the keys of the views for the tab.
    fn local_keys(&self, ui: &mut Ui) {
        egui::Grid::new("help local")
            .striped(true)
            .max_col_width(HELP_TEXT_WIDTH)
            .show(ui, |ui| {
                for line in shortcuts::local() {
                    let place = line.place;
                    let (keys, text) = (system_keys(line.keys), system_keys(line.text));
                    if (self.tab != ALL && self.tab != place)
                        || !matches(&self.search, &[place, line.label, &keys, &text])
                    {
                        continue;
                    }
                    if self.tab == ALL {
                        ui.weak(place);
                    }
                    ui.monospace(keys);
                    ui.label(text);
                    ui.end_row();
                }
            });
    }

    /// Show the console commands. They also run from the palette with `>`.
    fn console(&self, ui: &mut Ui) {
        ui.label("Console commands (type them in the palette after \">\", or start Sounder with --console):");
        egui::Grid::new("help console")
            .striped(true)
            .max_col_width(HELP_TEXT_WIDTH)
            .show(ui, |ui| {
                for entry in commands::console_entries(crate::console::HELP) {
                    if !matches(&self.search, &[entry.section, entry.syntax, &entry.text]) {
                        continue;
                    }
                    ui.weak(entry.section);
                    ui.monospace(entry.syntax);
                    ui.label(&entry.text);
                    ui.end_row();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_at_picks_the_tab_of_the_view() {
        let mut help = HelpUi::default();
        help.open_at("Arrangement");
        assert!(help.open);
        assert_eq!(help.tab, "Arrangement");
        help.open_at("Nowhere");
        assert_eq!(help.tab, ALL);
    }

    #[test]
    fn tabs_have_each_place_once() {
        let tabs = tabs();
        assert_eq!(tabs[0], ALL);
        assert_eq!(tabs.last(), Some(&CONSOLE));
        assert!(tabs.contains(&"Clip editor"));
        let mut unique = tabs.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), tabs.len());
    }

    #[test]
    fn search_needs_all_words() {
        assert!(matches("ctrl+u quant", &["Ctrl+U", "Quantize the notes"]));
        assert!(!matches("ctrl+u loop", &["Ctrl+U", "Quantize the notes"]));
        assert!(matches("", &["anything"]));
    }
}
