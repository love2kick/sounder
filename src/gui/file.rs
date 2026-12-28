//! The File menu and the project windows: the export settings, the versions
//! of the project, the question about unsaved changes, the recovery after a
//! crash and the missing files.
//!
//! These views give requests. The window does the requests: it opens the file
//! dialogs and calls the controller.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Ui};

pub use self::export_window::{ExportClick, ExportForm, ExportStatus, export_window};
use crate::gui::info::Hint;

pub mod export_window;

/// A request from the File menu.
#[derive(Debug, Clone, PartialEq)]
pub enum FileRequest {
    /// Start a new empty project.
    New,
    /// Choose a project file and open it.
    Open,
    /// Open a recent project.
    OpenPath(PathBuf),
    /// Save the project to its file, or choose a file.
    Save,
    /// Choose a new file and save the project to it.
    SaveAs,
    /// Choose a new file, copy the audio files next to it and save.
    Collect,
    /// Show the export settings.
    ExportWindow,
    /// Start a new project from a template file.
    NewFromTemplate(PathBuf),
    /// Ask for a name and save the project as a template.
    SaveTemplate,
    /// Choose audio and MIDI files and load them into new tracks.
    LoadFiles,
    /// Open or close the MIDI window.
    MidiWindow,
    /// Show the versions of the project file.
    Versions,
}

/// An action that waits for the answer about unsaved changes.
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    /// Close the window.
    Close,
    /// Start a new project.
    New,
    /// Open a project: this file, or a file from the dialog (`None`).
    Open(Option<PathBuf>),
    /// Start a new project from a template file.
    Template(PathBuf),
    /// Open a version of the project as a copy.
    Version(PathBuf),
}

/// The answer about unsaved changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// Save, then continue.
    Save,
    /// Continue without a save.
    Discard,
    /// Do not continue.
    Cancel,
}

/// An answer in the window of missing files.
#[derive(Debug, Clone, PartialEq)]
pub enum MissingAnswer {
    /// Choose another file for this file.
    Relink(PathBuf),
    /// Forget the missing files. Their clips stay silent.
    Skip,
}

/// The state of the file views.
#[derive(Debug, Default)]
pub struct FileUi {
    /// The export settings.
    pub export: ExportForm,
    /// The action that waits for the answer about unsaved changes.
    pub pending: Option<Pending>,
    /// Tells if the window can close without the question about unsaved changes.
    pub allow_close: bool,
    /// The last window title.
    pub title: String,
    /// The recent projects, read when the menu opens.
    pub recent: Vec<PathBuf>,
    /// The templates, read when the menu opens.
    pub templates: Vec<PathBuf>,
    /// The name in the "Save as template" window while it is open.
    pub template_name: Option<String>,
    /// The files of the "Versions" window while it is open.
    pub versions: Option<Versions>,
}

/// The files of the "Versions" window, the newest first.
#[derive(Debug)]
pub struct Versions {
    /// The versions of the project file: one for each save.
    pub saves: Vec<PathBuf>,
    /// The copies of all projects from before "Replace the arrangement".
    pub copies: Vec<PathBuf>,
}

/// Give the window title: the project name, with `*` for unsaved changes.
pub fn title(name: &str, dirty: bool) -> String {
    let mark = if dirty { " *" } else { "" };
    format!("{name}{mark} — Sounder")
}

