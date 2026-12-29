//! The archive on the disk: write, read back, thin, two programs, a full disk and a kill.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use sounder_core::wake::Wake;
use sounder_model::project_file::ProjectId;
use sounder_test_dir::TestDir;

use super::files::{Entry, read_file, temporary, version_files};
use super::thinning::{groups, oldest, thin};
use super::*;

const DAY: u64 = 86_400;

/// 2026-12-17 18:30:05 UTC, a Thursday.
const NOW: u64 = 1_797_532_205;

const ID: ProjectId = ProjectId::new(0x00ab_cdef);

fn archive(dir: &TestDir) -> Archive {
    Archive::new(dir.join("archive"))
}

fn facts(time: u64) -> Facts {
    Facts {
        time,
        reason: Reason::Save,
        unsaved: false,
        name: None,
        project: "My: song".into(),
        file: Some(PathBuf::from("/music/My song.sounder")),
        tracks: 3,
        tempo: 120.5,
    }
}

/// Give an entry of a list without a file on the disk.
fn entry(facts: Facts) -> Entry {
    Entry {
        path: PathBuf::from(format!("/a/x {ID}/{}", facts.time)),
        facts: Some(facts),
        size: 10,
    }
}

/// Give the times of the versions of the project in the archive, the newest first.
fn times(archive: &Archive) -> Vec<u64> {
    let entries = archive.entries_of(ID);
    entries
        .iter()
        .filter_map(|e| Some(e.facts.as_ref()?.time))
        .collect()
}

/// Send the text `text` of a project to `writer`.
fn send(writer: &mut ArchiveWriter, reason: Reason, text: &str, saved: &str) -> Done {
    let text = text.to_owned();
    let facts = Facts {
        time: unix_now(),
        reason,
        ..facts(0)
    };
    writer.send(Order::Write(Snapshot {
        id: ID,
        facts,
        text: Box::new(move || Ok(text)),
        saved: Arc::from(saved),
        same: None,
        limit: u64::MAX,
    }));
    let mut done = writer.finish(Duration::from_secs(60));
    assert_eq!(done.len(), 1);
    done.remove(0)
}

fn path(done: Done) -> PathBuf {
    done.result.unwrap().expect("a version")
}

#[test]
fn a_version_is_a_gzip_file_with_its_facts() {
    let dir = TestDir::new("archive-write");
    let archive = archive(&dir);
    let all = Facts {
        unsaved: true,
        reason: Reason::Close,
        name: Some("vor dem Mix ä".into()),
        ..facts(NOW)
    };
    let path = archive.write(ID, &all, "the text ä\n").unwrap();
    let name = path.strip_prefix(archive.dir()).unwrap();
    let folder = format!("My- song {ID}");
    assert_eq!(
        name,
        Path::new(&folder).join("2026-12-17_18-30-05.sounder.gz")
    );
    assert_eq!(
        read_file(&path).unwrap(),
        (all.clone(), "the text ä\n".into())
    );
    assert_eq!(archive.entries_of(ID)[0].facts, Some(all));
    // The renamed project keeps its folder, and the same second gives another name.
    let renamed = Facts {
        project: "Other".into(),
        ..facts(NOW)
    };
    let second = archive.write(ID, &renamed, "b").unwrap();
    assert_eq!(
        second,
        path.with_file_name("2026-12-17_18-30-05-2.sounder.gz")
    );
    assert_eq!(archive.entries_of(ID)[0].path, second);
    // No temporary file stays.
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2);
    // A reason of a newer version reads as "Other".
    let text = facts(1).to_text().unwrap().replace("save", "by_magic");
    assert_eq!(Facts::parse(text.as_bytes()).unwrap().reason, Reason::Other);
}

#[test]
fn the_same_state_makes_no_second_version() {
    let dir = TestDir::new("archive-same");
    let mut writer = ArchiveWriter::new(archive(&dir), Wake::new(), true);
    let first = path(send(&mut writer, Reason::Save, "a", "a"));
    assert_eq!(path(send(&mut writer, Reason::Close, "a", "a")), first);
    // Another program (or the next start) compares with the file.
    let mut other = ArchiveWriter::new(archive(&dir), Wake::new(), true);
    assert_eq!(path(send(&mut other, Reason::Open, "a", "a")), first);
    // A change makes one, and a close without a save has its mark.
    let timer = path(send(&mut writer, Reason::Timer, "b", "a"));
    let close = path(send(&mut writer, Reason::Close, "b", "a"));
    assert_ne!(timer, close);
    assert!(read_file(&close).unwrap().0.unsaved && !read_file(&timer).unwrap().0.unsaved);
    assert_eq!(path(send(&mut writer, Reason::Close, "b", "a")), close);
    // A version by hand is always a new file.
    assert_ne!(path(send(&mut writer, Reason::ByHand, "b", "a")), close);
}

