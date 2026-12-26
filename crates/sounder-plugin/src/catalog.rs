//! The search for CLAP and VST3 plugins and the plugin catalog.
//!
//! A scan finds the `.clap` and `.vst3` files in the plugin folders (see
//! [`crate::folders`]) and reads the plugin descriptions of each file. A plugin can crash when it loads, so
//! [`Scanner::Isolated`] reads each file in a child process: a crash stops
//! only the child, and the file goes into the scan errors. A cache file keeps
//! the results: a file with the same size and modification time is not read
//! again.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use clack_host::prelude::PluginEntry;
use serde::{Deserialize, Serialize};
use sounder_model::PluginFormat;

use crate::folders::{FolderContent, FolderState, SearchFolder};
use crate::{PluginError, builtin, load_entry, vst3};

/// The command line flag that makes the program scan one file and stop. It
/// scans CLAP and VST3 files.
pub const SCAN_FLAG: &str = "--clap-scan";

/// The time between two checks of a child process.
const CHILD_POLL: Duration = Duration::from_millis(10);

/// The longest wait for the output of a child process that ended.
const OUTPUT_WAIT: Duration = Duration::from_secs(2);

/// The description of one plugin in a plugin file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInfo {
    /// The plugin ID.
    pub id: String,
    /// The name for people.
    pub name: String,
    /// The vendor name.
    pub vendor: String,
    /// The plugin version.
    pub version: String,
    /// The plugin file.
    pub path: PathBuf,
    /// The feature words, for example `instrument` or `audio-effect`. A
    /// VST3 plugin has its sub-categories in lower case.
    pub features: Vec<String>,
    /// The plugin format. Old cache files have CLAP plugins only.
    #[serde(default)]
    pub format: PluginFormat,
}

impl PluginInfo {
    /// Tell if the plugin is an instrument.
    pub fn is_instrument(&self) -> bool {
        self.features.iter().any(|f| f == "instrument")
    }
}

/// A plugin file that the scan could not read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanError {
    /// The plugin file.
    pub path: PathBuf,
    /// The reason.
    pub message: String,
}

/// The known plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    plugins: Vec<PluginInfo>,
    errors: Vec<ScanError>,
    duplicates: Vec<PathBuf>,
}

impl Catalog {
    /// Make a catalog from a list of plugins.
    pub fn from_plugins(plugins: Vec<PluginInfo>) -> Self {
        Self {
            plugins,
            ..Self::default()
        }
    }

    /// All plugins, sorted by name.
    pub fn plugins(&self) -> &[PluginInfo] {
        &self.plugins
    }

    /// The files that the scan could not read.
    pub fn errors(&self) -> &[ScanError] {
        &self.errors
    }

    /// The plugin files that Sounder does not use: their plugins are built-in plugins.
    pub fn duplicates(&self) -> &[PathBuf] {
        &self.duplicates
    }

    /// Find a plugin by its ID.
    pub fn find(&self, id: &str) -> Option<&PluginInfo> {
        self.plugins.iter().find(|p| p.id == id)
    }

    /// The plugins that are not instruments.
    pub fn effects(&self) -> impl Iterator<Item = &PluginInfo> {
        self.plugins.iter().filter(|p| !p.is_instrument())
    }

    /// The instruments.
    pub fn instruments(&self) -> impl Iterator<Item = &PluginInfo> {
        self.plugins.iter().filter(|p| p.is_instrument())
    }
}

/// How a scan reads a plugin file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scanner {
    /// In this process. A crash of the plugin stops Sounder: use it for tests only.
    InProcess,
    /// In a child process: `program --clap-scan <file>`.
    Isolated {
        /// The program to start, normally the Sounder program itself.
        program: PathBuf,
        /// The longest time for one file.
        timeout: Duration,
    },
}

/// Read the plugin descriptions of one file in this process.
///
/// # Errors
///
/// Gives an error if the file does not load or has no plugin factory.
pub fn scan_file(path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    if vst3::is_vst3(path) {
        return vst3::scan_module(path);
    }
    describe_entry(&load_entry(path)?, path)
}

