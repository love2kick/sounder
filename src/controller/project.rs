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

use sounder_core::time::TimeSignature;
use sounder_engine::{Command, EngineSettings, LoopRange};
use sounder_io::import::ImportOptions;
use sounder_model::{
    ClipModel, LoadedProject, Project, ProjectFile, SlotClip, TimelineContent, TransportFile,
    project_file::write_atomic,
};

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
    /// Tells if the stop keeps the autosave: a stop by `SIGTERM` with unsaved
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
        let project = self.project_to_save();
        let transport = transport_file(&self.settings);
        let base = base.map(Path::to_owned);
        let midi_map = self.midi_map();
        let key_map = self.key_map();
        let (notes, last_edits) = self.notes.for_file();
        Box::new(move || {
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
            Some(path) => project_io::with_project_extension(path),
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
        let (mut file, warnings) = ProjectFile::new(
            &self.project_to_save(),
            transport_file(&self.settings),
            base,
        );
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
        self.forget_distortion_solo();
        self.project = project;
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
    /// delete an old autosave. A stop by `SIGTERM` calls this.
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
        let name = sanitize_export_name(self.project_name(), cfg!(windows));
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

/// Give a loudness value in LUFS or dBTP as text: one decimal, or "none" for no value.
/// Give a file name from a project name: no folder separators and no
/// control characters, "export" for an empty name. `windows` also removes the
/// characters that Windows does not allow in a file name.
fn sanitize_export_name(name: &str, windows: bool) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(c, '/' | '\\' | ':')
                || (windows && matches!(c, '*' | '?' | '"' | '<' | '>' | '|'))
            {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_matches('.');
    if clean.is_empty() {
        "export".to_owned()
    } else {
        clean.to_owned()
    }
}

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
mod tests {
    use std::time::{Duration, Instant};

    use sounder_io::export::{FileType, WavFormat};

    use super::*;

    #[test]
    fn the_default_export_file_is_the_project_name_in_its_folder() {
        let mut c = crate::controller::offline_controller();
        c.stop_autosave();
        let folder =
            std::env::temp_dir().join(format!("sounder-export-path-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        c.set_project_file(Some(folder.join("my beat.sounder")));
        assert_eq!(c.default_export_path("wav"), folder.join("my beat.wav"));
        std::fs::write(folder.join("my beat.wav"), b"x").unwrap();
        assert_eq!(c.default_export_path("wav"), folder.join("my beat 2.wav"));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(sanitize_export_name(" a/b:c? ", false), "a_b_c?");
        assert_eq!(sanitize_export_name("a \"b\" <c>|*?", true), "a _b_ _c____");
        assert_eq!(sanitize_export_name("..", false), "export");
    }

    #[test]
    fn a_new_default_project_has_one_scene() {
        let mut c = crate::controller::offline_controller();
        c.stop_autosave();
        c.new_default_project();
        assert_eq!(c.project().scenes().len(), 1);
        assert!(c.project().tracks().is_empty());
        assert!(!c.is_dirty());
    }

    /// Measure the costs of a big project (phase 83). Run with
    /// `SOUNDER_STRESS=<project file> cargo test --release -p sounder big_project_costs -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, not a check"]
    fn big_project_costs() {
        use std::time::Instant;
        let Some(path) = std::env::var_os("SOUNDER_STRESS").map(PathBuf::from) else {
            return;
        };
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
        let mut c = crate::controller::offline_controller();
        c.stop_autosave();
        let t = Instant::now();
        let loaded = read_project(&path).unwrap();
        println!("read_project: {:.1} ms", ms(t));
        let t = Instant::now();
        c.apply_loaded(loaded);
        c.set_project_file(Some(path.clone()));
        println!("apply and set file: {:.1} ms", ms(t));
        let t = Instant::now();
        c.start_waiting_imports(48_000);
        while c.importer.pending() > 0 {
            c.tick();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        c.tick();
        println!("all audio: {:.1} ms", ms(t));
        for _ in 0..3 {
            let t = Instant::now();
            let copy = c.project.clone();
            let clone = ms(t);
            drop(copy);
            let t = Instant::now();
            let saved = c.project_to_save();
            let to_save = ms(t);
            let t = Instant::now();
            let (file, _) = ProjectFile::new(&saved, transport_file(&c.settings), path.parent());
            let new = ms(t);
            let t = Instant::now();
            let text = file.to_text().unwrap();
            let to_text = ms(t);
            let t = Instant::now();
            c.checkpoint("x", None);
            let checkpoint = ms(t);
            let t = Instant::now();
            c.file.dirty = None;
            let _ = c.is_dirty();
            let dirty = ms(t);
            // The part of the window thread: the copy for the worker.
            let t = Instant::now();
            let maker = c.text_maker(path.parent());
            println!("text_maker on the window thread: {:.2} ms", ms(t));
            drop(maker);
            println!(
                "clone {clone:.2} ms, project_to_save {to_save:.2}, ProjectFile::new {new:.2}, \
                 to_text {to_text:.2} ({} kB), checkpoint {checkpoint:.2}, is_dirty with text {dirty:.2}",
                text.len() / 1024
            );
        }
    }
    use sounder_model::{ChannelTarget, ClipId, DeviceId, ProjectFileError, TrackId};

    use crate::controller::{ClipRef, NewTrack, offline_controller};
    use crate::project_io::{ExportContent, ExportRange};

    #[test]
    fn an_edit_is_unsaved_at_once_and_its_undo_is_not() {
        let mut controller = offline_controller();
        controller.new_project();
        assert!(!controller.is_dirty());
        controller.add_track(NewTrack::Audio, None).unwrap();
        // No wait: the old check gave the old result for 500 ms.
        assert!(controller.is_dirty());
        controller.undo().unwrap();
        assert!(!controller.is_dirty());
        controller.set_tempo(140.0);
        assert!(controller.is_dirty());
    }

    /// Make a controller with a MIDI track, a timeline MIDI clip, an audio
    /// track with an EQ and a second audio track, saved state. Give the clip,
    /// the EQ and the two audio tracks.
    fn saved_edit_project() -> (Controller, ClipId, DeviceId, TrackId, TrackId) {
        let mut c = offline_controller();
        c.new_project();
        let midi = c.add_track(NewTrack::Midi(None), None).unwrap();
        let clip = c.insert_timeline_midi_clip(midi, 0.0, 3_840.0).unwrap();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let other = c.add_track(NewTrack::Audio, None).unwrap();
        let eq = c
            .insert_device(
                ChannelTarget::Track(audio),
                None,
                &crate::controller::DeviceChoice::Builtin(sounder_model::DeviceKind::Eq),
            )
            .unwrap();
        c.set_project_file(None);
        assert!(!c.is_dirty());
        (c, clip, eq, audio, other)
    }

    /// Phase 83: the worker threads make the texts. The check gives "changed"
    /// at once and the true answer when the worker ends, and the autosave
    /// lands in the file without a wait of the window.
    #[test]
    fn the_texts_of_the_check_and_the_autosave_come_from_a_worker() {
        let dir = std::env::temp_dir().join(format!("sounder-test-texts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut c, ..) = saved_edit_project();
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        let autosave = project_io::autosave_path(Some(&path));
        c.file.texts.inline = false;
        let settle = |c: &mut Controller| {
            for _ in 0..2_000 {
                let dirty = c.is_dirty();
                if c.file.texts.dirty.is_none() {
                    return dirty;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            panic!("the worker does not end");
        };
        assert!(!c.is_dirty());
        c.add_track(NewTrack::Audio, None).unwrap();
        assert!(c.is_dirty(), "a new key is a change until the worker ends");
        assert!(settle(&mut c));
        // An undo back to the saved text: the worker finds no change.
        c.undo().unwrap();
        assert!(!settle(&mut c));
        // The autosave of a change: the worker writes the file.
        c.add_track(NewTrack::Midi(None), None).unwrap();
        c.file.next_autosave = Instant::now();
        c.autosave_tick();
        c.finish_autosave_job();
        assert!(autosave.is_file());
        assert_eq!(
            *c.file.autosave_text,
            *fs::read_to_string(&autosave).unwrap()
        );
        // A save waits for a running autosave, and a clean stop removes the file.
        c.file.next_autosave = Instant::now();
        c.autosave_tick();
        c.save_project(None).unwrap();
        assert!(c.file.texts.autosave.is_none());
        c.remove_autosave_at_stop();
        assert!(!autosave.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Phase 83: the project opens at once and its audio comes later. A play,
    /// an edit and a save while the audio loads keep the clips of the file.
    #[test]
    fn a_play_an_edit_and_a_save_while_the_audio_loads_keep_the_clips() {
        let dir = std::env::temp_dir().join(format!("sounder-test-loading-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let demo = crate::demo::find_dir().expect("the source tree has the demo");
        let mut c = offline_controller();
        c.open_template(&demo.join(crate::demo::PROJECT_FILE), crate::demo::NAME)
            .unwrap();
        c.stop_autosave();
        c.start_waiting_imports(48_000);
        // Nothing waits for the audio: the clips are placeholders now.
        let placeholders = |c: &Controller| {
            c.project()
                .tracks()
                .iter()
                .flat_map(|track| &track.clips)
                .filter(|clip| match &clip.content {
                    TimelineContent::Audio(audio) => audio.clip.source.is_placeholder(),
                    TimelineContent::Midi(_) => false,
                })
                .count()
        };
        assert!(placeholders(&c) > 0, "the audio loads after the open");
        c.play();
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let early = c.save_project(Some(dir.join("early"))).unwrap();
        for _ in 0..5_000 {
            c.tick();
            if c.importer.pending() == 0 && placeholders(&c) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(placeholders(&c), 0, "all audio came");
        assert!(c.project().track(track).is_some());
        let late = c.save_project(Some(dir.join("late"))).unwrap();
        // The same folder gives the same relative paths: the two files have
        // the same clips, and the early save lost nothing of the file.
        assert_eq!(
            fs::read_to_string(&early).unwrap(),
            fs::read_to_string(&late).unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Phase 194: the file keeps the notes and the names of the last edits. An open and a
    /// save without an edit change nothing, and a recovered autosave has the notes.
    #[test]
    fn the_notes_and_the_last_edits_go_through_the_files() {
        let dir = std::env::temp_dir().join(format!("sounder-test-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = crate::controller::offline_controller();
        let track = c.add_track(NewTrack::Midi(None), None).unwrap();
        for bpm in [100.0, 101.0, 102.0, 103.0, 104.0] {
            c.set_tempo(bpm);
            c.rename_track(track, &format!("Bass {bpm}")).unwrap();
        }
        let place = c.note_place(Some(3840.0 * 32.0), Some(track));
        c.add_note("hat too loud", place).unwrap();
        let labels: Vec<String> = c.history.undo_labels().map(Into::into).collect();
        let labels: Vec<String> = labels.into_iter().rev().take(5).collect();
        assert_eq!(labels.len(), 5);
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        assert!(!c.is_dirty(), "the save has the names of the last edits");
        assert_eq!(c.last_edits().unwrap().names, labels);

        // A new note alone is a change. The file on the disk stays.
        c.add_note("a second idea", crate::controller::NotePlace::default())
            .unwrap();
        assert!(c.is_dirty());
        c.autosave_now();
        c.open_project(&path).unwrap();
        assert!(!c.is_dirty(), "an open is no change");
        assert_eq!(c.open_notes(), 1);
        let messages: Vec<String> = c.take_notices().into_iter().map(|n| n.text).collect();
        let told = messages
            .iter()
            .any(|m| m.starts_with("1 open note. Opened"));
        assert!(told, "{messages:?}");
        assert_eq!(
            c.note_place_text(c.place_of_note(c.notes()[0]), false),
            "bar 33 · Bass 104"
        );

        // A save without an edit keeps the names and their time.
        let old = sounder_model::LastEdits {
            time: 7,
            names: labels,
        };
        c.notes.replace_last_edits(Some(old.clone()));
        let last = Some(old);
        c.set_note_done(1, true).unwrap();
        c.save_project(None).unwrap();
        assert_eq!(c.last_edits(), last.as_ref());

        // A copy has the notes. A template has none.
        c.save_project(Some(dir.join("copy"))).unwrap();
        assert_eq!(c.notes().len(), 1);
        let (template, _) = c.template_document(&dir);
        assert!(template.notes.is_empty() && template.last_edits.is_none());

        // A recovery has the notes of the autosave.
        c.add_note("lost?", crate::controller::NotePlace::default())
            .unwrap();
        c.autosave_now();
        let autosave = project_io::autosave_path(c.project_path());
        let mut other = crate::controller::offline_controller();
        other.file.recovery = Some(autosave);
        other.recover().unwrap();
        let texts: Vec<&str> = other.notes().iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["lost?", "hat too loud"]);
        other.stop_autosave();
        c.new_default_project();
        assert!(c.notes().is_empty() && c.last_edits().is_none());
        c.stop_autosave();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D72: a stop by `SIGTERM` keeps the autosave of unsaved changes.
    #[test]
    fn a_stop_by_sigterm_keeps_the_autosave_of_unsaved_changes() {
        let dir = std::env::temp_dir().join(format!("sounder-test-sigterm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut c, ..) = saved_edit_project();
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        c.add_track(NewTrack::Audio, None).unwrap();
        c.autosave_now();
        let autosave = project_io::autosave_path(Some(&path));
        assert!(autosave.is_file());
        c.shutdown();
        assert!(autosave.is_file(), "the stop deleted the autosave");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_save_makes_a_version_that_opens_as_a_copy() {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-versions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut c, ..) = saved_edit_project();
        assert!(c.versions().is_empty());
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        let tracks = c.project().tracks().len();
        c.add_track(NewTrack::Audio, None).unwrap();
        c.save_project(None).unwrap();
        let versions = c.versions();
        assert_eq!(versions.len(), 2);
        assert!(
            versions
                .iter()
                .all(|v| v.starts_with(project_io::backups_dir(&path)))
        );
        // The older version has one track less. It opens without a file.
        c.open_version(&versions[1]).unwrap();
        assert_eq!(c.project().tracks().len(), tracks);
        assert_eq!(c.project_path(), None);
        assert!(
            c.project_name().starts_with("song ("),
            "{}",
            c.project_name()
        );
        assert!(path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_open_in_another_sounder_opens_as_a_copy_or_stays() {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut c, ..) = saved_edit_project();
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        c.set_open_elsewhere(path.clone(), 4_194_303);
        assert_eq!(c.open_elsewhere(), Some((path.as_path(), 4_194_303)));
        c.answer_open_elsewhere(true).unwrap();
        assert_eq!(c.open_elsewhere(), None);
        assert_eq!(c.project_path(), None);
        assert_eq!(c.project_name(), "song (copy)");
        c.open_project(&path).unwrap();
        c.set_open_elsewhere(path.clone(), 4_194_303);
        c.answer_open_elsewhere(false).unwrap();
        assert_eq!(c.project_path(), Some(path.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// D83: a project that another running Sounder has open asks the question
    /// also for File → Open, and this Sounder does not write or delete its autosave.
    #[cfg(target_os = "linux")]
    #[test]
    fn file_open_of_a_project_of_another_sounder_asks_and_keeps_its_autosave() {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-open-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (mut first, ..) = saved_edit_project();
        let path = first.save_project(Some(dir.join("song"))).unwrap();
        drop(first);
        // The other Sounder: a process with a "sounder" name that holds the lock.
        // A link, not a copy: a copy is open for writing while a parallel test
        // forks, and the spawn then fails with "text file busy".
        let other_bin = dir.join("sounder-other");
        std::os::unix::fs::symlink("/bin/sleep", &other_bin).unwrap();
        let mut other = std::process::Command::new(&other_bin)
            .arg("30")
            .spawn()
            .unwrap();
        // Until the exec, the child has the name of the test thread.
        let start = std::time::Instant::now();
        while !project_io::process_runs(other.id()) && start.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let autosave = project_io::autosave_path(Some(&path));
        std::fs::write(project_io::lock_path(&autosave), other.id().to_string()).unwrap();
        std::fs::write(&autosave, "the autosave of the other Sounder").unwrap();
        let (mut c, ..) = saved_edit_project();
        c.open_project(&path).unwrap();
        assert_eq!(c.open_elsewhere().map(|(_, pid)| pid), Some(other.id()));
        c.add_track(NewTrack::Audio, None).unwrap();
        c.autosave_now();
        c.shutdown();
        let text = std::fs::read_to_string(&autosave);
        let _ = other.kill();
        let _ = other.wait();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(text.unwrap(), "the autosave of the other Sounder");
    }

    #[test]
    fn a_version_that_cannot_be_written_does_not_stop_the_save() {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-noversion-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A file with the name of the backups folder: the folder cannot exist.
        std::fs::write(dir.join("song.sounder.backups"), "mine").unwrap();
        let (mut c, ..) = saved_edit_project();
        let path = c.save_project(Some(dir.join("song"))).unwrap();
        assert!(path.exists());
        assert_eq!(c.project_path(), Some(path.as_path()));
        assert!(c.versions().is_empty());
        assert_eq!(
            std::fs::read_to_string(dir.join("song.sounder.backups")).unwrap(),
            "mine"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_edit_of_a_clip_a_route_or_a_rack_is_unsaved() {
        use sounder_model::routing::{AudioInput, Tap};
        use sounder_model::{FULL_CHANCE, Note};

        type Edit = fn(&mut Controller, ClipId, DeviceId, TrackId, TrackId);
        let edits: [(&str, Edit); 6] = [
            ("rename", |c, clip, _, _, _| {
                c.rename_clip(ClipRef::Timeline(clip), "New name").unwrap();
            }),
            ("trim", |c, clip, _, _, _| {
                c.trim_clip_end(clip, 1_920.0).unwrap();
            }),
            ("loop", |c, clip, _, _, _| {
                c.set_clip_loop(clip, Some(7_680.0)).unwrap();
            }),
            ("notes", |c, clip, _, _, _| {
                let note = Note {
                    start: 0.0,
                    length: 480.0,
                    pitch: 60,
                    velocity: 100,
                    chance: FULL_CHANCE,
                    ..Default::default()
                };
                c.set_notes(ClipRef::Timeline(clip), vec![note], "Add note")
                    .unwrap();
            }),
            ("audio input", |c, _, _, audio, other| {
                let input = AudioInput {
                    track: other,
                    tap: Tap::PostFx,
                };
                c.set_audio_input(audio, Some(input)).unwrap();
            }),
            ("group into rack", |c, _, eq, _, _| {
                c.group_into_rack(eq).unwrap();
            }),
        ];
        for (name, edit) in edits {
            let (mut c, clip, eq, audio, other) = saved_edit_project();
            edit(&mut c, clip, eq, audio, other);
            assert_ne!(
                c.document_text().unwrap().as_str(),
                &*c.file.saved_text,
                "{name}"
            );
            assert!(c.is_dirty(), "{name} is not shown as unsaved");
        }
    }

    #[test]
    fn the_check_for_changes_makes_the_text_only_after_a_change() {
        let mut controller = offline_controller();
        controller.new_project();
        for _ in 0..100 {
            assert!(!controller.is_dirty());
        }
        assert_eq!(controller.file.text_checks, 0);
        controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.is_dirty());
        assert!(controller.is_dirty());
        assert_eq!(controller.file.text_checks, 1);
        // A drag of a value changes the project each frame: one compare in 500 ms.
        for _ in 0..50 {
            controller.set_crossfader(0.5);
            assert!(controller.is_dirty());
        }
        assert_eq!(controller.file.text_checks, 1);
        // An undo compares one time, then the result stays.
        controller.undo().unwrap();
        controller.undo().unwrap();
        assert!(!controller.is_dirty());
        assert!(!controller.is_dirty());
        assert_eq!(controller.file.text_checks, 2);
    }

    #[test]
    fn cancel_stops_a_long_export_without_a_file() {
        let mut controller = offline_controller();
        let dir = std::env::temp_dir().join(format!("sounder-test-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("long.wav");
        controller
            .start_export(ExportRequest {
                path: path.clone(),
                file_type: FileType::Wav,
                format: WavFormat::Int24,
                dither: false,
                range: ExportRange::Bars(1, 2000),
                tail_seconds: 0.0,
                content: ExportContent::default(),
                mp3: Default::default(),
                target: None,
            })
            .unwrap();
        controller.cancel_export();
        let start = Instant::now();
        while controller.export_progress().is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the export did not stop"
            );
            std::thread::sleep(Duration::from_millis(10));
            controller.tick();
        }
        let notices = controller.take_notices();
        assert!(
            notices
                .iter()
                .any(|n| n.kind == NoticeKind::Info && n.text == project_io::EXPORT_CANCELLED),
            "{notices:?}"
        );
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Read an exported file at 48 kHz and give its loudness and its frame count.
    fn file_loudness(path: &Path) -> (sounder_engine::Loudness, usize) {
        let options = ImportOptions {
            sample_rate: 48_000,
            cache_dir: std::env::temp_dir(),
            stream_threshold: u64::MAX,
        };
        let audio = sounder_io::import::import_audio_file(path, &options).unwrap();
        let sounder_io::import::ImportedSource::Memory(buffer) = audio.source else {
            panic!("the file is not in memory");
        };
        let (left, right) = (buffer.channel(0).unwrap(), buffer.channel(1).unwrap());
        (
            sounder_dsp::loudness::LoudnessMeter::measure(left, right, 48_000.0),
            left.len(),
        )
    }

    #[test]
    fn an_mp3_export_has_the_length_and_the_loudness_of_the_wav_export() {
        let mut controller = offline_controller();
        let demo = crate::demo::find_dir()
            .unwrap()
            .join(crate::demo::PROJECT_FILE);
        controller.open_template(&demo, "Demo").unwrap();
        let dir = std::env::temp_dir().join(format!("sounder-test-mp3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut export = |file_type, content, last_bar, margin_db| {
            let request = ExportRequest {
                path: dir.join("mix"),
                file_type,
                format: WavFormat::Float32,
                dither: false,
                range: ExportRange::Bars(3, last_bar),
                tail_seconds: 0.5,
                content,
                mp3: crate::project_io::Mp3Options {
                    sample_rate: 48_000,
                    margin_db,
                    ..Default::default()
                },
                target: None,
            };
            controller.export_task(request, Arc::default())().unwrap()
        };
        let wav = export(FileType::Wav, ExportContent::Mix, 4, 1.0);
        let mp3 = export(FileType::Mp3, ExportContent::Mix, 4, 0.0);
        assert_eq!(mp3.files, [dir.join("mix.mp3")]);
        let (wav_loudness, wav_frames) = file_loudness(&wav.files[0]);
        let (mp3_loudness, mp3_frames) = file_loudness(&mp3.files[0]);
        // The gapless header gives the exact length of the range and the tail.
        assert_eq!(mp3_frames, wav_frames);
        let difference = mp3_loudness.integrated - wav_loudness.integrated;
        assert!(difference.abs() < 0.3, "{difference:.2} LU");
        assert!(mp3_loudness.true_peak < 0.0, "{mp3_loudness:?}");
        // D127: the answer gives the true peak of the decoded MP3, not of its input.
        let reported = mp3.loudness.unwrap();
        assert!((reported.true_peak - mp3_loudness.true_peak).abs() < 0.05);
        assert!(mp3.encoder_input.is_some());
        assert!(export_text(&mp3).contains("the decoded MP3"));
        // The margin does not change a WAV. It lowers the MP3 by its value (D118).
        assert_eq!(wav.encoder_input, None);
        let wav_reported = wav.loudness.unwrap().integrated;
        assert!((wav_reported - wav_loudness.integrated).abs() < 0.05);
        let lower = export(FileType::Mp3, ExportContent::Mix, 4, 1.5);
        let drop = reported.true_peak - lower.loudness.unwrap().true_peak;
        assert!((drop - 1.5).abs() < 0.3, "{drop:.2} dB");

        // Stems of one bar and the tail: 48 kHz, 120 BPM in the demo.
        let stems = export(FileType::Mp3, ExportContent::Stems, 3, 0.0);
        assert!(stems.files.len() > 1);
        for file in &stems.files {
            assert_eq!(file.extension().unwrap(), "mp3");
            assert_eq!(file_loudness(file).1, wav_frames / 2 + 12_000);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_mix_export_gives_its_loudness_and_true_peak() {
        let mut controller = offline_controller();
        let demo = crate::demo::find_dir()
            .unwrap()
            .join(crate::demo::PROJECT_FILE);
        controller.open_template(&demo, "Demo").unwrap();
        let dir =
            std::env::temp_dir().join(format!("sounder-test-loudness-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mix.wav");
        controller
            .start_export(ExportRequest {
                path: path.clone(),
                file_type: FileType::Wav,
                format: WavFormat::Int24,
                dither: false,
                range: ExportRange::Bars(3, 4),
                tail_seconds: 0.0,
                content: ExportContent::Mix,
                mp3: Default::default(),
                target: None,
            })
            .unwrap();
        let start = Instant::now();
        while controller.export_progress().is_some() {
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "the export did not end"
            );
            std::thread::sleep(Duration::from_millis(10));
            controller.tick();
        }
        let loudness = controller.last_export_loudness().unwrap();
        assert!((-40.0..0.0).contains(&loudness.integrated), "{loudness:?}");
        assert!((-30.0..=1.0).contains(&loudness.true_peak), "{loudness:?}");
        let notices = controller.take_notices();
        assert!(
            notices.iter().any(|n| n.text.contains("LUFS")),
            "{notices:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Give the byte ranges of the numbers with a decimal point outside the
    /// strings of a RON text.
    fn float_spans(text: &str) -> Vec<(usize, usize)> {
        let bytes = text.as_bytes();
        let mut spans = Vec::new();
        let mut in_string = false;
        let mut index = 0;
        while index < bytes.len() {
            let byte = bytes[index];
            if in_string {
                match byte {
                    b'\\' => index += 1,
                    b'"' => in_string = false,
                    _ => {}
                }
                index += 1;
                continue;
            }
            if byte == b'"' {
                in_string = true;
                index += 1;
                continue;
            }
            let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.';
            let starts =
                (byte.is_ascii_digit() || byte == b'-') && (index == 0 || !word(bytes[index - 1]));
            if !starts {
                index += 1;
                continue;
            }
            let mut end = index + usize::from(byte == b'-');
            let digits = |from: usize| (from..bytes.len()).find(|&i| !bytes[i].is_ascii_digit());
            let Some(point) = digits(end) else { break };
            end = point;
            if bytes[end] == b'.' && digits(end + 1).is_some_and(|after| after > end + 1) {
                end = digits(end + 1).unwrap_or(bytes.len());
                if end == bytes.len() || !word(bytes[end]) {
                    spans.push((index, end));
                }
            }
            index = end.max(index + 1);
        }
        spans
    }

    #[test]
    fn a_number_that_is_not_finite_refuses_the_file_with_its_line() {
        let text =
            std::fs::read_to_string(crate::demo::find_dir().unwrap().join("demo.sounder")).unwrap();
        let spans = float_spans(&text);
        assert!(spans.len() > 500, "{}", spans.len());
        for &(start, end) in &spans {
            let line =
                text[..start].lines().count().max(1) + usize::from(text[..start].ends_with('\n'));
            for value in ["NaN", "inf", "-inf"] {
                let damaged = format!("{}{value}{}", &text[..start], &text[end..]);
                match ProjectFile::from_text(&damaged) {
                    Err(ProjectFileError::NotFinite(at)) => assert_eq!(at, line, "{value}"),
                    other => panic!("{value} at line {line}: {:?}", other.err()),
                }
            }
        }
        // The demo itself has only finite numbers.
        ProjectFile::from_text(&text).unwrap();
    }

    #[test]
    fn a_tempo_that_is_not_finite_does_not_reach_the_engine() {
        let mut controller = offline_controller();
        controller.apply_tempo(f64::NAN);
        assert!(controller.settings().tempo.is_finite());
        controller.apply_tempo(f64::INFINITY);
        assert!(controller.settings().tempo.is_finite());
    }
}
