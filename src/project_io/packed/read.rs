//! Opens a packed project. The file can come from anybody:
//!
//! - All names in it are checked before the first write: no name leaves the folder, no links,
//!   and only names that each system accepts.
//! - Only the project file and the audio files that it uses come out of it.
//! - The project can use only files in its own folder.
//! - The number of files and their size have a limit.
//! - The project gets its folder only when all files are complete.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};

use sounder_core::file_name;
use sounder_model::PROJECT_EXTENSION;
use sounder_model::project_file::{ProjectFile, ProjectId};
use zip::ZipArchive;

use super::facts::foreign_plugins;
use super::{CopyError, MAX_FILES, Meter, PACK_CANCELLED, Temporary, size_text};
use crate::project_io::export::ExportProgress;
use crate::random;

/// The size in bytes that the unpacked files of a small packed project can have.
const FREE_SIZE: u64 = 1_000_000_000;

/// The unpacked files can be larger than [`FREE_SIZE`] by the size of the packed file times this
/// factor. Audio does not get much smaller in a ZIP file, except silence.
const MAX_RATIO: u64 = 20;

/// The largest project file in bytes. It is in memory as a whole.
const MAX_TEXT: u64 = 256_000_000;

/// A project folder that came out of a packed project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unpacked {
    /// The project file.
    pub project: PathBuf,
    /// The number of audio files.
    pub files: usize,
    /// The names of the audio files that were missing when a person packed the project.
    pub missing: Vec<String>,
    /// The names of the plugins of other makers that the project needs.
    pub plugins: Vec<String>,
}

/// Unpack the packed project `path` into a new folder in `folder`. The new folder has the name
/// of the project, with a number if the name is not free: no file in `folder` changes.
///
/// # Errors
///
/// Gives a message if the file is no packed project, is damaged, is not safe or is too large, if
/// the folder cannot be written, or [`PACK_CANCELLED`]. Then no new folder is there.
pub fn unpack(path: &Path, folder: &Path, progress: &ExportProgress) -> Result<Unpacked, String> {
    let tell = |error: String| match error.as_str() {
        PACK_CANCELLED => error,
        _ => format!("Cannot open {}: {error}", path.display()),
    };
    let mut content = Content::open(path).map_err(tell)?;
    let mut project = content.project().map_err(tell)?;
    let name = project.name.clone();
    let target = free_folder(folder, &name)?;
    let (used, missing) = project.used_files(&content, &target).map_err(tell)?;
    // The copy is a project of its own: the ID can be of a project of this person.
    project.file.id = Some(ProjectId::new(random::unique_number()));
    let text = project.file.to_text().map_err(|e| tell(e.to_string()))?;

    let write = |e: std::io::Error| format!("Cannot write into {}: {e}", folder.display());
    let temporary = Temporary::beside(&target)?;
    fs::create_dir(temporary.path()).map_err(write)?;
    let total = used.iter().map(|used| used.size).sum();
    let mut meter = Meter::new(progress, total);
    for file in &used {
        let to = temporary.path().join(&file.path);
        content
            .extract(file, &to, &mut meter)
            .map_err(|error| match error {
                CopyError::Cancelled => PACK_CANCELLED.to_owned(),
                CopyError::Read(e) => tell(format!("{} is damaged: {e}", file.path.display())),
                CopyError::Write(e) => write(e),
            })?;
    }
    let file = format!("{name}.{PROJECT_EXTENSION}");
    File::create_new(temporary.path().join(&file))
        .and_then(|mut to| {
            to.write_all(text.as_bytes())?;
            to.sync_all()
        })
        .map_err(write)?;
    if target.exists() {
        return Err(format!("{} exists already.", target.display()));
    }
    temporary.rename(&target).map_err(write)?;
    Ok(Unpacked {
        project: target.join(file),
        files: used.len(),
        missing,
        plugins: project.plugins,
    })
}