/// A path that is no text does not stop the archive.
#[cfg(unix)]
#[test]
fn a_path_that_is_no_text_gets_versions() {
    use std::os::unix::ffi::OsStrExt;
    let dir = TestDir::new("archive-path");
    let archive = archive(&dir);
    let file = PathBuf::from(std::ffi::OsStr::from_bytes(b"/music/\xff.sounder"));
    let odd = Facts {
        file: Some(file.clone()),
        ..facts(NOW)
    };
    archive.write(ID, &odd, "a").unwrap();
    let read = archive.entries_of(ID)[0].facts.clone().unwrap();
    assert!(read.is_of(Some(&file)) && !read.is_of(None));
}

#[test]
fn a_new_project_without_a_change_makes_no_version() {
    let dir = TestDir::new("archive-new");
    let archive = archive(&dir);
    let mut writer = ArchiveWriter::new(archive.clone(), Wake::new(), true);
    let mut order = |text: &'static str, saved: &str| {
        writer.send(Order::Write(Snapshot {
            id: ID,
            facts: Facts {
                file: None,
                reason: Reason::Close,
                ..facts(NOW)
            },
            text: Box::new(move || Ok(text.into())),
            saved: Arc::from(saved),
            same: None,
            limit: u64::MAX,
        }));
        writer.poll().unwrap().result.unwrap()
    };
    assert_eq!(order("template", "template"), None);
    assert!(!archive.dir().exists());
    assert!(order("changed", "template").is_some());
}

/// A cut file, a changed byte and a file with other content: the list shows them, no read
/// gives a wrong text, and nothing deletes them.
#[test]
fn a_damaged_version_is_told_and_stays() {
    let dir = TestDir::new("archive-damage");
    let archive = archive(&dir);
    let text = "a line of a project\n".repeat(500);
    let damage: [fn(&mut Vec<u8>); 4] = [
        |bytes| bytes.truncate(bytes.len() - 5),
        |bytes| bytes.truncate(30),
        |bytes| {
            let middle = bytes.len() - 20;
            bytes[middle] ^= 0x40;
        },
        |bytes| *bytes = b"not a gzip file".to_vec(),
    ];
    let old = NOW - 400 * DAY;
    let mut damaged = Vec::new();
    for (index, change) in damage.into_iter().enumerate() {
        let path = archive
            .write(ID, &facts(old + index as u64), &text)
            .unwrap();
        let mut bytes = fs::read(&path).unwrap();
        change(&mut bytes);
        fs::write(&path, bytes).unwrap();
        assert!(read_file(&path).is_err() && read_version(&path, None).is_err());
        damaged.push(path);
    }
    let good = archive.write(ID, &facts(old - 10), &text).unwrap();
    let last = archive.write(ID, &facts(NOW), &text).unwrap();
    assert_eq!(archive.entries_of(ID).len(), 6);
    // The damaged versions are newer in the same week: the good one still stays.
    thin(&archive, ID, &last, u64::MAX, NOW);
    assert!(good.exists() && last.exists());
    // Those without a header do not go away for the size.
    thin(&archive, ID, &last, 0, NOW);
    assert!(last.exists() && damaged[1].exists() && damaged[3].exists());
}

