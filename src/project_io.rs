//! Project files on disk: the data folder, autosave files, versions (backup
//! copies of each save), recent projects, templates, and the export of the
//! mix, the stems and the session clips.
//!
//! Versions: each save also writes a copy to `<project file>.backups/` with
//! the UTC time of the save as its name (`2026-12-17_18-30-05.sounder`). The
//! folder keeps the newest [`MAX_BACKUPS`] copies. The cleanup removes only
//! files with this name form: other files in the folder stay.
//!
//! The export renders a copy of the project with all audio in memory (see
//! [`memory_project`]) through its own engine ([`sounder_engine::render_with`]),
//! with its own plugin instances.
//! It runs in a worker thread, never in the audio thread.
//!
//! Stems: one file for each track. A stem is a render of the project with
//! only that track: its effects, its sends and the return tracks that it
//! feeds. The master channel volume and pan apply, but the master effects and
//! the output limiter do not. Thus the stems add up to the mix when the
//! master chain is linear: no master effects and no limiting.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Instant, SystemTime};

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_engine::{ChannelTarget, ClipSource, EngineSettings, RenderSettings, render_with};
use sounder_io::export::{AudioExport, FileType, WavFormat};
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_io::mp3::{MP3_RATES, Mp3Bitrate, Mp3Settings, Mp3Tags};
use sounder_model::{
    AudioTimelineClip, ClipId, ClipModel, MidiArrangementClip, PROJECT_EXTENSION, Project,
    SlotClip, TimelineClip, TimelineContent,
};
use sounder_plugin::{Catalog, PluginHost};

mod loudness;
use loudness::Spool;
pub use loudness::{LUFS_RANGE, LoudnessResult, LoudnessTarget, TRUE_PEAK_RANGE};

/// The file name extension of an autosave file, after the project extension.
const AUTOSAVE_SUFFIX: &str = ".autosave";

/// The end of the name of the lock file of an autosave.
const LOCK_SUFFIX: &str = ".lock";

/// The name ending of the folder of the versions, after the project file name.
const BACKUPS_SUFFIX: &str = ".backups";

/// The largest number of versions that the backups folder keeps.
pub const MAX_BACKUPS: usize = 20;

/// The end of the name of a copy that Sounder writes before "Replace the arrangement".
const REPLACE_SUFFIX: &str = " before Replace";

/// The largest number of copies before "Replace", over all projects.
pub const MAX_REPLACE_COPIES: usize = 20;

/// The name of the autosave file of a project without a file.
const UNTITLED_AUTOSAVE: &str = "untitled.sounder";

/// The largest number of recent projects.
const MAX_RECENT: usize = 8;

/// The name of the file with the recent projects in the data folder.
const RECENT_FILE: &str = "recent.txt";

/// The sample rate of an export without a running audio output, in Hz.
pub const EXPORT_RATE: u32 = 48_000;

/// The number of output channels of an export.
const EXPORT_CHANNELS: u16 = 2;

/// Give the data folder of Sounder (see [`crate::settings::data_dir`]), or a
/// folder in the system temporary folder if the system gives no data folder.
pub fn data_dir() -> PathBuf {
    crate::settings::data_dir().unwrap_or_else(|| std::env::temp_dir().join("sounder"))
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

/// Give the folder of the versions of a project file: `<project file>.backups`.
pub fn backups_dir(project: &Path) -> PathBuf {
    let mut name = project.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUPS_SUFFIX);
    project.with_file_name(name)
}

/// Give the name of a version file for a time: the UTC date and time,
/// `YYYY-MM-DD_HH-MM-SS`, and `-N` for the second and later version of the
/// same second (`n` from 1), then the project extension.
fn backup_name(time: SystemTime, n: u32) -> String {
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let (year, month, day) = civil_date(days);
    let stamp = format!(
        "{year:04}-{month:02}-{day:02}_{:02}-{:02}-{:02}",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    );
    if n > 1 {
        format!("{stamp}-{n}.{PROJECT_EXTENSION}")
    } else {
        format!("{stamp}.{PROJECT_EXTENSION}")
    }
}

/// Give the year, month and day of a count of days since 1970-01-01 (the
/// civil calendar algorithm of Howard Hinnant).
fn civil_date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Give a time in seconds since 1970-01-01 (UTC) for people, in the time zone of the
/// computer: "24 Dec, 23:10". A time in another year than now has its year.
pub fn local_time_text(seconds: u64) -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    time_text(local_date(seconds), local_date(now).0)
}

/// Give the line about the last work, for example "Last work (24 Dec, 23:10): Move clip".
pub fn last_work_text(last: &sounder_model::LastEdits) -> String {
    let time = local_time_text(last.time);
    format!("Last work ({time}): {}", last.names.join(" · "))
}

/// Give a date (year, month and day) and a time (hour and minute) for people. The year
/// shows only if it is not `this_year`.
fn time_text(
    (year, month, day, hour, minute): (u64, u64, u64, u64, u64),
    this_year: u64,
) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let name = MONTHS[(month.clamp(1, 12) - 1) as usize];
    let year = if year == this_year {
        String::new()
    } else {
        format!(" {year}")
    };
    format!("{day} {name}{year}, {hour:02}:{minute:02}")
}

/// Give the local year, month, day, hour and minute of a time in seconds since
/// 1970-01-01 (UTC). Without a time zone of the system it is UTC.
fn local_date(seconds: u64) -> (u64, u64, u64, u64, u64) {
    #[cfg(unix)]
    if let Ok(time) = libc::time_t::try_from(seconds) {
        // SAFETY: all fields of `tm` are numbers or a pointer: zero is a correct value.
        let mut date: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid during the call, which keeps none of them.
        let done = unsafe { libc::localtime_r(&raw const time, &raw mut date) };
        if !done.is_null() {
            let number = |value: i32| u64::try_from(value).unwrap_or(0);
            return (
                number(date.tm_year + 1900),
                number(date.tm_mon + 1),
                number(date.tm_mday),
                number(date.tm_hour),
                number(date.tm_min),
            );
        }
    }
    // A damaged file can have any number.
    let seconds = seconds.min(253_402_300_799);
    let (year, month, day) = civil_date(seconds / 86_400);
    let rest = seconds % 86_400;
    (year, month, day, rest / 3_600, rest % 3_600 / 60)
}

/// Tell if a file name has the form of a version file of Sounder.
fn is_backup_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(&format!(".{PROJECT_EXTENSION}")) else {
        return false;
    };
    let (stamp, count) = match stem.get(19..) {
        Some("") => (stem, None),
        Some(rest) => (&stem[..19], rest.strip_prefix('-')),
        None => return false,
    };
    let digits_at = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    let bytes = stamp.as_bytes();
    bytes.len() == 19
        && digits_at.iter().all(|i| bytes[*i].is_ascii_digit())
        && [(4, b'-'), (7, b'-'), (10, b'_'), (13, b'-'), (16, b'-')]
            .iter()
            .all(|(i, c)| bytes[*i] == *c)
        && count.is_none_or(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
}

/// Give the versions of a project file, the newest first.
pub fn backups(project: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(backups_dir(project)) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_backup_name)
        })
        .collect();
    // The names sort by time. The count after the second sorts as a number.
    files.sort_by_key(|p| {
        let name = p.file_stem().map(|n| n.to_string_lossy().into_owned());
        let name = name.unwrap_or_default();
        let count = name
            .get(20..)
            .and_then(|c| c.parse::<u32>().ok())
            .unwrap_or(1);
        (name.get(..19).unwrap_or_default().to_owned(), count)
    });
    files.reverse();
    files
}

