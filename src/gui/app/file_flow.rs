//! The way of a project file: open, save, close, export, and the questions before them.

use std::path::{Path, PathBuf};

use eframe::egui;
use sounder_core::file_name;

use super::SounderApp;
use super::dialogs::DialogTarget;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::file;
use crate::gui::file::{
    Answer, BrokenAnswer, ExportClick, ExportStatus, FileRequest, MissingAnswer, Pending,
};
use crate::gui::midi::MidiPorts;
use crate::gui::pack_window::PackClick;
use crate::gui::versions::VersionsClick;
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
                // An agent can use the folder of the open project, so it needs the folder before.
                if self.agent_input
                    && let Err(text) = self.agents.agent().check_file(controller, &path)
                {
                    self.add_error(text);
                    return;
                }
                self.ask_unsaved(ctx, controller, Pending::Open(Some(path)));
            }
            FileRequest::Save if controller.project_path().is_some() => {
                if let Err(text) = controller.save_project(None) {
                    self.add_error(text);
                }
            }
            FileRequest::Save | FileRequest::SaveAs => self.dialog.open(
                ctx,
                DialogTarget::SaveProject {
                    collect: false,
                    then: None,
                },
            ),
            FileRequest::Collect => self.dialog.open(
                ctx,
                DialogTarget::SaveProject {
                    collect: true,
                    then: None,
                },
            ),
            FileRequest::Pack => self.file.pack.show_now(ctx, controller.pack_source()),
            FileRequest::OpenPacked => self.dialog.open(ctx, DialogTarget::OpenPacked),
            FileRequest::ExportWindow => self.file.export.open = true,
            FileRequest::NewFromTemplate(path) => {
                self.ask_unsaved(ctx, controller, Pending::Template(path));
            }
            FileRequest::SaveTemplate => self.file.template_name = Some(String::new()),
            FileRequest::LoadFiles => self.dialog.open(ctx, DialogTarget::Tracks),
            FileRequest::MidiWindow => self.toggle_midi_window(controller),
            FileRequest::Versions => self.file.versions.show_now(false),
        }
    }

    /// Open or close the MIDI window. Opening reads the ports again.
    fn toggle_midi_window(&mut self, controller: &Controller) {
        self.windows.midi = !self.windows.midi;
        if self.windows.midi {
            self.midi_ports = MidiPorts::read(controller);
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
                    Err(text) => self.add_error(text),
                }
            }
            Answer::Save => self.dialog.open(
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
            Pending::Version(version) => {
                if let Err(text) = controller.open_version(&version) {
                    self.add_error(text);
                }
            }
            Pending::Template(path) => {
                if let Err(text) = controller.new_from_template(&path) {
                    self.add_error(text);
                }
            }
            Pending::Open(None) => self.dialog.open(ctx, DialogTarget::OpenProject),
            Pending::Open(Some(path)) => {
                if let Err(text) = controller.open_project(&path) {
                    self.add_error(text);
                }
            }
        }
    }

    /// Show the windows of the project file: export, unsaved changes, recovery and missing files.
    pub(super) fn file_windows(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        self.export_window(ctx, controller);
        let limit = self.settings.saved().archive_limit_mb;
        if let Some(click) = self.file.versions.show(ctx, controller, limit) {
            self.versions_click(ctx, controller, click);
        }
        self.pack_window(ctx, controller);
        if let Some(name) = file::template_window(ctx, &mut self.file.template_name)
            && let Err(text) = controller.save_template(&name)
        {
            self.add_error(text);
        }
        if self.file.pending.is_some() {
            let name = controller.project_name().to_owned();
            if let Some(answer) = file::unsaved_modal(ctx, &name) {
                self.answer_unsaved(ctx, controller, answer);
            }
        }
        self.start_questions(ctx, controller);
    }

    /// Show the window "Packed project", and open the project of a packed project.
    fn pack_window(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        match self.file.pack.show(ctx, controller.pack_progress()) {
            Some(PackClick::Choose { skip_missing }) => {
                let name = match file_name::safe(controller.project_name(), '_') {
                    empty if empty.is_empty() => "song".to_owned(),
                    name => name,
                };
                let target = DialogTarget::PackProject { name, skip_missing };
                self.dialog.open(ctx, target);
            }
            Some(PackClick::Cancel) => controller.cancel_pack(),
            None => {}
        }
        // Another question about unsaved changes comes first.
        if self.file.pending.is_none()
            && let Some(project) = controller.take_unpacked()
        {
            self.ask_unsaved(ctx, controller, Pending::Open(Some(project)));
        }
    }

    /// Do what a click in the window "Versions" asks for.
    fn versions_click(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        click: VersionsClick,
    ) {
        match click {
            VersionsClick::Open(version) => {
                self.ask_unsaved(ctx, controller, Pending::Version(Box::new(version)));
            }
            VersionsClick::Keep(name) => {
                if let Err(text) = controller.name_version(&name) {
                    self.add_error(text);
                }
            }
            VersionsClick::Rename(path, name) => controller.rename_version(&path, &name),
            VersionsClick::Delete(path) => controller.delete_version(&path),
            VersionsClick::Empty => controller.empty_archive(),
            VersionsClick::Limit(limit) => {
                self.update_settings(|s| s.archive_limit_mb = limit);
                controller.set_archive_limit(limit);
            }
            VersionsClick::ShowFolder => {
                let folder = controller.archive_dir();
                // The first version makes the folder.
                let opened = std::fs::create_dir_all(folder).and_then(|()| open_folder(folder));
                if let Err(error) = opened {
                    self.add_error(format!(
                        "Cannot open the folder {}: {error}. Open it in your file manager.",
                        folder.display()
                    ));
                }
            }
        }
    }

    /// Tell about a file that does not open, and offer its newest good version.
    fn broken_question(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        if let Some(broken) = controller.take_broken_file() {
            self.file.broken = Some(broken);
        }
        let Some(broken) = &self.file.broken else {
            return;
        };
        let Some(answer) = file::broken_modal(ctx, broken) else {
            return;
        };
        self.file.broken = None;
        match answer {
            BrokenAnswer::Open(version) => {
                self.ask_unsaved(ctx, controller, Pending::Version(version));
            }
            BrokenAnswer::Versions => self.file.versions.show_now(true),
            BrokenAnswer::Close => {}
        }
    }

    /// Show the export window, and do what a click in it asks for.
    fn export_window(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        let default_file = if self.file.export.open {
            controller.default_export_path(self.file.export.file_type.extension())
        } else {
            PathBuf::new()
        };
        let silent_pads = crate::project_io::silent_pads_warning(controller.project());
        let status = ExportStatus {
            running: controller.export_progress(),
            last: controller.last_export_loudness(),
            last_target: controller.last_export_target(),
            silent_pads: silent_pads.as_deref(),
            default_file: &default_file,
            last_file: controller.last_export_file(),
            threads: crate::project_io::export_threads(),
        };
        let click = file::export_window(ctx, &mut self.file.export, &status);
        match click {
            Some(ExportClick::ShowFolder) => self.show_export_folder(controller),
            Some(ExportClick::Midi) => self.dialog.open(ctx, DialogTarget::ArrangementMidi),
            Some(ExportClick::Cancel) => controller.cancel_export(),
            Some(ExportClick::Start) => {
                let request = self.export_request(default_file);
                self.dialog.open(ctx, DialogTarget::Export(request));
            }
            Some(ExportClick::Export) => {
                let request = self.export_request(default_file);
                self.export_here(controller, request);
            }
            None => {}
        }
    }

    /// Show the folder of the last export in the file manager.
    fn show_export_folder(&mut self, controller: &Controller) {
        if let Some(folder) = controller.last_export_file().and_then(Path::parent)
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
    }

    /// Give the export of the settings in the window into the file `path`.
    fn export_request(&self, path: PathBuf) -> ExportRequest {
        let form = &self.file.export;
        ExportRequest {
            path,
            file_type: form.file_type,
            format: form.format,
            dither: form.dither,
            range: form.range(),
            tail_seconds: form.tail_seconds,
            content: form.content,
            mp3: form.mp3.clone(),
            target: form.target(),
        }
    }

    /// Start an export into the file of `request`, and make its folder first.
    fn export_here(&mut self, controller: &mut Controller, request: ExportRequest) {
        if let Some(folder) = request.path.parent()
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
            self.add_error(text);
        }
    }

    /// Show the questions about a project that opened: open in another window, a recovery,
    /// missing files.
    fn start_questions(&mut self, ctx: &egui::Context, controller: &mut Controller) {
        if let Some((project, pid)) = controller
            .open_elsewhere()
            .map(|(path, pid)| (path.to_path_buf(), pid))
            && let Some(copy) = file::elsewhere_modal(ctx, &project, pid)
            && let Err(text) = controller.answer_open_elsewhere(copy)
        {
            self.add_error(text);
        }
        if let Some(autosave) = controller.recovery().map(PathBuf::from) {
            match file::recovery_modal(ctx, &autosave) {
                Some(true) => {
                    if let Err(text) = controller.recover() {
                        self.add_error(text);
                    }
                }
                Some(false) => controller.discard_recovery(),
                None => {}
            }
        }
        self.broken_question(ctx, controller);
        if !controller.missing_files().is_empty() {
            match file::missing_window(ctx, controller.missing_files()) {
                Some(MissingAnswer::Relink(old)) => {
                    self.dialog.open(ctx, DialogTarget::Relink(old));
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
