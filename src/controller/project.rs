//! Project files in the controller: save, open, new, collect, relink,
//! autosave, recovery after a crash and the export.
//!
//! The controller compares the project file text of the current project with
//! the text of the last save. A difference means unsaved changes. Thus each
//! change of the model counts, and the controller needs no change flags.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use sounder_core::time::TimeSignature;
use sounder_engine::{Command, LoopRange};
use sounder_io::import::ImportOptions;
use sounder_model::{
    ClipModel, LoadedProject, Project, ProjectFile, SlotClip, TimelineContent, TransportFile,
    project_file::write_atomic,
};

use super::{Controller, ImportKind, NoticeKind};
use crate::project_io::{
    self, EXPORT_RATE, ExportProgress, ExportRequest, ExportSummary, add_recent_project,
    autosave_path,
};

/// The time between two checks for an autosave.
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

/// The shortest time between two checks for unsaved changes.
const DIRTY_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// The name of a project without a file.
const UNTITLED: &str = "Untitled";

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
    saved_text: String,
    /// The last result of the check for unsaved changes, and its time.
    dirty: (bool, Instant),
    /// The text of the last autosave.
    autosave_text: String,
    next_autosave: Instant,
    /// The audio files that a load did not find.
    missing: Vec<PathBuf>,
    /// The autosave file to offer after a crash.
    recovery: Option<PathBuf>,
    export: Option<ExportJob>,
    /// The audio files of an opened project that wait for a running output.
    waiting: Vec<(PathBuf, ImportKind)>,
}

impl Default for ProjectState {
    fn default() -> Self {
        Self {
            path: None,
            name: UNTITLED.to_owned(),
            saved_text: String::new(),
            dirty: (false, Instant::now()),
            autosave_text: String::new(),
            next_autosave: Instant::now() + AUTOSAVE_INTERVAL,
            missing: Vec::new(),
            recovery: None,
            export: None,
            waiting: Vec::new(),
        }
    }
}

impl Controller {
    // --- State for the views ---

    /// The project file, or `None` for a project without a file.
    pub fn project_path(&self) -> Option<&Path> {
        self.file.path.as_deref()
    }

    /// The project name for people.
    pub fn project_name(&self) -> &str {
        &self.file.name
    }

