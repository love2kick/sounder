//! When the project goes into the archive (see [`crate::project_io::archive`]), and what the
//! window and the agents do with the versions.
//!
//! This thread only copies the project. The worker of the archive makes the text and writes it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_model::project_file::{FORMAT_VERSION, ProjectId, file_version};
use sounder_model::{ChannelTarget, ProjectFile};

use super::unsaved::DocumentKey;
use super::{project_name_of, read_project_text};
use crate::controller::{Controller, NoticeKind};
use crate::project_io::archive::{
    Archive, ArchiveWriter, Done, Facts, Listing, Order, Reason, Snapshot, TextMaker, Version,
    Which, read_version, unix_now,
};
use crate::project_io::{self, backups_dir, local_time_text};

/// The work with changes after which a version is due.
const WORK_TIME: Duration = Duration::from_secs(15 * 60);

/// The time between two looks for changes.
const LOOK_INTERVAL: Duration = Duration::from_secs(30);

/// Track deletes with a shorter time between them are one step.
const DELETE_PAUSE: Duration = Duration::from_secs(60);

/// The longest wait for the archive before a replace and at the end of the program.
const WRITE_TIME: Duration = Duration::from_secs(10);

/// The longest wait at a stop by the system, which kills a slow program. The autosave has the
/// changes then.
const STOP_WRITE_TIME: Duration = Duration::from_millis(1_500);

/// The bytes of a megabyte in the settings.
const MEGABYTE: u64 = 1_000_000;

/// A project file or an autosave that does not open.
#[derive(Debug, Clone)]
pub struct BrokenFile {
    /// The file. It stays as it is, or gets a name with "unreadable".
    pub file: PathBuf,
    /// Why it does not open.
    pub error: String,
    /// The newest version that opens, or `None`.
    pub copy: Option<Version>,
}

/// The archive in the controller.
pub(super) struct ArchiveState {
    archive: Archive,
    /// The worker, or `None` in the tests and in an export run: no version is written.
    writer: Option<ArchiveWriter>,
    /// The size limit in bytes.
    limit: u64,
    /// The folder with the copies of older Sounders before "Replace the arrangement".
    old_copies: PathBuf,
    /// The state of the project that the archive has or needs not.
    known: Option<DocumentKey>,
    /// The time of the first change after it, as far as the ticks saw it.
    changed: Option<Instant>,
    /// The time of the next look for changes.
    next_look: Instant,
    last_delete: Option<Instant>,
    /// Tells that the person knows of the error: it shows one time until a write works again.
    told: bool,
    /// The file that did not open, for the window.
    pub(super) broken: Option<BrokenFile>,
    /// Tells that the project file can be damaged: a recovery did not read it.
    pub(super) check_file: bool,
    /// Tells that the system stops the program.
    pub(super) system_stops: bool,
}

impl Default for ArchiveState {
    fn default() -> Self {
        Self {
            archive: Archive::new(project_io::archive_dir()),
            writer: None,
            limit: 0,
            old_copies: project_io::replace_copies_dir(),
            known: None,
            changed: None,
            next_look: Instant::now() + LOOK_INTERVAL,
            last_delete: None,
            told: false,
            broken: None,
            check_file: false,
            system_stops: false,
        }
    }
}

/// Give the ID of a project file without an ID: it comes from the absolute path.
pub(super) fn id_of_path(path: &Path) -> ProjectId {
    ProjectId::of_path(&std::path::absolute(path).unwrap_or_else(|_| path.to_owned()))
}

/// When the project goes into the archive.
impl Controller {
    /// Write versions of the projects from now on, at most `limit` megabytes for all. An export
    /// run and the tests do not call this.
    pub fn start_archive(&mut self, limit: u32) {
        let state = &mut self.file.archive;
        let writer = ArchiveWriter::new(state.archive.clone(), self.wake.clone(), false);
        state.writer = Some(writer);
        self.set_archive_limit(limit);
    }

    /// Set the size limit of the archive in megabytes. The next version applies it.
    pub fn set_archive_limit(&mut self, limit: u32) {
        self.file.archive.limit = u64::from(limit) * MEGABYTE;
    }

