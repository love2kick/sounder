//! The lock of an autosave and the recovery after a crash.

use std::fs;
use std::path::{Path, PathBuf};

use super::{autosave_path, modified};
use crate::process_mark::ProcessMark;

/// The end of the name of the lock file of an autosave.
const LOCK_SUFFIX: &str = ".lock";

/// Give the autosave file to offer after a crash, or `None`.
///
/// For a project file, the autosave file must be newer than the project file.
/// An autosave that another running Sounder writes is not a crash: it gives `None`.
pub fn recovery_candidate(project: Option<&Path>) -> Option<PathBuf> {
    recovery_with(project, process_runs)
}

/// Give the recovery of [`recovery_candidate`]. `runs` tells if the process of a
/// lock is a running Sounder.
pub(super) fn recovery_with(
    project: Option<&Path>,
    runs: impl Fn(&ProcessMark) -> bool,
) -> Option<PathBuf> {
    let autosave = autosave_path(project);
    if lock_owner(&autosave, runs).is_some() {
        return None;
    }
    let saved = modified(&autosave)?;
    match project {
        Some(path) if modified(path).is_some_and(|project| project >= saved) => None,
        _ => Some(autosave),
    }
}

/// Give the lock file of an autosave: `<autosave>.lock`. It holds the
/// [`ProcessMark`] of the Sounder that writes the autosave.
pub fn lock_path(autosave: &Path) -> PathBuf {
    let mut name = autosave.as_os_str().to_owned();
    name.push(LOCK_SUFFIX);
    PathBuf::from(name)
}

/// The lock of the autosave that this Sounder writes. The lock file goes
/// away with the lock. After a crash it stays, but its process does not run:
/// the next Sounder then offers the recovery.
#[derive(Debug)]
pub struct AutosaveLock {
    /// The autosave file of the lock.
    autosave: PathBuf,
}

impl AutosaveLock {
    /// Write the lock file of `autosave` with the ID of this process.
    ///
    /// # Errors
    ///
    /// Gives a message if the file cannot be written.
    pub fn take(autosave: &Path) -> Result<Self, String> {
        let path = lock_path(autosave);
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&path, ProcessMark::own().to_string()))
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok(Self {
            autosave: autosave.to_owned(),
        })
    }

    /// The autosave file of the lock.
    pub fn autosave(&self) -> &Path {
        &self.autosave
    }
}

impl Drop for AutosaveLock {
    fn drop(&mut self) {
        // Remove only our own lock: another Sounder can have taken it.
        let path = lock_path(&self.autosave);
        if read_lock(&path).is_some_and(|mark| mark.pid == std::process::id()) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Give the process ID of the other Sounder that writes `autosave`, or
/// `None` if no lock exists, the lock is ours, or its process does not run.
/// `runs` tells if the process of the lock is a running Sounder.
pub fn lock_owner(autosave: &Path, runs: impl Fn(&ProcessMark) -> bool) -> Option<u32> {
    read_lock(&lock_path(autosave))
        .filter(|mark| mark.pid != std::process::id() && runs(mark))
        .map(|mark| mark.pid)
}

/// Read the process of a lock file.
pub(super) fn read_lock(path: &Path) -> Option<ProcessMark> {
    ProcessMark::parse(&fs::read_to_string(path).ok()?)
}

/// Tell if the process of a lock file runs and is the Sounder that wrote it.
pub fn process_runs(mark: &ProcessMark) -> bool {
    mark.runs()
}
