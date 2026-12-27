//! The way of a project file: open, save, close, export, and the questions before them.

use std::path::{Path, PathBuf};

use eframe::egui;

use super::SounderApp;
use super::dialogs::DialogTarget;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::file;
use crate::gui::file::{Answer, FileRequest, MissingAnswer, Pending};
use crate::gui::midi::MidiPorts;
use crate::project_io::ExportRequest;

impl SounderApp {
    /// Do a File menu request. New and Open ask about unsaved changes first.
    pub(super) fn file_request(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        request: FileRequest,
    ) {
        match request {
            FileRequest::New => self.ask_unsaved(ctx, controller, Pending::New),
            FileRequest::Open => self.ask_unsaved(ctx, controller, Pending::Open(None)),
            FileRequest::OpenPath(path) => {
                self.ask_unsaved(ctx, controller, Pending::Open(Some(path)));
            }
            FileRequest::Save if controller.project_path().is_some() => {
                if let Err(text) = controller.save_project(None) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            FileRequest::Save | FileRequest::SaveAs => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: false,
                    then: None,
                },
            ),
            FileRequest::Collect => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: true,
                    then: None,
                },
            ),
            FileRequest::ExportWindow => self.file.export.open = true,
            FileRequest::NewFromTemplate(path) => {
                self.ask_unsaved(ctx, controller, Pending::Template(path));
            }
            FileRequest::SaveTemplate => self.file.template_name = Some(String::new()),
            FileRequest::LoadFiles => self.open_file_dialog(ctx, DialogTarget::Tracks),
            FileRequest::MidiWindow => self.toggle_midi_window(),
            FileRequest::Versions => {
                self.file.versions = Some(file::Versions {
                    saves: controller.versions(),
                    copies: controller.replace_copies(),
                });
            }
        }
    }

    /// Open or close the MIDI window. Opening reads the ports again.
    fn toggle_midi_window(&mut self) {
        self.show_midi = !self.show_midi;
        if self.show_midi {
            self.midi_ports = MidiPorts::read();
        }
    }

    /// Do `pending` now, or first ask about unsaved changes.
    fn ask_unsaved(&mut self, ctx: &egui::Context, controller: &mut Controller, pending: Pending) {
        if controller.is_dirty() {
            self.file.pending = Some(pending);
        } else {
            self.run_pending(ctx, controller, pending);
        }
    }

    /// Use the answer about unsaved changes.
    fn answer_unsaved(&mut self, ctx: &egui::Context, controller: &mut Controller, answer: Answer) {
        let Some(pending) = self.file.pending.take() else {
            return;
        };
        match answer {
            Answer::Cancel => {}
            Answer::Discard => self.run_pending(ctx, controller, pending),
            Answer::Save if controller.project_path().is_some() => {
                match controller.save_project(None) {
                    Ok(_) => self.run_pending(ctx, controller, pending),
                    Err(text) => self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    }),
                }
            }
            Answer::Save => self.open_file_dialog(
                ctx,
                DialogTarget::SaveProject {
                    collect: false,
                    then: Some(pending),
                },
            ),
        }
    }

    pub(super) fn run_pending(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        pending: Pending,
    ) {
        match pending {
            Pending::Close => {
                self.file.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Pending::New => controller.new_default_project(),
            Pending::Version(path) => {
                if let Err(text) = controller.open_version(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            Pending::Template(path) => {
                if let Err(text) = controller.new_from_template(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
            Pending::Open(None) => self.open_file_dialog(ctx, DialogTarget::OpenProject),
            Pending::Open(Some(path)) => {
                if let Err(text) = controller.open_project(&path) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            }
        }
    }

    /// Show the windows of the project file: export, unsaved changes, recovery and missing files.
    pub(super) fn file_windows(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let default_file = if self.file.export.open {
            controller.default_export_path(self.file.export.file_type.extension())
        } else {
            PathBuf::new()
        };
        let click = file::export_window(
            ctx,
            &mut self.file.export,
            controller.export_progress(),
            controller.last_export_loudness(),
            controller.last_export_target(),
            crate::project_io::silent_pads_warning(controller.project()).as_deref(),
            &default_file,
            controller.last_export_file(),
            crate::project_io::export_threads(),
        );
        if click == Some(file::ExportClick::ShowFolder)
            && let Some(folder) = controller.last_export_file().and_then(Path::parent)
            && let Err(error) = open_folder(folder)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: format!(
                    "Cannot open the folder {}: {error}. Open it in your file manager.",
                    folder.display()
                ),
            });
        }
        if click == Some(file::ExportClick::Midi) {
            self.open_file_dialog(ctx, DialogTarget::ArrangementMidi);
        }
        if click == Some(file::ExportClick::Cancel) {
            controller.cancel_export();
        }
        if matches!(
            click,
            Some(file::ExportClick::Start | file::ExportClick::Export)
        ) {
            let form = &self.file.export;
            let request = ExportRequest {
                path: default_file.clone(),
                file_type: form.file_type,
                format: form.format,
                dither: form.dither,
                range: form.range(),
                tail_seconds: form.tail_seconds,
                content: form.content,
                mp3: form.mp3.clone(),
                target: form.target(),
            };
            if click == Some(file::ExportClick::Export) {
                if let Some(folder) = default_file.parent()
                    && let Err(error) = std::fs::create_dir_all(folder)
                {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text: format!(
                            "Cannot make the folder {}: {error}. Use \"Choose a file…\".",
                            folder.display()
                        ),
                    });
                } else if let Err(text) = controller.start_export(request) {
                    self.add_notice(Notice {
                        kind: NoticeKind::Error,
                        text,
                    });
                }
            } else {
                self.open_file_dialog(ctx, DialogTarget::Export(request));
            }
        }
        if let Some(version) = file::versions_window(ctx, &mut self.file.versions) {
            self.ask_unsaved(ctx, controller, Pending::Version(version));
        }
        if let Some(name) = file::template_window(ctx, &mut self.file.template_name)
            && let Err(text) = controller.save_template(&name)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
        if self.file.pending.is_some() {
            let name = controller.project_name().to_owned();
            if let Some(answer) = file::unsaved_modal(ctx, &name) {
                self.answer_unsaved(ctx, controller, answer);
            }
        }
        if let Some((project, pid)) = controller
            .open_elsewhere()
            .map(|(path, pid)| (path.to_path_buf(), pid))
            && let Some(copy) = file::elsewhere_modal(ctx, &project, pid)
            && let Err(text) = controller.answer_open_elsewhere(copy)
        {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text,
            });
        }
        if let Some(autosave) = controller.recovery().map(PathBuf::from) {
            match file::recovery_modal(ctx, &autosave) {
                Some(true) => {
                    if let Err(text) = controller.recover() {
                        self.add_notice(Notice {
                            kind: NoticeKind::Error,
                            text,
                        });
                    }
                }
                Some(false) => controller.discard_recovery(),
                None => {}
            }
        }
        if !controller.missing_files().is_empty() {
            match file::missing_window(ctx, controller.missing_files()) {
                Some(MissingAnswer::Relink(old)) => {
                    self.open_file_dialog(ctx, DialogTarget::Relink(old));
                }
                Some(MissingAnswer::Skip) => controller.skip_missing(),
                None => {}
            }
        }
    }

    /// Ask about unsaved changes before the window closes, and keep the title up to date.
    pub(super) fn watch_close_and_title(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
    ) {
        let close = ctx.input(|input| input.viewport().close_requested());
        if close && !self.file.allow_close && controller.is_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.file.pending = Some(Pending::Close);
        }
        let dirty = controller.is_dirty();
        let title = file::title(controller.project_name(), dirty);
        if title != self.file.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.file.title = title;
        }
    }
}

/// Open a folder in the file manager of the system.
///
/// # Errors
///
/// Gives the error of the start of the file manager.
fn open_folder(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        // The parts again: the Windows Explorer does not read a path with `/`.
        .arg(folder.components().collect::<PathBuf>())
        .spawn()
        .map(|_| ())
}
