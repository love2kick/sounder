//! The autosave, its lock, and the project that another Sounder has open.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use sounder_model::project_file::write_atomic;

use super::archive::id_of_path;
use super::{TextMaker, project_name_of, read_project};
use crate::controller::Controller;
use crate::project_io::{AutosaveLock, autosave_path, lock_owner, process_runs};

/// The time between two checks for an autosave.
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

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

/// The autosave of the project: its text, its time and its owner.
pub(super) struct Autosave {
    /// The text of the last autosave.
    text: Arc<str>,
    /// The result of the autosave that a worker thread makes now.
    job: Option<Receiver<AutosaveDone>>,
    /// The time of the next autosave.
    next: Instant,
    /// Tells if the stop keeps the autosave: a stop by the system with unsaved
    /// changes wrote it for the recovery at the next start.
    keep: bool,
    /// The lock of the autosave that this Sounder writes, or `None`.
    lock: Option<AutosaveLock>,
    /// The project file and the process ID of another Sounder that has the
    /// project open, until the user answers the question.
    elsewhere: Option<(PathBuf, u32)>,
    /// Tells if the user chose "Open it here too": this Sounder then writes the
    /// autosave although another Sounder holds its lock.
    share: bool,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            text: Arc::from(""),
            job: None,
            next: Instant::now() + AUTOSAVE_INTERVAL,
            keep: false,
            lock: None,
            elsewhere: None,
            share: false,
        }
    }
}

impl Autosave {
    /// Take the text of a save or an open: an autosave with this text is not necessary.
    pub(super) fn set_text(&mut self, text: Arc<str>) {
        self.text = text;
    }

    /// Tell if this Sounder holds the lock of the file `autosave`.
    fn locks(&self, autosave: &Path) -> bool {
        (self.lock.as_ref()).is_some_and(|lock| lock.autosave() == autosave)
    }
}

/// What the tests see and set.
#[cfg(test)]
impl Autosave {
    /// Make the next tick write an autosave.
    pub(super) fn set_due(&mut self) {
        self.next = Instant::now();
    }

    /// The text of the last autosave.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Tell if a worker makes an autosave.
    pub(super) fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

impl Controller {
    /// The project file and the process ID of another Sounder that has the
    /// project open, or `None`. `main` sets it at the start.
    pub fn open_elsewhere(&self) -> Option<(&Path, u32)> {
        self.file
            .autosave
            .elsewhere
            .as_ref()
            .map(|(path, pid)| (path.as_path(), *pid))
    }

    /// Tell that another Sounder (process `pid`) has the project file `path` open.
    pub fn set_open_elsewhere(&mut self, path: PathBuf, pid: u32) {
        self.file.autosave.elsewhere = Some((path, pid));
    }

    /// Answer the question about a project that another Sounder has open:
    /// `copy` opens it as a copy without a file, else it stays open here too.
    ///
    /// # Errors
    ///
    /// Gives a message if the copy cannot be read.
    pub fn answer_open_elsewhere(&mut self, copy: bool) -> Result<(), String> {
        let Some((path, _)) = self.file.autosave.elsewhere.take() else {
            return Ok(());
        };
        if copy {
            let name = format!("{} (copy)", project_name_of(&path));
            let mut loaded = read_project(&path)?;
            loaded.id = loaded.id.or_else(|| Some(id_of_path(&path)));
            self.apply_copy(loaded, name);
        } else {
            self.file.autosave.share = true;
        }
        // The next autosave check takes the lock of the copy.
        Ok(())
    }

    /// Take the lock of the autosave of the current project, and give back
    /// the lock of another autosave. A lock that another running Sounder
    /// holds stays with it. `main` calls this at the start, the autosave
    /// check later.
    pub fn keep_autosave_lock(&mut self) {
        if self.file.autosave.elsewhere.is_some() {
            // Wait for the answer of the user.
            return;
        }
        let autosave = autosave_path(self.file.path.as_deref());
        if self.file.autosave.locks(&autosave) {
            return;
        }
        self.file.autosave.lock = None;
        if lock_owner(&autosave, process_runs).is_some() {
            return;
        }
        match AutosaveLock::take(&autosave) {
            Ok(lock) => self.file.autosave.lock = Some(lock),
            Err(error) => tracing::warn!(%error, "Cannot lock the autosave"),
        }
    }

