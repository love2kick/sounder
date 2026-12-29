//! The files of the archive: write, read, find and remove.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use flate2::bufread::GzDecoder;
use flate2::{Compression, GzBuilder};
use sounder_model::project_file::ProjectId;

use super::facts::{Facts, folder_name};
use crate::project_io::backups::{stamp, stamp_parts};

/// The end of the name of a version.
const ENDING: &str = ".sounder.gz";

/// The bytes of a file that one read takes for its header.
const HEADER_READ: usize = 1_024;

/// The age after which a file of a stopped write goes away: no write takes so long.
const LEFTOVER_AGE: Duration = Duration::from_secs(24 * 3_600);

/// The folder with the versions of all projects.
#[derive(Debug, Clone)]
pub struct Archive {
    dir: PathBuf,
}

/// A version file and what its header tells.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) path: PathBuf,
    /// `None`: the header is damaged.
    pub(super) facts: Option<Facts>,
    /// The size of the file in bytes.
    pub(super) size: u64,
}

impl Archive {
    /// Give the archive in the folder `dir`. The first write makes the folder.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Give the folders of all projects.
    pub(super) fn folders(&self) -> Vec<PathBuf> {
        let entries = fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let folders = entries.map(|entry| entry.path());
        folders
            .filter(|path| id_of_folder(path).is_some() && path.is_dir())
            .collect()
    }

    /// Give the folders of the project `id`: two Sounders with two names can make two.
    pub(super) fn folders_of(&self, id: ProjectId) -> Vec<PathBuf> {
        let mut folders = self.folders();
        folders.retain(|path| id_of_folder(path) == Some(id));
        folders.sort();
        folders
    }

    /// Give the versions of the project `id`, the newest first.
    pub(super) fn entries_of(&self, id: ProjectId) -> Vec<Entry> {
        entries_in(&self.folders_of(id))
    }

    /// Give the versions of all projects, the newest first.
    pub(super) fn all_entries(&self) -> Vec<Entry> {
        entries_in(&self.folders())
    }

    /// Write a version of the project `id` and compare it with `text`. Give its path.
    ///
    /// # Errors
    ///
    /// Gives an error if the folder or the file cannot be written, or does not read back.
    pub fn write(&self, id: ProjectId, facts: &Facts, text: &str) -> io::Result<PathBuf> {
        let folder = self.folders_of(id).into_iter().next();
        let folder = folder.unwrap_or_else(|| self.dir.join(folder_name(&facts.project, id)));
        fs::create_dir_all(&folder)?;
        let path = reserve(&folder, facts.time)?;
        write_checked(&path, facts, text).inspect_err(|_| {
            // Only the empty file that took the name.
            let _ = fs::remove_file(&path);
        })?;
        Ok(path)
    }

    /// Give the version `path` the name `name`, or take its name away (`None`).
    ///
    /// # Errors
    ///
    /// Gives an error if the file is not a good version of the archive or cannot be written.
    pub fn rename(&self, path: &Path, name: Option<String>) -> io::Result<()> {
        self.check(path)?;
        let (mut facts, text) = read_file(path)?;
        facts.name = name;
        write_checked(path, &facts, &text)
    }

    /// Delete the version `path`. A person asked for it.
    ///
    /// # Errors
    ///
    /// Gives an error if the file is not a version of the archive or cannot be removed.
    pub fn delete(&self, path: &Path) -> io::Result<()> {
        self.check(path)?;
        fs::remove_file(path)?;
        if let Some(folder) = path.parent() {
            // Only an empty folder goes away.
            let _ = fs::remove_dir(folder);
        }
        Ok(())
    }

    /// Delete all versions of all projects, also those with a name. Other files stay.
    ///
    /// # Errors
    ///
    /// Gives the first error. The other files go away.
    pub fn empty(&self) -> io::Result<()> {
        let mut result = Ok(());
        for folder in self.folders() {
            for (path, _) in version_files(&folder) {
                result = result.and(fs::remove_file(path));
            }
            let _ = fs::remove_dir(folder);
        }
        result
    }

    /// Remove what a stopped write left in `folder`: a temporary file, or an empty file that
    /// took a name.
    pub(super) fn remove_leftovers(&self, folder: &Path, now: SystemTime) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(data) = entry.metadata() else {
                continue;
            };
            let temporary = name.starts_with('.') && name.ends_with(".tmp");
            let empty = data.len() == 0 && is_version_name(&name);
            let age = data.modified().ok().map(|time| now.duration_since(time));
            let old = age.is_some_and(|age| age.is_ok_and(|age| age > LEFTOVER_AGE));
            if (temporary || empty) && old {
                let _ = fs::remove_file(path);
            }
        }
    }

    /// Check that `path` is a version in this archive.
    fn check(&self, path: &Path) -> io::Result<()> {
        let folder = path.parent().filter(|f| id_of_folder(f).is_some());
        let name = path.file_name().map(|n| n.to_string_lossy());
        if folder.and_then(Path::parent) == Some(self.dir.as_path())
            && name.is_some_and(|name| is_version_name(&name))
        {
            return Ok(());
        }
        let text = format!("{} is not a version of the archive", path.display());
        Err(io::Error::new(io::ErrorKind::InvalidInput, text))
    }
}

