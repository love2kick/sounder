//! The rule that removes old versions.
//!
//! For each project file:
//! - all versions of the last 24 hours and of today stay,
//! - then the newest of each day of the last two weeks, and each close without a save,
//! - then the newest of each week.
//!
//! A version with a name always stays, and so does the newest version of each project file. Over
//! the size limit, the oldest versions of all projects go away first. A damaged version never
//! goes away by itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use sounder_model::project_file::ProjectId;

use super::facts::Facts;
use super::files::{Archive, Entry, read_file, version_files};
use crate::project_io::times::local_day;

/// The days with one version for each day.
const DAYS: u64 = 14;

/// The seconds in which all versions stay.
const FRESH: u64 = 24 * 3_600;

/// What the versions of a group share: the project file, days (0) or weeks (1), and the number of
/// the day or the week.
type Group<'a> = (Option<&'a Path>, u64, u64);

/// Thin the versions of the project `id` at the time `now`, then remove the oldest versions of
/// all projects over `limit` bytes. `written` is the new version: it stays.
pub(super) fn thin(archive: &Archive, id: ProjectId, written: &Path, limit: u64, now: u64) {
    for folder in archive.folders_of(id) {
        archive.remove_leftovers(&folder, SystemTime::now());
    }
    for group in groups(&archive.entries_of(id), now) {
        // The newest version of the group stays for all others: it must be good.
        let good = group.iter().position(|path| read_file(path).is_ok());
        for old in good.map_or(&[][..], |good| &group[good + 1..]) {
            // A failed removal keeps one more version: no harm.
            let _ = fs::remove_file(old);
        }
    }
    limit_size(archive, written, limit);
}

/// Give the groups of versions of which only one stays, each with the newest first. `entries`
/// has the newest first.
pub(super) fn groups(entries: &[Entry], now: u64) -> Vec<Vec<PathBuf>> {
    let today = local_day(now);
    let mut groups: Vec<(Group<'_>, Vec<PathBuf>)> = Vec::new();
    for entry in entries {
        let Some(facts) = &entry.facts else {
            continue;
        };
        let age = now.saturating_sub(facts.time);
        let days = today.saturating_sub(local_day(facts.time));
        if facts.name.is_some() || age < FRESH || days == 0 || days <= DAYS && facts.unsaved {
            continue;
        }
        let day = local_day(facts.time);
        // 1970-01-01 was a Thursday: a week starts on Monday.
        let (kind, number) = if days <= DAYS {
            (0, day)
        } else {
            (1, (day + 3) / 7)
        };
        let key = (facts.file.as_deref(), kind, number);
        match groups.iter_mut().find(|(known, _)| *known == key) {
            Some((_, paths)) => paths.push(entry.path.clone()),
            None => groups.push((key, vec![entry.path.clone()])),
        }
    }
    let groups = groups.into_iter().map(|(_, paths)| paths);
    groups.filter(|paths| paths.len() > 1).collect()
}

/// Remove the oldest versions of all projects until the archive has at most `limit` bytes.
fn limit_size(archive: &Archive, written: &Path, limit: u64) {
    let files = archive.folders().into_iter();
    let mut size: u64 = files
        .flat_map(|folder| version_files(&folder))
        .map(|(_, size)| size)
        .sum();
    if size <= limit {
        return;
    }
    for entry in oldest(&archive.all_entries()) {
        if size <= limit {
            break;
        }
        if entry.path != written && fs::remove_file(&entry.path).is_ok() {
            size -= entry.size;
        }
    }
}

/// Give the versions that can go away for the size, the oldest first. `entries` has the newest
/// first. The newest version of each project file is not in the list.
pub(super) fn oldest(entries: &[Entry]) -> Vec<&Entry> {
    let mut newest: Vec<(Option<&Path>, Option<&Path>)> = Vec::new();
    let mut list = Vec::new();
    for entry in entries {
        let Some(Facts { name, file, .. }) = &entry.facts else {
            continue;
        };
        let project = (entry.path.parent(), file.as_deref());
        if !newest.contains(&project) {
            newest.push(project);
        } else if name.is_none() {
            list.push(entry);
        }
    }
    list.reverse();
    list
}
