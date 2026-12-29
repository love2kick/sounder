//! Project files in the controller: save, open, new, collect, relink,
//! autosave, recovery after a crash, the packed project and the export.
//!
//! The controller compares the project file text of the current project with
//! the text of the last save. A difference means unsaved changes. Thus each
//! change of the model counts, and the controller needs no change flags.
//!
//! The text of a big project takes milliseconds to make. The check for
//! unsaved changes and the autosave make it on a worker thread from a copy of
//! the project, so the window never waits for it (see `text_maker`).

mod archive;
mod audio_files;
mod autosave;
mod exports;
mod open_save;
mod packed;
mod unsaved;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use sounder_core::time::TimeSignature;
use sounder_engine::LoopRange;
use sounder_model::project_file::ProjectId;
use sounder_model::{LoadedProject, Project, ProjectFile, TransportFile};

use super::Controller;
use super::compare::saved::drop_equal;
use crate::project_io::archive::TextMaker;
use crate::{program_folder, random};
use archive::ArchiveState;
use audio_files::AudioFiles;
use autosave::Autosave;
use exports::Exports;
use packed::Packing;
use unsaved::Unsaved;

pub use crate::project_io::Exporter;
pub use archive::BrokenFile;
pub use exports::{export_text, threads_text};
pub use packed::{packed_text, unpacked_text};

/// The name of a project without a file.
const UNTITLED: &str = "Untitled";

/// The project file state of the controller.
pub(super) struct ProjectState {
    /// The project file, or `None` for a project without a file.
    path: Option<PathBuf>,
    /// The name for people: the file name, or a name for a project without a file.
    name: String,
    /// The ID of the project: the archive finds its versions with it.
    id: ProjectId,
    archive: ArchiveState,
    unsaved: Unsaved,
    autosave: Autosave,
    /// Tells if the calling thread makes the project file texts, not a worker thread.
    ///
    /// A copy of the project is cheap (the audio and the MIDI data are shared), so
    /// the window thread copies the project and a worker makes the text. The tests
    /// make the text at once, so a check gives its answer without a wait. The test of
    /// the worker turns this off.
    inline_texts: bool,
    /// The autosave file to offer after a crash.
    recovery: Option<PathBuf>,
    exports: Exports,
    packing: Packing,
    audio: AudioFiles,
    /// The number of project loads (open, new, recover). A new number tells
    /// the views that the IDs of the old project are gone.
    loads: u64,
}

impl Default for ProjectState {
    fn default() -> Self {
        Self {
            path: None,
            name: UNTITLED.to_owned(),
            id: new_id(),
            archive: ArchiveState::default(),
            unsaved: Unsaved::default(),
            autosave: Autosave::default(),
            inline_texts: cfg!(test),
            recovery: None,
            exports: Exports::default(),
            packing: Packing::default(),
            audio: AudioFiles::default(),
            loads: 0,
        }
    }
}

impl ProjectState {
    /// Run `work`, which makes a project file text, on a worker thread.
    fn run_text_job(&self, work: impl FnOnce() + Send + 'static) {
        if self.inline_texts {
            work();
        } else {
            thread::spawn(work);
        }
    }
}

impl Controller {
    /// Make the project file texts on worker threads as in the program, for a measuring test.
    #[cfg(test)]
    pub(crate) fn use_text_workers(&mut self) {
        self.file.inline_texts = false;
    }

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
        file.id = Some(self.file.id);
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
        self.file.autosave.set_text(Arc::clone(&text));
        self.set_saved_text(text);
        self.follow_project_file();
    }
}

/// Give the ID of a new project.
fn new_id() -> ProjectId {
    ProjectId::new(random::unique_number())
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
    Ok(read_project_text(path)?.0)
}

/// Read a project file like [`read_project`]. Give also its text.
fn read_project_text(path: &Path) -> Result<(LoadedProject, String), String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let file = ProjectFile::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((project_of(file, path.parent()), text))
}

/// Give the project of a file with the project folder `base`. A file of the program that is
/// gone, for example of an old installation, comes from the folders of this program.
fn project_of(file: ProjectFile, base: Option<&Path>) -> LoadedProject {
    file.into_project_with(base, &program_folder::present)
}

/// Give the name of a project from its file name.
fn project_name_of(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |s| s.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod archive_tests;
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod packed_tests;
#[cfg(test)]
mod tests;
