//! When the controller writes versions, the ID of a project, and files that do not open.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sounder_model::project_file::{FORMAT_VERSION, ProjectId};
use sounder_test_dir::TestDir;

use super::read_project;
use super::tests::saved_edit_project;
use crate::controller::{Controller, NewTrack, NoticeKind, offline_controller};
use crate::project_io::archive::Version;
use crate::project_io::autosave_path;

/// Make a controller with the archive in `dir` and a project with some tracks.
fn song(dir: &Path) -> Controller {
    let (mut c, ..) = saved_edit_project();
    c.use_archive(dir, false);
    c
}

/// Make an empty controller with the archive in `dir`.
fn empty(dir: &Path) -> Controller {
    let mut c = offline_controller();
    c.stop_autosave();
    c.use_archive(dir, false);
    c
}

fn change(c: &mut Controller) {
    c.add_track(NewTrack::Audio, None).unwrap();
}

/// Give all versions of all projects, the oldest first.
fn all(c: &Controller) -> Vec<Version> {
    let mut versions = c.version_lister(true, true)().versions;
    versions.reverse();
    versions
}

fn reasons(c: &Controller) -> Vec<String> {
    all(c).iter().map(Version::reason).collect()
}

fn errors(c: &mut Controller) -> Vec<String> {
    let notices = c.take_notices().into_iter();
    notices
        .filter(|n| n.kind == NoticeKind::Error)
        .map(|n| n.text)
        .collect()
}

#[test]
fn a_save_and_a_close_make_versions_that_open_as_a_copy() {
    let dir = TestDir::new("versions");
    let mut c = song(&dir);
    let tracks = c.project().tracks().len();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    assert!(!dir.join("song.sounder.backups").exists());
    change(&mut c);
    c.save_project(None).unwrap();
    assert_eq!(reasons(&c), ["Save", "Save"]);
    let old = all(&c)[0].clone();
    assert_eq!(
        (old.project(), old.facts.as_ref().unwrap().tracks),
        ("song".into(), tracks)
    );
    // "Do not save": the version has a mark.
    change(&mut c);
    let unsaved = c.project_file_text();
    c.open_version(&old).unwrap();
    assert_eq!(reasons(&c), ["Save", "Save", "Close, not saved"]);
    assert_eq!(
        crate::project_io::archive::read_version_text(&all(&c)[2].path).unwrap(),
        unsaved
    );
    assert_eq!(
        (c.project().tracks().len(), c.project_path()),
        (tracks, None)
    );
    assert!(
        c.project_name().starts_with("song ("),
        "{}",
        c.project_name()
    );
    assert!(!c.is_dirty());
    // The copy without a change makes no version at its close. A changed one belongs to the song.
    c.new_project();
    assert_eq!(all(&c).len(), 3);
    c.open_version(&old).unwrap();
    change(&mut c);
    c.new_project();
    assert_eq!(all(&c).len(), 4);
    // The newest version of the file is not its state: the open makes one.
    c.open_project(&path).unwrap();
    assert_eq!(reasons(&c)[4..], ["Open"]);
    assert_eq!(c.versions(None).unwrap().len(), 5);
}

#[test]
fn a_session_without_a_change_makes_one_version() {
    let dir = TestDir::new("same");
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    drop(c);
    fs::remove_dir_all(dir.join("archive")).unwrap();
    for _ in 0..3 {
        let mut c = empty(&dir);
        c.open_project(&path).unwrap();
        c.end_work_time();
        c.tick();
        c.shutdown();
    }
    assert_eq!(reasons(&empty(&dir)), ["Open"]);
}

#[test]
fn an_older_file_goes_into_the_archive_as_it_was() {
    let dir = TestDir::new("older");
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let id = format!("  id: Some(\"{}\"),\n", ProjectId::in_text(&text).unwrap());
    let old = text.replacen(&id, "", 1);
    let old = old.replacen(&format!("version: {FORMAT_VERSION}"), "version: 57", 1);
    fs::write(&path, &old).unwrap();
    fs::remove_dir_all(dir.join("archive")).unwrap();

    let mut c = empty(&dir);
    c.open_project(&path).unwrap();
    assert!(!c.is_dirty(), "the new ID is no change");
    assert_eq!(reasons(&c), ["Older file format"]);
    let version = &all(&c)[0];
    assert_eq!(
        crate::project_io::archive::read_version_text(&version.path).unwrap(),
        old
    );
    c.shutdown();
    let mut c = empty(&dir);
    assert_eq!(all(&c).len(), 1);
    // The ID comes from the path until the first save, so the versions stay together.
    c.open_project(&path).unwrap();
    change(&mut c);
    c.save_project(None).unwrap();
    assert_eq!(c.versions(None).unwrap().len(), 2);
    let id = read_project(&path).unwrap().id;
    assert_eq!(id, Some(ProjectId::of_path(&path)));
}

