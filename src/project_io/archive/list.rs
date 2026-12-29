//! The list of the versions: of the archive and of older Sounders. Open and check a version.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sounder_model::project_file::ProjectId;
use sounder_model::{LoadedProject, ProjectFile};

use super::facts::{Facts, Reason};
use super::files::{
    Archive, Entry, id_of_folder, read_file, read_version_text, stamp_of, version_files,
};
use crate::program_folder;
use crate::project_io::backups::{backups, replace_copies, replace_copy_project};

/// Where a version is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// In the archive.
    Archive,
    /// In the folder `<project file>.backups`: an older Sounder wrote it at a save.
    OldSave,
    /// In the autosave folder: an older Sounder wrote it before "Replace the arrangement".
    OldReplace,
}

/// A version of a project.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// The file of the version.
    pub path: PathBuf,
    /// Where it is.
    pub source: Source,
    /// The time in seconds since 1970-01-01 (UTC).
    pub time: u64,
    /// The size of the file in bytes.
    pub size: u64,
    /// What the version tells about itself. `None`: its header is damaged, or it is a version
    /// of an older Sounder in a list without details.
    pub facts: Option<Facts>,
}

/// The project whose versions a list has.
#[derive(Debug, Clone)]
pub struct Which {
    /// The ID of the project.
    pub id: ProjectId,
    /// Its file, or `None`.
    pub file: Option<PathBuf>,
    /// Its name.
    pub name: String,
}

/// A list of versions and the size of the archive.
#[derive(Debug, Default)]
pub struct Listing {
    /// The versions, the newest first.
    pub versions: Vec<Version>,
    /// The size of all versions of all projects in the archive, in bytes.
    pub archive_size: u64,
}

/// A version that Sounder read.
pub struct Opened {
    /// The project.
    pub loaded: LoadedProject,
    /// The ID of its project, if the version tells it.
    pub id: Option<ProjectId>,
    /// The name of its project, if the version tells it.
    pub project: Option<String>,
}

/// What a full read of a version tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionCheck {
    /// The number of audio files that the version uses.
    pub files: usize,
    /// The audio files that are not there now.
    pub missing: Vec<PathBuf>,
}

impl Version {
    /// The name of the version for the console and for agents: the time in its file name.
    pub fn key(&self) -> String {
        version_key(&self.path)
    }

    /// The reason for people.
    pub fn reason(&self) -> String {
        match (self.source, &self.facts) {
            (Source::OldSave, _) => "Save (older Sounder)".to_owned(),
            (Source::OldReplace, _) => "Before Replace (older Sounder)".to_owned(),
            (Source::Archive, None) => "Damaged".to_owned(),
            (Source::Archive, Some(facts)) if facts.unsaved => "Close, not saved".to_owned(),
            (Source::Archive, Some(facts)) => facts.reason.label().to_owned(),
        }
    }

    /// The name that a person gave, or an empty text.
    pub fn name(&self) -> &str {
        let facts = self.facts.as_ref();
        facts.and_then(|f| f.name.as_deref()).unwrap_or_default()
    }

    /// The name of the project, or an empty text.
    pub fn project(&self) -> String {
        let old = || project_of_old(&self.path, self.source);
        self.facts.as_ref().map_or_else(old, |f| f.project.clone())
    }
}

impl Archive {
    /// Give the versions of the project `which`, or of all projects (`None`), the newest first.
    ///
    /// `replaces` is the folder of the copies that older Sounders wrote before "Replace the
    /// arrangement". `details` reads also the versions of older Sounders for their tracks and
    /// tempo: this can take a second.
    pub fn versions(&self, which: Option<&Which>, replaces: &Path, details: bool) -> Vec<Version> {
        let (entries, saves) = match which {
            Some(which) => {
                let saves = which.file.as_deref().map(backups).unwrap_or_default();
                (self.entries_of(which.id), saves)
            }
            None => (self.all_entries(), Vec::new()),
        };
        let replaced = replace_copies(replaces).into_iter().filter(|path| {
            let name = which.map(|which| which.name.as_str());
            name.is_none() || replace_copy_project(path).as_deref() == name
        });
        let old = (saves.into_iter().map(|path| (path, Source::OldSave)))
            .chain(replaced.map(|path| (path, Source::OldReplace)));
        let mut versions: Vec<Version> = entries.into_iter().map(version_of).collect();
        versions.extend(old.map(|(path, source)| old_version(path, source, details)));
        // A stable sort: versions of one second keep their order.
        versions.sort_by_key(|version| std::cmp::Reverse(version.time));
        versions
    }

    /// Give the size of all versions of all projects in bytes.
    pub fn size(&self) -> u64 {
        let folders = self.folders().into_iter();
        let files = folders.flat_map(|folder| version_files(&folder));
        files.map(|(_, size)| size).sum()
    }

    /// Give the newest version of the project file `file` that opens, or of a project without a
    /// file (`None`). The versions are those with the ID `id` or with the path of the file.
    pub fn newest_good(&self, file: Option<&Path>, id: Option<ProjectId>) -> Option<Version> {
        let of_file = |entry: &Entry| {
            let same_id = id.is_some() && entry.path.parent().and_then(id_of_folder) == id;
            same_id || entry.facts.as_ref().is_some_and(|f| f.is_of(file))
        };
        let entries = self.all_entries().into_iter().filter(of_file);
        let old = file.map(backups).unwrap_or_default().into_iter();
        let old = old.map(|path| old_version(path, Source::OldSave, false));
        let mut versions: Vec<Version> = entries.map(version_of).chain(old).collect();
        versions.sort_by_key(|version| std::cmp::Reverse(version.time));
        versions
            .into_iter()
            .find(|version| parse_version(&version.path).is_ok())
    }
}