/// Write a version of a project file with the text `text` and the time
/// `time`, then remove the oldest versions over [`MAX_BACKUPS`]. Give the
/// path of the new version.
///
/// # Errors
///
/// Gives an error if the folder or the file cannot be written.
pub fn write_backup(project: &Path, text: &str, time: SystemTime) -> std::io::Result<PathBuf> {
    let dir = backups_dir(project);
    fs::create_dir_all(&dir)?;
    let path = (1..)
        .map(|n| dir.join(backup_name(time, n)))
        .find(|p| !p.exists())
        .unwrap_or_else(|| dir.join(backup_name(time, 1)));
    sounder_model::project_file::write_atomic(&path, text)?;
    for old in backups(project).into_iter().skip(MAX_BACKUPS) {
        // A failed removal keeps one more version: no harm.
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// Give the time of a version file from its name for people, for example
/// `2026-12-17 18:30:05 UTC`, or the file name.
pub fn backup_label(path: &Path) -> String {
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match (name.get(..10), name.get(11..19)) {
        (Some(date), Some(time)) if name.len() >= 19 => {
            let time = time.replace('-', ":");
            match name.get(20..).filter(|n| !n.is_empty()) {
                Some(count) => format!("{date} {time} UTC ({count})"),
                None => format!("{date} {time} UTC"),
            }
        }
        _ => name,
    }
}

/// Give the folder of the copies before "Replace the arrangement": the autosave
/// folder in the data folder. It is never the folder of the project.
pub fn replace_copies_dir() -> PathBuf {
    data_dir().join("autosave")
}

/// Write the project text `text` as a copy before "Replace the arrangement" into
/// `dir`, then remove the oldest copies over [`MAX_REPLACE_COPIES`]. The file name
/// has the time (UTC) and the name of the project. Give the path of the copy.
///
/// # Errors
///
/// Gives an error if the folder or the file cannot be written.
pub fn write_replace_copy(
    dir: &Path,
    project: &str,
    text: &str,
    time: SystemTime,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let project: String = project
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(80)
        .collect();
    let name = |n: u32| {
        let stamp = backup_name(time, n);
        let stamp = stamp.trim_end_matches(&format!(".{PROJECT_EXTENSION}"));
        format!("{stamp} {project}{REPLACE_SUFFIX}.{PROJECT_EXTENSION}")
    };
    // An empty file takes the name first: two copies in one second never share it.
    let mut number = 1;
    let path = loop {
        let path = dir.join(name(number));
        match fs::File::create_new(&path) {
            Ok(_) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    };
    if let Err(error) = sounder_model::project_file::write_atomic(&path, text) {
        let _ = fs::remove_file(&path);
        return Err(error);
    }
    // The new copy always stays, also when the clock of the computer went back.
    let old = replace_copies(dir).into_iter().filter(|p| *p != path);
    for old in old.skip(MAX_REPLACE_COPIES - 1) {
        // A failed removal keeps one more copy: no harm.
        let _ = fs::remove_file(old);
    }
    Ok(path)
}

/// Give the copies before "Replace the arrangement" in `dir`, the newest first.
pub fn replace_copies(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<PathBuf> = entries
        .map(|e| e.path())
        .filter(|p| p.is_file() && replace_copy_parts(p).is_some())
        .collect();
    files.sort_by_key(|p| replace_copy_parts(p).map(|(stamp, n, _)| (stamp, n)));
    files.reverse();
    files
}

/// Give the time stamp, the count in the second and the project name of a copy
/// before "Replace", or `None` for another file.
fn replace_copy_parts(path: &Path) -> Option<(String, u32, String)> {
    if path.extension()? != PROJECT_EXTENSION {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.strip_suffix(REPLACE_SUFFIX)?;
    let (stamp, project) = stem.split_once(' ')?;
    if !is_backup_name(&format!("{stamp}.{PROJECT_EXTENSION}")) {
        return None;
    }
    let count = stamp.get(20..).map_or(Some(1), |n| n.parse().ok())?;
    Some((stamp.get(..19)?.to_owned(), count, project.to_owned()))
}

/// Give the project name and the time of a copy before "Replace" for people, for
/// example `Song, 2026-12-23 18:30:05 UTC`, or `None` for another file.
pub fn replace_copy_label(path: &Path) -> Option<String> {
    let (stamp, count, project) = replace_copy_parts(path)?;
    let time = backup_label(Path::new(&stamp));
    let count = if count > 1 {
        format!(" ({count})")
    } else {
        String::new()
    };
    Some(format!("{project}, {time}{count}"))
}

/// Give the autosave file to offer after a crash, or `None`.
///
/// For a project file, the autosave file must be newer than the project file.
/// An autosave that another running Sounder writes is not a crash: it gives `None`.
pub fn recovery_candidate(project: Option<&Path>) -> Option<PathBuf> {
    recovery_with(project, process_runs)
}

/// Give the recovery of [`recovery_candidate`]. `runs` tells if a process
/// ID belongs to a running Sounder.
fn recovery_with(project: Option<&Path>, runs: impl Fn(u32) -> bool) -> Option<PathBuf> {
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
/// process ID of the Sounder that writes the autosave.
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
            .and_then(|()| fs::write(&path, std::process::id().to_string()))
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
        if read_lock(&path) == Some(std::process::id()) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Give the process ID of the other Sounder that writes `autosave`, or
/// `None` if no lock exists, the lock is ours, or its process does not run.
/// `runs` tells if a process ID belongs to a running Sounder.
pub fn lock_owner(autosave: &Path, runs: impl Fn(u32) -> bool) -> Option<u32> {
    read_lock(&lock_path(autosave)).filter(|pid| *pid != std::process::id() && runs(*pid))
}

/// Read the process ID of a lock file.
fn read_lock(path: &Path) -> Option<u32> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Tell if the process `pid` runs and is a Sounder. A process ID that the
/// system gave to another program after a crash does not count.
pub fn process_runs(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        fs::read_to_string(format!("/proc/{pid}/comm"))
            .is_ok_and(|name| name.trim_start().starts_with("sounder"))
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        let mut name = [0_u8; 64];
        // SAFETY: the buffer is valid for the length that the call gets.
        let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) };
        // 0 or less: no such process.
        length > 0 && name.starts_with(b"sounder")
    }
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    {
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        // Signal 0 only checks that the process exists. EPERM: it exists, but
        // belongs to another user.
        // SAFETY: `kill` with signal 0 sends no signal and reads no memory.
        let result = unsafe { libc::kill(pid, 0) };
        result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        // No check on this system: a lock never blocks the recovery.
        let _ = pid;
        false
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

/// Give the audio files of a project: the timeline clips (also of the take
/// lanes), the clip slots and the samples, each one time.
pub fn used_files(project: &Project) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for track in project.tracks() {
        let clips = track
            .clips
            .iter()
            .chain(track.takes.iter().flat_map(|take| &take.clips))
            .filter_map(|c| c.file.as_ref());
        let slots = track.slots.iter().flatten().filter_map(|s| s.file.as_ref());
        let samples = track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten())
            .filter_map(|s| s.file.as_ref());
        for file in clips.chain(slots).chain(samples) {
            if !files.contains(file) {
                files.push(file.clone());
            }
        }
    }
    files
}

/// Change the file paths in a project: each path that is a key of `paths` gets the value.
pub fn replace_files(project: &mut Project, paths: &HashMap<PathBuf, PathBuf>) {
    let replace = |file: &mut Option<PathBuf>| {
        if let Some(new) = file.as_ref().and_then(|f| paths.get(f)) {
            *file = Some(new.clone());
        }
    };
    let ids: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
    for id in ids {
        let Some(track) = project.track_mut(id) else {
            continue;
        };
        track
            .clips
            .iter_mut()
            .chain(track.takes.iter_mut().flat_map(|take| &mut take.clips))
            .for_each(|c| replace(&mut c.file));
        track
            .slots
            .iter_mut()
            .flatten()
            .for_each(|s| replace(&mut s.file));
        for sample in track
            .instrument
            .iter_mut()
            .flat_map(|i| i.samples.iter_mut().flatten())
        {
            replace(&mut sample.file);
        }
    }
}

/// Copy files into `dir` with their file names. A name that is in use by
/// another file gets a number. Gives the new path of each copied file and a
/// message for each file that cannot be copied. The sources do not change.
pub fn copy_files(files: &[PathBuf], dir: &Path) -> (HashMap<PathBuf, PathBuf>, Vec<String>) {
    let mut copied = HashMap::new();
    let mut errors = Vec::new();
    if let Err(error) = fs::create_dir_all(dir) {
        errors.push(format!("Cannot make {}: {error}", dir.display()));
        return (copied, errors);
    }
    let dir_abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    let mut taken: Vec<PathBuf> = Vec::new();
    for file in files {
        let abs = std::path::absolute(file).unwrap_or_else(|_| file.clone());
        if abs.parent() == Some(dir_abs.as_path()) {
            // The file is in the folder already.
            taken.push(abs);
            continue;
        }
        let Some(target) = free_name(&dir_abs, &abs, &taken) else {
            errors.push(format!("{} has no file name.", file.display()));
            continue;
        };
        match fs::copy(file, &target) {
            Ok(_) => {
                taken.push(target.clone());
                copied.insert(file.clone(), target);
            }
            Err(error) => errors.push(format!("Cannot copy {}: {error}", file.display())),
        }
    }
    (copied, errors)
}

/// Give a path in `dir` for a copy of `file`: its own name, or the name with
/// `-2`, `-3` and so on if another file has the name.
fn free_name(dir: &Path, file: &Path, taken: &[PathBuf]) -> Option<PathBuf> {
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let extension = file
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}{extension}")),
            n => dir.join(format!("{stem}-{n}{extension}")),
        })
        .find(|path| !taken.contains(path) && (!path.exists() || same_file(path, file)))
}

/// Tell if two files have the same content. An earlier collect can have made the copy.
fn same_file(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    size(a).is_some() && size(a) == size(b) && fs::read(a).ok() == fs::read(b).ok()
}

/// Give a copy of the project with all arrangement audio in memory at `sample_rate` Hz.
///
/// Streamed clips, placeholder clips (missing or not loaded files), clips at
/// another sample rate and sampler samples get their audio from their files
/// again. Warped clips get the time-stretch for `tempo`. Gives also a message
/// for each file that cannot be loaded: its clips stay silent.
pub fn memory_project(
    project: &Project,
    tempo: f64,
    sample_rate: u32,
    options: &ImportOptions,
) -> (Project, Vec<String>) {
    let needs_load = |clip: &ClipModel| {
        clip.sample_rate != sample_rate
            || clip.source.is_placeholder()
            || matches!(clip.source, ClipSource::Stream(_))
    };
    let mut files: Vec<PathBuf> = Vec::new();
    for track in project.tracks() {
        for clip in &track.clips {
            if let (TimelineContent::Audio(audio), Some(file)) = (&clip.content, &clip.file)
                && needs_load(&audio.clip)
                && !files.contains(file)
            {
                files.push(file.clone());
            }
        }
        for sample in track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten())
        {
            if (sample.buffer.frames() == 0 || sample.buffer.sample_rate() != sample_rate)
                && let Some(file) = &sample.file
                && !files.contains(file)
            {
                files.push(file.clone());
            }
        }
    }

    let options = ImportOptions {
        sample_rate,
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let (loaded, mut warnings) = load_files(&files, &options);
    let mut copy = project.clone();
    let timeline = project.song().timeline(48_000.0, tempo, Default::default());
    for clip in copy.clips_mut() {
        let start = clip.start();
        let TimelineContent::Audio(audio) = &mut clip.content else {
            continue;
        };
        if let Some(buffer) = clip.file.as_ref().and_then(|f| loaded.get(f)) {
            let ratio = f64::from(sample_rate) / f64::from(audio.clip.sample_rate);
            audio.clip = ClipModel {
                source: ClipSource::Memory(Arc::clone(buffer)),
                sample_rate,
                params: audio.clip.params.rescaled(ratio, buffer.frames() as u64),
            };
            audio.stretched = None;
        }
        let ClipSource::Memory(original) = &audio.clip.source else {
            continue;
        };
        let tempo = audio.clip_tempo(&timeline, start);
        let ready = audio.is_rendered(&tempo)
            && audio
                .stretched
                .as_ref()
                .is_some_and(|s| matches!(s.source, ClipSource::Memory(_)));
        if audio.needs_render() && !ready && original.frames() > 0 {
            let original = Arc::clone(original);
            audio.stretched = Some(crate::warp_render::render(audio, &original, &tempo));
        }
    }
    let ids: Vec<_> = copy.tracks().iter().map(|t| t.id).collect();
    for id in ids {
        let Some(track) = copy.track_mut(id) else {
            continue;
        };
        for sample in track
            .instrument
            .iter_mut()
            .flat_map(|i| i.samples.iter_mut().flatten())
        {
            if let Some(buffer) = sample.file.as_ref().and_then(|f| loaded.get(f)) {
                sample.buffer = Arc::clone(buffer);
            }
        }
        // The export plays the arrangement only: the clip slots are not needed.
        for slot in track.slots.iter_mut().flatten() {
            if let SlotClip::Audio(audio) = &mut slot.clip
                && matches!(audio.clip.source, ClipSource::Stream(_))
            {
                audio.clip.source = ClipSource::placeholder(audio.clip.sample_rate);
                audio.stretched = None;
            }
        }
    }
    warnings.sort();
    (copy, warnings)
}