    /// Use the archive folder `dir` for a test. `worker` writes on a thread, as the program.
    #[cfg(test)]
    pub(crate) fn use_archive(&mut self, dir: &Path, worker: bool) {
        let state = &mut self.file.archive;
        state.archive = Archive::new(dir.join("archive"));
        state.old_copies = dir.join("autosave");
        let writer = ArchiveWriter::new(state.archive.clone(), self.wake.clone(), !worker);
        state.writer = Some(writer);
        self.set_archive_limit(500);
    }

    /// Make the work time of the changes end now, for a test.
    #[cfg(test)]
    pub(super) fn end_work_time(&mut self) {
        let state = &mut self.file.archive;
        state.next_look = Instant::now();
        if state.changed.is_some() {
            state.changed = Instant::now().checked_sub(WORK_TIME);
        }
    }

    /// Give the project to the archive for the reason `reason`.
    fn send_version(&mut self, reason: Reason) {
        if self.file.archive.writer.is_none() || self.is_new_song() {
            return;
        }
        let text = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        self.send_text(reason, text, None);
    }

    /// Give the project with the text of `text` to the archive (see [`Snapshot`]).
    fn send_text(&mut self, reason: Reason, text: TextMaker, same: Option<Arc<str>>) {
        let snapshot = self.snapshot(reason, None, text, same);
        let key = self.document_key();
        let state = &mut self.file.archive;
        if let Some(writer) = &mut state.writer {
            state.known = Some(key);
            state.changed = None;
            writer.send(Order::Write(snapshot));
        }
        self.poll_archive();
    }

    fn snapshot(
        &self,
        reason: Reason,
        name: Option<String>,
        text: TextMaker,
        same: Option<Arc<str>>,
    ) -> Snapshot {
        Snapshot {
            id: self.file.id,
            facts: Facts {
                time: unix_now(),
                reason,
                unsaved: false,
                name,
                project: self.file.name.clone(),
                file: self.file.path.clone(),
                tracks: self.saved_project().tracks().len(),
                tempo: self.settings.tempo,
            },
            text,
            saved: Arc::clone(self.file.unsaved.saved_text()),
            same,
            limit: self.file.archive.limit,
        }
    }

    /// Tell if the project has no file and nothing in it.
    fn is_new_song(&self) -> bool {
        let project = &self.project;
        let master = project.devices(ChannelTarget::Master);
        self.file.path.is_none()
            && project.tracks().is_empty()
            && project.returns().is_empty()
            && master.is_none_or(<[_]>::is_empty)
            && self.notes.for_file().0.is_empty()
    }

    /// Give the saved project to the archive.
    pub(super) fn archive_save(&mut self) {
        self.file.archive.check_file = false;
        let text = Arc::clone(self.file.unsaved.saved_text());
        self.send_text(Reason::Save, Box::new(move || Ok(text.to_string())), None);
    }

    /// Give the opened file with the text `text` to the archive, before the first change.
    pub(super) fn archive_open(&mut self, text: String) {
        self.file.archive.check_file = false;
        let old = file_version(&text).is_some_and(|version| version < FORMAT_VERSION);
        let reason = if old { Reason::OldFormat } else { Reason::Open };
        // A session without a change makes no second version, although the texts differ.
        let same = Arc::clone(self.file.unsaved.saved_text());
        self.send_text(reason, Box::new(move || Ok(text)), Some(same));
    }

    /// Give the project to the archive at its end: a close, or another project comes.
    pub(in crate::controller) fn archive_close(&mut self) {
        if self.file.archive.writer.is_none() {
            return;
        }
        if self.trying().is_none() {
            self.store_plugin_states();
        }
        self.send_version(Reason::Close);
    }

    /// Give the project to the archive before the delete of a track: one time for a series.
    pub(in crate::controller) fn archive_before_delete(&mut self) {
        let last = self.file.archive.last_delete.replace(Instant::now());
        if last.is_none_or(|last| last.elapsed() > DELETE_PAUSE) {
            self.send_version(Reason::BeforeDelete);
        }
    }

