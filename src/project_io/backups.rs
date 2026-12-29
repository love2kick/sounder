//! The versions that older Sounders wrote: a copy at each save in `<project file>.backups`, and
//! the copies before "Replace the arrangement" in the autosave folder.
//!
//! Sounder writes new versions into the [archive](super::archive). It reads the old ones and
//! never removes them by itself. The names of all versions have the time.

use std::fs;
use std::path::{Path, PathBuf};

use sounder_model::PROJECT_EXTENSION;

use super::data_dir;
use super::times::{civil_date, days_of};

/// The name ending of the folder of the versions, after the project file name.
const BACKUPS_SUFFIX: &str = ".backups";

/// The seconds of a day.
const DAY: u64 = 86_400;

/// The end of the name of a copy that an older Sounder wrote before "Replace the arrangement".
const REPLACE_SUFFIX: &str = " before Replace";

/// Give the folder of the versions of a project file: `<project file>.backups`.
pub fn backups_dir(project: &Path) -> PathBuf {
    let mut name = project.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUPS_SUFFIX);
    project.with_file_name(name)
}

/// Give the name of a version for the time `seconds` (since 1970-01-01): the UTC date and time,
/// `YYYY-MM-DD_HH-MM-SS`, and `-N` for the second and later version of the same second (`n`
/// from 1).
pub(super) fn stamp(seconds: u64, n: u32) -> String {
    let (days, rest) = (seconds / DAY, seconds % DAY);
    let (year, month, day) = civil_date(days);
    let (hour, minute, second) = (rest / 3_600, rest % 3_600 / 60, rest % 60);
    let stamp = format!("{year:04}-{month:02}-{day:02}_{hour:02}-{minute:02}-{second:02}");
    if n > 1 { format!("{stamp}-{n}") } else { stamp }
}

/// Give the time (seconds since 1970-01-01) and the number in the second of a name that
/// [`stamp`] made, or `None` for another name.
pub(super) fn stamp_parts(name: &str) -> Option<(u64, u32)> {
    let number = |range: std::ops::Range<usize>| -> Option<u64> {
        let digits = name.get(range)?;
        let good = digits.bytes().all(|b| b.is_ascii_digit());
        good.then(|| digits.parse().ok()).flatten()
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let time = number(11..13)? * 3_600 + number(14..16)? * 60 + number(17..19)?;
    let count = match name.get(19..)? {
        "" => 1,
        rest => u32::try_from(number(20..19 + rest.len())?).ok()?,
    };
    let seconds = days_of(year, month, day)? * DAY + time;
    // Only the exact name: no other file of a person has this form.
    (stamp(seconds, count) == name).then_some((seconds, count))
}

/// Give the versions that an older Sounder wrote for a project file, the newest first.
pub fn backups(project: &Path) -> Vec<PathBuf> {
    let parts = |path: &Path| {
        let extension = path.extension()? == PROJECT_EXTENSION;
        stamp_parts(path.file_stem()?.to_str()?).filter(|_| extension)
    };
    let entries = fs::read_dir(backups_dir(project)).into_iter().flatten();
    let files = entries.flatten().map(|entry| entry.path());
    let mut files: Vec<PathBuf> = files
        .filter(|path| path.is_file() && parts(path).is_some())
        .collect();
    files.sort_by_key(|path| std::cmp::Reverse(parts(path)));
    files
}

/// Give the folder of the copies before "Replace the arrangement": the autosave
/// folder in the data folder. It is never the folder of the project.
pub fn replace_copies_dir() -> PathBuf {
    data_dir().join("autosave")
}

/// Give the copies that an older Sounder wrote before "Replace the arrangement" into `dir`, the
/// newest first.
pub fn replace_copies(dir: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut files: Vec<PathBuf> = entries
        .map(|e| e.path())
        .filter(|p| p.is_file() && replace_copy_parts(p).is_some())
        .collect();
    files.sort_by_key(|p| std::cmp::Reverse(replace_copy_parts(p).map(|(stamp, _)| stamp)));
    files
}

/// Give the time, the count in the second and the project name of a copy before "Replace", or
/// `None` for another file.
fn replace_copy_parts(path: &Path) -> Option<((u64, u32), String)> {
    if path.extension()? != PROJECT_EXTENSION {
        return None;
    }
    let stem = path.file_stem()?.to_str()?.strip_suffix(REPLACE_SUFFIX)?;
    let (stamp, project) = stem.split_once(' ')?;
    Some((stamp_parts(stamp)?, project.to_owned()))
}

/// Give the project name of a copy before "Replace", or `None` for another file.
pub fn replace_copy_project(path: &Path) -> Option<String> {
    Some(replace_copy_parts(path)?.1)
}
