//! The File menu and the project windows: the export settings, the versions
//! of the project, the packed project, the question about unsaved changes, the recovery after a
//! crash and the missing files.
//!
//! These views give requests. The window does the requests: it opens the file
//! dialogs and calls the controller.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Ui};

pub use self::export_window::{ExportClick, ExportForm, ExportStatus, export_window};
use super::pack_window::PackUi;
use super::shortcuts::{KeyCommand, Shortcut, menu_button};
use super::versions::VersionsUi;
use crate::controller::BrokenFile;
use crate::gui::info::Hint;
use crate::project_io::archive::Version;
use crate::project_io::local_time_text;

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
    /// Show what goes into a packed project, then choose its file.
    Pack,
    /// Choose a packed project and a folder for it, then open it.
    OpenPacked,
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
    /// Open a version of a project as a copy.
    Version(Box<Version>),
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

/// The answer about a file that does not open.
#[derive(Debug, Clone, PartialEq)]
pub enum BrokenAnswer {
    /// Open this good version as a copy.
    Open(Box<Version>),
    /// Show the versions of all projects.
    Versions,
    /// Close the message.
    Close,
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
    /// The window "Versions".
    pub versions: VersionsUi,
    /// The window "Packed project".
    pub pack: PackUi,
    /// The project file or the autosave that does not open, until the person answers.
    pub broken: Option<BrokenFile>,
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
            let mut item =
                |ui: &mut Ui, label: &str, keys: Option<KeyCommand>, value: FileRequest| {
                    if ui.add(menu_button(label, keys)).clicked() {
                        request = Some(value);
                    }
                };
            item(ui, "New", Shortcut::New.into(), FileRequest::New);
            item(ui, "Open…", Shortcut::Open.into(), FileRequest::Open);
            item(ui, "Open packed project…", None, FileRequest::OpenPacked);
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
            let mut item =
                |ui: &mut Ui, label: &str, keys: Option<KeyCommand>, value: FileRequest| {
                    if ui.add(menu_button(label, keys)).clicked() {
                        request = Some(value);
                    }
                };
            item(ui, "Save", Shortcut::Save.into(), FileRequest::Save);
            item(ui, "Save as…", Shortcut::SaveAs.into(), FileRequest::SaveAs);
            item(ui, "Collect and save…", None, FileRequest::Collect);
            item(ui, "Pack into one file…", None, FileRequest::Pack);
            item(ui, "Save as template…", None, FileRequest::SaveTemplate);
            item(ui, "Versions…", None, FileRequest::Versions);
            ui.separator();
            item(
                ui,
                "Load files…",
                Shortcut::LoadFiles.into(),
                FileRequest::LoadFiles,
            );
            item(
                ui,
                "Export…",
                Shortcut::Export.into(),
                FileRequest::ExportWindow,
            );
            ui.separator();
            item(ui, "MIDI…", None, FileRequest::MidiWindow);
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

/// Tell that a project file or an autosave does not open, and offer its newest good version.
/// Gives `None` before an answer.
pub fn broken_modal(ctx: &egui::Context, broken: &BrokenFile) -> Option<BrokenAnswer> {
    let mut answer = None;
    let shown = egui::Modal::new(egui::Id::unique("broken file")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading("The project does not open");
        ui.label("Sounder cannot read this file. It does not change or delete it:");
        ui.monospace(broken.file.display().to_string());
        ui.label(&broken.error);
        ui.add_space(4.0);
        match &broken.copy {
            Some(copy) => {
                let (time, reason) = (local_time_text(copy.time), copy.reason());
                ui.label(format!("The newest good version is of {time} ({reason})."));
            }
            None => {
                ui.label("The archive has no good version of this project.");
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if let Some(copy) = &broken.copy
                && ui.button("Open the version as copy").clicked()
            {
                answer = Some(BrokenAnswer::Open(Box::new(copy.clone())));
            }
            if ui.button("Show all versions").clicked() {
                answer = Some(BrokenAnswer::Versions);
            }
            if ui.button("Close").clicked() {
                answer = Some(BrokenAnswer::Close);
            }
        });
    });
    if answer.is_none() && shown.should_close() {
        answer = Some(BrokenAnswer::Close);
    }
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