    /// Give the project to the archive before the first change of an agent task.
    pub fn archive_before_agent(&mut self) {
        self.send_version(Reason::BeforeAgent);
    }

    /// Write a version before "Replace the arrangement" and wait for it. Give its path, or `None`
    /// without an archive (a test).
    ///
    /// # Errors
    ///
    /// Gives a message if the version cannot be written.
    pub(in crate::controller) fn archive_before_replace(
        &mut self,
    ) -> Result<Option<PathBuf>, String> {
        self.store_plugin_states();
        self.write_and_wait(Reason::BeforeReplace, None)
    }

    /// Write a version with the name `name`. It stays until a person deletes it.
    ///
    /// # Errors
    ///
    /// Gives a message if the name is empty or the version cannot be written.
    pub fn name_version(&mut self, name: &str) -> Result<PathBuf, String> {
        if name.trim().is_empty() {
            return Err("Give the version a name.".to_owned());
        }
        if self.trying().is_none() {
            self.store_plugin_states();
        }
        self.write_and_wait(Reason::ByHand, Some(name.to_owned()))?
            .ok_or_else(|| "This run of Sounder writes no versions.".to_owned())
    }

    fn write_and_wait(
        &mut self,
        reason: Reason,
        name: Option<String>,
    ) -> Result<Option<PathBuf>, String> {
        let text = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let snapshot = self.snapshot(reason, name, text, None);
        let key = self.document_key();
        let state = &mut self.file.archive;
        let Some(writer) = &mut state.writer else {
            return Ok(None);
        };
        let version = writer.send_and_wait(Order::Write(snapshot), WRITE_TIME);
        let version = version.result?;
        state.known = Some(key);
        state.changed = None;
        state.told = false;
        Ok(version)
    }

    /// Give an autosave that the person does not want to the archive.
    pub(super) fn archive_autosave(&mut self, autosave: &Path, project: Option<PathBuf>) {
        let Ok(text) = fs::read_to_string(autosave) else {
            return;
        };
        let Ok(file) = ProjectFile::from_text(&text) else {
            return;
        };
        let state = &mut self.file.archive;
        let Some(writer) = &mut state.writer else {
            return;
        };
        let id = file.id.or_else(|| project.as_deref().map(id_of_path));
        writer.send(Order::Write(Snapshot {
            id: id.unwrap_or_else(super::new_id),
            facts: Facts {
                time: unix_now(),
                reason: Reason::Close,
                unsaved: true,
                name: None,
                project: (project.as_deref())
                    .map_or_else(|| super::UNTITLED.to_owned(), project_name_of),
                file: project,
                tracks: file.tracks.len(),
                tempo: file.transport.tempo,
            },
            text: Box::new(move || Ok(text)),
            saved: Arc::from(""),
            same: None,
            limit: state.limit,
        }));
    }

    /// Tell that the archive needs no version of the current state: a new project or a copy.
    pub(super) fn archive_known(&mut self) {
        self.file.archive.check_file = false;
        self.file.archive.known = Some(self.document_key());
        self.file.archive.changed = None;
    }

    /// Write a version after some minutes of work, and take the answers of the worker. `tick`
    /// calls this.
    pub(in crate::controller) fn archive_tick(&mut self) {
        self.poll_archive();
        if self.file.archive.writer.is_none() || Instant::now() < self.file.archive.next_look {
            return;
        }
        self.file.archive.next_look = Instant::now() + LOOK_INTERVAL;
        if self.file.archive.known.as_ref() == Some(&self.document_key()) {
            self.file.archive.changed = None;
            return;
        }
        let since = *self.file.archive.changed.get_or_insert_with(Instant::now);
        // A try is not a part of the project: the version waits for its end.
        if since.elapsed() >= WORK_TIME && self.trying().is_none() {
            self.store_plugin_states();
            self.send_version(Reason::Timer);
        }
    }

    /// Take the answers of the worker. An error shows one time.
    fn poll_archive(&mut self) {
        while let Some(done) = self
            .file
            .archive
            .writer
            .as_mut()
            .and_then(ArchiveWriter::poll)
        {
            self.take_answer(done);
        }
    }