/// Read the plugin descriptions of a loaded entry. `path` is the file of the entry.
///
/// # Errors
///
/// Gives an error if the entry has no plugin factory.
pub fn describe_entry(entry: &PluginEntry, path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    let factory = entry
        .get_plugin_factory()
        .ok_or_else(|| PluginError::Load("the file has no plugin factory".into()))?;
    let text = |value: Option<&std::ffi::CStr>| {
        value.map_or_else(String::new, |v| v.to_string_lossy().into_owned())
    };
    let plugins = factory
        .plugin_descriptors()
        .filter_map(|descriptor| {
            let id = descriptor.id()?.to_string_lossy().into_owned();
            Some(PluginInfo {
                name: text(descriptor.name()).trim().to_owned(),
                vendor: text(descriptor.vendor()),
                version: text(descriptor.version()),
                features: descriptor
                    .features()
                    .map(|f| f.to_string_lossy().into_owned())
                    .collect(),
                path: path.to_owned(),
                id,
                format: PluginFormat::Clap,
            })
        })
        .collect();
    Ok(plugins)
}

/// Give the descriptions of the built-in plugins. A plugin that fails is logged and left out.
fn builtin_plugins() -> Vec<PluginInfo> {
    builtin::plugins()
        .iter()
        .filter_map(|plugin| {
            let path = plugin.path();
            let described = load_entry(path).and_then(|entry| describe_entry(&entry, path));
            described
                .inspect_err(|error| tracing::error!(%error, "A built-in plugin did not load"))
                .ok()
        })
        .flatten()
        .collect()
}

/// Scan one file and give the result as text for the parent process.
///
/// The program calls this for [`SCAN_FLAG`] and writes the text to its output.
pub fn scan_output(path: &Path) -> String {
    let result = scan_file(path).map_err(|e| e.to_string());
    ron::to_string(&result).unwrap_or_else(|e| format!("Err(\"{e}\")"))
}

/// One file in the scan cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct CacheEntry {
    path: PathBuf,
    /// The modification time in nanoseconds since 1970.
    modified: u64,
    size: u64,
    result: Result<Vec<PluginInfo>, String>,
}

/// The progress of a scan: the file that the scan reads now.
#[derive(Debug, Clone, Copy)]
pub struct ScanProgress<'a> {
    /// The number of files before this file.
    pub done: usize,
    /// The number of plugin files in the folders.
    pub total: usize,
    /// The file that the scan reads now.
    pub path: &'a Path,
}

/// What a scan reads and how.
pub struct ScanRequest<'a> {
    /// The folders to search.
    pub folders: &'a [SearchFolder],
    /// How the scan reads a file.
    pub scanner: &'a Scanner,
    /// The cache file: a file with the same size and modification time as in
    /// the cache is not read again. The cache file gets the new results.
    pub cache: Option<&'a Path>,
    /// Tells for a file that the scan reads it again and ignores the cache.
    pub rescan: &'a dyn Fn(&Path) -> bool,
    /// Stops the scan when it becomes `true`.
    pub cancel: &'a AtomicBool,
}

/// What a scan found in one folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderReport {
    /// The folder.
    pub folder: SearchFolder,
    /// Tells if the scan read the folder.
    pub state: FolderState,
    /// The number of plugin files that the folder gives.
    pub files: usize,
    /// The number of plugin files of the other format, which the folder does not give.
    pub other: usize,
    /// The number of files with the VST2 extension outside the bundles.
    pub vst2: usize,
    /// The number of plugins in the catalog that come from the folder.
    pub plugins: usize,
    /// The number of plugins that Sounder does not use from this folder:
    /// another file has the same plugin, or the plugin is built in.
    pub duplicates: usize,
    /// The number of files that did not load.
    pub failed: usize,
}

/// The result of a scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanResult {
    /// The plugins of all folders and the built-in plugins.
    pub catalog: Catalog,
    /// One report for each folder of the request, in its order.
    pub folders: Vec<FolderReport>,
}

/// Scan `folders` for the files of both formats.
///
/// With `cache`, a file with the same size and modification time as in the
/// cache is not read again. `rescan` ignores the cache. The cache file gets
/// the new results.
pub fn scan(folders: &[PathBuf], scanner: &Scanner, cache: Option<&Path>, rescan: bool) -> Catalog {
    let folders: Vec<_> = folders
        .iter()
        .map(|path| SearchFolder::standard(path.clone(), PluginFormat::Clap))
        .collect();
    let request = ScanRequest {
        folders: &folders,
        scanner,
        cache,
        rescan: &|_| rescan,
        cancel: &AtomicBool::new(false),
    };
    scan_with(&request, &mut |_| {})
        .map(|result| result.catalog)
        .unwrap_or_default()
}