/// Import files into memory, in parallel. Gives the buffers and a message for each error.
fn load_files(
    files: &[PathBuf],
    options: &ImportOptions,
) -> (HashMap<PathBuf, Arc<AudioBuffer>>, Vec<String>) {
    let workers = thread::available_parallelism().map_or(2, |n| n.get());
    let mut loaded = HashMap::new();
    let mut errors = Vec::new();
    for group in files.chunks(workers) {
        let results: Vec<_> = thread::scope(|scope| {
            let handles: Vec<_> = group
                .iter()
                .map(|file| scope.spawn(move || (file, import_audio_file(file, options))))
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (file, result) in results {
            match result.map(|audio| audio.source) {
                Ok(ImportedSource::Memory(buffer)) => {
                    loaded.insert(file.clone(), buffer);
                }
                Ok(ImportedSource::Stream(_)) => {
                    errors.push(format!("{} did not load into memory.", file.display()));
                }
                Err(error) => errors.push(format!(
                    "Cannot load {}: {error}. Its clips are silent.",
                    file.display()
                )),
            }
        }
    }
    (loaded, errors)
}

/// The range of an export.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum ExportRange {
    /// From the start of the timeline to the end of the last clip.
    #[default]
    Arrangement,
    /// The loop range of the transport.
    Loop,
    /// From the start of the first bar to the end of the last bar (bars from 1).
    Bars(u64, u64),
    /// From a start to an end in ticks. A copy of a project with fewer
    /// tracks keeps the range of the full project with it.
    Ticks(f64, f64),
}

impl ExportRange {
    /// Read a range: `all` (or `arrangement`), `loop`, or bars `5-8`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" | "arrangement" => Some(Self::Arrangement),
            "loop" => Some(Self::Loop),
            _ => {
                let (first, last) = text.split_once('-')?;
                let (first, last) = (first.trim().parse().ok()?, last.trim().parse().ok()?);
                (first >= 1 && last >= first && last <= sounder_model::MAX_BARS)
                    .then_some(Self::Bars(first, last))
            }
        }
    }
}

/// The settings of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    /// The file of the mix. The stems and the session clips go next to it:
    /// `<name>-01-<track>.<ext>` and `<name>-<track>-S1-<clip>.<ext>`.
    pub path: PathBuf,
    /// The file type.
    pub file_type: FileType,
    /// The sample format.
    pub format: WavFormat,
    /// Tells if integer formats get TPDF dither.
    pub dither: bool,
    /// The range. Session clips ignore it: each file has the length of its clip.
    pub range: ExportRange,
    /// The tail after the range in seconds: the end of the reverb and the delay.
    pub tail_seconds: f64,
    /// What the export renders.
    pub content: ExportContent,
    /// The settings of an MP3 export. Other file types ignore them.
    pub mp3: Mp3Options,
    /// The loudness of the file, or `None` for the level of the mix. The stems
    /// get the gain of the mix. Session clips cannot have a target. With a
    /// target, the margin of an MP3 has no effect: the limit of the true peak
    /// is for the decoded file.
    pub target: Option<LoudnessTarget>,
}

/// The settings of an MP3 export.
#[derive(Debug, Clone, PartialEq)]
pub struct Mp3Options {
    /// The bit rate.
    pub bitrate: Mp3Bitrate,
    /// The sample rate of the render in Hz, one of [`MP3_RATES`]. It can be
    /// different from the rate of the audio output.
    pub sample_rate: u32,
    /// The title tag of the mix. Empty gives the file name. Stems and session
    /// clips always get their file name.
    pub title: String,
    /// The artist tag. Empty writes no tag.
    pub artist: String,
    /// The album tag. Empty writes no tag.
    pub album: String,
    /// The margin in dB, from 0 to [`MAX_MP3_MARGIN_DB`]: the mix goes this
    /// much lower into the encoder. The encoder adds peaks over the limiter
    /// ceiling (D118). The margin keeps the true peak of the MP3 lower.
    pub margin_db: f32,
}

/// The largest margin of an MP3 export in dB.
pub const MAX_MP3_MARGIN_DB: f32 = 6.0;

/// The true peak in dBTP over which a lossy file can clip in a player: an
/// MP3 export over it, and over its own input, gets a warning.
const LOSSY_TRUE_PEAK_DBTP: f32 = -1.0;

impl Default for Mp3Options {
    fn default() -> Self {
        Self {
            bitrate: Mp3Bitrate::default(),
            sample_rate: MP3_RATES[0],
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            margin_db: 0.0,
        }
    }
}

impl Mp3Options {
    /// Give the MP3 settings of the file at `path`: the bit rate and the tags
    /// with the tempo and the key of the project.
    fn settings(
        &self,
        path: &Path,
        content: ExportContent,
        project: &Project,
        tempo: f64,
    ) -> Mp3Settings {
        let file_name = || {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let title = if content == ExportContent::Mix && !self.title.is_empty() {
            self.title.clone()
        } else {
            file_name()
        };
        Mp3Settings {
            bitrate: self.bitrate,
            tags: Mp3Tags {
                title,
                artist: self.artist.clone(),
                album: self.album.clone(),
                bpm: Some(tempo.round() as u32),
                key: project.song().scale.and_then(id3_key),
            },
        }
    }
}

/// Give the key of a project scale in the ID3 notation: the root and `m` for
/// a scale with a minor third, for example `Am` or `F#`. Gives `None` for a
/// scale without one third (chromatic).
fn id3_key(scale: sounder_model::ProjectScale) -> Option<String> {
    let mask = scale.scale.mask();
    let root = sounder_core::midi::NOTE_NAMES[usize::from(scale.root % 12)];
    match (mask & (1 << 3) != 0, mask & (1 << 4) != 0) {
        (true, false) => Some(format!("{root}m")),
        (false, true) => Some(root.to_owned()),
        _ => None,
    }
}

/// What an export renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportContent {
    /// One file with the mix, without the output limiter: a render of a
    /// track (freeze, bounce) keeps its level.
    Track,
    /// One file with the mix of the arrangement.
    #[default]
    Mix,
    /// One file for each track (stems).
    Stems,
    /// One file for each clip of the Session view: the clip plays one time on
    /// its track, with the effects of the track.
    SessionClips,
}

/// The result of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSummary {
    /// The files that the export wrote.
    pub files: Vec<PathBuf>,
    /// The length of the audio in all files, in seconds.
    pub seconds: f64,
    /// The time that the export took, in seconds.
    pub elapsed: f64,
    /// The number of threads that rendered the files.
    pub threads: usize,
    /// The loudness of the mix file (integrated loudness and true peak), or
    /// `None` for stems and session clips. For an MP3 it is the measure of the
    /// decoded file (D127).
    pub loudness: Option<sounder_engine::Loudness>,
    /// The loudness of an MP3 mix before the encoder (after the margin), or
    /// `None` for other files.
    pub encoder_input: Option<sounder_engine::Loudness>,
    /// The margin of an MP3 export in dB (see [`Mp3Options::margin_db`]), 0 for other files.
    pub margin_db: f32,
    /// What the loudness target did, or `None` without a target.
    pub target: Option<LoudnessResult>,
    /// The number of files with samples over 0 dBFS that the file format cuts.
    /// The text of a loudness target tells it (see [`ExportSummary::target_text`]).
    pub clipped_files: usize,
    /// The warning about muted or soloed drum pads (see [`silent_pads_warning`]).
    pub silent_pads: Option<String>,
}

/// Give the mutes and the solos of the pads of a drum machine as text, for
/// example "pads 3, 5 muted, pad 1 soloed", or `None` if all pads play.
pub fn pad_mutes_text(instrument: &sounder_model::InstrumentModel) -> Option<String> {
    if instrument.kind != sounder_model::InstrumentKind::Drums {
        return None;
    }
    let mutes = sounder_dsp::drums::PadMutes::of(&instrument.params);
    let list = |on: &[bool], state: &str| {
        let pads: Vec<String> = (on.iter().zip(1..))
            .filter(|(on, _)| **on)
            .map(|(_, pad): (_, usize)| pad.to_string())
            .collect();
        let word = if pads.len() == 1 { "pad" } else { "pads" };
        (!pads.is_empty()).then(|| format!("{word} {} {state}", pads.join(", ")))
    };
    let parts: Vec<String> = [list(&mutes.muted, "muted"), list(&mutes.soloed, "soloed")]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Give a warning that names the tracks with muted or soloed drum pads, or
/// `None` if all pads play. A frozen track has the mutes in its audio: its
/// original tells them.
pub fn silent_pads_warning(project: &Project) -> Option<String> {
    let tracks: Vec<String> = project
        .tracks()
        .iter()
        .filter_map(|track| {
            let original = project.frozen_original(track.id).unwrap_or(track);
            let text = pad_mutes_text(original.instrument.as_ref()?)?;
            Some(format!("{} {} ({text})", track.id, track.name))
        })
        .collect();
    (!tracks.is_empty()).then(|| {
        format!(
            "Some drum pads are silent through a mute or a solo: {}.",
            tracks.join("; ")
        )
    })
}

impl ExportSummary {
    /// Give a warning when the encoder put the true peak of an MP3 mix over
    /// -1 dBTP and over the true peak of the mix (the limiter ceiling), with
    /// the margin that keeps that true peak (or -1 dBTP).
    ///
    /// An export with a loudness target has no warning: its gain already
    /// follows the peaks of the decoded file.
    pub fn lossy_warning(&self) -> Option<String> {
        if self.target.is_some() {
            return None;
        }
        let decoded = self.loudness?.true_peak;
        let input = self.encoder_input?.true_peak;
        // The true peak of the mix before the margin.
        let target = (input + self.margin_db).min(LOSSY_TRUE_PEAK_DBTP);
        if !(decoded > LOSSY_TRUE_PEAK_DBTP && decoded > target + 0.05) {
            return None;
        }
        let margin = self.margin_db + ((decoded - target) * 10.0 - 0.01).ceil() / 10.0;
        Some(format!(
            "The MP3 true peak is {decoded:.1} dBTP: the encoder added {:.1} dB over its \
             input ({input:.1} dBTP). Export again with margin={margin:.1} for a true peak \
             near {target:.1} dBTP.",
            decoded - input
        ))
    }

    /// Give the text of the loudness target: if the export reached it, and a
    /// warning for files that clip. `None` without a target.
    pub fn target_text(&self) -> Option<String> {
        let mut text = self.target?.text();
        if self.clipped_files > 0 {
            text.push_str(&format!(
                " Warning: {} file(s) go over 0 dBFS and clip. Export 32-bit float WAV files, \
                 or use a lower target.",
                self.clipped_files
            ));
        }
        Some(text)
    }

    /// The speed of the export as a multiple of real time.
    pub fn speed(&self) -> f64 {
        self.seconds / self.elapsed.max(1e-6)
    }
}

/// The progress of an export, shared between the export thread and its owner.
#[derive(Debug, Default)]
pub struct ExportProgress {
    /// The part of the work that is done, as `f32` bits from 0 to 1.
    done: AtomicU32,
    /// Tells if the owner asks the export to stop.
    cancel: AtomicBool,
}

impl ExportProgress {
    /// Give the part of the work that is done, from 0 to 1.
    pub fn fraction(&self) -> f32 {
        f32::from_bits(self.done.load(Ordering::Relaxed))
    }

    /// Ask the export to stop. It stops after the current block and removes the
    /// file that it writes.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Tell if the owner asked the export to stop.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn set(&self, fraction: f32) {
        self.done.store(fraction.to_bits(), Ordering::Relaxed);
    }
}

