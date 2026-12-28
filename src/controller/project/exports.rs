//! The export: its start on a worker thread, its progress and its result.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::thread;

use sounder_core::file_name;
use sounder_engine::EngineSettings;
use sounder_io::import::ImportOptions;
use sounder_model::Project;

use crate::controller::{Controller, NoticeKind};
use crate::project_io::{self, EXPORT_RATE, ExportProgress, ExportRequest, ExportSummary};

/// An export in a worker thread.
pub(super) struct ExportJob {
    progress: Arc<ExportProgress>,
    done: Receiver<Result<ExportSummary, String>>,
}

impl Controller {
    /// The part of the running export that is done (0 to 1), or `None` without an export.
    pub fn export_progress(&self) -> Option<f32> {
        let job = self.file.export.as_ref()?;
        Some(job.progress.fraction())
    }

    /// Stop the running export after its current block. The unfinished file is
    /// removed, and a notice says that the export was cancelled. Nothing
    /// happens without an export.
    pub fn cancel_export(&self) {
        if let Some(job) = &self.file.export {
            job.progress.cancel();
        }
    }

    /// Start an export in a worker thread. [`Controller::export_progress`]
    /// shows the progress, and a notice gives the result.
    ///
    /// # Errors
    ///
    /// Gives a message if an export runs already.
    pub fn start_export(&mut self, request: ExportRequest) -> Result<(), String> {
        if self.file.export.is_some() {
            return Err("An export runs already.".into());
        }
        self.stop_try();
        let progress = Arc::new(ExportProgress::default());
        let (tx, rx) = mpsc::channel();
        let task = self.export_task(request, Arc::clone(&progress));
        thread::spawn(move || {
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(task());
        });
        self.file.export = Some(ExportJob { progress, done: rx });
        self.notice(NoticeKind::Info, "Export started.".into());
        Ok(())
    }

    /// Give an export of the current project as a task for a worker thread.
    /// The task writes the progress from 0 to 1 into `progress`.
    /// An MP3 mix without a title gets the project name as its title.
    pub fn export_task(
        &mut self,
        mut request: ExportRequest,
        progress: Arc<ExportProgress>,
    ) -> impl FnOnce() -> Result<ExportSummary, String> + Send + 'static {
        if request.mp3.title.is_empty() {
            request.mp3.title = self.project_name().to_owned();
        }
        self.stop_try();
        // The export plugins start from the current plugin states.
        self.store_plugin_states();
        let project = self.project.clone();
        let settings = self.settings;
        self.export_task_of(project, settings, request, progress)
    }

    /// Give an export of `project` (for example a copy with changes for an
    /// agent) with the transport `settings` as a task for a worker thread.
    pub fn export_task_of(
        &self,
        project: Project,
        settings: EngineSettings,
        request: ExportRequest,
        progress: Arc<ExportProgress>,
    ) -> impl FnOnce() -> Result<ExportSummary, String> + Send + 'static {
        let exporter = self.exporter();
        move || exporter.export(&project, &settings, &request, &progress)
    }

    /// Give what an export on a worker thread needs: the sample rate, the
    /// plugins and the import options. The worker can make the project later.
    pub fn exporter(&self) -> Exporter {
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        Exporter {
            rate,
            plugins: self.plugins.catalog().clone(),
            options: self.importer.options(rate),
        }
    }

    /// The import options of the disk thread for audio at `sample_rate` Hz.
    pub fn import_options(&self, sample_rate: u32) -> ImportOptions {
        self.importer.options(sample_rate)
    }

    /// The first file of the last finished export, or `None`.
    pub fn last_export_file(&self) -> Option<&Path> {
        self.file.last_export_file.as_deref()
    }

    /// Give the file of an export without a file dialog: the project name in
    /// the project folder, else in the recordings folder (`Sounder/Recordings`
    /// in the home folder). A file that exists gets a number: `song 2.wav`.
    pub fn default_export_path(&self, extension: &str) -> PathBuf {
        let folder = self
            .project_path()
            .and_then(Path::parent)
            .map_or_else(|| self.timeline.record_dir.clone(), Path::to_owned);
        let name = export_name(self.project_name());
        let mut path = folder.join(format!("{name}.{extension}"));
        let mut number = 2;
        while path.exists() {
            path = folder.join(format!("{name} {number}.{extension}"));
            number += 1;
        }
        path
    }

    /// The integrated loudness and the true peak of the last finished mix export, or `None`.
    pub fn last_export_loudness(&self) -> Option<sounder_engine::Loudness> {
        self.file.last_export
    }

    /// Give the text of the loudness target of the last export, or `None`
    /// if it had no target.
    pub fn last_export_target(&self) -> Option<&str> {
        self.file.last_export_target.as_deref()
    }

    /// Give the result of a finished export as a notice. `tick` calls this.
    pub(in crate::controller) fn poll_export(&mut self) {
        let Some(job) = &self.file.export else {
            return;
        };
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The export stopped with an error.".into())
            }
        };
        self.finish_export(result);
    }

    /// Wait for the end of a running export and give its result as a
    /// notice. With `cancel`, the export stops first and removes its
    /// unfinished file. Call it before Sounder stops: else the export thread
    /// ends with the process and leaves its temporary file (D104).
    pub fn wait_export(&mut self, cancel: bool) {
        let Some(job) = &self.file.export else {
            return;
        };
        if cancel {
            job.progress.cancel();
        }
        let result = job
            .done
            .recv()
            .unwrap_or_else(|_| Err("The export stopped with an error.".into()));
        self.finish_export(result);
    }

    /// Forget the running export and give its result as a notice.
    fn finish_export(&mut self, result: Result<ExportSummary, String>) {
        self.file.export = None;
        match result {
            Ok(summary) => {
                self.file.last_export = summary.loudness;
                self.file.last_export_target = summary.target_text();
                self.file.last_export_file = summary.files.first().cloned();
                self.notice(NoticeKind::Info, export_text(&summary));
            }
            Err(message) if message == project_io::EXPORT_CANCELLED => {
                self.notice(NoticeKind::Info, message);
            }
            Err(message) => self.notice(NoticeKind::Error, message),
        }
    }
}