/// Give the key of the version file `path` (see [`Version::key`]).
pub fn version_key(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let end = name.find(['.', ' ']).unwrap_or(name.len());
    name[..end].to_owned()
}

/// Find the version with the key `key` (see [`Version::key`]).
///
/// # Errors
///
/// Gives a message if no version or more than one version has the key.
pub fn find_version<'a>(versions: &'a [Version], key: &str) -> Result<&'a Version, String> {
    let mut found = versions.iter().filter(|version| version.key() == key);
    match (found.next(), found.next()) {
        (Some(version), None) => Ok(version),
        (None, _) => Err(format!(
            "There is no version `{key}`. List the versions first."
        )),
        (Some(_), Some(_)) => Err(format!(
            "More than one version has the time `{key}`. Open it in the window \"Versions\"."
        )),
    }
}

fn version_of(entry: Entry) -> Version {
    let stamp = stamp_of(&entry.path).map_or(0, |(time, _)| time);
    Version {
        time: entry.facts.as_ref().map_or(stamp, |facts| facts.time),
        path: entry.path,
        source: Source::Archive,
        size: entry.size,
        facts: entry.facts,
    }
}

/// Give a version of an older Sounder. `details` reads its tracks and its tempo.
fn old_version(path: PathBuf, source: Source, details: bool) -> Version {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let stamp = stamp_of(Path::new(name.split([' ', '.']).next().unwrap_or_default()));
    let time = stamp.map_or(0, |(time, _)| time);
    let file = details.then(|| parse_version(&path).ok()).flatten();
    let facts = file.map(|(file, _)| Facts {
        time,
        reason: Reason::Other,
        unsaved: false,
        name: None,
        project: project_of_old(&path, source),
        file: None,
        tracks: file.tracks.len(),
        tempo: file.transport.tempo,
    });
    Version {
        size: std::fs::metadata(&path).map_or(0, |data| data.len()),
        path,
        source,
        time,
        facts,
    }
}

/// Give the project name of a version of an older Sounder: the name of the folder
/// `<project file>.backups`, or the name in the file name.
fn project_of_old(path: &Path, source: Source) -> String {
    let folder = path.parent().and_then(Path::file_name);
    let folder = folder.unwrap_or_default().to_string_lossy();
    match source {
        Source::OldReplace => replace_copy_project(path).unwrap_or_default(),
        Source::OldSave => folder.trim_end_matches(".sounder.backups").to_owned(),
        Source::Archive => {
            let name = folder.rsplit_once(' ');
            name.map_or_else(String::new, |(name, _)| name.to_owned())
        }
    }
}

/// Read the version `path`. The relative paths of the audio files are in the folder of its
/// project file, or in `folder` if the old folder is gone: a person moved the project.
///
/// # Errors
///
/// Gives a message if the file cannot be read, is damaged or has a newer format.
pub fn read_version(path: &Path, folder: Option<&Path>) -> Result<Opened, String> {
    let (file, facts) = parse_version(path)?;
    let base = base_of(facts.as_ref(), folder);
    Ok(Opened {
        id: file.id.or_else(|| path.parent().and_then(id_of_folder)),
        project: facts.map(|f| f.project),
        loaded: file.into_project_with(base.as_deref(), &program_folder::present),
    })
}

/// Read the version `path` completely and look for its audio files (see [`read_version`]).
///
/// # Errors
///
/// Gives a message if the file cannot be read, is damaged or has a newer format.
pub fn check_version(path: &Path, folder: Option<&Path>) -> Result<VersionCheck, String> {
    let (file, facts) = parse_version(path)?;
    let base = base_of(facts.as_ref(), folder);
    let found = Mutex::new(Vec::new());
    file.into_project_with(base.as_deref(), &|file| {
        let file = program_folder::present(file);
        if let Ok(mut found) = found.lock()
            && !found.contains(&file)
        {
            found.push(file.clone());
        }
        file
    });
    let mut missing = found.into_inner().unwrap_or_default();
    let files = missing.len();
    missing.retain(|file| !file.exists());
    Ok(VersionCheck { files, missing })
}

fn parse_version(path: &Path) -> Result<(ProjectFile, Option<Facts>), String> {
    let tell = |error: String| format!("The version {} does not open: {error}", path.display());
    // A damaged header text does not stop the open: the project has its own checksum.
    let facts = read_file(path).ok().map(|(facts, _)| facts);
    let text = read_version_text(path).map_err(|e| tell(e.to_string()))?;
    let file = ProjectFile::from_text(&text).map_err(|e| tell(e.to_string()))?;
    Ok((file, facts))
}

/// Give the folder for the relative paths of a version.
fn base_of(facts: Option<&Facts>, folder: Option<&Path>) -> Option<PathBuf> {
    let old = facts.and_then(|facts| facts.file.as_deref()?.parent());
    old.filter(|old| old.is_dir())
        .or(folder)
        .or(old)
        .map(Path::to_owned)
}