/// The list, the thinning rule and the names with one version for each hour of 60 days.
#[test]
fn old_versions_thin_out_by_their_age() {
    let hour = 3_600;
    let mut entries: Vec<Entry> = (0..60 * 24)
        .map(|index| entry(facts(NOW - index * hour)))
        .collect();
    let mark = |entries: &mut Vec<Entry>, index: usize, change: fn(&mut Facts)| {
        change(entries[index].facts.as_mut().unwrap());
        entries[index].path.clone()
    };
    let named = mark(&mut entries, 1_000, |f| f.name = Some("x".into()));
    let unsaved = mark(&mut entries, 100, |f| f.unsaved = true);
    let old_unsaved = mark(&mut entries, 1_001, |f| f.unsaved = true);
    let groups = groups(&entries, NOW);
    let gone: Vec<&PathBuf> = groups.iter().flat_map(|group| &group[1..]).collect();
    let stays = |path: &PathBuf| !gone.contains(&path);
    assert!(stays(&named) && stays(&unsaved) && !stays(&old_unsaved));
    // All of the last 24 hours.
    assert!(entries[..24].iter().all(|entry| stays(&entry.path)));
    let left = |from: usize, to: usize| {
        let part = &entries[from * 24..to * 24];
        part.iter().filter(|entry| stays(&entry.path)).count()
    };
    // One for each day, the unsaved one, and a part of a day at each end.
    let days = left(1, 14);
    assert!((13..=38).contains(&days), "{days}");
    assert!((2..=3).contains(&left(3, 5)), "{}", left(3, 5));
    // One for each week, and the one with a name.
    let weeks = left(16, 60);
    assert!((7..=9).contains(&weeks), "{weeks}");
    // The first of a group is its newest.
    assert!(
        groups
            .iter()
            .all(|group| group.windows(2).all(|two| two[0] > two[1]))
    );
}

#[test]
fn two_files_of_one_project_thin_apart() {
    let old = NOW - 30 * DAY;
    let other = |time| Facts {
        file: Some("/music/copy.sounder".into()),
        ..facts(time)
    };
    let entries = [
        entry(facts(old)),
        entry(other(old - 1)),
        entry(facts(old - 2)),
    ];
    let groups = groups(&entries, NOW);
    assert_eq!(groups, [[entries[0].path.clone(), entries[2].path.clone()]]);
}

#[test]
fn the_size_limit_takes_the_oldest_versions_of_all_projects() {
    let dir = TestDir::new("archive-size");
    let archive = archive(&dir);
    let other = ProjectId::new(9);
    let named = Facts {
        name: Some("keep".into()),
        ..facts(NOW - 90)
    };
    let named = archive.write(ID, &named, "n").unwrap();
    let old: Vec<PathBuf> = [80, 70, 60, 50]
        .map(|age| archive.write(ID, &facts(NOW - age), "a").unwrap())
        .to_vec();
    let single = archive.write(other, &facts(NOW - 85), "b").unwrap();
    let size = fs::metadata(&old[0]).unwrap().len();
    thin(&archive, ID, &old[3], archive.size() - size - 1, NOW);
    let left = old.iter().map(|path| path.exists()).collect::<Vec<_>>();
    assert_eq!(left, [false, false, true, true]);
    // The newest of each project, and a version with a name, stay under each limit.
    thin(&archive, ID, &old[3], 1, NOW);
    assert!(old[3].exists() && !old[2].exists() && named.exists() && single.exists());
    assert!(oldest(&archive.all_entries()).is_empty());
}

/// A kill leaves an empty file with the name, and a temporary file: they are no versions, and
/// go away after a day.
#[test]
fn a_kill_during_a_write_leaves_no_version() {
    let dir = TestDir::new("archive-kill");
    let archive = archive(&dir);
    let good = archive.write(ID, &facts(NOW), "good").unwrap();
    let taken = good.with_file_name("2026-12-17_18-30-06.sounder.gz");
    fs::write(&taken, "").unwrap();
    let half = temporary(&taken);
    fs::write(&half, &fs::read(&good).unwrap()[..20]).unwrap();
    let mine = good.with_file_name("notes.txt");
    fs::write(&mine, "").unwrap();
    assert_eq!(times(&archive), [NOW]);
    // The next write takes another name.
    let next = archive.write(ID, &facts(NOW + 1), "next").unwrap();
    assert_eq!(
        next,
        good.with_file_name("2026-12-17_18-30-06-2.sounder.gz")
    );
    let folder = good.parent().unwrap();
    // Another program can write now: only old ones go away.
    archive.remove_leftovers(folder, SystemTime::now());
    assert!(taken.exists() && half.exists());
    archive.remove_leftovers(folder, SystemTime::now() + Duration::from_secs(25 * 3_600));
    assert!(!taken.exists() && !half.exists() && mine.exists() && good.exists());
}