/// Run the scan `request` and tell `progress` about each file before it is read.
///
/// Gives `None` if the request was cancelled. The cache then keeps the files
/// that the scan read.
pub fn scan_with(
    request: &ScanRequest<'_>,
    progress: &mut dyn FnMut(ScanProgress<'_>),
) -> Option<ScanResult> {
    let old = read_cache(request.cache);
    let contents: Vec<FolderContent> = request
        .folders
        .iter()
        .map(|folder| folder.search(request.cancel))
        .collect::<Option<_>>()?;
    let mut files: Vec<&PathBuf> = contents.iter().flat_map(|c| &c.files).collect();
    files.sort();
    files.dedup();
    let mut entries = Vec::new();
    for (done, path) in files.iter().enumerate() {
        progress(ScanProgress {
            done,
            total: files.len(),
            path,
        });
        let entry = scan_entry(path, request, &old);
        if request.cancel.load(Ordering::Relaxed) {
            // The next scan goes on with the files that this scan read.
            let unread = old
                .into_iter()
                .filter(|e| !entries.iter().any(|new: &CacheEntry| new.path == e.path));
            let unread: Vec<_> = unread.collect();
            entries.extend(unread);
            write_cache(request.cache, &entries);
            return None;
        }
        entries.push(entry);
    }
    write_cache(request.cache, &entries);
    Some(scan_result(request.folders, contents, entries))
}

/// Give the scan result of the file `path`: from the cache entries `old`, or a new one.
fn scan_entry(path: &Path, request: &ScanRequest<'_>, old: &[CacheEntry]) -> CacheEntry {
    let (modified, size) = file_stamp(path);
    let cached = old
        .iter()
        .find(|e| e.path == path && e.modified == modified && e.size == size)
        .filter(|_| !(request.rescan)(path));
    let result = match (cached, request.scanner) {
        (Some(entry), _) => entry.result.clone(),
        (None, Scanner::InProcess) => scan_file(path).map_err(|e| e.to_string()),
        (None, Scanner::Isolated { program, timeout }) => {
            scan_isolated(program, path, *timeout, request.cancel)
        }
    };
    CacheEntry {
        path: path.to_owned(),
        modified,
        size,
        result,
    }
}

/// Make the catalog of `entries` and the reports of `folders` with their `contents`.
fn scan_result(
    folders: &[SearchFolder],
    contents: Vec<FolderContent>,
    entries: Vec<CacheEntry>,
) -> ScanResult {
    // The number of plugins in each file, or `None` for a file that failed.
    let found: HashMap<PathBuf, Option<usize>> = entries
        .iter()
        .map(|e| (e.path.clone(), e.result.as_ref().ok().map(Vec::len)))
        .collect();
    let catalog = build_catalog(entries);
    let mut used: HashMap<&Path, usize> = HashMap::new();
    for plugin in &catalog.plugins {
        *used.entry(&plugin.path).or_default() += 1;
    }
    let folders = folders
        .iter()
        .zip(contents)
        .map(|(folder, content)| {
            let counts = |file| found.get(file).copied().flatten();
            let all: usize = content.files.iter().filter_map(counts).sum();
            let plugins = content
                .files
                .iter()
                .filter_map(|file| used.get(file.as_path()))
                .sum();
            FolderReport {
                folder: folder.clone(),
                plugins,
                duplicates: all.saturating_sub(plugins),
                failed: content
                    .files
                    .iter()
                    .filter(|f| counts(*f).is_none())
                    .count(),
                files: content.files.len(),
                state: content.state,
                other: content.other,
                vst2: content.vst2,
            }
        })
        .collect();
    ScanResult { catalog, folders }
}

/// Give the catalog of the scan cache `cache` and the built-in plugins,
/// without a scan. A missing or broken cache gives the built-in plugins only.
/// A file that is in none of `folders` is left out.
///
/// The cache can be old: a file that changed or went away since the last
/// scan is still in it. Use it to start fast, and start a scan after it.
pub fn cached(cache: Option<&Path>, folders: &[SearchFolder]) -> Catalog {
    let mut entries = read_cache(cache);
    entries.retain(|entry| folders.iter().any(|folder| folder.covers(&entry.path)));
    build_catalog(entries)
}

/// Read the entries of the scan cache file `cache`. A missing or broken file gives none.
fn read_cache(cache: Option<&Path>) -> Vec<CacheEntry> {
    cache
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| ron::from_str(&text).ok())
        .map(|mut entries: Vec<CacheEntry>| {
            entries.retain(|entry| !(cfg!(target_os = "macos") && is_from_0_6_0(&entry.result)));
            entries
        })
        .unwrap_or_default()
}

