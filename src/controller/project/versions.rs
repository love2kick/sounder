//! The versions of the project file and the copies before "Replace the arrangement".

use std::path::{Path, PathBuf};

use crate::controller::{Controller, NoticeKind};
use crate::project_io;

impl Controller {
    /// Write a version of the saved project into its backups folder. The
    /// version has absolute paths, so it opens from the backups folder. A
    /// failed write gives a notice: the save itself is done.
    pub(super) fn write_version(&mut self, path: &Path) {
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
    pub(in crate::controller) fn write_replace_copy(&mut self) -> Result<PathBuf, String> {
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
}