/// Two programs write versions of one project in the same second, and thin them.
#[test]
fn two_programs_write_at_the_same_time() {
    let dir = TestDir::new("archive-two");
    let archive = archive(&dir);
    std::thread::scope(|scope| {
        for program in 0..4 {
            let archive = archive.clone();
            scope.spawn(move || {
                for index in 0..10 {
                    let text = format!("{program} {index}");
                    let path = archive.write(ID, &facts(NOW), &text).unwrap();
                    thin(&archive, ID, &path, u64::MAX, NOW);
                    assert_eq!(read_file(&path).unwrap().1, text);
                }
            });
        }
    });
    assert_eq!(archive.entries_of(ID).len(), 40);
    let texts: std::collections::HashSet<String> = (archive.entries_of(ID).iter())
        .map(|entry| read_file(&entry.path).unwrap().1)
        .collect();
    assert_eq!(texts.len(), 40);
}

/// A full disk: the write fails, no file stays, and the next write works.
#[cfg(target_os = "linux")]
#[test]
fn a_full_disk_leaves_no_version() {
    let dir = TestDir::new("archive-full");
    let archive = archive(&dir);
    let first = archive.write(ID, &facts(NOW), "a").unwrap();
    // `/dev/full` gives the error of a full disk at each write.
    let next = first.with_file_name("2026-12-17_18-30-06.sounder.gz");
    std::os::unix::fs::symlink("/dev/full", temporary(&next)).unwrap();
    let error = archive.write(ID, &facts(NOW + 1), "b").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
    assert_eq!(fs::read_dir(first.parent().unwrap()).unwrap().count(), 1);
    archive.write(ID, &facts(NOW + 1), "b").unwrap();
    assert_eq!(times(&archive), [NOW + 1, NOW]);
}

#[test]
fn a_name_and_a_delete_change_only_versions() {
    let dir = TestDir::new("archive-change");
    let archive = archive(&dir);
    let mut writer = ArchiveWriter::new(archive.clone(), Wake::new(), false);
    let version = path(send(&mut writer, Reason::Save, "a", "a"));
    let mut order = |order| {
        writer.send(order);
        writer.finish(Duration::from_secs(60)).remove(0).result
    };
    order(Order::Rename(version.clone(), "  good  ".into())).unwrap();
    let (facts, text) = read_file(&version).unwrap();
    assert_eq!((facts.name.as_deref(), text.as_str()), (Some("good"), "a"));
    order(Order::Rename(version.clone(), " ".into())).unwrap();
    assert_eq!(read_file(&version).unwrap().0.name, None);

    // Files of the person stay, also with the form of a name in another folder.
    let outside = dir.join("2026-12-17_18-30-05.sounder.gz");
    fs::copy(&version, &outside).unwrap();
    let mine = version.with_file_name("mine.txt");
    fs::write(&mine, "").unwrap();
    for path in [&outside, &mine] {
        assert!(order(Order::Delete(path.clone())).is_err());
        assert!(order(Order::Rename(path.clone(), "x".into())).is_err());
    }
    order(Order::Delete(version.clone())).unwrap();
    assert!(!version.exists() && mine.exists() && outside.exists());
    let again = archive
        .write(ID, &super::Facts { time: 1, ..facts }, "b")
        .unwrap();
    order(Order::Empty).unwrap();
    assert!(!again.exists() && mine.exists());
    assert_eq!(version_files(mine.parent().unwrap()), []);
}

/// The end of the program waits for the writes, but not for ever.
#[test]
fn the_end_waits_with_a_limit() {
    let dir = TestDir::new("archive-end");
    let mut writer = ArchiveWriter::new(archive(&dir), Wake::new(), false);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    writer.send(Order::Write(Snapshot {
        id: ID,
        facts: facts(unix_now()),
        text: Box::new(move || {
            let _ = wait.recv();
            Ok("slow".into())
        }),
        saved: Arc::from(""),
        same: None,
        limit: u64::MAX,
    }));
    assert!(writer.finish(Duration::from_millis(20)).is_empty() && writer.is_busy());
    go.send(()).unwrap();
    assert_eq!(writer.finish(Duration::from_secs(60)).len(), 1);
    assert!(!writer.is_busy());
}