/// Give a path in `folder` with the name `name` that does not exist: `Song`, `Song 2`.
fn free_folder(folder: &Path, name: &str) -> Result<PathBuf, String> {
    if !folder.is_dir() {
        return Err(format!("There is no folder {}.", folder.display()));
    }
    let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
    let mut number = 1;
    loop {
        let path = match number {
            1 => folder.join(name),
            number => folder.join(format!("{name} {number}")),
        };
        // A link to nowhere is in the way too.
        if fs::symlink_metadata(&path).is_err() {
            return Ok(path);
        }
        number += 1;
    }
}

/// A file in the packed project.
#[derive(Clone, Copy)]
struct Entry {
    index: usize,
    size: u64,
}

/// An audio file that the project uses.
struct Used {
    entry: usize,
    size: u64,
    /// The path in the project folder. It has only names.
    path: PathBuf,
}

/// The checked content of a packed project.
struct Content {
    zip: ZipArchive<BufReader<File>>,
    /// The files by their names. No folders.
    entries: HashMap<String, Entry>,
}

impl Content {
    /// Read the list of the files and check it.
    fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| e.to_string())?;
        let packed_size = file.metadata().map_err(|e| e.to_string())?.len();
        let mut zip = ZipArchive::new(BufReader::new(file)).map_err(|e| {
            format!("it is no packed project, or a part of the file is missing ({e})")
        })?;
        if zip.len() > MAX_FILES {
            let count = zip.len();
            return Err(format!("it has {count} files. The limit is {MAX_FILES}."));
        }
        if zip.has_duplicate_names() {
            return Err("two files in it have the same name.".to_owned());
        }
        let mut entries = HashMap::new();
        let mut seen = HashSet::new();
        for index in 0..zip.len() {
            let entry = zip.by_index_raw(index).map_err(|e| e.to_string())?;
            let name = entry.name().map_err(|e| e.to_string())?.into_owned();
            if entry.is_symlink() {
                return Err(format!("`{name}` in it is a link. This is not safe."));
            }
            check_name(name.strip_suffix('/').unwrap_or(&name))?;
            if !seen.insert(name.to_lowercase()) {
                return Err(format!(
                    "`{name}` and another file in it differ only in upper and lower case."
                ));
            }
            if entry.is_file() {
                let size = entry.size();
                entries.insert(name, Entry { index, size });
            }
        }
        let content = Self { zip, entries };
        content.check_size(packed_size)?;
        Ok(content)
    }

    /// Check the size that the files tell. [`Self::extract`] checks that it is true.
    fn check_size(&self, packed_size: u64) -> Result<(), String> {
        let sizes = self.entries.values().map(|entry| entry.size);
        let size = sizes.fold(0_u64, u64::saturating_add);
        let limit = packed_size
            .saturating_mul(MAX_RATIO)
            .saturating_add(FREE_SIZE);
        if size > limit {
            return Err(format!(
                "its files have {} unpacked. The limit for a file of this size is {}.",
                size_text(size),
                size_text(limit)
            ));
        }
        Ok(())
    }

    /// Find and read the project file: in the top folder, or in the one folder in it.
    fn project(&mut self) -> Result<PackedProject, String> {
        let mut found = self.entries.iter().filter(|(name, _)| {
            let path = Path::new(name);
            let is_project = path.extension().is_some_and(|e| e == PROJECT_EXTENSION);
            // A file such as `__MACOSX/._Song.sounder` has data of the system macOS.
            let hidden = path
                .file_name()
                .is_some_and(|n| n.as_encoded_bytes()[0] == b'.');
            is_project && !hidden && name.matches('/').count() <= 1
        });
        let (Some((name, entry)), None) = (found.next(), found.next()) else {
            return Err("it does not have one project file.".to_owned());
        };
        let (folder, file) = match name.rsplit_once('/') {
            Some((folder, file)) => (format!("{folder}/"), file),
            None => (String::new(), name.as_str()),
        };
        let stem = Path::new(file).file_stem().unwrap_or_default();
        let project = match file_name::safe(&stem.to_string_lossy(), '_') {
            empty if empty.is_empty() => "Project".to_owned(),
            name => name,
        };
        let entry = *entry;
        if entry.size > MAX_TEXT {
            return Err(format!("its project file has {}.", size_text(entry.size)));
        }
        let mut text = String::new();
        let reader = self.zip.by_index(entry.index).map_err(|e| e.to_string())?;
        reader
            .take(MAX_TEXT + 1)
            .read_to_string(&mut text)
            .map_err(|e| format!("its project file is damaged: {e}"))?;
        if text.len() as u64 != entry.size {
            return Err("its project file is damaged.".to_owned());
        }
        Ok(PackedProject {
            name: project,
            folder,
            file: ProjectFile::from_text(&text).map_err(|e| e.to_string())?,
            plugins: Vec::new(),
        })
    }

    /// Write the file `used` to the new file `to`.
    fn extract(&mut self, used: &Used, to: &Path, meter: &mut Meter) -> Result<(), CopyError> {
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder).map_err(CopyError::Write)?;
        }
        let mut out = File::create_new(to).map_err(CopyError::Write)?;
        let entry = self.zip.by_index(used.entry);
        let entry = entry.map_err(|e| CopyError::Read(e.into()))?;
        // One byte more than the file tells: a file that is larger does not fill the disk.
        let copied = meter.copy(&mut entry.take(used.size.saturating_add(1)), &mut out)?;
        if copied != used.size {
            let error = std::io::Error::other("its size is wrong");
            return Err(CopyError::Read(error));
        }
        out.sync_all().map_err(CopyError::Write)
    }
}