    fn take_answer(&mut self, done: Done) {
        let Err(error) = done.result else {
            self.file.archive.told &= done.reason.is_none();
            return;
        };
        if done.reason.is_none() {
            self.notice(NoticeKind::Error, format!("The archive: {error}."));
            return;
        }
        // The next look tries again.
        self.file.archive.known = None;
        if !std::mem::replace(&mut self.file.archive.told, true) {
            self.notice(
                NoticeKind::Error,
                format!(
                    "Sounder cannot write a version of the project: {error}. A save of the \
                     project still works."
                ),
            );
        }
    }

    /// Wait at the end of the program until the versions are on the disk.
    pub(in crate::controller) fn finish_archive(&mut self) {
        let state = &mut self.file.archive;
        let Some(writer) = &mut state.writer else {
            return;
        };
        let limit = if state.system_stops {
            STOP_WRITE_TIME
        } else {
            WRITE_TIME
        };
        for done in writer.finish(limit) {
            if let Err(error) = done.result {
                tracing::warn!(error, "The archive");
            }
        }
        if writer.is_busy() {
            tracing::warn!("The archive did not finish the last version in time");
        }
    }
}

/// What the window, the console and the agents do with the versions.
impl Controller {
    /// The folder of the archive.
    pub fn archive_dir(&self) -> &Path {
        self.file.archive.archive.dir()
    }

    /// Tell if the archive has an order that is not done.
    pub fn is_archive_busy(&self) -> bool {
        (self.file.archive.writer.as_ref()).is_some_and(ArchiveWriter::is_busy)
    }

    /// Give the project of the versions that belong to this project.
    fn which(&self) -> Which {
        Which {
            id: self.file.id,
            file: self.file.path.clone(),
            name: self.file.name.clone(),
        }
    }

    /// Give the work that lists the versions of this project, or of `all` projects, the newest
    /// first. It reads files: the window runs it on another thread. `details` reads also the
    /// tracks and the tempo of the versions of older Sounders.
    pub fn version_lister(
        &self,
        all: bool,
        details: bool,
    ) -> impl FnOnce() -> Listing + Send + 'static {
        let which = (!all).then(|| self.which());
        self.lister(which, details)
    }

    fn lister(
        &self,
        which: Option<Which>,
        details: bool,
    ) -> impl FnOnce() -> Listing + Send + 'static {
        let archive = self.file.archive.archive.clone();
        let old_copies = self.file.archive.old_copies.clone();
        move || Listing {
            versions: archive.versions(which.as_ref(), &old_copies, details),
            archive_size: archive.size(),
        }
    }

    /// Give the versions of the project file `path`, or of this project (`None`), the newest
    /// first. The versions of older Sounders have no tracks and no tempo here.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be read.
    pub fn versions(&self, path: Option<&Path>) -> Result<Vec<Version>, String> {
        let which = match path {
            None => self.which(),
            Some(path) => {
                let file = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
                let bytes =
                    fs::read(&file).map_err(|e| format!("Cannot read {}: {e}", file.display()))?;
                // Also of a damaged file: its versions can help.
                let id = ProjectId::in_text(&String::from_utf8_lossy(&bytes));
                Which {
                    id: id.unwrap_or_else(|| id_of_path(&file)),
                    name: project_name_of(&file),
                    file: Some(file),
                }
            }
        };
        Ok(self.lister(Some(which), false)().versions)
    }

    /// Open a version as a copy: the project has no file after the load, so a save asks for a
    /// path. The project file and its versions do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the version cannot be read.
    pub fn open_version(&mut self, version: &Version) -> Result<(), String> {
        let path = &version.path;
        let folder = self.file.path.as_deref().and_then(Path::parent);
        let opened = read_version(path, folder)?;
        let mut loaded = opened.loaded;
        let of_this = (self.file.path.as_deref())
            .is_some_and(|file| path.parent() == Some(backups_dir(file).as_path()));
        // The copy goes on with the versions of its project.
        loaded.id = opened.id.or(of_this.then_some(self.file.id));
        let project = opened.project.unwrap_or_else(|| version.project());
        let time = local_time_text(version.time);
        self.apply_copy(loaded, format!("{project} ({time})"));
        self.notice(
            NoticeKind::Info,
            format!("Opened the version of {time} as a copy. A save asks for a place."),
        );
        Ok(())
    }

    /// Give a version of the archive a name, or take its name away with an empty text.
    pub fn rename_version(&mut self, version: &Path, name: &str) {
        self.order(Order::Rename(version.to_owned(), name.to_owned()));
    }

    /// Delete a version of the archive.
    pub fn delete_version(&mut self, version: &Path) {
        self.order(Order::Delete(version.to_owned()));
    }

    /// Delete all versions of all projects in the archive.
    pub fn empty_archive(&mut self) {
        self.order(Order::Empty);
    }

    fn order(&mut self, order: Order) {
        // A version that is gone must not count as the last state.
        self.file.archive.known = None;
        if let Some(writer) = &mut self.file.archive.writer {
            writer.send(order);
        }
        self.poll_archive();
    }
}

