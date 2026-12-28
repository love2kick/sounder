//! Project files in the controller: save, open, new, collect, relink,
//! autosave, recovery after a crash and the export.
//!
//! The controller compares the project file text of the current project with
//! the text of the last save. A difference means unsaved changes. Thus each
//! change of the model counts, and the controller needs no change flags.
//!
//! The text of a big project takes milliseconds to make. The check for
//! unsaved changes and the autosave make it on a worker thread from a copy of
//! the project, so the window never waits for it (see [`TextJobs`]).

mod audio_files;
mod autosave;
mod exports;
mod open_save;
mod unsaved;
mod versions;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use sounder_core::time::TimeSignature;
use sounder_engine::LoopRange;
use sounder_model::{LoadedProject, Project, ProjectFile, TransportFile};

use super::compare::saved::drop_equal;
use super::{Controller, ImportKind};
use crate::project_io::{self, AutosaveLock, autosave_path};
use autosave::{AUTOSAVE_INTERVAL, AutosaveJob};
use exports::ExportJob;
use unsaved::{DirtyJob, DocumentKey};

pub use exports::{Exporter, export_text, threads_text};

/// The name of a project without a file.
const UNTITLED: &str = "Untitled";

/// The work that gives a project file text on another thread.
type TextMaker = Box<dyn FnOnce() -> Result<String, String> + Send>;

/// The project file texts that worker threads make.
///
/// A copy of the project is cheap (the audio and the MIDI data are shared), so
/// the window thread copies the project and a worker makes the text. Tests
/// make the text at once on the calling thread (`inline`), so a check gives
/// its answer without a wait. The test of the worker turns `inline` off.
struct TextJobs {
    dirty: Option<DirtyJob>,
    autosave: Option<AutosaveJob>,
    inline: bool,
}

#[allow(
    clippy::derivable_impls,
    reason = "the tests make the texts on the calling thread"
)]
impl Default for TextJobs {
    fn default() -> Self {
        Self {
            dirty: None,
            autosave: None,
            inline: cfg!(test),
        }
    }
}

/// The project file state of the controller.
pub(super) struct ProjectState {
    /// The project file, or `None` for a project without a file.
    path: Option<PathBuf>,
    /// The name for people: the file name, or a name for a project without a file.
    name: String,
    /// The project file text at the last save or open.
    saved_text: Arc<str>,
    /// The key of the saved text, or `None` when no save gave the saved text.
    saved_key: Option<DocumentKey>,
    /// The key, the result and the time of the last text compare for unsaved
    /// changes, or `None` when the next check must compare the text.
    dirty: Option<(DocumentKey, bool, Instant)>,
    /// The number of text compares of the check for unsaved changes.
    #[cfg(test)]
    text_checks: usize,
    /// The text of the last autosave.
    autosave_text: Arc<str>,
    /// The texts that worker threads make.
    texts: TextJobs,
    /// Tells if the stop keeps the autosave: a stop by the system with unsaved
    /// changes wrote it for the recovery at the next start.
    keep_autosave: bool,
    next_autosave: Instant,
    /// The audio files that a load did not find.
    missing: Vec<PathBuf>,
    /// Tells if the user got the notice about warped clips that stream from
    /// disk after the last load.
    stream_warp_told: bool,
    /// The autosave file to offer after a crash.
    recovery: Option<PathBuf>,
    /// The folder of the copies before "Replace the arrangement".
    replace_copies: PathBuf,
    /// The lock of the autosave that this Sounder writes, or `None`.
    lock: Option<AutosaveLock>,
    /// The project file and the process ID of another Sounder that has the
    /// project open, until the user answers the question.
    elsewhere: Option<(PathBuf, u32)>,
    /// Tells if the user chose "Open it here too": this Sounder then writes the
    /// autosave although another Sounder holds its lock.
    share_autosave: bool,
    export: Option<ExportJob>,
    /// The loudness of the last finished mix export, or `None`.
    last_export: Option<sounder_engine::Loudness>,
    /// The text of the loudness target of the last export, if it had one.
    last_export_target: Option<String>,
    /// The first file of the last finished export, for "Show in folder".
    last_export_file: Option<PathBuf>,
    /// The audio files of an opened project that wait for a running output.
    waiting: Vec<(PathBuf, ImportKind)>,
    /// The number of project loads (open, new, recover). A new number tells
    /// the views that the IDs of the old project are gone.
    loads: u64,
}

impl Default for ProjectState {
    fn default() -> Self {
        Self {
            path: None,
            name: UNTITLED.to_owned(),
            saved_text: Arc::from(""),
            saved_key: None,
            dirty: None,
            #[cfg(test)]
            text_checks: 0,
            autosave_text: Arc::from(""),
            texts: TextJobs::default(),
            keep_autosave: false,
            next_autosave: Instant::now() + AUTOSAVE_INTERVAL,
            missing: Vec::new(),
            stream_warp_told: false,
            recovery: None,
            replace_copies: project_io::replace_copies_dir(),
            lock: None,
            elsewhere: None,
            share_autosave: false,
            export: None,
            last_export: None,
            last_export_target: None,
            last_export_file: None,
            waiting: Vec::new(),
            loads: 0,
        }
    }
}