/// Give the text of a finished export: the files, the length, the speed and
/// the loudness of a mix.
pub fn export_text(summary: &ExportSummary) -> String {
    let files: Vec<String> = summary
        .files
        .iter()
        .map(|f| f.display().to_string())
        .collect();
    let loudness = summary.loudness.map_or_else(String::new, |l| {
        format!(
            " Loudness {} LUFS, true peak {} dBTP{}.",
            loudness_text(l.integrated),
            loudness_text(l.true_peak),
            summary
                .encoder_input
                .map_or_else(String::new, |input| format!(
                    " (the decoded MP3, {} dBTP before the encoder)",
                    loudness_text(input.true_peak)
                ))
        )
    });
    let warning = summary
        .target_text()
        .or_else(|| summary.lossy_warning())
        .map_or_else(String::new, |w| format!(" {w}"));
    let pads = summary
        .silent_pads
        .as_ref()
        .map_or_else(String::new, |w| format!(" {w}"));
    format!(
        "Exported {} ({:.1} s of audio, {:.0}x real time, {}).{loudness}{warning}{pads}",
        files.join(", "),
        summary.seconds,
        summary.speed(),
        threads_text(summary.threads)
    )
}

/// Give a thread count as text: "1 thread" or "4 threads".
pub fn threads_text(threads: usize) -> String {
    if threads == 1 {
        "1 thread".to_owned()
    } else {
        format!("{threads} threads")
    }
}

/// Give the name of an export file from a project name (see [`file_name::safe`]), "export"
/// for an empty name.
pub(super) fn export_name(project: &str) -> String {
    match file_name::safe(project, '_') {
        empty if empty.is_empty() => "export".to_owned(),
        name => name,
    }
}

/// Give a loudness value in LUFS or dBTP as text: one decimal, or "none" for no value.
fn loudness_text(value: f32) -> String {
    if value.is_finite() {
        format!("{value:.1}")
    } else {
        "none".to_owned()
    }
}

/// The parts of the controller that an export on a worker thread needs.
#[derive(Clone)]
pub struct Exporter {
    rate: u32,
    plugins: sounder_plugin::Catalog,
    options: ImportOptions,
}

impl Exporter {
    /// Export `project` with the transport `settings` (see [`project_io::export`]).
    ///
    /// # Errors
    ///
    /// Gives a message if a file cannot be written or the export is cancelled.
    pub fn export(
        &self,
        project: &Project,
        settings: &EngineSettings,
        request: &ExportRequest,
        progress: &ExportProgress,
    ) -> Result<ExportSummary, String> {
        project_io::export(
            project,
            settings,
            request,
            self.rate,
            &self.plugins,
            &self.options,
            progress,
        )
    }
}