/// Check the name of a file in a packed project: folders and names that each system accepts, and
/// no way out of the folder.
fn check_name(name: &str) -> Result<(), String> {
    for part in name.split('/') {
        // The rules of Windows refuse `..`, `\`, the `:` of a drive and the names of devices.
        if part.is_empty() || part.ends_with('.') || file_name::check(part, true).is_err() {
            return Err(format!("the name `{name}` in it is not safe."));
        }
    }
    Ok(())
}

/// The project file of a packed project.
struct PackedProject {
    /// The name of the project, in a form for each system.
    name: String,
    /// The folder of the project file in the packed project, with a `/` at its end, or an empty text.
    folder: String,
    file: ProjectFile,
    plugins: Vec<String>,
}

impl PackedProject {
    /// Give the audio files that the project uses in the folder `target`, and the names of those
    /// that the packed project does not have.
    fn used_files(
        &mut self,
        content: &Content,
        target: &Path,
    ) -> Result<(Vec<Used>, Vec<String>), String> {
        let project = self.file.clone().into_project(Some(target)).project;
        self.plugins = foreign_plugins(&project);
        let (mut used, mut missing) = (Vec::new(), Vec::new());
        for file in project.files() {
            let path = inside(&file, target).ok_or_else(|| {
                format!(
                    "the project uses the file {} outside of its folder. This is not safe.",
                    file.display()
                )
            })?;
            let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
            let name = format!("{}{}", self.folder, parts.join("/"));
            match content.entries.get(&name) {
                Some(entry) => used.push(Used {
                    entry: entry.index,
                    size: entry.size,
                    path,
                }),
                None => missing.push(path.display().to_string()),
            }
        }
        Ok((used, missing))
    }
}

/// Give the path of `file` in the folder `folder`, or `None` if it is not in it.
fn inside(file: &Path, folder: &Path) -> Option<PathBuf> {
    let path = file.strip_prefix(folder).ok()?;
    let names = path.components().all(|c| matches!(c, Component::Normal(_)));
    (names && path.components().next().is_some()).then(|| path.to_owned())
}
