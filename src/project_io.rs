//! Project files on disk: the data folder, autosave files, versions, recent
//! projects, templates, and the export of the mix, the stems and the session clips.
//!
//! The versions of all projects are in the [`archive`]. A packed project (`packed`) is one file
//! with a project and its audio files.
//!
//! The export renders a copy of the project with all audio in memory (see
//! [`memory::memory_project`]) through its own engine ([`sounder_engine::render_with`]),
//! with its own plugin instances.
//! It runs in a worker thread, never in the audio thread.
//!
//! Stems: one file for each track. A stem is a render of the project with
//! only that track: its effects, its sends and the return tracks that it
//! feeds. The master channel volume and pan apply, but the master effects and
//! the output limiter do not. Thus the stems add up to the mix when the
//! master chain is linear: no master effects and no limiting.

pub mod archive;
mod autosave_lock;
mod backups;
mod collect;
mod export;
mod export_jobs;
mod export_render;
mod export_request;
mod export_summary;
mod loudness;
mod memory;
mod packed;
mod times;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sounder_core::file_name;
use sounder_model::PROJECT_EXTENSION;

#[cfg(test)]
pub use autosave_lock::lock_path;
pub use autosave_lock::{AutosaveLock, lock_owner, process_runs, recovery_candidate};
pub use backups::{backups_dir, replace_copies_dir};
pub use collect::{copy_files, replace_files};
pub use export::{EXPORT_CANCELLED, EXPORT_RATE, ExportProgress, Exporter, export_threads};
pub(crate) use export_jobs::slot_content;
pub use export_jobs::{range_ticks, session_clips_ticks};
pub use export_request::{
    ExportContent, ExportRange, ExportRequest, MAX_MP3_MARGIN_DB, Mp3Options,
};
pub use export_summary::{ExportSummary, pad_mutes_text, silent_pads_warning};
pub use loudness::{LUFS_RANGE, LoudnessTarget, TRUE_PEAK_RANGE};
#[cfg(test)]
pub use memory::memory_project;
pub use packed::{
    PACK_CANCELLED, PACKED_EXTENSION, PackFacts, PackRequest, PackSource, Packed, Unpacked,
    has_packed_extension, pack, size_text, unpack,
};
pub use times::{last_work_text, local_time_text};

/// The file name extension of an autosave file, after the project extension.
const AUTOSAVE_SUFFIX: &str = ".autosave";

/// The name of the autosave file of a project without a file.
const UNTITLED_AUTOSAVE: &str = "untitled.sounder";

/// The name of the folder of the archive in the data folder.
const ARCHIVE_DIR: &str = "archive";

/// The largest number of recent projects.
const MAX_RECENT: usize = 8;

/// The name of the file with the recent projects in the data folder.
const RECENT_FILE: &str = "recent.txt";

/// Give the data folder of Sounder (see [`crate::settings::data_dir`]), or a
/// folder in the system temporary folder if the system gives no data folder.
pub fn data_dir() -> PathBuf {
    crate::settings::data_dir().unwrap_or_else(|| std::env::temp_dir().join("sounder"))
}

/// Give the folder of the archive: `archive` in the data folder.
pub fn archive_dir() -> PathBuf {
    data_dir().join(ARCHIVE_DIR)
}

/// Give the autosave file of a project: `<project file>.autosave` next to the
/// project file, or `autosave/untitled.sounder` in the data folder for a
/// project without a file.
pub fn autosave_path(project: Option<&Path>) -> PathBuf {
    match project {
        Some(path) => {
            let mut name = path.as_os_str().to_owned();
            name.push(AUTOSAVE_SUFFIX);
            PathBuf::from(name)
        }
        None => data_dir().join("autosave").join(UNTITLED_AUTOSAVE),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Give the path with the project extension. A path without an extension gets it.
pub fn with_project_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some_and(|e| e == PROJECT_EXTENSION) {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".");
        name.push(PROJECT_EXTENSION);
        PathBuf::from(name)
    }
}

/// The name of the template that a new project uses.
pub const DEFAULT_TEMPLATE: &str = "Default";

/// The name of the templates folder in the data folder.
const TEMPLATES_DIR: &str = "templates";

/// Give the templates folder: `templates` in the data folder.
pub fn templates_dir() -> PathBuf {
    data_dir().join(TEMPLATES_DIR)
}

/// Give the file of the template `name` in the templates folder. Characters
/// that are not allowed in file names become `_`.
pub fn template_path(name: &str) -> PathBuf {
    let name: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " -_".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = file_name::safe(&name, '_');
    let name = if name.is_empty() { "Template" } else { &name };
    templates_dir().join(format!("{name}.{PROJECT_EXTENSION}"))
}

/// Give the templates in the templates folder, sorted by name.
pub fn templates() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = fs::read_dir(templates_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == PROJECT_EXTENSION))
        .collect();
    list.sort();
    list
}

/// Give the default template if it exists.
pub fn default_template() -> Option<PathBuf> {
    Some(template_path(DEFAULT_TEMPLATE)).filter(|path| path.is_file())
}

/// Give the recent projects, the newest first. Files that do not exist are left out.
pub fn recent_projects() -> Vec<PathBuf> {
    fs::read_to_string(data_dir().join(RECENT_FILE))
        .unwrap_or_default()
        .lines()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .take(MAX_RECENT)
        .collect()
}

/// Put a project at the top of the recent projects. An error is not important: it only goes to the log.
pub fn add_recent_project(path: &Path) {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    let mut recent = recent_projects();
    recent.retain(|p| *p != path);
    recent.insert(0, path);
    recent.truncate(MAX_RECENT);
    let text: String = recent
        .iter()
        .map(|p| format!("{}\n", p.display()))
        .collect();
    let dir = data_dir();
    if let Err(error) =
        fs::create_dir_all(&dir).and_then(|()| fs::write(dir.join(RECENT_FILE), text))
    {
        tracing::warn!(%error, "Cannot write the list of recent projects");
    }
}

#[cfg(test)]
mod tests;
