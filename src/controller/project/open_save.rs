//! Save, open, templates, a new project and the recovery after a crash.

use std::fs;
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_core::time::TimeSignature;
use sounder_engine::{Command, LoopRange};
use sounder_model::project_file::write_atomic;
use sounder_model::{LoadedProject, Project, ProjectFile, TransportFile};

use super::archive::id_of_path;
use super::audio_files::AudioFiles;
use super::{
    UNTITLED, new_id, project_name_of, project_of, read_project, read_project_text, transport_file,
};
use crate::controller::{Controller, ImportKind, NoticeKind};
use crate::program_folder;
use crate::project_io::{self, add_recent_project};

impl Controller {
    /// The autosave file to offer after a crash, or `None`.
    pub fn recovery(&self) -> Option<&Path> {
        self.file.recovery.as_deref()
    }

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
                program_folder::check_save(&path)?;
                path
            }
            None => self
                .file
                .path
                .clone()
                .ok_or("The project has no file. Give a path.")?,
        };
        self.keep_unreadable_file(&path)?;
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
        // The old autosave belongs to the state before this save.
        self.remove_autosave();
        self.set_project_file_with_text(Some(path.clone()), Some(text));
        self.archive_save();
        add_recent_project(&path);
        self.notice(NoticeKind::Info, format!("Saved {}.", path.display()));
        Ok(path)
    }

    /// Open a project file. A song in the folder of the installation opens as a copy without a
    /// file: an update removes this folder.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read or is not a correct project file.
    pub fn open_project(&mut self, path: &Path) -> Result<(), String> {
        if program_folder::is_installed(path) {
            let name = project_name_of(path);
            self.open_template(path, &name)?;
            self.notice(
                NoticeKind::Info,
                format!("{name} comes with Sounder and opened as a copy. A save asks for a place."),
            );
            return Ok(());
        }
        self.file.archive.broken = None;
        let (mut loaded, text) =
            read_project_text(path).map_err(|error| self.broken_file(path, error))?;
        loaded.id = loaded.id.or_else(|| Some(id_of_path(path)));
        self.apply_loaded(loaded);
        self.set_project_file(Some(path.to_owned()));
        self.archive_open(text);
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
        let mut loaded = read_project(path)?;
        // A new song: it does not belong to the versions of the template.
        loaded.id = None;
        self.apply_copy(loaded, name.to_owned());
        Ok(())
    }

    /// Put a loaded project in place of the current project as a project without a file.
    pub(super) fn apply_copy(&mut self, loaded: LoadedProject, name: String) {
        self.apply_loaded(loaded);
        self.set_project_file(None);
        self.file.name = name;
        self.archive_known();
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
    pub(super) fn template_document(&self, dir: &Path) -> (ProjectFile, Vec<String>) {
        let (mut file, warnings) = self.document(Some(dir));
        // The notes and the last edits are about this song, not about the next ones.
        file.id = None;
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
            id: None,
            project,
            added_scenes: 0,
            moved_files: 0,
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
        self.archive_known();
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
        self.file.archive.broken = None;
        let file = fs::read_to_string(&autosave)
            .map_err(|e| format!("Cannot read {}: {e}", autosave.display()))
            .and_then(|text| {
                ProjectFile::from_text(&text).map_err(|e| format!("{}: {e}", autosave.display()))
            })
            .map_err(|error| self.broken_autosave(&autosave, project.as_deref(), error))?;
        let base = project.as_deref().and_then(Path::parent);
        let mut loaded = project_of(file, base);
        loaded.id = loaded.id.or_else(|| project.as_deref().map(id_of_path));
        self.apply_loaded(loaded);
        let name = project
            .as_deref()
            .map_or_else(|| "Recovered".to_owned(), project_name_of);
        self.file.path = project;
        self.file.name = name;
        self.file.unsaved.forget_saved();
        self.file.archive.check_file = true;
        self.notice(
            NoticeKind::Info,
            format!("Recovered {}.", autosave.display()),
        );
        Ok(())
    }

    /// Delete the autosave file that [`Controller::recovery`] offers.
    pub fn discard_recovery(&mut self) {
        if let Some(autosave) = self.file.recovery.take() {
            self.archive_autosave(&autosave, project_of_autosave(&autosave));
            let _ = fs::remove_file(autosave);
        }
    }

    /// Put a loaded project in place of the current project and start the imports of its audio.
    pub(super) fn apply_loaded(&mut self, loaded: LoadedProject) {
        self.archive_close();
        let LoadedProject {
            id,
            project,
            added_scenes,
            moved_files,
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
        self.plugin_links.forget_project();
        self.clear_play_source();
        self.forget_bands();
        self.side_listening = None;
        self.forget_histories();
        self.analyzers.forget();
        self.project = project;
        self.check_compares();
        self.file.loads += 1;
        self.file.id = id.unwrap_or_else(new_id);
        self.history.clear();
        self.session.clear();
        self.record.clear();
        self.keys.clear();
        self.set_midi_map(&midi_map);
        self.set_key_map(&key_map);
        self.notes.load(notes, last_edits);
        self.automation.touches.clear();
        self.automation.moved.clear();
        self.file.audio = AudioFiles::default();
        self.apply_transport(&transport);
        self.rebuild_graph();
        if !self.routes_wait_for_ports() {
            self.check_route_ports();
        }
        self.tell_added_scenes(added_scenes);
        self.tell_moved_files(moved_files);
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

    /// Tell that the last `count` scenes are new: the file had clips after its last scene.
    fn tell_added_scenes(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        let first = self.project.scenes().len() - count;
        let name = self.project.scenes()[first].name.clone();
        self.notice(
            NoticeKind::Info,
            format!(
                "The project had clips without a scene. New scenes at the bottom keep them, \
                 from \"{name}\". The clips of a frozen track show after \"Back to MIDI\"."
            ),
        );
    }

    /// Tell that the project uses `count` files of this installation in place of an old one.
    fn tell_moved_files(&mut self, count: usize) {
        if count > 0 {
            self.notice(
                NoticeKind::Info,
                format!(
                    "Sounds of Sounder in an old folder are gone. The project uses the same \
                     sounds of this installation ({count}). Save the project to keep this."
                ),
            );
        }
    }

    /// Take the transport settings of a project file and go to the start.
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
}

/// Give the project file of an autosave file next to it, or `None` for the
/// autosave of a project without a file.
fn project_of_autosave(autosave: &Path) -> Option<PathBuf> {
    let text = autosave.to_string_lossy();
    text.strip_suffix(".autosave").map(PathBuf::from)
}