/// The error text of a cancelled export.
pub const EXPORT_CANCELLED: &str = "The export was cancelled.";

/// One file of an export: the path, the project to render and the range in ticks.
struct ExportJob {
    path: PathBuf,
    project: Project,
    start: f64,
    end: f64,
    /// Tells if the output limiter is on: for the mix only.
    limiter: bool,
}

/// The settings that all files of one export share.
struct ExportContext<'a> {
    settings: &'a EngineSettings,
    request: &'a ExportRequest,
    /// The render rate in Hz: the rate of the file.
    sample_rate: u32,
    plugins: &'a Catalog,
    options: &'a ImportOptions,
    progress: &'a ExportProgress,
    /// The gain of the samples before the file: the MP3 margin, else 1. A
    /// loudness target replaces it.
    gain: f32,
    /// The worker threads beside the export thread.
    workers: usize,
}

/// Export a project. The audio of each rendered project loads into memory
/// first (see [`memory_project`]).
///
/// The export uses [`export_threads`] threads: the mix renders its tracks on
/// all of them, and stems and session clips render that many files at a
/// time. The bytes of the files are the same with any thread count.
///
/// `progress` gets the part of the work that is done. If its owner cancels
/// it, the export stops, removes the files that it writes and gives
/// [`EXPORT_CANCELLED`]. The files that are complete stay.
///
/// # Errors
///
/// Gives a message if the range is empty, there is nothing to export, a
/// file cannot be written, or the export is cancelled.
pub fn export(
    project: &Project,
    settings: &EngineSettings,
    request: &ExportRequest,
    sample_rate: u32,
    plugins: &Catalog,
    options: &ImportOptions,
    progress: &ExportProgress,
) -> Result<ExportSummary, String> {
    // MP3 has only some sample rates: the render runs at the rate of the file.
    let (sample_rate, gain) = match request.file_type {
        FileType::Mp3 => (
            request.mp3.sample_rate,
            if request.target.is_some() {
                1.0
            } else {
                sounder_core::level::db_to_gain(
                    -request.mp3.margin_db.clamp(0.0, MAX_MP3_MARGIN_DB),
                )
            },
        ),
        FileType::Wav | FileType::Flac => (sample_rate, 1.0),
    };
    let context = ExportContext {
        settings,
        request,
        sample_rate,
        plugins,
        options,
        progress,
        gain,
        workers: export_threads() - 1,
    };
    export_in(project, &context)
}

/// Give the number of threads of an export: the physical cores (see
/// [`crate::settings::suggested_threads`]), at least 1. The value of the
/// first call stays: the window asks for it at each frame.
pub fn export_threads() -> usize {
    static THREADS: OnceLock<usize> = OnceLock::new();
    *THREADS.get_or_init(|| crate::settings::suggested_threads() + 1)
}

/// Export a project like [`export`] with the settings of `context`.
fn export_in(project: &Project, context: &ExportContext<'_>) -> Result<ExportSummary, String> {
    let request = context.request;
    match (request.target, request.content) {
        (None, _) => export_files(project, context, 0.0),
        (Some(_), ExportContent::SessionClips) => Err(
            "A loudness target works for the mix and the stems, not for the session clips.".into(),
        ),
        (Some(target), ExportContent::Mix | ExportContent::Track) => {
            export_mix_to(project, context, target)
        }
        (Some(target), ExportContent::Stems) => export_stems_to(project, context, target),
    }
}

/// The part of the progress of an export with a target that the render of the mix takes.
const RENDER_PART: f32 = 0.9;

/// Export the mix with the gain that brings it to `target`.
///
/// The render goes into a temporary file, so the gain, and an encoder that
/// needs a second pass, do not render the song again.
fn export_mix_to(
    project: &Project,
    context: &ExportContext<'_>,
    target: LoudnessTarget,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let request = context.request;
    let mut jobs = export_jobs(project, context.settings, request)?;
    let job = jobs.remove(0);
    let path = &job.path;
    let error = |e: std::io::Error| write_error(path, &e);
    let mut spool = Spool::create(path).map_err(error)?;
    let mut meter = LoudnessMeter::new(context.sample_rate as f32);
    let seconds = render_audio(
        &job,
        context,
        context.workers,
        |block| {
            measure(&mut meter, block);
            spool.write(block)
        },
        |done| context.progress.set(done * RENDER_PART),
    )?;
    let mut gain_db = target.gain_db(&meter.loudness());
    let mut pass = 0;
    let (input, loudness) = loop {
        let gain = sounder_core::level::db_to_gain(gain_db);
        let mut meter = LoudnessMeter::new(context.sample_rate as f32);
        let mut file = create_file(project, &job, context)?;
        let written = spool.read(|block| {
            if context.progress.cancelled() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            for sample in block.iter_mut() {
                *sample *= gain;
            }
            measure(&mut meter, block);
            file.write(block)
        });
        finish_file(path, context, file, written)?;
        let input = meter.loudness();
        // The limit is for the file that the user gets: measure the decoded MP3.
        let loudness = match request.file_type {
            FileType::Mp3 => decoded_loudness(path, context.sample_rate, context.options)?,
            FileType::Wav | FileType::Flac => input,
        };
        match target.correction_db(&loudness, pass) {
            Some(change) if pass + 1 < loudness::MAX_PASSES => gain_db += change,
            _ => break (input, loudness),
        }
        pass += 1;
    };
    context.progress.set(1.0);
    let mp3 = request.file_type == FileType::Mp3;
    Ok(ExportSummary {
        files: vec![job.path],
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
        threads: context.workers + 1,
        loudness: Some(loudness),
        encoder_input: mp3.then_some(input),
        margin_db: 0.0,
        target: Some(LoudnessResult {
            target,
            gain_db,
            loudness,
        }),
        clipped_files: 0,
        silent_pads: silent_pads_warning(project),
    })
}

/// Export the stems with the gain that brings the mix to `target`: together
/// the stems give the mix with this gain. The mix renders first, without a file.
fn export_stems_to(
    project: &Project,
    context: &ExportContext<'_>,
    target: LoudnessTarget,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let mix = ExportRequest {
        content: ExportContent::Mix,
        ..context.request.clone()
    };
    let job = export_jobs(project, context.settings, &mix)?.remove(0);
    let part = 1.0 / (project.tracks().len() + 1) as f32;
    let mut meter = LoudnessMeter::new(context.sample_rate as f32);
    render_audio(
        &job,
        context,
        context.workers,
        |block| {
            measure(&mut meter, block);
            Ok(())
        },
        |done| context.progress.set(done * part),
    )?;
    let before = meter.loudness();
    let gain_db = target.gain_db(&before);
    let context = ExportContext {
        gain: sounder_core::level::db_to_gain(gain_db),
        ..*context
    };
    let summary = export_files(project, &context, part)?;
    Ok(ExportSummary {
        elapsed: started.elapsed().as_secs_f64(),
        margin_db: 0.0,
        target: Some(LoudnessResult {
            target,
            gain_db,
            loudness: sounder_engine::Loudness {
                integrated: before.integrated + gain_db,
                true_peak: before.true_peak + gain_db,
                ..before
            },
        }),
        ..summary
    })
}

/// Add a block of stereo samples to a loudness meter.
fn measure(meter: &mut LoudnessMeter, block: &[f32]) {
    for [left, right] in block.as_chunks::<{ EXPORT_CHANNELS as usize }>().0 {
        meter.process(*left, *right);
    }
}

/// Render and write the files of an export with the gain of `context`.
/// `before` is the part of the progress that is done before the files.
fn export_files(
    project: &Project,
    context: &ExportContext<'_>,
    before: f32,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let request = context.request;
    let jobs = export_jobs(project, context.settings, request)?;
    // Only the mix gets a loudness: a stem alone does not tell the loudness of the song.
    let mut meter = (request.content == ExportContent::Mix)
        .then(|| LoudnessMeter::new(context.sample_rate as f32));
    let fractions: Vec<AtomicU32> = jobs.iter().map(|_| AtomicU32::new(0)).collect();
    let report = |index: usize, done: f32| {
        fractions[index].store(done.to_bits(), Ordering::Relaxed);
        let sum: f32 = fractions
            .iter()
            .map(|f| f32::from_bits(f.load(Ordering::Relaxed)))
            .sum();
        let done = sum / jobs.len() as f32;
        context.progress.set(before + (1.0 - before) * done);
    };
    let (results, threads) = if let [job] = jobs.as_slice() {
        let result = render_job(
            project,
            job,
            context,
            context.workers,
            meter.as_mut(),
            |done| {
                report(0, done);
            },
        );
        (vec![result], context.workers + 1)
    } else {
        render_parallel(project, &jobs, context, &report)
    };
    let mut files = Vec::new();
    let mut seconds = 0.0;
    let mut clipped_files = 0;
    let float = request.file_type == FileType::Wav && request.format == WavFormat::Float32;
    for (job, result) in jobs.into_iter().zip(results) {
        let rendered = result?;
        seconds += rendered.seconds;
        clipped_files += usize::from(rendered.peak > 1.0 && !float);
        files.push(job.path);
    }
    let input = meter.map(|m| m.loudness());
    // The encoder changes the peaks: measure the MP3 that the user gets (D118).
    let decoded = match (request.file_type, input, files.first()) {
        (FileType::Mp3, Some(_), Some(path)) => {
            match decoded_loudness(path, context.sample_rate, context.options) {
                Ok(loudness) => Some(loudness),
                Err(message) => {
                    tracing::warn!(message, "Export");
                    None
                }
            }
        }
        _ => None,
    };
    Ok(ExportSummary {
        files,
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
        threads,
        loudness: decoded.or(input),
        encoder_input: decoded.and(input),
        margin_db: match request.file_type {
            FileType::Mp3 => request.mp3.margin_db.clamp(0.0, MAX_MP3_MARGIN_DB),
            FileType::Wav | FileType::Flac => 0.0,
        },
        target: None,
        clipped_files,
        silent_pads: silent_pads_warning(project),
    })
}

