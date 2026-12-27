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

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use sounder_core::file_name;
use sounder_core::time::TimeSignature;
use sounder_engine::{Command, EngineSettings, LoopRange};
use sounder_io::import::ImportOptions;
use sounder_model::{
    ClipModel, LoadedProject, Project, ProjectFile, SlotClip, TimelineContent, TransportFile,
    project_file::write_atomic,
};

use super::compare::saved::drop_equal;
use super::{Controller, ImportKind, NoticeKind};
use crate::project_io::{
    self, AutosaveLock, EXPORT_RATE, ExportProgress, ExportRequest, ExportSummary,
    add_recent_project, autosave_path, lock_owner, process_runs,
};

/// The time between two checks for an autosave.
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// The shortest time between two text compares while the project has changes.
const DIRTY_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// What the project file text depends on. The check for unsaved changes
/// compares this key and makes the text only when the key changed.
#[derive(Debug, Clone, PartialEq)]
struct DocumentKey {
    /// The revision of the project (see [`Project::revision`]).
    revision: u64,
    transport: TransportFile,
    /// A hash of the MIDI and key mappings and of the file path: the window
    /// asks for the key in each frame, and a hash needs no copy of them.
    mappings: u64,
    /// The number of changes of the notes.
    notes: u64,
}

/// The name of a project without a file.
const UNTITLED: &str = "Untitled";

/// The work that gives a project file text on another thread.
type TextMaker = Box<dyn FnOnce() -> Result<String, String> + Send>;

/// The text compare of the check for unsaved changes on a worker thread.
struct DirtyJob {
    /// The key of the project state of the text.
    key: DocumentKey,
    /// Gives `true` if the text differs from the saved text.
    done: Receiver<bool>,
}

/// What an autosave on a worker thread did.
enum AutosaveDone {
    /// The text is the saved text: an old autosave is not necessary.
    Clean(Arc<str>),
    /// The text is the text of the last autosave: nothing to write.
    Unchanged,
    /// The worker wrote the text to the autosave file.
    Written(Arc<str>),
    /// The text or the write failed, with the reason.
    Failed(String),
}

/// An autosave on a worker thread.
struct AutosaveJob {
    done: Receiver<AutosaveDone>,
}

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

/// An export in a worker thread.
struct ExportJob {
    progress: Arc<ExportProgress>,
    done: Receiver<Result<ExportSummary, String>>,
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
    // --- State for the views ---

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

    /// Tell if the project has changes after the last save.
    ///
    /// The window asks each frame, so the check is fast and never waits:
    /// - The key of the saved text gives "no changes" (also after an undo
    ///   back to the saved state).
    /// - The key of the last text compare gives its result.
    /// - A project with changes stays "changed" for 500 ms without a compare,
    ///   so a fader drag does not make the text each frame.
    /// - Else a worker compares the project file text with the saved text.
    ///   Until it ends, the check gives "changed": the key is not the key of
    ///   the save, so a change is the likely answer.
    pub fn is_dirty(&mut self) -> bool {
        self.poll_dirty_job();
        let key = self.document_key();
        if self.file.saved_key.as_ref() == Some(&key) {
            return false;
        }
        if let Some((last, dirty, time)) = &self.file.dirty
            && (*last == key || (*dirty && time.elapsed() < DIRTY_CHECK_INTERVAL))
        {
            return *dirty;
        }
        if self.file.texts.dirty.is_none() {
            self.start_dirty_job(key);
            self.poll_dirty_job();
        }
        self.file
            .dirty
            .as_ref()
            .filter(|(last, ..)| *last == self.document_key())
            .is_none_or(|(_, dirty, _)| *dirty)
    }

    /// Start the text compare for unsaved changes of the state `key`.
    fn start_dirty_job(&mut self, key: DocumentKey) {
        #[cfg(test)]
        {
            self.file.text_checks += 1;
        }
        let make = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let saved = Arc::clone(&self.file.saved_text);
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        let work = move || {
            let dirty = make().is_ok_and(|text| *text != *saved);
            let _ = tx.send(dirty);
            wake.wake();
        };
        if self.file.texts.inline {
            work();
        } else {
            thread::spawn(work);
        }
        self.file.texts.dirty = Some(DirtyJob { key, done: rx });
    }

