//! The tab "Folders" of the Settings window: the browser folders and the cache
//! folder, and the folder dialog of the window.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;

use eframe::egui::{self, Grid, Ui};
use sounder_model::PluginFormat;

use super::{SettingsUi, Tab};
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::settings::Settings;

impl SettingsUi {
    /// Show the folder for the cache files.
    pub(super) fn cache_section(&mut self, ui: &mut Ui) {
        Grid::new("settings-cache").num_columns(2).show(ui, |ui| {
            ui.label("Cache folder");
            let cache = ui
                .add(
                    egui::TextEdit::singleline(&mut self.cache_text)
                        .hint_text("System temporary folder"),
                )
                .hint("Sounder uses a new folder at the next start.");
            if cache.lost_focus() {
                let text = self.cache_text.trim();
                self.draft.cache_dir = (!text.is_empty()).then(|| PathBuf::from(text));
            }
            ui.end_row();
        });
    }

    /// Show the user folders of the browser. A change applies and saves at once.
    pub(super) fn folder_section(&mut self, ui: &mut Ui) {
        ui.strong("Browser folders");
        ui.weak("The browser shows the samples, kits and presets in these folders.");
        let mut remove = None;
        for (index, folder) in self.saved.user_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("✕")
                    .hint("Remove the folder from the browser")
                    .clicked()
                {
                    remove = Some(index);
                }
                let text = folder.display().to_string();
                if folder.is_dir() {
                    ui.label(text);
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, text)
                        .hint("The folder does not exist.");
                }
            });
        }
        if let Some(index) = remove {
            let result = self.update(|s| {
                if index < s.user_folders.len() {
                    s.user_folders.remove(index);
                }
            });
            self.report(result);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.folder_text)
                    .hint_text("Folder path")
                    .desired_width(260.0),
            );
            if ui.button("Add").clicked() && !self.folder_text.trim().is_empty() {
                let path = PathBuf::from(self.folder_text.trim());
                self.folder_text.clear();
                self.add_folder(path);
            }
            if ui
                .add_enabled(self.folder_dialog.is_none(), egui::Button::new("Choose…"))
                .why("A folder dialog is open. Close it first")
                .clicked()
            {
                self.choose_folder(ui.ctx());
            }
        });
    }

    /// Open the folder dialog for a new sample folder of the browser and show
    /// the tab "Folders". The chosen folder goes into the list there.
    pub fn choose_folder(&mut self, ctx: &egui::Context) {
        self.tab = Tab::Folders;
        self.open_folder_dialog(ctx, FolderFor::Browser);
    }

    /// Open the folder dialog in a thread: the dialog blocks, the window must
    /// not. Nothing happens while a dialog is open.
    pub(super) fn open_folder_dialog(&mut self, ctx: &egui::Context, target: FolderFor) {
        if self.folder_dialog.is_some() {
            return;
        }
        let title = match target {
            FolderFor::Browser => "Add a folder to the browser".to_owned(),
            FolderFor::Plugins(format) => format!("Add a folder with {} plugins", format.label()),
        };
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let picker = Arc::clone(&self.folder_picker);
        std::thread::spawn(move || {
            // The receiver can be gone when the window closed: nothing to do then.
            let _ = sender.send(picker(&title));
            ctx.request_repaint();
        });
        self.folder_dialog = Some((target, receiver));
    }

    /// Take the folder of a closed dialog, also when another tab shows.
    pub(super) fn take_folder(&mut self, controller: &mut Controller) {
        let Some((target, receiver)) = &self.folder_dialog else {
            return;
        };
        let folder = match receiver.try_recv() {
            Ok(folder) => folder,
            Err(mpsc::TryRecvError::Empty) => return,
            // The dialog thread failed: a new dialog can open.
            Err(mpsc::TryRecvError::Disconnected) => None,
        };
        let target = *target;
        self.folder_dialog = None;
        match (folder, target) {
            (Some(path), FolderFor::Browser) => self.add_folder(path),
            (Some(path), FolderFor::Plugins(format)) => {
                self.add_plugin_folder(controller, format, path);
            }
            // The user closed the dialog without a choice.
            (None, _) => {}
        }
    }

    /// Add a browser folder if it exists and is not in the list yet.
    fn add_folder(&mut self, path: PathBuf) {
        if !path.is_dir() {
            self.message = Some((true, format!("{} is not a folder.", path.display())));
            return;
        }
        let result = self.update(|s| {
            if !s.user_folders.contains(&path) {
                s.user_folders.push(path.clone());
            }
        });
        self.report(result);
    }

    /// Put the default values of the tab from `new` into the draft.
    pub(super) fn reset_folders(&mut self, new: Settings) {
        let draft = &mut self.draft;
        draft.user_folders = new.user_folders;
        draft.cache_dir = new.cache_dir;
        self.cache_text.clear();
    }
}

/// What the folder of the folder dialog is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FolderFor {
    /// A folder of the browser.
    Browser,
    /// A folder of the plugin list of this format.
    Plugins(PluginFormat),
}

/// A function that asks the user for a folder. It gets the title of the
/// dialog and blocks until the dialog closes.
pub(in crate::gui) type FolderPicker = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;