/// Render `jobs` on `context.workers + 1` threads, each job on one thread.
/// Gives the result of each job in the order of `jobs`, and the thread count.
/// After an error, the jobs that did not start do not run.
fn render_parallel(
    project: &Project,
    jobs: &[ExportJob],
    context: &ExportContext<'_>,
    report: &(dyn Fn(usize, f32) + Sync),
) -> (Vec<Result<Rendered, String>>, usize) {
    let threads = (context.workers + 1).min(jobs.len());
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let run = || {
        let mut results = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs.get(index) else {
                break;
            };
            let result = render_job(project, job, context, 0, None, |done| report(index, done));
            failed.fetch_or(result.is_err(), Ordering::Relaxed);
            results.push((index, result));
        }
        results
    };
    let mut results: Vec<Option<Result<Rendered, String>>> = jobs.iter().map(|_| None).collect();
    thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(run)).collect();
        for handle in handles {
            match handle.join() {
                Ok(done) => {
                    for (index, result) in done {
                        results[index] = Some(result);
                    }
                }
                Err(_) => failed.store(true, Ordering::Relaxed),
            }
        }
    });
    let results = results
        .into_iter()
        .map(|r| r.unwrap_or_else(|| Err("The export stopped after an error.".into())))
        .collect();
    (results, threads)
}

/// What the render of one file gives.
#[derive(Debug, Clone, Copy)]
struct Rendered {
    /// The length of the audio in seconds.
    seconds: f64,
    /// The highest absolute sample, after the gain.
    peak: f32,
}

/// Render one file of an export with `workers` worker threads for its
/// tracks. `meter` gets the samples of the file. `done` gets the part of the
/// file that is done.
///
/// # Errors
///
/// Gives a message if the file cannot be written or the export is
/// cancelled. Then the file is removed.
fn render_job(
    project: &Project,
    job: &ExportJob,
    context: &ExportContext<'_>,
    workers: usize,
    mut meter: Option<&mut LoudnessMeter>,
    done: impl FnMut(f32),
) -> Result<Rendered, String> {
    let mut file = create_file(project, job, context)?;
    let mut scaled = Vec::new();
    let mut peak = 0.0_f32;
    let rendered = render_audio(
        job,
        context,
        workers,
        |block| {
            let block = if context.gain == 1.0 {
                block
            } else {
                scaled.clear();
                scaled.extend(block.iter().map(|x| x * context.gain));
                &scaled
            };
            if let Some(meter) = meter.as_deref_mut() {
                measure(meter, block);
            }
            peak = block.iter().fold(peak, |peak, x| peak.max(x.abs()));
            file.write(block)
        },
        done,
    );
    let seconds = match rendered {
        Ok(seconds) => seconds,
        Err(message) => {
            drop(file);
            if context.progress.cancelled() {
                remove_unfinished(&job.path);
            }
            return Err(message);
        }
    };
    finish_file(&job.path, context, file, Ok(()))?;
    Ok(Rendered { seconds, peak })
}

/// Give the message of an error of the file at `path`.
fn write_error(path: &Path, error: &std::io::Error) -> String {
    format!("Cannot write {}: {error}", path.display())
}

/// Remove a file that is not complete. A failed removal leaves a broken file,
/// which is no worse than the cancel itself.
fn remove_unfinished(path: &Path) {
    let _ = fs::remove_file(path);
}

/// Make the file of `job` with the format and the tags of the export.
fn create_file(
    project: &Project,
    job: &ExportJob,
    context: &ExportContext<'_>,
) -> Result<AudioExport, String> {
    let request = context.request;
    let mp3 = request
        .mp3
        .settings(&job.path, request.content, project, context.settings.tempo);
    AudioExport::create(
        &job.path,
        request.file_type,
        request.format,
        request.dither,
        &mp3,
        context.sample_rate,
        EXPORT_CHANNELS,
    )
    .map_err(|e| write_error(&job.path, &e))
}

/// Finish the file at `path` after the write of its samples gave `written`,
/// or remove it if the export is cancelled.
fn finish_file(
    path: &Path,
    context: &ExportContext<'_>,
    file: AudioExport,
    written: std::io::Result<()>,
) -> Result<(), String> {
    if context.progress.cancelled() {
        drop(file);
        remove_unfinished(path);
        return Err(EXPORT_CANCELLED.into());
    }
    written
        .and_then(|()| file.finish())
        .map_err(|e| write_error(path, &e))
}

/// Render the audio of `job` into `sink`, without the gain of `context`.
/// Gives the length in seconds.
///
/// # Errors
///
/// Gives a message for an error of `sink` and for a cancelled export.
fn render_audio(
    job: &ExportJob,
    context: &ExportContext<'_>,
    workers: usize,
    mut sink: impl FnMut(&[f32]) -> std::io::Result<()>,
    done: impl FnMut(f32),
) -> Result<f64, String> {
    let (settings, sample_rate) = (context.settings, context.sample_rate);
    let (memory, warnings) =
        memory_project(&job.project, settings.tempo, sample_rate, context.options);
    for warning in &warnings {
        tracing::warn!(warning, "Export");
    }
    let render_settings = RenderSettings {
        sample_rate,
        start: job.start,
        end: job.end,
        tail_seconds: context.request.tail_seconds,
        limiter: job.limiter,
        workers,
    };
    let timeline = memory.song().timeline(
        f64::from(sample_rate),
        settings.tempo,
        settings.time_signature,
    );
    let seconds = (render_settings.range_frames_in(&timeline) + render_settings.tail_frames())
        as f64
        / f64::from(sample_rate);
    // The export has its own plugin instances: the live engine keeps its instances.
    let mut host = PluginHost::new(context.plugins.clone());
    let rendered = render_with(
        &memory,
        settings,
        &render_settings,
        &mut host,
        |block| {
            if context.progress.cancelled() {
                return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
            }
            sink(block)
        },
        done,
    );
    if context.progress.cancelled() {
        return Err(EXPORT_CANCELLED.into());
    }
    rendered.map_err(|e| write_error(&job.path, &e))?;
    Ok(seconds)
}

/// Decode an exported file and measure its loudness and true peak.
fn decoded_loudness(
    path: &Path,
    sample_rate: u32,
    options: &ImportOptions,
) -> Result<sounder_engine::Loudness, String> {
    // The rate of the file: no resampler changes the peaks.
    let options = ImportOptions {
        sample_rate,
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let imported = import_audio_file(path, &options)
        .map_err(|e| format!("Cannot measure {}: {e}", path.display()))?;
    let ImportedSource::Memory(buffer) = imported.source else {
        return Err(format!(
            "Cannot measure {}: no audio in memory.",
            path.display()
        ));
    };
    let left = buffer.channel(0).unwrap_or_default();
    let right = buffer.channel(1).unwrap_or(left);
    Ok(LoudnessMeter::measure(
        left,
        right,
        buffer.sample_rate() as f32,
    ))
}

/// Give the range of an export in ticks.
pub fn range_ticks(project: &Project, settings: &EngineSettings, range: ExportRange) -> (f64, f64) {
    match range {
        ExportRange::Arrangement => (0.0, project.arrangement_end(settings.tempo)),
        ExportRange::Loop => (settings.loop_range.start(), settings.loop_range.end()),
        ExportRange::Bars(first, last) => {
            let timeline = project.song().timeline(
                f64::from(EXPORT_RATE),
                settings.tempo,
                settings.time_signature,
            );
            (timeline.bar_tick(first), timeline.bar_tick(last + 1))
        }
        ExportRange::Ticks(start, end) => (start, end),
    }
}

/// Give the files of an export.
fn export_jobs(
    project: &Project,
    settings: &EngineSettings,
    request: &ExportRequest,
) -> Result<Vec<ExportJob>, String> {
    let extension = request.file_type.extension();
    let path = request.path.with_extension(extension);
    let (start, end) = range_ticks(project, settings, request.range);
    let jobs: Vec<ExportJob> = match request.content {
        ExportContent::Mix | ExportContent::Track => {
            vec![ExportJob {
                path,
                project: project.clone(),
                start,
                end,
                limiter: request.content == ExportContent::Mix,
            }]
        }
        ExportContent::Stems => project
            .tracks()
            .iter()
            .enumerate()
            .map(|(index, track)| ExportJob {
                path: stem_path(&path, &format!("{:02}-{}", index + 1, track.name)),
                project: stem_project(project, track.id),
                start,
                end,
                limiter: false,
            })
            .collect(),
        ExportContent::SessionClips => session_jobs(project, settings.tempo, &path),
    };
    if request.content != ExportContent::SessionClips && end <= start {
        return Err("The range is empty: there is nothing to export.".into());
    }
    if jobs.is_empty() {
        return Err(match request.content {
            ExportContent::SessionClips => "The Session view has no clips.".into(),
            _ => "The project has no tracks: there are no stems.".into(),
        });
    }
    Ok(jobs)
}

/// Give one export job for each clip of the Session view: the stem project of
/// its track, with only that clip on the timeline from tick 0, for one pass.
/// Give the timeline content for the export of a slot clip: one pass from tick 0.
pub(crate) fn slot_content(clip: &SlotClip) -> TimelineContent {
    match clip {
        SlotClip::Audio(audio) => {
            // The warp settings stay: the export renders the clip for its tempo.
            let mut audio = AudioTimelineClip {
                stretched: None,
                ..audio.clone()
            };
            audio.clip.params.start = 0.0;
            audio.clip.params.looped = false;
            TimelineContent::Audio(audio)
        }
        SlotClip::Midi(clip) => TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::clone(clip),
            start: 0.0,
            length: clip.length(),
            offset: 0.0,
        }),
    }
}

/// Give the sum of the lengths of all session clips in ticks at `tempo`, as
/// an export of the session clips renders them.
pub fn session_clips_ticks(project: &Project, tempo: f64) -> f64 {
    project
        .tracks()
        .iter()
        .flat_map(|track| track.slots.iter().flatten())
        .map(|slot| {
            let clip = TimelineClip {
                id: ClipId(0),
                name: String::new(),
                file: None,
                content: slot_content(&slot.clip),
                color: None,
                envelopes: Vec::new(),
            };
            clip.length(tempo).max(0.0)
        })
        .sum()
}

fn session_jobs(project: &Project, tempo: f64, mix: &Path) -> Vec<ExportJob> {
    let mut jobs = Vec::new();
    for track in project.tracks() {
        for (scene, slot) in track.slots.iter().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            let mut job = stem_project(project, track.id);
            if let Some(model) = job.track_mut(track.id) {
                model.clips.clear();
                model.automation.clear();
            }
            let content = slot_content(&slot.clip);
            let Some(id) = job.add_clip(track.id, slot.name.clone(), slot.file.clone(), content)
            else {
                continue;
            };
            let end = job.clip(id).map_or(0.0, |(_, c)| c.end(tempo));
            if end <= 0.0 {
                continue;
            }
            jobs.push(ExportJob {
                path: stem_path(mix, &format!("{}-S{}-{}", track.name, scene + 1, slot.name)),
                project: job,
                start: 0.0,
                end,
                limiter: false,
            });
        }
    }
    jobs
}

/// Give the project of the stem of one track: only that track, without master effects.
fn stem_project(project: &Project, keep: sounder_engine::TrackId) -> Project {
    let mut stem = project.clone();
    let others: Vec<_> = stem
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|id| *id != keep)
        .collect();
    for id in others {
        stem.remove_track(id);
    }
    let master: Vec<_> = stem
        .devices(ChannelTarget::Master)
        .unwrap_or_default()
        .iter()
        .map(|d| d.id)
        .collect();
    for id in master {
        stem.remove_device(id);
    }
    stem
}

