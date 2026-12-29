//! The packed project: one file with the project and its audio files (see
//! [`crate::project_io::pack`]). The work runs on a worker thread, a notice gives its result.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use super::transport_file;
use crate::controller::compare::saved::drop_equal;
use crate::controller::{Controller, NoticeKind};
use crate::project_io::{
    ExportProgress, PACK_CANCELLED, PackRequest, PackSource, Packed, Unpacked, pack, size_text,
    unpack,
};
use crate::settings;

/// A finished work.
enum Done {
    Packed(Packed),
    Unpacked(Unpacked),
}

/// A pack or an open of a packed project on a worker thread.
struct PackJob {
    progress: Arc<ExportProgress>,
    done: Receiver<Result<Done, String>>,
}

/// The running work with a packed project and the result of the last open.
#[derive(Default)]
pub(super) struct Packing {
    job: Option<PackJob>,
    /// The project that came out of the last file, until the window opens it.
    unpacked: Option<PathBuf>,
}

impl Controller {
    /// Give a copy of the project for [`crate::project_io::pack`] and its facts. The song does
    /// not change. The try of a sound ends, as before a save.
    pub fn pack_source(&mut self) -> PackSource {
        self.stop_try();
        self.store_plugin_states();
        let mut project = self.project_to_save();
        drop_equal(&mut project);
        let (notes, last_edits) = self.notes.for_file();
        PackSource {
            project,
            transport: transport_file(&self.settings),
            midi_map: self.midi_map(),
            key_map: self.key_map(),
            notes,
            last_edits,
            folder: self.project_path().and_then(Path::parent).map(Into::into),
            home: settings::home_dir(),
        }
    }

    /// Pack the project and its audio files into one file on a worker thread. The project, its
    /// file and the audio files do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if another packed project is in work.
    pub fn start_pack(&mut self, request: PackRequest) -> Result<(), String> {
        let source = self.pack_source();
        self.start_packing(move |progress| pack(source, &request, progress).map(Done::Packed))
    }

    /// Unpack the packed project `path` into a new folder in `folder` on a worker thread. Then
    /// [`Self::take_unpacked`] gives its project file.
    ///
    /// # Errors
    ///
    /// Gives a message if another packed project is in work.
    pub fn start_unpack(&mut self, path: PathBuf, folder: PathBuf) -> Result<(), String> {
        self.start_packing(move |progress| unpack(&path, &folder, progress).map(Done::Unpacked))
    }

    /// Give a pack as a task for a worker thread of the caller.
    pub fn pack_task(
        &mut self,
        request: PackRequest,
        progress: Arc<ExportProgress>,
    ) -> impl FnOnce() -> Result<Packed, String> + Send + 'static {
        let source = self.pack_source();
        move || pack(source, &request, &progress)
    }

    fn start_packing(
        &mut self,
        work: impl FnOnce(&ExportProgress) -> Result<Done, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.file.packing.job.is_some() {
            return Err("Sounder works on another packed project.".to_owned());
        }
        let progress = Arc::new(ExportProgress::default());
        let (sender, done) = mpsc::channel();
        let of_worker = Arc::clone(&progress);
        thread::spawn(move || {
            // The receiver is gone only when Sounder stops.
            let _ = sender.send(work(&of_worker));
        });
        self.file.packing.job = Some(PackJob { progress, done });
        Ok(())
    }

    /// The part of the running work with a packed project that is done (0 to 1), or `None`.
    pub fn pack_progress(&self) -> Option<f32> {
        let job = self.file.packing.job.as_ref()?;
        Some(job.progress.fraction())
    }

    /// Stop the running work with a packed project. It leaves no file.
    pub fn cancel_pack(&self) {
        if let Some(job) = &self.file.packing.job {
            job.progress.cancel();
        }
    }

    /// Take the project file that came out of a packed project, to open it.
    pub fn take_unpacked(&mut self) -> Option<PathBuf> {
        self.file.packing.unpacked.take()
    }

    /// Give the result of a finished work as a notice. `tick` calls this.
    pub(in crate::controller) fn poll_pack(&mut self) {
        let Some(job) = &self.file.packing.job else {
            return;
        };
        match job.done.try_recv() {
            Ok(result) => self.finish_pack(result),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.finish_pack(Err(stopped())),
        }
    }

    /// Wait for the end of the running work and give its result as a notice. With `cancel`, the
    /// work stops first: call it before Sounder stops, else a temporary file stays.
    pub fn wait_pack(&mut self, cancel: bool) {
        let Some(job) = &self.file.packing.job else {
            return;
        };
        if cancel {
            job.progress.cancel();
        }
        let result = job.done.recv().unwrap_or_else(|_| Err(stopped()));
        self.finish_pack(result);
    }

    fn finish_pack(&mut self, result: Result<Done, String>) {
        self.file.packing.job = None;
        match result {
            Ok(Done::Packed(packed)) => {
                for warning in &packed.warnings {
                    self.notice(NoticeKind::Error, warning.clone());
                }
                self.notice(NoticeKind::Info, packed_text(&packed));
            }
            Ok(Done::Unpacked(unpacked)) => {
                self.notice(NoticeKind::Info, unpacked_text(&unpacked));
                self.file.packing.unpacked = Some(unpacked.project);
            }
            Err(message) if message == PACK_CANCELLED => self.notice(NoticeKind::Info, message),
            Err(message) => self.notice(NoticeKind::Error, message),
        }
    }
}

fn stopped() -> String {
    "The work stopped with an error.".to_owned()
}

/// Give the text of a finished pack: the file, what is in it and what the other person needs.
pub fn packed_text(packed: &Packed) -> String {
    let facts = &packed.facts;
    let mut text = format!(
        "Packed the project and {} audio file(s) into {} ({}).",
        facts.files,
        packed.path.display(),
        size_text(packed.size)
    );
    if !facts.missing.is_empty() {
        let count = facts.missing.len();
        text += &format!(" {count} missing file(s) are not in it.");
    }
    text + &plugins_text(&facts.plugins)
}

/// Give the text of a packed project that has its folder.
pub fn unpacked_text(unpacked: &Unpacked) -> String {
    let project = unpacked.project.display();
    let mut text = format!(
        "Unpacked the project and {} audio file(s): {project}.",
        unpacked.files
    );
    if !unpacked.missing.is_empty() {
        let missing = unpacked.missing.join(", ");
        text += &format!(" These files are not in the packed project: {missing}.");
    }
    text + &plugins_text(&unpacked.plugins)
}

/// Give the sentence about the plugins that are not in the file, or an empty text.
fn plugins_text(plugins: &[String]) -> String {
    match plugins {
        [] => String::new(),
        plugins => format!(
            " The project needs these plugins, which are not in the file: {}.",
            plugins.join(", ")
        ),
    }
}