    /// Follow a new project file: give back the lock of the old autosave, ask about another
    /// Sounder that has the project open, and take the lock of the new autosave.
    pub(super) fn follow_project_file(&mut self) {
        // Another running Sounder with this project: ask before both write one autosave (D83).
        self.file.autosave.share = false;
        let Some(path) = self.file.path.clone() else {
            // A project without a file waits for the next check: the tests do not lock the
            // autosave of the data folder of the user. The old project is free at once.
            if !self.file.autosave.locks(&autosave_path(None)) {
                self.file.autosave.lock = None;
            }
            return;
        };
        if let Some(pid) = lock_owner(&autosave_path(Some(&path)), process_runs) {
            self.file.autosave.elsewhere = Some((path, pid));
        }
        // The lock follows a Save As or an Open at once, not at the next check.
        self.keep_autosave_lock();
    }

    /// Tell if another running Sounder owns the autosave of the project: this
    /// Sounder then neither writes nor deletes it.
    fn autosave_of_other(&self) -> bool {
        let autosave = autosave_path(self.file.path.as_deref());
        if self.file.autosave.share || self.file.autosave.locks(&autosave) {
            return false;
        }
        self.file.autosave.elsewhere.is_some() || lock_owner(&autosave, process_runs).is_some()
    }

    /// Stop the autosave for a test: the autosave file of the user stays as it is.
    #[cfg(test)]
    pub(crate) fn stop_autosave(&mut self) {
        self.file.autosave.next = Instant::now() + Duration::from_secs(365 * 24 * 3600);
    }

    /// Let the next tick write an autosave, for a measuring test.
    #[cfg(test)]
    pub(crate) fn autosave_soon(&mut self) {
        self.file.autosave.set_due();
    }

    /// Start an autosave on a worker thread when the project changed, and
    /// take the result of the last one. `tick` calls this.
    pub(in crate::controller) fn autosave_tick(&mut self) {
        self.poll_autosave_job(false);
        if Instant::now() < self.file.autosave.next || self.file.autosave.job.is_some() {
            return;
        }
        self.file.autosave.next = Instant::now() + AUTOSAVE_INTERVAL;
        self.keep_autosave_lock();
        if self.autosave_of_other() {
            return;
        }
        if self.trying().is_none() {
            self.store_plugin_states();
        }
        let make = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let saved = Arc::clone(self.file.unsaved.saved_text());
        let last = Arc::clone(&self.file.autosave.text);
        let path = autosave_path(self.file.path.as_deref());
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        let work = move || {
            let _ = tx.send(write_autosave(make, &saved, &last, &path));
            wake.wake();
        };
        self.file.run_text_job(work);
        self.file.autosave.job = Some(rx);
        self.poll_autosave_job(false);
    }

    /// Take the result of the autosave on the worker thread. `wait` waits
    /// for it: a stop, a save and an open must not race with the write.
    fn poll_autosave_job(&mut self, wait: bool) {
        let Some(done) = &self.file.autosave.job else {
            return;
        };
        let done = if wait {
            done.recv().ok()
        } else {
            match done.try_recv() {
                Ok(done) => Some(done),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => None,
            }
        };
        self.file.autosave.job = None;
        match done {
            Some(AutosaveDone::Clean(text)) => {
                if *text != *self.file.autosave.text {
                    self.remove_autosave();
                    self.file.autosave.text = text;
                }
            }
            Some(AutosaveDone::Written(text)) => {
                tracing::debug!("Autosave");
                self.file.autosave.text = text;
            }
            Some(AutosaveDone::Failed(error)) => {
                tracing::warn!(%error, "Cannot write the autosave");
            }
            Some(AutosaveDone::Unchanged) | None => {}
        }
    }

    /// Wait for the autosave on the worker thread and take its result.
    pub(super) fn finish_autosave_job(&mut self) {
        self.poll_autosave_job(true);
    }

    /// Write the autosave now if the project has unsaved changes, else
    /// delete an old autosave. A stop by the system calls this.
    pub fn autosave_now(&mut self) {
        self.drop_try();
        self.finish_autosave_job();
        let inline = std::mem::replace(&mut self.file.inline_texts, true);
        self.file.autosave.next = Instant::now();
        self.autosave_tick();
        self.file.inline_texts = inline;
        self.file.autosave.keep = *self.file.autosave.text != **self.file.unsaved.saved_text();
        self.file.archive.system_stops = self.file.autosave.keep;
    }

    /// Delete the autosave file at a clean stop, unless [`Self::autosave_now`]
    /// wrote it for the recovery.
    pub(in crate::controller) fn remove_autosave_at_stop(&mut self) {
        self.finish_autosave_job();
        if !self.file.autosave.keep {
            self.remove_autosave();
        }
    }

    /// Delete the autosave file of the current project. A clean stop calls this.
    pub(in crate::controller) fn remove_autosave(&mut self) {
        if self.autosave_of_other() {
            return;
        }
        let _ = fs::remove_file(autosave_path(self.file.path.as_deref()));
    }
}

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
