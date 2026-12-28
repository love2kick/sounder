//! The render cache: a stem that did not change does not render again.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sounder_engine::EngineSettings;
use sounder_model::{Project, ProjectFile};

use super::Export;
use super::files::{folder, next_call, remove_old_files};
use super::request::request;
use crate::controller::{Controller, Exporter, transport_file};
use crate::project_io::{ExportContent, ExportProgress, ExportRange, ExportSummary, range_ticks};

/// The folder of the render cache in the agent folder.
const CACHE_FOLDER: &str = "Cache";

/// The most files in the render cache folder.
const MAX_CACHE_FILES: usize = 40;

/// The most bytes of the files in the render cache folder (1 GB).
const MAX_CACHE_BYTES: u64 = 1 << 30;

/// The most renders that the cache remembers.
const MAX_CACHE_ENTRIES: usize = 200;

/// The cache folders that this run of Sounder used.
static CACHE_FOLDERS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Give the render cache folder, without its oldest files: at most
/// [`MAX_CACHE_FILES`] files and [`MAX_CACHE_BYTES`] bytes. The first use in
/// a run removes the files of an earlier run: the cache lives for one run.
pub(in crate::mcp) fn cache_folder(c: &Controller) -> Result<PathBuf, String> {
    let dir = folder(c, CACHE_FOLDER)?;
    let mut used = CACHE_FOLDERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !used.contains(&dir) {
        trim_cache(&dir, 0, 0);
        used.push(dir.clone());
    }
    trim_cache(&dir, MAX_CACHE_FILES, MAX_CACHE_BYTES);
    Ok(dir)
}

/// Remove the render cache files of this run. Call it when Sounder exits.
pub fn clear_cache() {
    let used = CACHE_FOLDERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for dir in used.iter() {
        trim_cache(dir, 0, 0);
    }
}

/// Remove the oldest cache files of `dir` until at most `files` files with
/// at most `bytes` bytes stay.
pub(super) fn trim_cache(dir: &Path, files: usize, bytes: u64) {
    remove_old_files(dir, "cache-", ".wav", files);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut cached: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("cache-") && name.ends_with(".wav")
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    // The newest first: the files after the size limit go away.
    cached.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, len, path) in cached {
        total += len;
        if total > bytes
            && let Err(e) = std::fs::remove_file(&path)
        {
            tracing::warn!("Cannot remove the cache file {}: {e}", path.display());
        }
    }
}

/// Give an export of `project` that a later call reuses while the copy, the
/// range and the tail stay the same (see [`render_cached`]).
pub(in crate::mcp) fn cached_export(
    c: &Controller,
    dir: &Path,
    project: Project,
    settings: EngineSettings,
    range: ExportRange,
    tail: f64,
) -> Export {
    let (exporter, dir) = (c.exporter(), dir.to_path_buf());
    Box::new(move || render_cached(&exporter, &dir, &project, &settings, range, tail))
}

/// The renders of this run of Sounder: the key of a project copy with its
/// range and tail, and the result of its render.
static CACHE: Mutex<Vec<(u64, ExportSummary)>> = Mutex::new(Vec::new());

/// Render a project copy into the cache folder `dir`, or give the earlier
/// render of the same copy, range and tail if its file is still there. The
/// cache lives only while Sounder runs: a new build can sound different.
/// A copy with audio that is not in a file (a new recording) is not kept.
///
/// # Errors
///
/// Gives a message if the render fails.
pub(in crate::mcp) fn render_cached(
    exporter: &Exporter,
    dir: &Path,
    project: &Project,
    settings: &EngineSettings,
    range: ExportRange,
    tail: f64,
) -> Result<ExportSummary, String> {
    let lock = || {
        CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let (start, end) = range_ticks(project, settings, range);
    let key = cache_key(project, settings, (start, end, tail));
    let hit = key.and_then(|key| {
        lock()
            .iter()
            .find(|(k, summary)| *k == key && summary.files.iter().all(|f| f.is_file()))
            .map(|(_, summary)| summary.clone())
    });
    if let Some(summary) = hit {
        // A used file is new again for the clean-up of the oldest files.
        for file in &summary.files {
            let touched = std::fs::File::options()
                .append(true)
                .open(file)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
            if let Err(e) = touched {
                tracing::warn!("Cannot touch {}: {e}", file.display());
            }
        }
        return Ok(summary);
    }
    // The render goes to a file of its own first: a broken render never has
    // the name of a cache entry.
    let call = next_call();
    let part = dir.join(format!("cache-part-{call}.wav"));
    let request = request(part.clone(), range, tail, ExportContent::Mix);
    let mut summary = exporter.export(project, settings, &request, &ExportProgress::default())?;
    let Some(key) = key else {
        return Ok(summary);
    };
    let file = dir.join(format!("cache-{key:016x}.wav"));
    std::fs::rename(&part, &file).map_err(|e| format!("Cannot rename {}: {e}", part.display()))?;
    summary.files = vec![file];
    let mut cache = lock();
    cache.retain(|(k, _)| *k != key);
    cache.push((key, summary.clone()));
    if cache.len() > MAX_CACHE_ENTRIES {
        cache.remove(0);
    }
    Ok(summary)
}

/// Give the cache key of a project copy with its transport settings and its
/// range and tail, or `None` if the project file cannot hold the copy.
fn cache_key(project: &Project, settings: &EngineSettings, range: (f64, f64, f64)) -> Option<u64> {
    let (file, warnings) = ProjectFile::new(project, transport_file(settings), None);
    let text = file.to_text().ok().filter(|_| warnings.is_empty())?;
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    for value in [range.0, range.1, range.2] {
        value.to_bits().hash(&mut hasher);
    }
    Some(hasher.finish())
}

/// Run exports on a few threads at the same time. Give the results in the
/// order of the input.
pub(in crate::mcp) fn run_exports(
    exports: Vec<(String, Export)>,
) -> Vec<(String, Result<ExportSummary, String>)> {
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get() / 2)
        .clamp(1, 4);
    let queue = Mutex::new(exports.into_iter().enumerate().collect::<Vec<_>>());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            // The threads inherit the low priority of the agent thread.
            scope.spawn(|| {
                loop {
                    let job = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop();
                    let Some((index, (name, export))) = job else {
                        break;
                    };
                    let result = export();
                    results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((index, name, result));
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    results.sort_by_key(|(index, ..)| *index);
    results
        .into_iter()
        .map(|(_, name, result)| (name, result))
        .collect()
}
