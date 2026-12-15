//! The File menu and the project windows: the export settings, the question
//! about unsaved changes, the recovery after a crash and the missing files.
//!
//! These views give requests. The window does the requests: it opens the file
//! dialogs and calls the controller.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Ui};
use sounder_io::export::WavFormat;

use crate::project_io::ExportRange;

/// The longest export tail in seconds.
const MAX_TAIL_SECONDS: f64 = 60.0;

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

/// The export settings.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportForm {
    /// Tells if the export window is open.
    pub open: bool,
    /// The sample format.
    pub format: WavFormat,
    /// The range.
    pub range: ExportRange,
    /// The tail after the range in seconds.
    pub tail_seconds: f64,
    /// Tells if the export makes one file for each track.
    pub stems: bool,
}

impl Default for ExportForm {
    fn default() -> Self {
        Self {
            open: false,
            format: WavFormat::default(),
            range: ExportRange::default(),
            tail_seconds: crate::console::DEFAULT_EXPORT_TAIL,
            stems: false,
        }
    }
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
}

/// Give the window title: the project name, with `*` for unsaved changes.
pub fn title(name: &str, dirty: bool) -> String {
    let mark = if dirty { " *" } else { "" };
    format!("{name}{mark} — Sounder")
}

/// Show the File menu. Gives the request of a clicked item.
pub fn menu(ui: &mut Ui, file: &mut FileUi) -> Option<FileRequest> {
    let mut request = None;
    egui::MenuBar::new().ui(ui, |ui| {
        let response = ui.menu_button("File", |ui| {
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
                        .on_hover_text(path.display().to_string())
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
            ui.separator();
            item(ui, "Export…", "", FileRequest::ExportWindow);
        });
        if response.response.clicked() {
            file.recent = crate::project_io::recent_projects();
        }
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

/// Show the export window. Gives `true` when the user pushes "Export…".
///
/// `running` is the progress of a running export (0 to 1), or `None`.
pub fn export_window(ctx: &egui::Context, form: &mut ExportForm, running: Option<f32>) -> bool {
    let mut start = false;
    let mut open = form.open;
    egui::Window::new("Export")
        .open(&mut open)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            egui::Grid::new("export").num_columns(2).show(ui, |ui| {
                ui.label("Format");
                ui.horizontal(|ui| {
                    for format in WavFormat::ALL {
                        ui.selectable_value(&mut form.format, format, format.to_string());
                    }
                });
                ui.end_row();
                ui.label("Range");
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut form.range, ExportRange::Arrangement, "Arrangement")
                        .on_hover_text("From the start to the end of the last clip");
                    ui.selectable_value(&mut form.range, ExportRange::Loop, "Loop")
                        .on_hover_text("The loop range of the transport");
                });
                ui.end_row();
                ui.label("Tail");
                ui.add(
                    egui::DragValue::new(&mut form.tail_seconds)
                        .range(0.0..=MAX_TAIL_SECONDS)
                        .speed(0.1)
                        .suffix(" s"),
                )
                .on_hover_text("The time after the range for the end of the reverb and the delay");
                ui.end_row();
                ui.label("Files");
                ui.checkbox(&mut form.stems, "One file for each track (stems)")
                    .on_hover_text(
                        "Stems have no master effects and no limiter: together they give the mix",
                    );
                ui.end_row();
            });
            ui.separator();
            match running {
                Some(progress) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add(egui::ProgressBar::new(progress).show_percentage());
                    });
                }
                None => {
                    start = ui.button("Export…").clicked();
                }
            }
        });
    form.open = open;
    start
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
                    ui.colored_label(Color32::LIGHT_RED, file.display().to_string());
                });
            }
            ui.add_space(4.0);
            if ui
                .button("Skip")
                .on_hover_text("Keep the clips silent. A save keeps their paths.")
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
    }

    #[test]
    fn export_form_defaults() {
        let form = ExportForm::default();
        assert_eq!(form.format, WavFormat::Int24);
        assert_eq!(form.range, ExportRange::Arrangement);
        assert!(!form.open && !form.stems);
    }
}