#[test]
fn a_project_keeps_its_id_and_a_new_song_gets_one() {
    let dir = TestDir::new("ids");
    let mut c = song(&dir);
    let id = |path: &Path| read_project(path).unwrap().id.expect("an ID");
    let first = c.save_project(Some(dir.join("one"))).unwrap();
    let copy = c.save_project(Some(dir.join("two"))).unwrap();
    assert_eq!(id(&first), id(&copy));
    assert_eq!(c.versions(None).unwrap().len(), 2);
    // A moved file has its versions too.
    let moved = dir.join("moved.sounder");
    fs::rename(&first, &moved).unwrap();
    c.open_project(&moved).unwrap();
    assert!(c.versions(None).unwrap().len() >= 2);
    let template = c.save_template("Archive test").unwrap();
    assert_eq!(read_project(&template).unwrap().id, None);
    c.new_from_template(&template).unwrap();
    let new = c.save_project(Some(dir.join("new"))).unwrap();
    assert_ne!(id(&new), id(&copy));
    assert_eq!(c.versions(None).unwrap().len(), 1);
    // The versions of a file that is not open.
    assert!(c.versions(Some(&moved)).unwrap().len() >= 2);
    fs::remove_file(template).unwrap();
}

#[test]
fn work_with_changes_makes_a_version_after_some_minutes() {
    let dir = TestDir::new("timer");
    let mut c = song(&dir);
    c.save_project(Some(dir.join("song"))).unwrap();
    c.end_work_time();
    c.tick();
    assert_eq!(all(&c).len(), 1, "no change");
    change(&mut c);
    // The first look sees the change, a later one writes.
    c.end_work_time();
    c.tick();
    assert_eq!(all(&c).len(), 1);
    c.end_work_time();
    c.tick();
    assert_eq!(reasons(&c), ["Save", "While you work"]);
    c.end_work_time();
    c.tick();
    assert_eq!(all(&c).len(), 2);
}

#[test]
fn large_steps_make_one_version_before_them() {
    let dir = TestDir::new("steps");
    let mut c = song(&dir);
    for _ in 0..3 {
        change(&mut c);
    }
    let count = c.project().tracks().len();
    for _ in 0..3 {
        let id = c.project().tracks()[0].id;
        c.remove_track(id).unwrap();
    }
    assert_eq!(reasons(&c), ["Before a track delete"]);
    assert_eq!(all(&c)[0].facts.as_ref().unwrap().tracks, count);
    c.archive_before_agent();
    assert_eq!(all(&c).len(), 2);
    let path = c.name_version(" before the mix ").unwrap();
    let named = all(&c)[2].clone();
    assert_eq!(
        (named.path.as_path(), named.name()),
        (path.as_path(), "before the mix")
    );
    assert!(c.name_version(" ").is_err());
}

/// The folder is a file: one message, and the save of the project works.
#[test]
fn an_error_of_the_archive_shows_one_time_and_never_stops_a_save() {
    let dir = TestDir::new("noversion");
    fs::write(dir.join("archive"), "mine").unwrap();
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let told = errors(&mut c);
    assert!(
        told.len() == 1 && told[0].contains("cannot write a version"),
        "{told:?}"
    );
    for _ in 0..3 {
        change(&mut c);
        c.save_project(None).unwrap();
    }
    assert_eq!(errors(&mut c), [""; 0]);
    assert_eq!(fs::read_to_string(&path).unwrap(), c.project_file_text());
    // It works again: the next error shows again.
    fs::remove_file(dir.join("archive")).unwrap();
    change(&mut c);
    c.save_project(None).unwrap();
    assert_eq!(all(&c).len(), 1);
    fs::remove_dir_all(dir.join("archive")).unwrap();
    fs::write(dir.join("archive"), "mine").unwrap();
    change(&mut c);
    c.save_project(None).unwrap();
    assert_eq!(errors(&mut c).len(), 1);
}