impl Controller {
    /// The project file, or `None` for a project without a file.
    pub fn project_path(&self) -> Option<&Path> {
        self.file.path.as_deref()
    }

    /// The number of project loads (open, new, recover) since the start.
    pub fn project_loads(&self) -> u64 {
        self.file.loads
    }

    /// The project name for people.
    pub fn project_name(&self) -> &str {
        &self.file.name
    }

    /// Give the project to save. The file keeps the frozen tracks with their
    /// originals, so a frozen track stays frozen after a load. It has no try.
    pub(super) fn project_to_save(&self) -> Project {
        self.saved_project().clone()
    }

    /// Give the file data of the project for the project folder `base`.
    pub(super) fn document(&self, base: Option<&Path>) -> (ProjectFile, Vec<String>) {
        let mut project = self.project_to_save();
        drop_equal(&mut project);
        let (mut file, warnings) = ProjectFile::new(&project, transport_file(&self.settings), base);
        file.midi_map = self.midi_map();
        file.key_map = self.key_map();
        (file.notes, file.last_edits) = self.notes.for_file();
        (file, warnings)
    }

    /// Give the project file text with the paths for the current project file.
    fn document_text(&self) -> Result<String, String> {
        let base = self.file.path.as_deref().and_then(Path::parent);
        self.document(base).0.to_text().map_err(|e| e.to_string())
    }

    /// Set the project file and take the current project as the saved state.
    pub(super) fn set_project_file(&mut self, path: Option<PathBuf>) {
        self.set_project_file_with_text(path, None);
    }

    /// Set the project file like [`Self::set_project_file`]. `text` is the
    /// project file text for the folder of `path` if the caller has it.
    fn set_project_file_with_text(&mut self, path: Option<PathBuf>, text: Option<String>) {
        // An autosave of the old state must not land after the new saved state.
        self.finish_autosave_job();
        self.file.texts.dirty = None;
        // An absolute path keeps the folder of the project when the working folder changes.
        // The agent path check also needs it (see `mcp::paths`).
        let path = path.map(|p| std::path::absolute(&p).unwrap_or(p));
        self.file.name = path
            .as_deref()
            .map_or_else(|| UNTITLED.to_owned(), project_name_of);
        self.file.path = path;
        // The text depends on the path: the paths of the audio files are relative to its folder.
        let text: Arc<str> =
            Arc::from(text.unwrap_or_else(|| self.document_text().unwrap_or_default()));
        self.file.autosave_text = Arc::clone(&text);
        self.file.saved_text = text;
        self.file.saved_key = Some(self.document_key());
        self.file.dirty = None;
        // Another running Sounder with this project: ask before both write one autosave (D83).
        self.file.share_autosave = false;
        if let Some(path) = self.file.path.clone()
            && let Some(pid) =
                project_io::lock_owner(&autosave_path(Some(&path)), project_io::process_runs)
        {
            self.file.elsewhere = Some((path, pid));
        }
        // The lock follows a Save As or an Open at once, not at the next check. A
        // project without a file waits for the check: the tests do not lock the
        // autosave of the data folder of the user.
        if self.file.path.is_some() {
            self.keep_autosave_lock();
        }
    }
}

/// Give engine settings with the transport settings of a project file.
pub fn engine_settings(transport: &TransportFile) -> sounder_engine::EngineSettings {
    let defaults = sounder_engine::EngineSettings::default();
    sounder_engine::EngineSettings {
        tempo: transport.tempo,
        time_signature: TimeSignature::new(transport.numerator, transport.denominator)
            .unwrap_or(defaults.time_signature),
        loop_range: LoopRange::new(transport.loop_start, transport.loop_end)
            .unwrap_or(defaults.loop_range),
        loop_enabled: transport.loop_enabled,
        metronome: transport.metronome,
        launch_quantization: transport.launch_quantization,
        ..defaults
    }
}

/// Give the transport settings of a project file.
pub fn transport_file(settings: &sounder_engine::EngineSettings) -> TransportFile {
    TransportFile {
        tempo: settings.tempo,
        numerator: settings.time_signature.numerator(),
        denominator: settings.time_signature.denominator(),
        loop_start: settings.loop_range.start(),
        loop_end: settings.loop_range.end(),
        loop_enabled: settings.loop_enabled,
        metronome: settings.metronome,
        launch_quantization: settings.launch_quantization,
    }
}

/// Read a project file. The relative paths are relative to its folder.
///
/// # Errors
///
/// Gives a message if the file cannot be read or is not a correct project file.
pub fn read_project(path: &Path) -> Result<LoadedProject, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let file = ProjectFile::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file.into_project(path.parent()))
}

fn project_name_of(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |s| s.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod tests;