/// Tell if `result` has an error that only version 0.6.0 on macOS gave: it did not load VST3
/// plugins. The scan must read these files again.
fn is_from_0_6_0(result: &Result<Vec<PluginInfo>, String>) -> bool {
    result.as_ref().is_err_and(|message| {
        message == "VST3 on macOS is not supported yet"
            || message.starts_with("the bundle has no binary for this system")
    })
}

/// Make the catalog of the built-in plugins and the results of `entries`.
fn build_catalog(entries: Vec<CacheEntry>) -> Catalog {
    let mut catalog = Catalog {
        plugins: builtin_plugins(),
        ..Catalog::default()
    };
    for entry in entries {
        match entry.result {
            Ok(plugins) => {
                let (copies, plugins): (Vec<_>, Vec<_>) = plugins
                    .into_iter()
                    .partition(|p| catalog.plugins.iter().any(|b| b.id == p.id));
                if !copies.is_empty() {
                    catalog.duplicates.push(entry.path);
                }
                catalog.plugins.extend(plugins);
            }
            Err(message) => catalog.errors.push(ScanError {
                path: entry.path,
                message,
            }),
        }
    }
    // The same plugin in CLAP and VST3: CLAP comes first.
    catalog
        .plugins
        .sort_by_key(|p| (p.name.to_lowercase(), p.format != PluginFormat::Clap));
    // Two files with the same plugin: the first file wins.
    let mut seen = Vec::new();
    catalog.plugins.retain(|p| {
        let new = !seen.contains(&p.id);
        seen.push(p.id.clone());
        new
    });
    catalog
}

/// Write `entries` to the cache file `path`. `None` writes nothing.
fn write_cache(path: Option<&Path>, entries: &[CacheEntry]) {
    let Some(path) = path else {
        return;
    };
    let Ok(text) = ron::to_string(entries) else {
        return;
    };
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    if let Err(error) = fs::write(path, text) {
        tracing::warn!(%error, "Cannot write the plugin scan cache");
    }
}

fn file_stamp(path: &Path) -> (u64, u64) {
    let Ok(metadata) = fs::metadata(path) else {
        return (0, 0);
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos() as u64);
    (modified, metadata.len())
}

/// Scan one file in a child process. A crash, a timeout or `cancel` gives an error.
fn scan_isolated(
    program: &Path,
    path: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<PluginInfo>, String> {
    let mut child = crate::plugin_command(program)
        .arg(SCAN_FLAG)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(crate::log_output())
        .spawn()
        .map_err(|e| format!("cannot start the scan process: {e}"))?;
    // A file with many plugins fills the pipe: without a reader the child waits forever.
    let output = child.stdout.take().map(read_in_thread);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout && !cancel.load(Ordering::Relaxed) => {
                thread::sleep(CHILD_POLL);
            }
            Ok(None) => {
                // Stop only our own child process.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "the plugin did not answer in {} s",
                    timeout.as_secs()
                ));
            }
            Err(error) => return Err(format!("cannot check the scan process: {error}")),
        }
    };
    if !status.success() {
        return Err(format!("the plugin stopped the scan process ({status})"));
    }
    // A process that the plugin started can keep the pipe open: do not wait for its end.
    let output = output
        .and_then(|output| output.recv_timeout(OUTPUT_WAIT).ok())
        .unwrap_or_default();
    let output = String::from_utf8_lossy(&output);
    let line = output.lines().last().unwrap_or_default();
    ron::from_str::<Result<Vec<PluginInfo>, String>>(line)
        .map_err(|e| format!("the scan process gave no result: {e}"))?
}

/// Read `pipe` to its end in a thread. The receiver gets the bytes.
fn read_in_thread(mut pipe: ChildStdout) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        // A broken pipe gives the bytes before it: the parent then tells that the result is bad.
        let _ = pipe.read_to_end(&mut bytes);
        // The receiver is gone after a timeout.
        let _ = tx.send(bytes);
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scan on macOS reads the VST3 files again that version 0.6.0 did not load.
    #[test]
    fn only_the_vst3_errors_of_version_0_6_0_are_old() {
        let error = |text: &str| Err(text.to_owned());
        assert!(is_from_0_6_0(&error("VST3 on macOS is not supported yet")));
        assert!(is_from_0_6_0(&error(
            "the bundle has no binary for this system (/A.vst3/Contents/MacOS/A)"
        )));
        assert!(!is_from_0_6_0(&error(
            "the bundle has no binary Contents/MacOS/A"
        )));
        assert!(!is_from_0_6_0(&Ok(Vec::new())));
    }
}
