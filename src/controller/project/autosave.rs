//! The autosave, its lock, and the project that another Sounder has open.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sounder_model::project_file::write_atomic;

use super::{TextMaker, project_name_of};
use crate::controller::Controller;
use crate::project_io::{self, AutosaveLock, autosave_path, lock_owner, process_runs};

/// The time between two checks for an autosave.
pub(super) const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);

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
pub(super) struct AutosaveJob {
    done: Receiver<AutosaveDone>,
}

impl Controller {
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

    /// Stop the autosave for a test: the autosave file of the user stays as it is.
    #[cfg(test)]
    pub(crate) fn stop_autosave(&mut self) {
        self.file.next_autosave = Instant::now() + Duration::from_secs(365 * 24 * 3600);
    }

    /// Start an autosave on a worker thread when the project changed, and
    /// take the result of the last one. `tick` calls this.
    pub(in crate::controller) fn autosave_tick(&mut self) {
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
    pub(super) fn finish_autosave_job(&mut self) {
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
    pub(in crate::controller) fn remove_autosave_at_stop(&mut self) {
        self.finish_autosave_job();
        if !self.file.keep_autosave {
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