    /// Tell if the project has changes after the last save. The check runs at most every 500 ms.
    pub fn is_dirty(&mut self) -> bool {
        let (dirty, checked) = self.file.dirty;
        if checked.elapsed() < DIRTY_CHECK_INTERVAL {
            return dirty;
        }
        let dirty = self
            .document_text()
            .is_ok_and(|text| text != self.file.saved_text);
        self.file.dirty = (dirty, Instant::now());
        dirty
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
        let path = match path {
            Some(path) => project_io::with_project_extension(path),
            None => self
                .file
                .path
                .clone()
                .ok_or("The project has no file. Give a path.")?,
        };
        self.store_plugin_states();
        let (file, warnings) = self.document(path.parent());
        let text = file.to_text().map_err(|e| e.to_string())?;
        write_atomic(&path, &text).map_err(|e| format!("Cannot save {}: {e}", path.display()))?;
        for warning in warnings {
            self.notice(NoticeKind::Error, warning);
        }
        // The old autosave belongs to the state before this save.
        self.remove_autosave();
        self.set_project_file(Some(path.clone()));
        add_recent_project(&path);
        self.notice(NoticeKind::Info, format!("Saved {}.", path.display()));
        Ok(path)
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
        self.notice(NoticeKind::Info, format!("Opened {}.", path.display()));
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
        let path = project_io::template_path(name);
        let dir = project_io::templates_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
        self.store_plugin_states();
        let (file, warnings) = self.document(Some(&dir));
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

    /// Start a new project: from the template `Default` if it exists, else empty.
    pub fn new_default_project(&mut self) {
        if let Some(path) = project_io::default_template() {
            match self.new_from_template(&path) {
                Ok(()) => return,
                Err(message) => self.notice(NoticeKind::Error, message),
            }
        }
        self.new_project();
    }

    /// Start a new empty project. The audio device and the MIDI settings stay.
    pub fn new_project(&mut self) {
        let transport = transport_file(&sounder_engine::EngineSettings::default());
        self.apply_loaded(LoadedProject {
            project: Project::new(),
            transport,
            files: Vec::new(),
            samples: Vec::new(),
            midi_map: Vec::new(),
            key_map: Vec::new(),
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
        self.file.saved_text = String::new();
        self.file.dirty = (true, Instant::now());
        self.notice(
            NoticeKind::Info,
            format!("Recovered {}.", autosave.display()),
        );
        Ok(())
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
    pub fn export_task(
        &mut self,
        request: ExportRequest,
        progress: Arc<ExportProgress>,
    ) -> impl FnOnce() -> Result<ExportSummary, String> + Send + 'static {
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        // The export plugins start from the current plugin states.
        self.store_plugin_states();
        let project = self.project.clone();
        let plugins = self.plugins.catalog().clone();
        let settings = self.settings;
        let options = self.importer.options(rate);
        move || {
            project_io::export(
                &project, &settings, &request, rate, &plugins, &options, &progress,
            )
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
        (file, warnings)
    }

    /// Give the project file text with the paths for the current project file.
    fn document_text(&self) -> Result<String, String> {
        let base = self.file.path.as_deref().and_then(Path::parent);
        self.document(base).0.to_text().map_err(|e| e.to_string())
    }

    /// Set the project file and take the current project as the saved state.
    fn set_project_file(&mut self, path: Option<PathBuf>) {
        // An absolute path keeps the folder of the project when the working folder changes.
        // The agent path check also needs it (see `mcp::paths`).
        let path = path.map(|p| std::path::absolute(&p).unwrap_or(p));
        self.file.name = path
            .as_deref()
            .map_or_else(|| UNTITLED.to_owned(), project_name_of);
        self.file.path = path;
        // The text depends on the path: the paths of the audio files are relative to its folder.
        let text = self.document_text().unwrap_or_default();
        self.file.autosave_text = text.clone();
        self.file.saved_text = text;
        self.file.dirty = (false, Instant::now());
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
        } = loaded;
        if self.settings.playing {
            self.send(Command::Stop);
        }
        // Device and track IDs of the new project can be the same as in the old
        // project: the old plugin instances must not continue.
        self.plugins.retire_all();
        self.project = project;
        self.history.clear();
        self.session.clear();
        self.record.clear();
        self.set_midi_map(&midi_map);
        self.set_key_map(&key_map);
        self.automation.touches.clear();
        self.file.missing.clear();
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
    fn start_project_import(&mut self, file: PathBuf, kind: ImportKind) -> Result<(), String> {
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
    pub(super) fn start_waiting_imports(&mut self, rate: u32) {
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
                        changed = true;
                    }
                }
            }
        });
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

    /// Write the autosave file when the project changed. `tick` calls this.
    pub(super) fn autosave_tick(&mut self) {
        if Instant::now() < self.file.next_autosave {
            return;
        }
        self.file.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.store_plugin_states();
        let Ok(text) = self.document_text() else {
            return;
        };
        if text == self.file.saved_text {
            // No unsaved changes: an old autosave is not necessary.
            if text != self.file.autosave_text {
                self.remove_autosave();
                self.file.autosave_text = text;
            }
            return;
        }
        if text == self.file.autosave_text {
            return;
        }
        let path = autosave_path(self.file.path.as_deref());
        let result = path
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| write_atomic(&path, &text));
        match result {
            Ok(()) => {
                tracing::debug!(path = %path.display(), "Autosave");
                self.file.autosave_text = text;
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "Cannot write the autosave")
            }
        }
    }

    /// Delete the autosave file of the current project. A clean stop calls this.
    pub(super) fn remove_autosave(&mut self) {
        let _ = fs::remove_file(autosave_path(self.file.path.as_deref()));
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
        self.file.export = None;
        match result {
            Ok(summary) => {
                let files: Vec<String> = summary
                    .files
                    .iter()
                    .map(|f| f.display().to_string())
                    .collect();
                self.notice(
                    NoticeKind::Info,
                    format!(
                        "Exported {} ({:.1} s of audio, {:.0}x real time).",
                        files.join(", "),
                        summary.seconds,
                        summary.speed()
                    ),
                );
            }
            Err(message) if message == project_io::EXPORT_CANCELLED => {
                self.notice(NoticeKind::Info, message);
            }
            Err(message) => self.notice(NoticeKind::Error, message),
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
    use crate::controller::offline_controller;
    use crate::project_io::{ExportContent, ExportRange};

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
}