/// Give the file of a part of an export: `<dir>/<name>-<part>.<ext>` for the
/// mix file `<dir>/<name>.<ext>`. Characters other than letters, digits and
/// `-` in `part` become `_`.
fn stem_path(mix: &Path, part: &str) -> PathBuf {
    let stem = mix
        .file_stem()
        .map_or_else(|| "export".to_owned(), |s| s.to_string_lossy().into_owned());
    let part: String = part
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let extension = mix
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    mix.with_file_name(format!("{stem}-{part}{extension}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sounder-test-project-io-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_time_for_people_has_the_year_only_when_it_is_another_one() {
        let time = (2026, 12, 24, 23, 5);
        assert_eq!(time_text(time, 2026), "24 Dec, 23:05");
        assert_eq!(time_text(time, 2027), "24 Dec 2026, 23:05");
        // The zone of the computer moves the time by at most 14 hours.
        let (year, month, day, hour, minute) = local_date(1_766_620_800);
        assert_eq!((year, month), (2025, 12));
        assert!((24..=25).contains(&day) && hour < 24 && minute < 60);
        // A damaged file stops nothing.
        assert!(!local_time_text(u64::MAX).is_empty());
    }

    #[test]
    fn a_lock_names_its_process_and_goes_away_with_it() {
        let dir = dir("lock");
        let autosave = dir.join("song.sounder.autosave");
        assert_eq!(lock_path(&autosave), dir.join("song.sounder.autosave.lock"));
        let lock = AutosaveLock::take(&autosave).unwrap();
        assert_eq!(read_lock(&lock_path(&autosave)), Some(std::process::id()));
        // Our own lock is no other Sounder.
        assert_eq!(lock_owner(&autosave, |_| true), None);
        drop(lock);
        assert!(!lock_path(&autosave).exists());
    }

    #[test]
    fn a_lock_of_a_running_sounder_blocks_the_recovery_and_a_stale_lock_does_not() {
        let dir = dir("lock-owner");
        let autosave = dir.join("song.sounder.autosave");
        fs::write(lock_path(&autosave), "4194303").unwrap();
        assert_eq!(
            lock_owner(&autosave, |pid| pid == 4_194_303),
            Some(4_194_303)
        );
        // A crash leaves the lock, but its process does not run.
        assert_eq!(lock_owner(&autosave, |_| false), None);
        // No running process has this ID: the real check finds no Sounder.
        assert!(!process_runs(4_194_303));
        // The test program has the name `sounder-<hash>`. Windows has no check yet.
        assert_eq!(process_runs(std::process::id()), cfg!(unix));
        let project = dir.join("song.sounder");
        fs::write(&project, "project").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&autosave, "autosave").unwrap();
        assert_eq!(recovery_with(Some(&project), |_| true), None);
        assert_eq!(recovery_with(Some(&project), |_| false), Some(autosave));
    }

    #[test]
    fn dropping_a_lock_keeps_the_lock_of_another_sounder() {
        let dir = dir("lock-other");
        let autosave = dir.join("song.sounder.autosave");
        let lock = AutosaveLock::take(&autosave).unwrap();
        fs::write(lock_path(&autosave), "4194303").unwrap();
        drop(lock);
        assert_eq!(read_lock(&lock_path(&autosave)), Some(4_194_303));
    }

    #[test]
    fn version_names_have_the_utc_time() {
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_797_532_205);
        assert_eq!(backup_name(time, 1), "2026-12-17_18-30-05.sounder");
        assert_eq!(backup_name(time, 3), "2026-12-17_18-30-05-3.sounder");
        assert_eq!(
            backup_name(SystemTime::UNIX_EPOCH, 1),
            "1970-01-01_00-00-00.sounder"
        );
        // A leap day.
        let leap = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(951_782_400);
        assert_eq!(backup_name(leap, 1), "2000-02-29_00-00-00.sounder");
        assert!(is_backup_name("2026-12-17_18-30-05.sounder"));
        assert!(is_backup_name("2026-12-17_18-30-05-12.sounder"));
        for other in [
            "song.sounder",
            "2026-12-17_18-30-05.wav",
            "2026-12-17 18-30-05.sounder",
            "2026-12-17_18-30-05-.sounder",
            "2026-12-17_18-30-05-x.sounder",
            "notes.txt",
        ] {
            assert!(!is_backup_name(other), "{other}");
        }
        assert_eq!(
            backup_label(Path::new("/a/2026-12-17_18-30-05-2.sounder")),
            "2026-12-17 18:30:05 UTC (2)"
        );
        assert_eq!(
            backups_dir(Path::new("/music/song.sounder")),
            PathBuf::from("/music/song.sounder.backups")
        );
    }

    #[test]
    fn twenty_five_saves_keep_twenty_versions_and_other_files() {
        let dir = dir("versions");
        let project = dir.join("song.sounder");
        let folder = backups_dir(&project);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("notes.txt"), "mine").unwrap();
        fs::write(folder.join("old take.sounder"), "mine").unwrap();
        let start = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_797_532_205);
        let mut written = Vec::new();
        for i in 0..25_u64 {
            // Two saves in the same second get two files.
            let time = start + std::time::Duration::from_secs(i / 2);
            written.push(write_backup(&project, &format!("{i}"), time).unwrap());
        }
        let list = backups(&project);
        assert_eq!(list.len(), MAX_BACKUPS);
        // The newest first: the last write is the first item.
        assert_eq!(list[0], written[24]);
        assert_eq!(fs::read_to_string(&list[0]).unwrap(), "24");
        assert_eq!(list[MAX_BACKUPS - 1], written[5]);
        assert!(!written[4].exists());
        assert!(folder.join("notes.txt").exists());
        assert!(folder.join("old take.sounder").exists());
    }

    /// R-3: the copies before "Replace" keep their names and their limit, and no
    /// other file of the autosave folder goes away.
    #[test]
    fn copies_before_replace_have_a_limit_and_leave_other_files() {
        let dir = dir("replace-copies");
        let _ = fs::remove_dir_all(&dir);
        assert!(replace_copies(&dir).is_empty());
        let time = |seconds: u64| SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        let write = |name: &str, seconds| write_replace_copy(&dir, name, name, time(seconds));
        let first = write("My: song", 0).unwrap();
        assert_eq!(
            first.file_name().unwrap(),
            "1970-01-01_00-00-00 My- song before Replace.sounder"
        );
        let same = write("My: song", 0).unwrap();
        assert_ne!(first, same);
        assert_eq!(
            replace_copy_label(&same).as_deref(),
            Some("My- song, 1970-01-01 00:00:00 UTC (2)")
        );
        assert_eq!(replace_copies(&dir), [same.clone(), first.clone()]);
        let others = [
            "untitled.sounder",
            "1970-01-01_00-00-00.sounder",
            "x before Replace.sounder",
        ];
        for other in others {
            fs::write(dir.join(other), "").unwrap();
            assert_eq!(replace_copy_label(&dir.join(other)), None);
        }
        for second in 1..=25 {
            write("Song", second).unwrap();
        }
        let copies = replace_copies(&dir);
        assert_eq!(copies.len(), MAX_REPLACE_COPIES);
        assert_eq!(
            replace_copy_label(&copies[0]).as_deref(),
            Some("Song, 1970-01-01 00:00:25 UTC")
        );
        assert!(!first.exists() && !same.exists());
        // The clock went back: the new copy stays.
        let late = write("Song", 1).unwrap();
        assert!(late.exists());
        assert_eq!(replace_copies(&dir).len(), MAX_REPLACE_COPIES);
        assert!(others.iter().all(|other| dir.join(other).exists()));
        // The folder is a file: an error and no copy.
        let file = dir.join("untitled.sounder");
        assert!(write_replace_copy(&file, "Song", "", time(0)).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn autosave_is_next_to_project_file() {
        assert_eq!(
            autosave_path(Some(Path::new("/music/song.sounder"))),
            PathBuf::from("/music/song.sounder.autosave")
        );
        assert!(autosave_path(None).ends_with("autosave/untitled.sounder"));
    }

    #[test]
    fn recovery_needs_newer_autosave() {
        let dir = dir("recovery");
        let project = dir.join("song.sounder");
        fs::write(&project, "a").unwrap();
        assert_eq!(recovery_candidate(Some(&project)), None);
        // The autosave is written after the project: it is newer.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(autosave_path(Some(&project)), "b").unwrap();
        assert_eq!(
            recovery_candidate(Some(&project)),
            Some(autosave_path(Some(&project)))
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&project, "c").unwrap();
        assert_eq!(recovery_candidate(Some(&project)), None);
    }

    #[test]
    fn project_extension_is_added_once() {
        assert_eq!(
            with_project_extension("a/song".into()),
            PathBuf::from("a/song.sounder")
        );
        assert_eq!(
            with_project_extension("a/song.sounder".into()),
            PathBuf::from("a/song.sounder")
        );
        assert_eq!(
            with_project_extension("a/song.wav".into()),
            PathBuf::from("a/song.wav.sounder")
        );
    }

    #[test]
    fn used_files_and_replace_files_see_the_take_lanes() {
        // D37: collect and relink read only the clips of the main lane.
        use sounder_model::{MidiArrangementClip, MidiClip, TimelineContent};

        let mut project = Project::new();
        let track = project.add_track("a");
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: std::sync::Arc::new(MidiClip::new(Vec::new(), 960.0, false)),
            start: 0.0,
            length: 960.0,
            offset: 0.0,
        });
        let id = project
            .add_clip(track, "take", Some("/x/take.wav".into()), content)
            .unwrap();
        let (_, clip) = project.remove_clip(id).unwrap();
        project.add_take(track, &[clip]).unwrap();
        assert_eq!(used_files(&project), [PathBuf::from("/x/take.wav")]);
        let paths = HashMap::from([(PathBuf::from("/x/take.wav"), PathBuf::from("/y/take.wav"))]);
        replace_files(&mut project, &paths);
        assert_eq!(used_files(&project), [PathBuf::from("/y/take.wav")]);
    }

    #[test]
    fn copy_files_copies_and_renames_on_clash() {
        let dir = dir("copy");
        let (a, b) = (dir.join("x/loop.wav"), dir.join("y/loop.wav"));
        fs::create_dir_all(a.parent().unwrap()).unwrap();
        fs::create_dir_all(b.parent().unwrap()).unwrap();
        fs::write(&a, "first").unwrap();
        fs::write(&b, "second").unwrap();
        let target = dir.join("project/audio");
        let missing = dir.join("missing.wav");
        let (copied, errors) = copy_files(&[a.clone(), b.clone(), missing], &target);
        assert_eq!(errors.len(), 1);
        assert_eq!(copied[&a], target.join("loop.wav"));
        assert_eq!(copied[&b], target.join("loop-2.wav"));
        assert_eq!(
            fs::read_to_string(target.join("loop-2.wav")).unwrap(),
            "second"
        );
        // The sources stay.
        assert!(a.is_file() && b.is_file());
        // A second collect uses the same copies.
        let (again, _) = copy_files(&[a.clone(), b], &target);
        assert_eq!(again[&a], target.join("loop.wav"));
        assert_eq!(fs::read_dir(&target).unwrap().count(), 2);
    }

    #[test]
    fn template_names_are_safe_file_names() {
        let path = template_path("My / set");
        assert_eq!(path.file_name().unwrap(), "My _ set.sounder");
        assert!(path.starts_with(templates_dir()));
        assert_eq!(template_path("  ").file_name().unwrap(), "Template.sounder");
    }

    fn demo_options() -> ImportOptions {
        ImportOptions {
            sample_rate: 48_000,
            cache_dir: std::env::temp_dir().join("sounder-test-demo"),
            stream_threshold: u64::MAX,
        }
    }

    /// Export `request` of `project` with `workers` worker threads. Give the
    /// summary and the bytes of each file.
    fn export_bytes(
        project: &Project,
        settings: &EngineSettings,
        request: &ExportRequest,
        workers: usize,
    ) -> (ExportSummary, Vec<Vec<u8>>) {
        let context = ExportContext {
            settings,
            request,
            sample_rate: 48_000,
            plugins: &Catalog::default(),
            options: &demo_options(),
            progress: &ExportProgress::default(),
            gain: 1.0,
            workers,
        };
        let summary = export_in(project, &context).unwrap();
        let bytes = summary.files.iter().map(|f| fs::read(f).unwrap()).collect();
        (summary, bytes)
    }

    #[test]
    fn the_worker_threads_do_not_change_the_bytes_of_the_mix_and_the_stems() {
        // P-1: the mix order does not change with the pool (decision 2026-12-15).
        let demo = crate::demo::find_dir()
            .unwrap()
            .join(crate::demo::PROJECT_FILE);
        let loaded = crate::controller::read_project(&demo).unwrap();
        let settings = crate::controller::engine_settings(&loaded.transport);
        // One load for all exports: the decode of the files is most of the
        // time of a debug build. The exports then find the audio in memory.
        let (project, warnings) =
            memory_project(&loaded.project, settings.tempo, 48_000, &demo_options());
        assert!(warnings.is_empty(), "{warnings:?}");
        let out = dir("export-workers");
        let request = |name: &str, content, last_bar| ExportRequest {
            path: out.join(name),
            file_type: FileType::Wav,
            format: WavFormat::Float32,
            dither: false,
            range: ExportRange::Bars(3, last_bar),
            tail_seconds: 0.5,
            content,
            mp3: Mp3Options::default(),
            target: None,
        };
        let mix = request("mix", ExportContent::Mix, 4);
        let (one, one_bytes) = export_bytes(&project, &settings, &mix, 0);
        let (pooled, pooled_bytes) = export_bytes(&project, &settings, &mix, 3);
        assert_eq!((one.threads, pooled.threads), (1, 4));
        assert!(one_bytes[0].len() > 500_000);
        assert!(one_bytes == pooled_bytes, "the mix bytes differ");
        assert_eq!(one.loudness, pooled.loudness);
        // The stems render four at a time. Each file is the file of one thread.
        let stems = request("stems", ExportContent::Stems, 3);
        let (one, one_bytes) = export_bytes(&project, &settings, &stems, 0);
        let (pooled, pooled_bytes) = export_bytes(&project, &settings, &stems, 3);
        assert_eq!(one.files, pooled.files);
        assert_eq!(pooled.threads, 4.min(pooled.files.len()));
        assert!(one_bytes.len() > 4);
        assert!(one_bytes == pooled_bytes, "the stem bytes differ");
        fs::remove_dir_all(out).unwrap();
    }

    /// A project with two tracks: a bass tone and short noise hits, in files of
    /// `out`. The mix is quiet, with high peaks.
    fn hits_and_bass(out: &Path) -> crate::controller::Controller {
        let mut c = crate::controller::offline_controller();
        let mut state = 0x1234_5678_u32;
        let mut hit = |n: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let decay = (-((n % 24_000) as f32) / 1_500.0).exp();
            0.5 * decay * (state as f32 / u32::MAX as f32 * 2.0 - 1.0)
        };
        let bass = |n: usize| 0.06 * (std::f32::consts::TAU * 110.0 * n as f32 / 48_000.0).sin();
        let parts: [(&str, &mut dyn FnMut(usize) -> f32); 2] =
            [("hits", &mut hit), ("bass", &mut { bass })];
        for (name, sample) in parts {
            let track = c
                .add_track(crate::controller::NewTrack::Audio, None)
                .unwrap();
            let file = out.join(format!("{name}.wav"));
            let spec = hound::WavSpec {
                channels: 2,
                sample_rate: 48_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut writer = hound::WavWriter::create(&file, spec).unwrap();
            for n in 0..4 * 48_000 {
                let value = sample(n);
                writer.write_sample(value).unwrap();
                writer.write_sample(value).unwrap();
            }
            writer.finalize().unwrap();
            c.add_clip_from_file(track, file, 0.0).unwrap();
        }
        assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
        c
    }

    #[test]
    fn an_export_reaches_its_loudness_or_its_true_peak_limit() {
        let out = dir("export-lufs");
        let c = hits_and_bass(&out);
        let (project, _) = memory_project(c.project(), 120.0, 48_000, &demo_options());
        let export = |name: &str, file_type, format, target: Option<LoudnessTarget>, content| {
            let request = ExportRequest {
                path: out.join(name),
                file_type,
                format,
                dither: true,
                range: ExportRange::Arrangement,
                tail_seconds: 0.0,
                content,
                mp3: Mp3Options {
                    sample_rate: 48_000,
                    ..Mp3Options::default()
                },
                target,
            };
            export_bytes(&project, c.settings(), &request, 0).0
        };
        let mix = ExportContent::Mix;
        let plain = export("plain", FileType::Wav, WavFormat::Float32, None, mix);
        assert_eq!((plain.target, plain.target_text()), (None, None));
        let before = plain.loudness.unwrap();
        let near = |lufs: f32, true_peak: f32| Some(LoudnessTarget { lufs, true_peak });
        // The first target has room, the second one goes against the true peak.
        let targets = [
            (near(before.integrated + 1.0, -1.0), true),
            (near(before.integrated + 20.0, -1.0), false),
            (near(before.integrated - 6.0, -1.0), true),
        ];
        for (index, (target, reached)) in targets.into_iter().enumerate() {
            let aim = target.unwrap();
            for (file_type, format) in [
                (FileType::Wav, WavFormat::Float32),
                (FileType::Wav, WavFormat::Int16),
                (FileType::Flac, WavFormat::Int24),
                (FileType::Mp3, WavFormat::Int16),
            ] {
                let name = format!("{index}-{format:?}");
                let summary = export(&name, file_type, format, target, mix);
                let result = summary.target.unwrap();
                // Measure the file that the user gets.
                let file = decoded_loudness(&summary.files[0], 48_000, &demo_options()).unwrap();
                let case = format!("{name} {file_type:?} {result:?} {file:?}");
                assert!(file.true_peak <= aim.true_peak + 0.02, "{case}");
                assert!(
                    (file.integrated - result.loudness.integrated).abs() < 0.05,
                    "{case}"
                );
                assert!(
                    (file.true_peak - result.loudness.true_peak).abs() < 0.05,
                    "{case}"
                );
                if reached {
                    assert!((file.integrated - aim.lufs).abs() < 0.1, "{case}");
                    assert_eq!(result.missing_db(), 0.0, "{case}");
                } else {
                    // The gain uses the full room under the limit.
                    assert!(file.true_peak > aim.true_peak - 0.6, "{case}");
                    let missing = aim.lufs - file.integrated;
                    assert!((result.missing_db() - missing).abs() < 0.1, "{case}");
                    assert!(summary.target_text().unwrap().contains("not reached"));
                }
                assert_eq!(summary.lossy_warning(), None);
            }
        }
        // No temporary file stays.
        let names: Vec<String> = fs::read_dir(&out)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| !n.contains("render")), "{names:?}");

        // One constant gain: the file is the plain mix times the gain. The
        // stems with the target add up to it.
        let read = |path: &Path| -> Vec<f32> {
            let mut reader = hound::WavReader::open(path).unwrap();
            reader.samples::<f32>().map(Result::unwrap).collect()
        };
        let target = targets[0].0;
        let scaled = export("scaled", FileType::Wav, WavFormat::Float32, target, mix);
        let gain = sounder_core::level::db_to_gain(scaled.target.unwrap().gain_db);
        let (plain, scaled) = (read(&plain.files[0]), read(&scaled.files[0]));
        assert_eq!(plain.len(), scaled.len());
        assert!(plain.iter().zip(&scaled).all(|(a, b)| a * gain == *b));
        let stems = export(
            "stems",
            FileType::Wav,
            WavFormat::Float32,
            target,
            ExportContent::Stems,
        );
        assert_eq!(stems.files.len(), 2);
        assert!((stems.target.unwrap().loudness.integrated - target.unwrap().lufs).abs() < 0.05);
        let parts: Vec<Vec<f32>> = stems.files.iter().map(|f| read(f)).collect();
        for (n, mix) in scaled.iter().enumerate() {
            let sum: f32 = parts.iter().map(|p| p[n]).sum();
            assert!((sum - mix).abs() < 1e-5, "{n}: {sum} {mix}");
        }
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn a_target_without_a_result_gives_a_clear_message() {
        let out = dir("export-lufs-edges");
        let request = |content| ExportRequest {
            path: out.join("mix"),
            file_type: FileType::Wav,
            format: WavFormat::Int16,
            dither: false,
            range: ExportRange::Bars(1, 1),
            tail_seconds: 0.0,
            content,
            mp3: Mp3Options::default(),
            target: Some(LoudnessTarget::default()),
        };
        let mut c = crate::controller::offline_controller();
        c.add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        let run = |request: &ExportRequest, progress: &ExportProgress| {
            export(
                c.project(),
                c.settings(),
                request,
                48_000,
                &Catalog::default(),
                &demo_options(),
                progress,
            )
        };
        // Silence keeps its level.
        let silent = run(&request(ExportContent::Mix), &ExportProgress::default()).unwrap();
        assert_eq!(silent.target.unwrap().gain_db, 0.0);
        assert!(silent.target_text().unwrap().contains("silent"));
        // Session clips have no mix.
        let clips = run(
            &request(ExportContent::SessionClips),
            &ExportProgress::default(),
        );
        assert!(clips.unwrap_err().contains("not for the session clips"));
        // A cancelled export leaves no file.
        fs::remove_file(&silent.files[0]).unwrap();
        let progress = ExportProgress::default();
        progress.cancel();
        let cancelled = run(&request(ExportContent::Mix), &progress);
        assert_eq!(cancelled.unwrap_err(), EXPORT_CANCELLED);
        assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn an_mp3_over_its_input_and_over_minus_one_dbtp_gets_a_warning() {
        let loudness = |true_peak| sounder_engine::Loudness {
            true_peak,
            ..Default::default()
        };
        let summary = |decoded, input: Option<f32>| ExportSummary {
            files: Vec::new(),
            seconds: 1.0,
            elapsed: 1.0,
            threads: 1,
            loudness: Some(loudness(decoded)),
            encoder_input: input.map(loudness),
            margin_db: 0.0,
            target: None,
            clipped_files: 0,
            silent_pads: None,
        };
        // D118: the TBM v3 case, -1.1 dBTP into the encoder, -0.6 dBTP out.
        let warning = summary(-0.6, Some(-1.1)).lossy_warning().unwrap();
        assert!(
            warning.contains("-0.6 dBTP") && warning.contains("margin=0.5"),
            "{warning}"
        );
        // Without a limiter the margin goes to -1 dBTP.
        let warning = summary(0.2, Some(-0.3)).lossy_warning().unwrap();
        assert!(warning.contains("margin=1.2"), "{warning}");
        assert_eq!(summary(-1.4, Some(-2.0)).lossy_warning(), None);
        assert_eq!(summary(-0.6, None).lossy_warning(), None);
        // A margin of 0.5 dB that is too small: the next try adds to it.
        let small = ExportSummary {
            margin_db: 0.5,
            ..summary(-0.9, Some(-1.6))
        };
        let warning = small.lossy_warning().unwrap();
        assert!(
            warning.contains("margin=0.7") && warning.contains("near -1.1"),
            "{warning}"
        );
    }

    #[test]
    fn export_ranges_parse_and_give_ticks() {
        assert_eq!(ExportRange::parse("5-8"), Some(ExportRange::Bars(5, 8)));
        assert_eq!(ExportRange::parse("8-5"), None);
        assert_eq!(ExportRange::parse("0-2"), None);
        assert_eq!(ExportRange::parse("1-18446744073709551615"), None);
        let project = Project::new();
        let settings = EngineSettings::default();
        let bar = f64::from(settings.time_signature.ticks_per_bar());
        assert_eq!(
            range_ticks(&project, &settings, ExportRange::Bars(5, 8)),
            (4.0 * bar, 8.0 * bar)
        );
    }

    #[test]
    fn session_jobs_play_each_slot_clip_one_time() {
        use sounder_model::{MidiClip, SlotModel};

        let mut project = Project::new();
        project.add_scene("a");
        project.add_scene("b");
        let keys = project.add_midi_track("Keys", None);
        let other = project.add_track("Drums");
        let clip = Arc::new(MidiClip::new(Vec::new(), 3_840.0, true));
        project.set_slot(
            keys,
            1,
            Some(SlotModel::new("Riff", None, SlotClip::Midi(clip))),
        );
        let jobs = session_jobs(&project, 120.0, Path::new("/out/set.flac"));
        assert_eq!(jobs.len(), 1);
        let job = &jobs[0];
        assert_eq!(job.path, PathBuf::from("/out/set-Keys-S2-Riff.flac"));
        assert_eq!((job.start, job.end), (0.0, 3_840.0));
        // Only the track of the clip, with only that clip on its timeline.
        assert!(job.project.track(other).is_none());
        assert_eq!(job.project.track(keys).unwrap().clips.len(), 1);
    }

    #[test]
    fn stem_paths_follow_the_mix_name() {
        assert_eq!(
            stem_path(Path::new("/out/song.wav"), "03-Bass / Sub"),
            PathBuf::from("/out/song-03-Bass___Sub.wav")
        );
        assert_eq!(
            stem_path(Path::new("/out/song.flac"), "Keys-S2-Riff"),
            PathBuf::from("/out/song-Keys-S2-Riff.flac")
        );
    }

    /// A controller at 48 kHz with the part `order` of a song: 0 is the Verse
    /// (one bar), 1 the Drop (two bars, 90 to 150 BPM). An Intro of one bar comes first.
    fn song_in_order(order: &[usize]) -> crate::controller::Controller {
        use sounder_model::{AutomationOwner, AutomationTarget, Note};

        const BAR: f64 = 3_840.0;
        let mut c = crate::controller::offline_controller();
        let keys = c
            .add_track(
                crate::controller::NewTrack::Midi(Some(
                    crate::controller::InstrumentChoice::Builtin(
                        sounder_model::InstrumentKind::Synth2,
                    ),
                )),
                None,
            )
            .unwrap();
        let audio = c
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        let delay = crate::controller::DeviceChoice::Builtin(sounder_engine::DeviceKind::Delay);
        c.insert_device(sounder_engine::ChannelTarget::Track(keys), None, &delay)
            .unwrap();
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/vocal_word_up.wav");
        let mut at = 0.0;
        for part in std::iter::once(2).chain(order.iter().copied()) {
            let (name, bars, tempo, pitch) = [
                ("Verse", 1.0, 120.0, 60),
                ("Drop", 2.0, 90.0, 48),
                ("Intro", 1.0, 120.0, 72),
            ][part];
            let clip = c.insert_timeline_midi_clip(keys, at, bars * BAR).unwrap();
            // The last note ends with the bar: its tail and its echoes cross the edge.
            let notes = (0..bars as u32 * 4)
                .map(|i| Note::new(f64::from(i) * 960.0, 960.0, pitch + i as u8, 100))
                .collect();
            c.set_notes(crate::controller::ClipRef::Timeline(clip), notes, "Notes")
                .unwrap();
            // Two seconds: one bar at 120 BPM.
            c.add_clip_from_file(audio, file.clone(), at).unwrap();
            for (beat, value) in [
                (0.0, 0.3),
                (1.0, 0.3 + 0.2 * part as f32),
                (3.0, 0.9),
                // A jump at the edge: a ramp over it would go to another value.
                (bars * 4.0 - 1.0 / 960.0, 0.9),
            ] {
                let owner = AutomationOwner::Track(keys);
                let tick = at + beat * 960.0;
                c.add_automation_point(owner, AutomationTarget::Volume, tick, value)
                    .unwrap();
            }
            c.add_tempo_point(at, tempo, false).unwrap();
            if part == 1 {
                c.add_tempo_point(at + BAR + 960.0, 150.0, false).unwrap();
            }
            if part != 2 {
                c.add_locator(at, name);
            }
            at += bars * BAR;
        }
        assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
        c
    }

    #[test]
    fn a_song_with_moved_sections_exports_the_bytes_of_the_song_built_by_hand() {
        let out = dir("export-sections");
        let request = ExportRequest {
            path: out.join("mix"),
            file_type: FileType::Wav,
            format: WavFormat::Float32,
            dither: false,
            range: ExportRange::Arrangement,
            tail_seconds: 1.0,
            content: ExportContent::Mix,
            mp3: Mp3Options::default(),
            target: None,
        };
        let bytes = |c: &crate::controller::Controller| {
            let (project, warnings) =
                memory_project(c.project(), c.settings().tempo, 48_000, &demo_options());
            assert!(warnings.is_empty(), "{warnings:?}");
            export_bytes(&project, c.settings(), &request, 0)
                .1
                .remove(0)
        };
        let mut moved = song_in_order(&[0, 1]);
        let old = bytes(&moved);
        let file = moved.project_file_text();

        moved.move_section(1, 0).unwrap();
        assert!(bytes(&moved) == bytes(&song_in_order(&[1, 0])), "move");
        moved.undo().unwrap();
        assert_eq!(moved.project_file_text(), file);
        assert!(bytes(&moved) == old, "undo");

        moved.duplicate_section(0, 2).unwrap();
        assert!(bytes(&moved) == bytes(&song_in_order(&[0, 1, 0])), "copy");
        moved.undo().unwrap();

        moved.delete_section(0).unwrap();
        assert!(bytes(&moved) == bytes(&song_in_order(&[1])), "delete");
        fs::remove_dir_all(out).unwrap();
    }

    #[test]
    fn a_volume_pump_moves_the_level_of_the_render() {
        use crate::controller::{AutomationShape, ShapeEdit};

        const BEAT: f64 = 960.0;
        let mut c = crate::controller::offline_controller();
        let track = c
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        let out = dir("export-pump");
        // A constant level of 0.5 for four seconds: 8 beats at 120 BPM.
        let file = out.join("level.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut writer = hound::WavWriter::create(&file, spec).unwrap();
        for _ in 0..2 * 4 * 48_000 {
            writer.write_sample(0.5_f32).unwrap();
        }
        writer.finalize().unwrap();
        c.add_clip_from_file(track, file, 0.0).unwrap();
        assert!(c.wait_for_imports(std::time::Duration::from_secs(20)));
        let edit = ShapeEdit {
            shape: AutomationShape::Pump,
            range: (2.0 * BEAT, 6.0 * BEAT),
            cycle: BEAT,
            values: Some((0.1, 1.0)),
        };
        let owner = sounder_model::AutomationOwner::Track(track);
        c.write_automation_shape(owner, sounder_model::AutomationTarget::Volume, edit)
            .unwrap();
        let request = ExportRequest {
            path: out.join("mix"),
            file_type: FileType::Wav,
            format: WavFormat::Float32,
            dither: false,
            range: ExportRange::Arrangement,
            tail_seconds: 0.0,
            content: ExportContent::Mix,
            mp3: Mp3Options::default(),
            target: None,
        };
        let (project, _) = memory_project(c.project(), 120.0, 48_000, &demo_options());
        let (summary, _) = export_bytes(&project, c.settings(), &request, 0);
        let samples: Vec<f32> = hound::WavReader::open(&summary.files[0])
            .unwrap()
            .samples::<f32>()
            .map(Result::unwrap)
            .collect();
        // The level against the level before the range, at a beat of the song.
        let level = |beat: f64| samples[2 * (beat * 24_000.0) as usize] / samples[2 * 24_000];
        for beat in 2..6 {
            let beat = f64::from(beat);
            assert!(level(beat + 0.02) < 0.35, "{beat}: {}", level(beat + 0.02));
            assert!(level(beat + 0.4) > level(beat + 0.1), "{beat}");
            assert!((level(beat + 0.85) - 1.0).abs() < 0.02, "{beat}");
        }
        assert!((level(1.9) - 1.0).abs() < 1e-3 && (level(6.1) - 1.0).abs() < 1e-3);
        fs::remove_dir_all(out).unwrap();
    }
}