    /// Take the result of a finished text compare for unsaved changes.
    fn poll_dirty_job(&mut self) {
        let Some(job) = &self.file.texts.dirty else {
            return;
        };
        match job.done.try_recv() {
            Ok(dirty) => {
                let Some(job) = self.file.texts.dirty.take() else {
                    return;
                };
                self.file.dirty = Some((job.key, dirty, Instant::now()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.file.texts.dirty = None,
        }
    }

    /// Give the project file text, for tests that check the saved values.
    #[cfg(test)]
    pub(crate) fn project_file_text(&self) -> String {
        self.document_text().unwrap()
    }

    /// Make the next check for unsaved changes compare the text.
    pub(super) fn forget_dirty_check(&mut self) {
        self.file.dirty = None;
    }

    /// Make the work that gives the project file text of the current state
    /// for the project folder `base`. The window thread copies the project
    /// (the audio and the MIDI data are shared), the work runs on any thread.
    fn text_maker(&self, base: Option<&Path>) -> TextMaker {
        let mut project = self.project_to_save();
        let transport = transport_file(&self.settings);
        let base = base.map(Path::to_owned);
        let midi_map = self.midi_map();
        let key_map = self.key_map();
        let (notes, last_edits) = self.notes.for_file();
        Box::new(move || {
            drop_equal(&mut project);
            let (mut file, _) = ProjectFile::new(&project, transport, base.as_deref());
            file.midi_map = midi_map;
            file.key_map = key_map;
            file.notes = notes;
            file.last_edits = last_edits;
            file.to_text().map_err(|e| e.to_string())
        })
    }

    /// Give the key of the current project file text.
    fn document_key(&self) -> DocumentKey {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.learn.map.hash(&mut hasher);
        self.learn.keys.hash(&mut hasher);
        self.file.path.hash(&mut hasher);
        DocumentKey {
            revision: self.saved_project().revision(),
            transport: transport_file(&self.settings),
            mappings: hasher.finish(),
            notes: self.notes.revision(),
        }
    }

    /// The audio files that the last load did not find.
    pub fn missing_files(&self) -> &[PathBuf] {
        &self.file.missing
    }

    /// The autosave file to offer after a crash, or `None`.
    pub fn recovery(&self) -> Option<&Path> {
        self.file.recovery.as_deref()
    }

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

    // --- Save and open ---

    /// Save the project to `path`, or to its file (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the project has no file and `path` is `None`, or if the write fails.
    pub fn save_project(&mut self, path: Option<PathBuf>) -> Result<PathBuf, String> {
        self.stop_try();
        let path = match path {
            Some(path) => {
                let path = project_io::with_project_extension(path);
                file_name::check_path(&path)?;
                path
            }
            None => self
                .file
                .path
                .clone()
                .ok_or("The project has no file. Give a path.")?,
        };
        self.store_plugin_states();
        let last_edits = self.last_edits_now();
        let old_edits = self.notes.replace_last_edits(last_edits);
        let (file, warnings) = self.document(path.parent());
        let written = file.to_text().map_err(|e| e.to_string()).and_then(|text| {
            write_atomic(&path, &text)
                .map(|()| text)
                .map_err(|e| format!("Cannot save {}: {e}", path.display()))
        });
        let text = match written {
            Ok(text) => text,
            Err(message) => {
                self.notes.replace_last_edits(old_edits);
                return Err(message);
            }
        };
        self.notes.saved();
        for warning in warnings {
            self.notice(NoticeKind::Error, warning);
        }
        self.write_version(&path);
        // The old autosave belongs to the state before this save.
        self.remove_autosave();
        self.set_project_file_with_text(Some(path.clone()), Some(text));
        add_recent_project(&path);
        self.notice(NoticeKind::Info, format!("Saved {}.", path.display()));
        Ok(path)
    }

    /// Write a version of the saved project into its backups folder. The
    /// version has absolute paths, so it opens from the backups folder. A
    /// failed write gives a notice: the save itself is done.
    fn write_version(&mut self, path: &Path) {
        let result = self
            .document(None)
            .0
            .to_text()
            .map_err(|e| e.to_string())
            .and_then(|text| {
                project_io::write_backup(path, &text, std::time::SystemTime::now())
                    .map_err(|e| e.to_string())
            });
        if let Err(error) = result {
            self.notice(
                NoticeKind::Error,
                format!(
                    "The project is saved, but its version copy is not: {error}. \
                     Check the folder {}.",
                    project_io::backups_dir(path).display()
                ),
            );
        }
    }

    /// The versions of the project file, the newest first. A project without a file has none.
    pub fn versions(&self) -> Vec<PathBuf> {
        self.file
            .path
            .as_deref()
            .map(project_io::backups)
            .unwrap_or_default()
    }

    /// The copies of projects before "Replace the arrangement", the newest first.
    pub fn replace_copies(&self) -> Vec<PathBuf> {
        project_io::replace_copies(&self.file.replace_copies)
    }

    /// Write a copy of the project before "Replace the arrangement" (see
    /// [`project_io::write_replace_copy`]). The project and its file do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the copy cannot be written.
    pub(super) fn write_replace_copy(&mut self) -> Result<PathBuf, String> {
        self.store_plugin_states();
        let text = self.document(None).0.to_text().map_err(|e| e.to_string())?;
        let (dir, name) = (&self.file.replace_copies, &self.file.name);
        project_io::write_replace_copy(dir, name, &text, std::time::SystemTime::now())
            .map_err(|e| format!("Cannot write into {}: {e}", dir.display()))
    }

    /// Set the folder of the copies before "Replace", for a test of a failed write.
    #[cfg(test)]
    pub(crate) fn set_replace_copies_dir(&mut self, dir: PathBuf) {
        self.file.replace_copies = dir;
    }

    /// Open a version of the project, or a copy before "Replace", as a copy: the
    /// project has no file after the load, so a save asks for a path and the project
    /// file and its versions do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the version cannot be read.
    pub fn open_version(&mut self, version: &Path) -> Result<(), String> {
        let name = project_io::replace_copy_label(version).unwrap_or_else(|| {
            let time = project_io::backup_label(version);
            format!("{} ({time})", self.project_name())
        });
        self.open_template(version, &name)?;
        self.notice(
            NoticeKind::Info,
            format!("Opened the version {} as a copy.", version.display()),
        );
        Ok(())
    }

    /// Open a project file.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read or is not a correct project file.
    pub fn open_project(&mut self, path: &Path) -> Result<(), String> {
        let loaded = read_project(path)?;
        self.apply_loaded(loaded);
        self.set_project_file(Some(path.to_owned()));
        add_recent_project(path);
        // The open notes come first: the status bar cuts a long path.
        let text = match self.open_notes_text() {
            Some(notes) => format!("{notes}. Opened {}.", path.display()),
            None => format!("Opened {}.", path.display()),
        };
        self.notice(NoticeKind::Info, text);
        Ok(())
    }

    /// Open a project file as a template: the project has no file after the
    /// load, so a save asks for a new path. The demo project opens like this.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read or is not a correct project file.
    pub fn open_template(&mut self, path: &Path, name: &str) -> Result<(), String> {
        let loaded = read_project(path)?;
        self.apply_loaded(loaded);
        self.set_project_file(None);
        self.file.name = name.to_owned();
        Ok(())
    }

    /// Save the project as the template `name` in the templates folder. The
    /// project keeps its file. The template `Default` is the start of each new project.
    ///
    /// # Errors
    ///
    /// Gives a message if the folder or the file cannot be written.
    pub fn save_template(&mut self, name: &str) -> Result<PathBuf, String> {
        self.stop_try();
        let path = project_io::template_path(name);
        let dir = project_io::templates_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
        self.store_plugin_states();
        let (file, warnings) = self.template_document(&dir);
        let text = file.to_text().map_err(|e| e.to_string())?;
        write_atomic(&path, &text).map_err(|e| format!("Cannot save {}: {e}", path.display()))?;
        for warning in warnings {
            self.notice(NoticeKind::Error, warning);
        }
        self.notice(
            NoticeKind::Info,
            format!("Saved the template {}.", path.display()),
        );
        Ok(path)
    }

    /// Give the document for a template in the folder `dir`.
    fn template_document(&self, dir: &Path) -> (ProjectFile, Vec<String>) {
        let (mut file, warnings) = self.document(Some(dir));
        // The notes and the last edits are about this song, not about the next ones.
        file.notes.clear();
        file.last_edits = None;
        (file, warnings)
    }

    /// Start a new project from a template file. The project has no file.
    ///
    /// # Errors
    ///
    /// Gives a message if the template cannot be read.
    pub fn new_from_template(&mut self, path: &Path) -> Result<(), String> {
        self.open_template(path, UNTITLED)?;
        self.remove_autosave();
        Ok(())
    }

    /// Start a new project: from the template `Default` if it exists, else
    /// empty with one scene.
    pub fn new_default_project(&mut self) {
        if let Some(path) = project_io::default_template() {
            match self.new_from_template(&path) {
                Ok(()) => return,
                Err(message) => self.notice(NoticeKind::Error, message),
            }
        }
        // One scene: a new track has a slot for its first clip in the Session view.
        let mut project = Project::new();
        project.add_scene("");
        self.start_project(project);
    }

    /// Start a new empty project. The audio device and the MIDI settings stay.
    pub fn new_project(&mut self) {
        self.start_project(Project::new());
    }

    /// Start a new project without a file from `project`, with the default transport.
    fn start_project(&mut self, project: Project) {
        let transport = transport_file(&sounder_engine::EngineSettings::default());
        self.apply_loaded(LoadedProject {
            project,
            transport,
            files: Vec::new(),
            samples: Vec::new(),
            midi_map: Vec::new(),
            key_map: Vec::new(),
            notes: Vec::new(),
            last_edits: None,
        });
        self.remove_autosave();
        self.set_project_file(None);
    }

    /// Set the autosave file to offer after a crash. `main` calls this at the start.
    pub fn set_recovery(&mut self, autosave: Option<PathBuf>) {
        self.file.recovery = autosave;
    }

    /// Open the autosave file that [`Controller::recovery`] offers.
    ///
    /// The project keeps its file (for the autosave of a project file) and
    /// has unsaved changes.
    ///
    /// # Errors
    ///
    /// Gives a message if there is no autosave file or it cannot be read.
    pub fn recover(&mut self) -> Result<(), String> {
        let autosave = self
            .file
            .recovery
            .take()
            .ok_or("There is no autosave to recover.")?;
        let project = project_of_autosave(&autosave);
        let text = fs::read_to_string(&autosave)
            .map_err(|e| format!("Cannot read {}: {e}", autosave.display()))?;
        let base = project.as_deref().and_then(Path::parent);
        let file = ProjectFile::from_text(&text).map_err(|e| e.to_string())?;
        self.apply_loaded(file.into_project(base));
        let name = project
            .as_deref()
            .map_or_else(|| "Recovered".to_owned(), project_name_of);
        self.file.path = project;
        self.file.name = name;
        // A text that no save gives: the project shows unsaved changes.
        self.file.saved_text = Arc::from("");
        self.file.saved_key = None;
        self.file.dirty = None;
        self.notice(
            NoticeKind::Info,
            format!("Recovered {}.", autosave.display()),
        );
        Ok(())
    }

    /// The project file and the process ID of another Sounder that has the
    /// project open, or `None`. `main` sets it at the start.
    pub fn open_elsewhere(&self) -> Option<(&Path, u32)> {
        self.file
            .elsewhere
            .as_ref()
            .map(|(path, pid)| (path.as_path(), *pid))
    }

    /// Tell that another Sounder (process `pid`) has the project file `path` open.
    pub fn set_open_elsewhere(&mut self, path: PathBuf, pid: u32) {
        self.file.elsewhere = Some((path, pid));
    }

    /// Answer the question about a project that another Sounder has open:
    /// `copy` opens it as a copy without a file, else it stays open here too.
    ///
    /// # Errors
    ///
    /// Gives a message if the copy cannot be read.
    pub fn answer_open_elsewhere(&mut self, copy: bool) -> Result<(), String> {
        let Some((path, _)) = self.file.elsewhere.take() else {
            return Ok(());
        };
        if copy {
            let name = format!("{} (copy)", project_name_of(&path));
            self.open_template(&path, &name)?;
        } else {
            self.file.share_autosave = true;
        }
        // The next autosave check takes the lock of the copy.
        Ok(())
    }

    /// Take the lock of the autosave of the current project, and give back
    /// the lock of another autosave. A lock that another running Sounder
    /// holds stays with it. `main` calls this at the start, the autosave
    /// check later.
    pub fn keep_autosave_lock(&mut self) {
        if self.file.elsewhere.is_some() {
            // Wait for the answer of the user.
            return;
        }
        let autosave = autosave_path(self.file.path.as_deref());
        if self
            .file
            .lock
            .as_ref()
            .is_some_and(|lock| lock.autosave() == autosave)
        {
            return;
        }
        self.file.lock = None;
        if lock_owner(&autosave, process_runs).is_some() {
            return;
        }
        match AutosaveLock::take(&autosave) {
            Ok(lock) => self.file.lock = Some(lock),
            Err(error) => tracing::warn!(%error, "Cannot lock the autosave"),
        }
    }

    /// Delete the autosave file that [`Controller::recovery`] offers.
    pub fn discard_recovery(&mut self) {
        if let Some(autosave) = self.file.recovery.take() {
            let _ = fs::remove_file(autosave);
        }
    }

    /// Copy all audio files of the project into the `audio` folder next to
    /// `path`, then save the project to `path`. The source files do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the save fails. A file that cannot be copied gives a notice.
    pub fn collect_and_save(&mut self, path: PathBuf) -> Result<PathBuf, String> {
        self.stop_try();
        let path = project_io::with_project_extension(path);
        file_name::check_path(&path)?;
        let folder = path.parent().unwrap_or(Path::new(".")).join("audio");
        let files = project_io::used_files(&self.project);
        let (copied, errors) = project_io::copy_files(&files, &folder);
        for error in errors {
            self.notice(NoticeKind::Error, error);
        }
        let count = copied.len();
        self.apply_everywhere(|project| project_io::replace_files(project, &copied));
        let saved = self.save_project(Some(path))?;
        self.notice(
            NoticeKind::Info,
            format!("Copied {count} file(s) into {}.", folder.display()),
        );
        Ok(saved)
    }

    /// Use the file `new` for all clips and samples of the file `old`, and load it.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run.
    pub fn relink(&mut self, old: &Path, new: PathBuf) -> Result<(), String> {
        let paths = HashMap::from([(old.to_owned(), new.clone())]);
        self.apply_everywhere(|project| project_io::replace_files(project, &paths));
        self.file.missing.retain(|f| f != old);
        let samples: Vec<_> = self
            .project
            .tracks()
            .iter()
            .filter_map(|t| t.instrument.as_ref().map(|i| (t.id, i)))
            .flat_map(|(track, instrument)| {
                instrument
                    .samples
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.as_ref().is_some_and(|s| s.file.as_ref() == Some(&new)))
                    .map(move |(index, _)| (track, index))
            })
            .collect();
        self.start_project_import(new.clone(), ImportKind::Open)?;
        for (track, index) in samples {
            self.start_project_import(new.clone(), ImportKind::ReloadSample(track, index))?;
        }
        Ok(())
    }

    /// Forget the list of missing files. Their clips stay silent and keep their paths.
    pub fn skip_missing(&mut self) {
        self.file.missing.clear();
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

    // --- Internal ---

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

    /// Tell if another running Sounder owns the autosave of the project: this
    /// Sounder then neither writes nor deletes it.
    fn autosave_of_other(&self) -> bool {
        let autosave = autosave_path(self.file.path.as_deref());
        let ours = (self.file.lock.as_ref()).is_some_and(|lock| lock.autosave() == autosave);
        if self.file.share_autosave || ours {
            return false;
        }
        self.file.elsewhere.is_some()
            || project_io::lock_owner(&autosave, project_io::process_runs).is_some()
    }

    /// Put a loaded project in place of the current project and start the imports of its audio.
    fn apply_loaded(&mut self, loaded: LoadedProject) {
        let LoadedProject {
            project,
            transport,
            files,
            samples,
            midi_map,
            key_map,
            notes,
            last_edits,
        } = loaded;
        if self.settings.playing {
            self.send(Command::Stop);
        }
        // Device and track IDs of the new project can be the same as in the old
        // project: the old plugin instances must not continue.
        self.forget_try();
        self.plugins.retire_all();
        self.plugins.forget_windows();
        self.plugin_edits.clear();
        self.new_plugin_window = None;
        self.clear_play_source();
        self.forget_bands();
        self.side_listening = None;
        self.forget_histories();
        self.analyzers.forget();
        self.project = project;
        self.check_compares();
        self.file.loads += 1;
        self.history.clear();
        self.session.clear();
        self.record.clear();
        self.keys.clear();
        self.set_midi_map(&midi_map);
        self.set_key_map(&key_map);
        self.notes.load(notes, last_edits);
        self.automation.touches.clear();
        self.automation.moved.clear();
        self.file.missing.clear();
        self.file.stream_warp_told = false;
        self.file.waiting.clear();
        self.apply_transport(&transport);
        self.rebuild_graph();
        self.check_route_ports();
        let imports = files
            .into_iter()
            .map(|file| (file, ImportKind::Open))
            .chain(
                samples
                    .into_iter()
                    .map(|(track, index, file)| (file, ImportKind::ReloadSample(track, index))),
            );
        for (file, kind) in imports {
            if let Err(message) = self.start_project_import(file, kind) {
                tracing::debug!(message, "Import waits for the audio output");
            }
        }
    }

    /// Start an import for a project load, or keep it for the next audio start.
    pub(super) fn start_project_import(
        &mut self,
        file: PathBuf,
        kind: ImportKind,
    ) -> Result<(), String> {
        match self.sample_rate() {
            Some(rate) => {
                self.importer.start(file, kind, rate);
                Ok(())
            }
            None => {
                self.file.waiting.push((file, kind));
                Err("The audio output does not run. The file loads when it starts.".into())
            }
        }
    }

    /// Start the imports that wait for the audio output. `start_audio` calls this.
    pub(crate) fn start_waiting_imports(&mut self, rate: u32) {
        for (file, kind) in std::mem::take(&mut self.file.waiting) {
            self.importer.start(file, kind, rate);
        }
    }

    fn apply_transport(&mut self, transport: &TransportFile) {
        self.apply_tempo(transport.tempo);
        if let Some(signature) = TimeSignature::new(transport.numerator, transport.denominator) {
            self.apply_signature(signature);
        }
        if let Some(range) = LoopRange::new(transport.loop_start, transport.loop_end) {
            self.settings.loop_range = range;
            self.send(Command::SetLoopRange(range));
        }
        self.apply_loop_enabled(transport.loop_enabled);
        self.keep_transport_values();
        self.set_metronome(transport.metronome);
        self.set_launch_quantization(transport.launch_quantization);
        self.locate(0.0);
        self.settings.position = 0.0;
    }

    /// Put the audio of a project load into all clips and slots of the file.
    ///
    /// The frame values change by the rate ratio. Gives `true` if a clip changed.
    pub(super) fn fill_opened_audio(&mut self, path: &Path, clip: &ClipModel, frames: u64) -> bool {
        let mut changed = false;
        let mut warped = false;
        let rescaled = |old: &ClipModel| {
            let ratio = f64::from(clip.sample_rate) / f64::from(old.sample_rate);
            ClipModel {
                params: old.params.rescaled(ratio, frames),
                ..clip.clone()
            }
        };
        self.apply_everywhere(|project| {
            for timeline_clip in project.clips_mut() {
                if timeline_clip.file.as_deref() != Some(path) {
                    continue;
                }
                if let TimelineContent::Audio(audio) = &mut timeline_clip.content {
                    audio.clip = rescaled(&audio.clip);
                    audio.stretched = None;
                    warped |= audio.warp.is_some();
                    changed = true;
                }
            }
            let ids: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
            for id in ids {
                let Some(track) = project.track_mut(id) else {
                    continue;
                };
                for slot in track.slots.iter_mut().flatten() {
                    if slot.file.as_deref() == Some(path)
                        && let SlotClip::Audio(old) = &mut slot.clip
                    {
                        old.clip = rescaled(&old.clip);
                        old.stretched = None;
                        warped |= old.warp.is_some();
                        changed = true;
                    }
                }
            }
        });
        if warped
            && matches!(clip.source, sounder_model::ClipSource::Stream(_))
            && !self.file.stream_warp_told
        {
            self.file.stream_warp_told = true;
            self.notice(
                NoticeKind::Info,
                "A warped clip streams from disk: it follows the tempo with a real-time \
                 stretch of less quality. For the best sound, set a higher \
                 \"Stream from disk above\" length in Settings and open the project again."
                    .into(),
            );
        }
        changed
    }

    /// Remember a file of a project load that did not load.
    pub(super) fn add_missing(&mut self, path: PathBuf) {
        if !self.file.missing.contains(&path) {
            self.file.missing.push(path);
        }
    }

    /// Stop the autosave for a test: the autosave file of the user stays as it is.
    #[cfg(test)]
    pub(crate) fn stop_autosave(&mut self) {
        self.file.next_autosave = Instant::now() + Duration::from_secs(365 * 24 * 3600);
    }

    /// Start an autosave on a worker thread when the project changed, and
    /// take the result of the last one. `tick` calls this.
    pub(super) fn autosave_tick(&mut self) {
        self.poll_autosave_job(false);
        if Instant::now() < self.file.next_autosave || self.file.texts.autosave.is_some() {
            return;
        }
        self.file.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.keep_autosave_lock();
        if self.autosave_of_other() {
            return;
        }
        if self.trying().is_none() {
            self.store_plugin_states();
        }
        let make = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let saved = Arc::clone(&self.file.saved_text);
        let last = Arc::clone(&self.file.autosave_text);
        let path = autosave_path(self.file.path.as_deref());
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        let work = move || {
            let _ = tx.send(write_autosave(make, &saved, &last, &path));
            wake.wake();
        };
        if self.file.texts.inline {
            work();
        } else {
            thread::spawn(work);
        }
        self.file.texts.autosave = Some(AutosaveJob { done: rx });
        self.poll_autosave_job(false);
    }

    /// Take the result of the autosave on the worker thread. `wait` waits
    /// for it: a stop, a save and an open must not race with the write.
    fn poll_autosave_job(&mut self, wait: bool) {
        let Some(job) = &self.file.texts.autosave else {
            return;
        };
        let done = if wait {
            job.done.recv().ok()
        } else {
            match job.done.try_recv() {
                Ok(done) => Some(done),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        self.file.texts.autosave = None;
        match done {
            Some(AutosaveDone::Clean(text)) => {
                if *text != *self.file.autosave_text {
                    self.remove_autosave();
                    self.file.autosave_text = text;
                }
            }
            Some(AutosaveDone::Written(text)) => {
                tracing::debug!("Autosave");
                self.file.autosave_text = text;
            }
            Some(AutosaveDone::Failed(error)) => {
                tracing::warn!(%error, "Cannot write the autosave");
            }
            Some(AutosaveDone::Unchanged) | None => {}
        }
    }

    /// Wait for the autosave on the worker thread and take its result.
    fn finish_autosave_job(&mut self) {
        self.poll_autosave_job(true);
    }

    /// Write the autosave now if the project has unsaved changes, else
    /// delete an old autosave. A stop by the system calls this.
    pub fn autosave_now(&mut self) {
        self.drop_try();
        self.finish_autosave_job();
        let inline = std::mem::replace(&mut self.file.texts.inline, true);
        self.file.next_autosave = Instant::now();
        self.autosave_tick();
        self.file.texts.inline = inline;
        self.file.keep_autosave = *self.file.autosave_text != *self.file.saved_text;
    }

    /// Delete the autosave file at a clean stop, unless [`Self::autosave_now`]
    /// wrote it for the recovery.
    pub(super) fn remove_autosave_at_stop(&mut self) {
        self.finish_autosave_job();
        if !self.file.keep_autosave {
            self.remove_autosave();
        }
    }

    /// Delete the autosave file of the current project. A clean stop calls this.
    pub(super) fn remove_autosave(&mut self) {
        if self.autosave_of_other() {
            return;
        }
        let _ = fs::remove_file(autosave_path(self.file.path.as_deref()));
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
    pub(super) fn poll_export(&mut self) {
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
fn export_name(project: &str) -> String {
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
/// Make the project file text with `make` and write it to the autosave file
/// `path` when it differs from the `saved` text and from the `last` autosave.
fn write_autosave(make: TextMaker, saved: &str, last: &str, path: &Path) -> AutosaveDone {
    let text = match make() {
        Ok(text) => text,
        Err(error) => return AutosaveDone::Failed(error),
    };
    if text == saved {
        return AutosaveDone::Clean(Arc::from(text));
    }
    if text == last {
        return AutosaveDone::Unchanged;
    }
    let result = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| write_atomic(path, &text));
    match result {
        Ok(()) => AutosaveDone::Written(Arc::from(text)),
        Err(error) => AutosaveDone::Failed(format!("{}: {error}", path.display())),
    }
}

pub fn read_project(path: &Path) -> Result<LoadedProject, String> {
    let text =
        fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    let file = ProjectFile::from_text(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file.into_project(path.parent()))
}

/// Give the project file of an autosave file next to it, or `None` for the
/// autosave of a project without a file.
fn project_of_autosave(autosave: &Path) -> Option<PathBuf> {
    let text = autosave.to_string_lossy();
    text.strip_suffix(".autosave").map(PathBuf::from)
}

fn project_name_of(path: &Path) -> String {
    path.file_stem().map_or_else(
        || path.display().to_string(),
        |s| s.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests;