/// Show the File menu, then the menus of `more` in the same menu bar. Gives
/// the request of a clicked File item.
pub fn menu(ui: &mut Ui, file: &mut FileUi, more: impl FnOnce(&mut Ui)) -> Option<FileRequest> {
    let mut request = None;
    egui::MenuBar::new().ui(ui, |ui| {
        let response = ui.menu_button("File", |ui| {
            ui.menu_button("New from template", |ui| {
                if file.templates.is_empty() {
                    ui.weak("No templates. Use \"Save as template…\".");
                }
                for path in &file.templates {
                    if ui
                        .button(template_label(path))
                        .hint(path.display().to_string())
                        .clicked()
                    {
                        request = Some(FileRequest::NewFromTemplate(path.clone()));
                    }
                }
            });
            let mut item = |ui: &mut Ui, label: &str, shortcut: &str, value: FileRequest| {
                let button = egui::Button::new(label).shortcut_text(shortcut);
                if ui.add(button).clicked() {
                    request = Some(value);
                }
            };
            item(ui, "New", "Ctrl+N", FileRequest::New);
            item(ui, "Open…", "Ctrl+O", FileRequest::Open);
            ui.menu_button("Open recent", |ui| {
                if file.recent.is_empty() {
                    ui.weak("No recent projects");
                }
                for path in &file.recent {
                    if ui
                        .button(path_label(path))
                        .hint(path.display().to_string())
                        .clicked()
                    {
                        request = Some(FileRequest::OpenPath(path.clone()));
                    }
                }
            });
            ui.separator();
            let mut item = |ui: &mut Ui, label: &str, shortcut: &str, value: FileRequest| {
                let button = egui::Button::new(label).shortcut_text(shortcut);
                if ui.add(button).clicked() {
                    request = Some(value);
                }
            };
            item(ui, "Save", "Ctrl+S", FileRequest::Save);
            item(ui, "Save as…", "Ctrl+Shift+S", FileRequest::SaveAs);
            item(ui, "Collect and save…", "", FileRequest::Collect);
            item(ui, "Save as template…", "", FileRequest::SaveTemplate);
            item(ui, "Versions…", "", FileRequest::Versions);
            ui.separator();
            item(ui, "Load files…", "Ctrl+I", FileRequest::LoadFiles);
            item(ui, "Export…", "Ctrl+Shift+R", FileRequest::ExportWindow);
            ui.separator();
            item(ui, "MIDI…", "", FileRequest::MidiWindow);
        });
        if response.response.clicked() {
            file.recent = crate::project_io::recent_projects();
            file.templates = crate::project_io::templates();
        }
        more(ui);
    });
    request
}

/// Give the file name of a path for a menu, or the full path.
fn path_label(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Give the name of a template for a menu: the file name without the extension.
fn template_label(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Show the "Versions" window: the saved versions of the project file, and the copies from
/// before "Replace the arrangement", the newest first. Gives the file that the user
/// opens as a copy.
pub fn versions_window(ctx: &egui::Context, versions: &mut Option<Versions>) -> Option<PathBuf> {
    let mut result = None;
    let mut open = versions.is_some();
    if let Some(Versions { saves, copies }) = versions.as_ref() {
        egui::Window::new("Versions")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.strong("Saves of this project");
                if saves.is_empty() {
                    ui.label("No versions yet. Each save of the project keeps a version.");
                } else {
                    ui.label(format!(
                        "Each save keeps a version, at most {}. A version opens as a copy: \
                         the project file does not change.",
                        crate::project_io::MAX_BACKUPS
                    ));
                    file_rows(ui, saves, crate::project_io::backup_label, &mut result);
                }
                ui.add_space(8.0);
                ui.strong("Before \"Replace the arrangement\"");
                ui.label(format!(
                    "\"Make song\" keeps the full project here before it replaces an \
                     arrangement, at most {} for all projects.",
                    crate::project_io::MAX_REPLACE_COPIES
                ));
                let label = |path: &Path| {
                    crate::project_io::replace_copy_label(path).unwrap_or_else(|| path_label(path))
                };
                file_rows(ui, copies, label, &mut result);
            });
    }
    if !open || result.is_some() {
        *versions = None;
    }
    result
}

/// Show a row for each file: its label and a button that puts it into `result`.
fn file_rows(
    ui: &mut Ui,
    files: &[PathBuf],
    label: impl Fn(&Path) -> String,
    result: &mut Option<PathBuf>,
) {
    let id = files.first();
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(220.0)
        .show(ui, |ui| {
            for path in files {
                ui.horizontal(|ui| {
                    ui.label(label(path)).hint(path.display().to_string());
                    if ui.button("Open as copy").clicked() {
                        *result = Some(path.clone());
                    }
                });
            }
        });
}

