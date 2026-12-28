//! The versions of a project file and the copies before "Replace the arrangement".
//!
//! The names of the files have the time. The cleanup removes only files with this name form.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sounder_core::file_name;
use sounder_model::PROJECT_EXTENSION;

use super::data_dir;
use super::times::civil_date;

/// The name ending of the folder of the versions, after the project file name.
const BACKUPS_SUFFIX: &str = ".backups";

/// The largest number of versions that the backups folder keeps.
pub const MAX_BACKUPS: usize = 20;

/// The end of the name of a copy that Sounder writes before "Replace the arrangement".
const REPLACE_SUFFIX: &str = " before Replace";

/// The largest number of copies before "Replace", over all projects.
pub const MAX_REPLACE_COPIES: usize = 20;

/// Give the folder of the versions of a project file: `<project file>.backups`.
pub fn backups_dir(project: &Path) -> PathBuf {
    let mut name = project.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUPS_SUFFIX);
    project.with_file_name(name)
}

/// Give the name of a version file for a time: the UTC date and time,
/// `YYYY-MM-DD_HH-MM-SS`, and `-N` for the second and later version of the
/// same second (`n` from 1), then the project extension.
pub(super) fn backup_name(time: SystemTime, n: u32) -> String {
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

/// Tell if a file name has the form of a version file of Sounder.
pub(super) fn is_backup_name(name: &str) -> bool {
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
    let project: String = file_name::safe(project, '-').chars().take(80).collect();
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