/// Give the ID at the end of the name of a project folder.
pub(super) fn id_of_folder(folder: &Path) -> Option<ProjectId> {
    let name = folder.file_name()?.to_str()?;
    ProjectId::parse(name.rsplit_once(' ')?.1)
}

/// Tell if a file name has the form of a version of the archive.
fn is_version_name(name: &str) -> bool {
    name.strip_suffix(ENDING).and_then(stamp_parts).is_some()
}

/// Give the version files in `folder` with their sizes. A file without content is not there
/// yet: another Sounder writes it.
pub(super) fn version_files(folder: &Path) -> Vec<(PathBuf, u64)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter(|entry| is_version_name(&entry.file_name().to_string_lossy()))
        .filter_map(|entry| Some((entry.path(), entry.metadata().ok()?.len())))
        .filter(|(_, size)| *size > 0)
        .collect()
}

/// Read the headers of the versions in `folders`. Give the newest first.
fn entries_in(folders: &[PathBuf]) -> Vec<Entry> {
    let files = folders.iter().flat_map(|folder| version_files(folder));
    let mut entries: Vec<Entry> = files
        .map(|(path, size)| Entry {
            facts: read_facts(&path),
            path,
            size,
        })
        .collect();
    entries.sort_by_cached_key(|entry| {
        let parts = stamp_of(&entry.path);
        std::cmp::Reverse((
            entry.facts.as_ref().map(|f| f.time).or(parts.map(|p| p.0)),
            parts,
        ))
    });
    entries
}

/// Give the time in the name of a version (seconds since 1970) and its number in the second.
pub(super) fn stamp_of(path: &Path) -> Option<(u64, u32)> {
    let name = path.file_name()?.to_str()?;
    stamp_parts(name.strip_suffix(ENDING).unwrap_or(name))
}

/// Make an empty file with a free name for the time `time`: two Sounders never share a name.
fn reserve(folder: &Path, time: u64) -> io::Result<PathBuf> {
    let mut number = 1;
    loop {
        let path = folder.join(format!("{}{ENDING}", stamp(time, number)));
        match File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Give the temporary file of a write to `path`.
pub(super) fn temporary(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{}.tmp", std::process::id()))
}

/// Write a version to `path`: into a temporary file, which must read back as `text`, then a
/// rename.
fn write_checked(path: &Path, facts: &Facts, text: &str) -> io::Result<()> {
    let temp = temporary(path);
    let result = (|| {
        let mut writer = GzBuilder::new()
            .mtime(u32::try_from(facts.time).unwrap_or(0))
            .comment(facts.to_text()?)
            .write(File::create(&temp)?, Compression::default());
        writer.write_all(text.as_bytes())?;
        writer.finish()?.sync_all()?;
        if read_file(&temp)?.1 != text {
            return Err(io::Error::other(
                "the file does not read back as it was written",
            ));
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Read only the header of a version.
fn read_facts(path: &Path) -> Option<Facts> {
    let file = BufReader::with_capacity(HEADER_READ, File::open(path).ok()?);
    Facts::parse(GzDecoder::new(file).header()?.comment()?)
}

/// Read a version of the archive and compare its checksum.
///
/// # Errors
///
/// Gives an error if the file cannot be read or is damaged.
pub(super) fn read_file(path: &Path) -> io::Result<(Facts, String)> {
    let mut reader = GzDecoder::new(BufReader::new(File::open(path)?));
    let mut text = String::new();
    // The end of the data has a checksum: `read_to_string` gives an error if it is wrong.
    reader.read_to_string(&mut text)?;
    let facts = reader
        .header()
        .and_then(|header| Facts::parse(header.comment()?));
    let facts = facts.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "the header of the version is damaged",
        )
    })?;
    Ok((facts, text))
}

/// Read the project text of a version: of the archive, or of an older Sounder.
///
/// # Errors
///
/// Gives an error if the file cannot be read or is damaged.
pub fn read_version_text(path: &Path) -> io::Result<String> {
    if path.extension().is_some_and(|e| e == "gz") {
        let mut text = String::new();
        // Also with a damaged header text: the project itself has its own checksum.
        GzDecoder::new(BufReader::new(File::open(path)?)).read_to_string(&mut text)?;
        return Ok(text);
    }
    fs::read_to_string(path)
}