/// Show the "Save as template" window. Gives the name when the user pushes "Save".
pub fn template_window(ctx: &egui::Context, name: &mut Option<String>) -> Option<String> {
    let mut result = None;
    let mut close = false;
    if let Some(text) = name.as_mut() {
        egui::Modal::new(egui::Id::unique("save-template")).show(ctx, |ui| {
            ui.heading("Save as template");
            ui.label("The template keeps the tracks, devices, clips and settings of this project.");
            ui.horizontal(|ui| {
                ui.label("Name");
                ui.text_edit_singleline(text).request_focus();
            });
            let mut default = text == crate::project_io::DEFAULT_TEMPLATE;
            if ui
                .checkbox(
                    &mut default,
                    "Use it for each new project (the name \"Default\")",
                )
                .changed()
            {
                *text = if default {
                    crate::project_io::DEFAULT_TEMPLATE.to_owned()
                } else {
                    String::new()
                };
            }
            ui.horizontal(|ui| {
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button("Save").clicked() || enter) && !text.trim().is_empty() {
                    result = Some(text.trim().to_owned());
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
    }
    if close {
        *name = None;
    }
    result
}

/// Show the question about unsaved changes. Gives the answer, or `None` while there is no answer.
pub fn unsaved_modal(ctx: &egui::Context, name: &str) -> Option<Answer> {
    let mut answer = None;
    let response = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
        ui.heading("Unsaved changes");
        ui.label(format!("Save the changes to \"{name}\"?"));
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Save").clicked() {
                answer = Some(Answer::Save);
            }
            if ui.button("Do not save").clicked() {
                answer = Some(Answer::Discard);
            }
            if ui.button("Cancel").clicked() {
                answer = Some(Answer::Cancel);
            }
        });
    });
    if response.should_close() && answer.is_none() {
        answer = Some(Answer::Cancel);
    }
    answer
}

/// Show the recovery question after a crash. Gives `Some(true)` to recover,
/// `Some(false)` to delete the autosave, or `None` while there is no answer.
pub fn recovery_modal(ctx: &egui::Context, autosave: &Path) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("recovery")).show(ctx, |ui| {
        ui.heading("Recover the project?");
        ui.label("Sounder did not stop correctly. An autosave exists:");
        ui.monospace(autosave.display().to_string());
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Recover").clicked() {
                answer = Some(true);
            }
            if ui.button("Delete the autosave").clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Ask what to do with a project that another Sounder (process `pid`) has
/// open. Gives `Some(true)` for "Open a copy", `Some(false)` for "Open it
/// here too", or `None` before an answer.
pub fn elsewhere_modal(ctx: &egui::Context, project: &Path, pid: u32) -> Option<bool> {
    let mut answer = None;
    egui::Modal::new(egui::Id::unique("open elsewhere")).show(ctx, |ui| {
        ui.heading("The project is open in another Sounder");
        ui.label(format!(
            "Sounder (process {pid}) has this project open and writes its autosave:"
        ));
        ui.monospace(project.display().to_string());
        ui.label("Open a copy to work on it here. A save of the copy asks for a new file.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.button("Open a copy").clicked() {
                answer = Some(true);
            }
            if ui
                .button("Open it here too")
                .hint("Both Sounder windows then save to the same file. The last save wins.")
                .clicked()
            {
                answer = Some(false);
            }
        });
    });
    answer
}

/// Show the files that the last load did not find. Gives the answer of a clicked button.
pub fn missing_window(ctx: &egui::Context, files: &[PathBuf]) -> Option<MissingAnswer> {
    let mut answer = None;
    egui::Window::new("Missing files")
        .collapsible(false)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label("Sounder did not find these audio files. Their clips are silent.");
            ui.add_space(4.0);
            for file in files {
                ui.horizontal(|ui| {
                    if ui.button("Relink…").clicked() {
                        answer = Some(MissingAnswer::Relink(file.clone()));
                    }
                    ui.colored_label(
                        super::theme::Palette::of_ui(ui).error,
                        file.display().to_string(),
                    );
                });
            }
            ui.add_space(4.0);
            if ui
                .button("Skip")
                .hint("Keep the clips silent. A save keeps their paths.")
                .clicked()
            {
                answer = Some(MissingAnswer::Skip);
            }
        });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_marks_unsaved_changes() {
        assert_eq!(title("song", false), "song — Sounder");
        assert_eq!(title("song", true), "song * — Sounder");
    }

    #[test]
    fn path_label_is_the_file_name() {
        assert_eq!(path_label(Path::new("/music/song.sounder")), "song.sounder");
        assert_eq!(template_label(Path::new("/t/Default.sounder")), "Default");
    }
}