#[test]
fn a_damaged_project_offers_its_newest_good_version_and_stays() {
    let dir = TestDir::new("damaged");
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    change(&mut c);
    c.save_project(None).unwrap();
    c.new_project();
    let good = all(&c);
    // The newest version is damaged too.
    let bytes = fs::read(&good[1].path).unwrap();
    fs::write(&good[1].path, &bytes[..bytes.len() / 2]).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let cut = &text[..text.len() / 2];
    fs::write(&path, cut).unwrap();

    let error = c.open_project(&path).unwrap_err();
    assert!(error.contains("newest good copy"), "{error}");
    let broken = c.take_broken_file().expect("the broken file");
    assert_eq!(
        (&broken.file, broken.copy.as_ref().map(|v| &v.path)),
        (&path, Some(&good[0].path))
    );
    assert!(c.take_broken_file().is_none());
    c.open_version(&broken.copy.unwrap()).unwrap();
    // A save to the damaged file puts it aside, two times.
    c.save_project(Some(path.clone())).unwrap();
    let aside = dir.join("song.sounder.unreadable");
    assert_eq!(fs::read_to_string(&aside).unwrap(), cut);
    assert!(read_project(&path).is_ok());
    c.new_project();
    fs::write(&path, "x").unwrap();
    c.save_project(Some(path)).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("song.sounder.unreadable-2")).unwrap(),
        "x"
    );
    // A file that is not there is no broken file.
    assert!(c.open_project(&dir.join("none.sounder")).is_err());
    assert!(c.take_broken_file().is_none());
}

#[test]
fn a_damaged_autosave_stays_under_another_name() {
    let dir = TestDir::new("autosave");
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let autosave = autosave_path(Some(&path));
    fs::write(&autosave, "Sounder(cut").unwrap();
    c.set_recovery(Some(autosave.clone()));
    let error = c.recover().unwrap_err();
    assert!(error.contains("newest good copy"), "{error}");
    let aside = dir.join("song.sounder.autosave.unreadable");
    assert_eq!(c.take_broken_file().unwrap().file, aside);
    assert!(!autosave.exists() && aside.exists());

    // The project file can be damaged when only the autosave opens.
    change(&mut c);
    c.autosave_now();
    fs::write(&path, "cut").unwrap();
    c.set_recovery(Some(autosave.clone()));
    c.recover().unwrap();
    c.save_project(None).unwrap();
    assert_eq!(
        fs::read_to_string(dir.join("song.sounder.unreadable")).unwrap(),
        "cut"
    );

    // An autosave that the person deletes goes into the archive first.
    change(&mut c);
    c.autosave_now();
    let text = fs::read_to_string(&autosave).unwrap();
    let count = all(&c).len();
    c.set_recovery(Some(autosave.clone()));
    c.discard_recovery();
    assert!(!autosave.exists());
    let versions = all(&c);
    assert_eq!(versions.len(), count + 1);
    let last = &versions[count];
    assert_eq!(last.reason(), "Close, not saved");
    assert_eq!(
        crate::project_io::archive::read_version_text(&last.path).unwrap(),
        text
    );
}

#[test]
fn the_versions_of_an_older_sounder_stay_and_open() {
    let dir = TestDir::new("old-versions");
    let mut c = song(&dir);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let old = dir.join("song.sounder.backups/2020-01-02_03-04-05.sounder");
    fs::create_dir_all(old.parent().unwrap()).unwrap();
    fs::copy(&path, &old).unwrap();
    let replaced = dir.join("autosave/2020-01-02_03-04-06 song before Replace.sounder");
    fs::create_dir_all(replaced.parent().unwrap()).unwrap();
    fs::copy(&path, &replaced).unwrap();
    change(&mut c);
    c.save_project(None).unwrap();
    let versions = c.versions(None).unwrap();
    let paths: Vec<&PathBuf> = versions.iter().map(|v| &v.path).collect();
    assert_eq!(paths[2..], [&replaced, &old]);
    let versions = c.version_lister(false, true)().versions;
    assert_eq!(
        versions[3].facts.as_ref().unwrap().tracks + 1,
        c.project().tracks().len()
    );
    c.delete_version(&old);
    assert!(old.exists() && errors(&mut c).len() == 1);
    c.open_version(&versions[3]).unwrap();
    assert_eq!(
        c.project().tracks().len(),
        versions[3].facts.as_ref().unwrap().tracks
    );
}

/// The largest demo with the worker of the program: the calling thread does not wait, and the
/// version is complete at the end. Prints the times for the notes.
#[test]
fn a_large_project_closes_fast() {
    let dir = TestDir::new("large");
    let demo = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
    let demo = [
        demo.join("jcore/neon_sakura_overdrive.sounder"),
        demo.join("demo.sounder"),
    ];
    let demo = demo
        .iter()
        .find(|path| path.is_file())
        .expect("a demo song");
    let path = dir.join("large.sounder");
    fs::copy(demo, &path).unwrap();
    let mut c = offline_controller();
    c.stop_autosave();
    c.use_archive(&dir, true);
    c.open_project(&path).unwrap();
    change(&mut c);
    let start = Instant::now();
    c.archive_close();
    let call = start.elapsed();
    c.finish_archive();
    let close = start.elapsed();
    println!("call {call:?}, on the disk after {close:?}");
    assert_eq!(all(&c).len(), 2);
    assert!(call < Duration::from_millis(500) && close < Duration::from_secs(10));
}