/// Files that do not open.
impl Controller {
    /// Take the file that did not open at the last open or recovery, for the window.
    pub fn take_broken_file(&mut self) -> Option<BrokenFile> {
        self.file.archive.broken.take()
    }

    /// Keep the project file `path` that does not open for the window. Give `error` with the
    /// time of the newest good copy. The file stays as it is.
    pub(super) fn broken_file(&mut self, path: &Path, error: String) -> String {
        if !path.is_file() {
            return error;
        }
        let bytes = fs::read(path).unwrap_or_default();
        let id = ProjectId::in_text(&String::from_utf8_lossy(&bytes));
        let file = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let id = id.unwrap_or_else(|| id_of_path(&file));
        self.broken(file.clone(), Some(&file), Some(id), error)
    }

    /// Put the autosave `autosave` that does not open aside: the next autosave does not write
    /// over it. Give `error` with the time of the newest good copy.
    pub(super) fn broken_autosave(
        &mut self,
        autosave: &Path,
        project: Option<&Path>,
        error: String,
    ) -> String {
        let bytes = fs::read(autosave).unwrap_or_default();
        let id = ProjectId::in_text(&String::from_utf8_lossy(&bytes));
        let kept = put_aside(autosave).unwrap_or_else(|_| autosave.to_owned());
        self.broken(kept, project, id.or(project.map(id_of_path)), error)
    }

    fn broken(
        &mut self,
        file: PathBuf,
        project: Option<&Path>,
        id: Option<ProjectId>,
        error: String,
    ) -> String {
        let copy = self.file.archive.archive.newest_good(project, id);
        let hint = copy.as_ref().map(|copy| {
            let time = local_time_text(copy.time);
            format!(" The newest good copy is of {time}: open it in File → \"Versions…\".")
        });
        let text = format!("{error}{}", hint.unwrap_or_default());
        self.file.archive.broken = Some(BrokenFile { file, error, copy });
        text
    }

    /// Put a file at `path` that does not open aside before a save writes over it.
    ///
    /// # Errors
    ///
    /// Gives a message if the file does not open and cannot get another name.
    pub(super) fn keep_unreadable_file(&mut self, path: &Path) -> Result<(), String> {
        let current = self.file.path.as_deref() == Some(path) && !self.file.archive.check_file;
        if current || !path.is_file() || read_project_text(path).is_ok() {
            return Ok(());
        }
        let kept = put_aside(path).map_err(|e| {
            format!(
                "{} does not open. It cannot move aside: {e}",
                path.display()
            )
        })?;
        self.notice(
            NoticeKind::Info,
            format!("The old file does not open. It is now {}.", kept.display()),
        );
        Ok(())
    }
}

/// Give the file `path` a free name with "unreadable" at its end. Give the new path.
fn put_aside(path: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let free = (1..).map(|n| match n {
        1 => path.with_file_name(format!("{name}.unreadable")),
        n => path.with_file_name(format!("{name}.unreadable-{n}")),
    });
    let mut free = free.filter(|path| !path.exists());
    let new = free.next().unwrap_or_else(|| path.to_owned());
    fs::rename(path, &new)?;
    Ok(new)
}
