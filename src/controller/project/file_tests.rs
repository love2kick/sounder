//! The files that a save, an open, an autosave, a collect and an export write and remove.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use sounder_io::export::{FileType, WavExport, WavFormat};
use sounder_model::{
    AudioTimelineClip, ClipModel, ClipParams, ClipSource, MidiClip, Monitor, Project, SlotClip,
    SlotModel, TimelineContent,
};
use sounder_test_dir::TestDir;

use super::tests::saved_edit_project;
use crate::controller::{Controller, NewTrack, NoticeKind, offline_controller};
use crate::project_io::{self, ExportContent, ExportRange, ExportRequest, autosave_path};

/// Give the paths of all files below `dir`, sorted. The versions of a project are one name with
/// their number, because their names have the time.
fn files(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".backups") {
            found.push(format!("{name} {}", fs::read_dir(&path).unwrap().count()));
        } else if path.is_dir() {
            found.extend(files(&path).iter().map(|file| format!("{name}/{file}")));
        } else {
            found.push(name);
        }
    }
    found.sort();
    found
}

/// Make an edit that changes the project text.
fn change(c: &mut Controller) {
    c.add_track(NewTrack::Audio, None).unwrap();
}

/// Take the texts of the notices.
fn told(c: &mut Controller) -> Vec<String> {
    c.take_notices().into_iter().map(|n| n.text).collect()
}

/// Write a short sound file.
fn write_sound(path: &Path, level: f32) {
    let mut wav = WavExport::create(path, WavFormat::Float32, 48_000, 1).unwrap();
    wav.write(&vec![level; 4_800]).unwrap();
    wav.finish().unwrap();
}

/// Make a controller with an audio track that has one clip of the file `path`.
fn song_with_clip(path: &Path) -> Controller {
    let mut c = offline_controller();
    c.stop_autosave();
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let audio = AudioTimelineClip::new(ClipModel {
        source: ClipSource::placeholder(48_000),
        sample_rate: 48_000,
        params: ClipParams::full(4_800, 0.0, 48_000.0),
    });
    let content = TimelineContent::Audio(audio);
    let file = Some(path.to_owned());
    c.project.add_clip(track, "hit", file, content).unwrap();
    c
}

/// Give the file of the first clip of a project.
fn clip_file(project: &Project) -> Option<PathBuf> {
    project.tracks()[0].clips[0].file.clone()
}

#[test]
fn each_step_leaves_the_files_of_the_project() {
    let dir = TestDir::new("file-steps");
    let (mut c, ..) = saved_edit_project();
    let song = c.save_project(Some(dir.join("song"))).unwrap();
    let saved = ["song.sounder", "song.sounder.autosave.lock"];
    let backups = |n: usize| format!("song.sounder.backups {n}");
    assert_eq!(files(&dir), [saved[0], saved[1], &backups(1)]);
    let text = fs::read_to_string(&song).unwrap();
    assert_eq!(text, c.project_file_text());

    // The autosave has the change, the project file has not.
    change(&mut c);
    c.autosave_now();
    let autosave = autosave_path(Some(&song));
    let changed = ["song.sounder", "song.sounder.autosave", saved[1]];
    assert_eq!(
        files(&dir),
        [changed[0], changed[1], changed[2], &backups(1)]
    );
    assert_eq!(
        fs::read_to_string(&autosave).unwrap(),
        c.project_file_text()
    );
    assert_eq!(fs::read_to_string(&song).unwrap(), text);

    // The same text is not written again. The saved text removes the autosave.
    fs::write(&autosave, "a mark").unwrap();
    c.autosave_now();
    assert_eq!(fs::read_to_string(&autosave).unwrap(), "a mark");
    c.undo().unwrap();
    c.autosave_now();
    assert_eq!(files(&dir), [saved[0], saved[1], &backups(1)]);

    // A save removes the autosave and adds a version.
    change(&mut c);
    c.autosave_now();
    assert!(autosave.is_file());
    c.save_project(None).unwrap();
    assert_eq!(files(&dir), [saved[0], saved[1], &backups(2)]);
    let text = fs::read_to_string(&song).unwrap();

    // A save under a new name removes the autosave and the lock of the old file only.
    change(&mut c);
    c.autosave_now();
    c.save_project(Some(dir.join("other"))).unwrap();
    let other = [
        "other.sounder",
        "other.sounder.autosave.lock",
        "other.sounder.backups 1",
    ];
    assert_eq!(
        files(&dir),
        [other[0], other[1], other[2], "song.sounder", &backups(2)]
    );
    assert_eq!(fs::read_to_string(&song).unwrap(), text);

    // An open leaves the autosave of the project before it. The lock goes to the new file.
    change(&mut c);
    c.autosave_now();
    c.open_project(&song).unwrap();
    assert_eq!(
        files(&dir),
        [
            other[0],
            "other.sounder.autosave",
            other[2],
            saved[0],
            saved[1],
            &backups(2)
        ]
    );

    // A new project removes the autosave of the project before it.
    change(&mut c);
    c.autosave_now();
    assert!(autosave.is_file());
    c.new_project();
    assert!(!autosave.exists());
    drop(c);
    assert_eq!(
        files(&dir),
        [
            other[0],
            "other.sounder.autosave",
            other[2],
            saved[0],
            &backups(2)
        ]
    );
}

/// D214: another Sounder can open the old project without a question.
#[test]
fn a_new_project_gives_back_the_lock_of_the_old_one_at_once() {
    let dir = TestDir::new("lock-new");
    let (mut c, ..) = saved_edit_project();
    c.stop_autosave();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let lock = project_io::lock_path(&autosave_path(Some(&path)));
    assert!(lock.exists());
    c.new_project();
    assert!(!lock.exists());

    // A lock and an autosave that another Sounder took in the meantime stay with it.
    c.open_project(&path).unwrap();
    assert!(lock.exists());
    fs::write(&lock, "4194303").unwrap();
    c.open_template(&path, "Copy").unwrap();
    assert_eq!(fs::read_to_string(&lock).unwrap(), "4194303");
}

/// D196: an older build saved a clip of a frozen track after the last scene.
#[test]
fn an_open_tells_the_new_scenes_for_clips_without_a_scene() {
    let dir = TestDir::new("surplus");
    let mut c = offline_controller();
    c.stop_autosave();
    c.add_scene("One");
    let track = c.add_track(NewTrack::Midi(None), None).unwrap();
    c.insert_midi_clip(track, 0, None).unwrap();
    let mut original = c.project.track(track).unwrap().clone();
    original.slots.push(original.slots[0].clone());
    c.project.set_frozen_original(original);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    c.take_notices();
    c.open_project(&path).unwrap();
    assert_eq!(c.project().scenes()[1].name, "Recovered");
    assert!(told(&mut c)[0].contains("\"Recovered\""));
    c.unfreeze(track).unwrap();
    assert!(c.project().slot(track, 1).is_some());
}

#[test]
fn a_save_that_fails_keeps_the_autosave_and_the_state() {
    let dir = TestDir::new("save-fails");
    let (mut c, ..) = saved_edit_project();
    let song = c.save_project(Some(dir.join("song"))).unwrap();
    change(&mut c);
    c.autosave_now();
    // A folder with the name of the file: the rename cannot work.
    fs::remove_file(&song).unwrap();
    fs::create_dir(&song).unwrap();
    let edits = c.last_edits().cloned();
    let before = files(&dir);
    assert_eq!(before.len(), 3, "{before:?}");
    c.take_notices();
    let error = c.save_project(None).unwrap_err();
    assert!(error.starts_with("Cannot save"), "{error}");
    assert_eq!(files(&dir), before);
    assert_eq!(c.last_edits().cloned(), edits);
    assert_eq!(c.project_path(), Some(song.as_path()));
    assert!(c.is_dirty());
    assert!(told(&mut c).is_empty());

    // A new name that fails does not become the name of the project.
    fs::create_dir(dir.join("new.sounder")).unwrap();
    assert!(c.save_project(Some(dir.join("new"))).is_err());
    assert_eq!(c.project_path(), Some(song.as_path()));
    let mut unnamed = offline_controller();
    unnamed.stop_autosave();
    let error = unnamed.save_project(None).unwrap_err();
    assert_eq!(error, "The project has no file. Give a path.");
}

#[test]
fn a_recovery_keeps_the_file_of_the_project_and_its_autosave() {
    let dir = TestDir::new("recovery");
    let (mut c, ..) = saved_edit_project();
    let song = c.save_project(Some(dir.join("song"))).unwrap();
    change(&mut c);
    c.autosave_now();
    let tracks = c.project().tracks().len();
    let autosave = autosave_path(Some(&song));

    let mut c = offline_controller();
    c.stop_autosave();
    let none = c.recover().unwrap_err();
    assert_eq!(none, "There is no autosave to recover.");
    c.set_recovery(Some(autosave.clone()));
    assert_eq!(c.recovery(), Some(autosave.as_path()));
    c.recover().unwrap();
    assert_eq!(c.recovery(), None);
    assert_eq!(c.project_path(), Some(song.as_path()));
    assert_eq!(c.project_name(), "song");
    assert_eq!(c.project().tracks().len(), tracks);
    assert!(c.is_dirty());
    assert!(autosave.is_file());
    assert_eq!(told(&mut c), [format!("Recovered {}.", autosave.display())]);

    // An autosave without a project file gives a project without a file.
    let unnamed = dir.join("untitled.sounder");
    fs::copy(&autosave, &unnamed).unwrap();
    c.set_recovery(Some(unnamed.clone()));
    c.recover().unwrap();
    assert_eq!((c.project_path(), c.project_name()), (None, "Recovered"));

    // A damaged autosave changes nothing. "Discard" removes the file.
    fs::write(&unnamed, "no project").unwrap();
    c.set_recovery(Some(unnamed.clone()));
    assert!(c.recover().is_err());
    assert_eq!(c.project_name(), "Recovered");
    c.set_recovery(Some(unnamed.clone()));
    c.discard_recovery();
    assert!(!unnamed.exists() && c.recovery().is_none());
}

#[test]
fn a_collect_copies_the_sounds_and_changes_the_paths_also_in_the_undo_history() {
    let dir = TestDir::new("collect");
    let sounds = dir.join("sounds");
    fs::create_dir(&sounds).unwrap();
    let hit = sounds.join("hit.wav");
    write_sound(&hit, 0.5);
    let mut c = song_with_clip(&hit);
    change(&mut c);
    // Another sound with the same name is in the folder already.
    fs::create_dir_all(dir.join("set/audio")).unwrap();
    write_sound(&dir.join("set/audio/hit.wav"), 0.1);
    let saved = c.collect_and_save(dir.join("set/song")).unwrap();
    assert_eq!(saved, dir.join("set/song.sounder"));
    let copy = dir.join("set/audio/hit-2.wav");
    assert_eq!(fs::read(&copy).unwrap(), fs::read(&hit).unwrap());
    assert_eq!(clip_file(c.project()), Some(copy.clone()));
    assert_eq!(c.history_depth(), 2, "a collect is no edit");
    assert!(!c.is_dirty());
    // The message has the separators of the system.
    let folder = dir.join("set").join("audio");
    let last = told(&mut c).pop().unwrap();
    assert_eq!(last, format!("Copied 1 file(s) into {}.", folder.display()));
    c.undo().unwrap();
    assert_eq!(clip_file(c.project()), Some(copy));

    // A sound that is gone gives a message. The project is saved with its old path.
    let gone = sounds.join("gone.wav");
    let mut c = song_with_clip(&gone);
    let path = c.collect_and_save(dir.join("gone/song")).unwrap();
    assert!(path.is_file());
    assert_eq!(clip_file(c.project()), Some(gone));
    let told = told(&mut c);
    assert!(told[0].starts_with("Cannot copy"), "{told:?}");
}

#[test]
fn a_missing_sound_stays_in_the_list_until_a_relink_or_a_skip() {
    let dir = TestDir::new("missing");
    let old = dir.join("old.wav");
    let song = song_with_clip(&old)
        .save_project(Some(dir.join("song")))
        .unwrap();
    let open = || {
        let mut c = offline_controller();
        c.open_project(&song).unwrap();
        c.stop_autosave();
        assert!(c.missing_files().is_empty(), "the output does not run");
        c.start_waiting_imports(48_000);
        while c.importer.pending() > 0 {
            c.tick();
            thread::sleep(Duration::from_millis(1));
        }
        c.tick();
        assert_eq!(c.missing_files(), std::slice::from_ref(&old));
        c
    };
    let mut c = open();
    c.skip_missing();
    assert!(c.missing_files().is_empty());
    assert_eq!(clip_file(c.project()), Some(old.clone()));

    let mut c = open();
    change(&mut c);
    let new = dir.join("new.wav");
    write_sound(&new, 0.5);
    // Without an audio output, the new file waits.
    assert!(c.relink(&old, new.clone()).is_err());
    assert!(c.missing_files().is_empty());
    c.start_waiting_imports(48_000);
    while c.importer.pending() > 0 {
        c.tick();
        thread::sleep(Duration::from_millis(1));
    }
    c.tick();
    c.undo().unwrap();
    assert_eq!(clip_file(c.project()), Some(new));
    let TimelineContent::Audio(audio) = &c.project().tracks()[0].clips[0].content else {
        panic!("the clip has audio");
    };
    assert!(!audio.clip.source.is_placeholder());
}

/// Give the request of an export into `path`.
fn request(path: PathBuf, content: ExportContent) -> ExportRequest {
    ExportRequest {
        path,
        file_type: FileType::Wav,
        format: WavFormat::Int16,
        dither: false,
        range: ExportRange::Bars(1, 1),
        tail_seconds: 0.0,
        content,
        mp3: Default::default(),
        target: None,
    }
}

#[test]
fn an_export_names_its_files_and_keeps_its_result() {
    let dir = TestDir::new("export-names");
    let mut c = offline_controller();
    c.stop_autosave();
    let keys = c.add_track(NewTrack::Midi(None), None).unwrap();
    c.rename_track(keys, "Keys/2").unwrap();
    change(&mut c);
    let clip = Arc::new(MidiClip::new(Vec::new(), 960.0, true));
    let slot = SlotModel::new("Riff", None, SlotClip::Midi(clip));
    c.project.add_scene("");
    c.project.set_slot(keys, 0, Some(slot));
    let bass = c.project().tracks()[1].name.clone();

    c.start_export(request(dir.join("mix"), ExportContent::Mix))
        .unwrap();
    let error = c.start_export(request(dir.join("two"), ExportContent::Mix));
    assert_eq!(error.unwrap_err(), "An export runs already.");
    c.wait_export(false);
    assert_eq!(c.export_progress(), None);
    assert_eq!(c.last_export_file(), Some(dir.join("mix.wav").as_path()));
    assert!(c.last_export_loudness().is_some());
    let notices = told(&mut c);
    assert_eq!(notices[0], "Export started.");
    let start = format!(
        "Exported {} (2.0 s of audio, ",
        dir.join("mix.wav").display()
    );
    assert!(notices[1].starts_with(&start), "{notices:?}");
    assert!(
        notices[1].ends_with(" Loudness none LUFS, true peak none dBTP."),
        "{notices:?}"
    );

    c.start_export(request(dir.join("stem"), ExportContent::Stems))
        .unwrap();
    c.wait_export(false);
    assert_eq!(c.last_export_loudness(), None);
    c.start_export(request(dir.join("set"), ExportContent::SessionClips))
        .unwrap();
    c.wait_export(false);
    let bass = format!("stem-02-{}.wav", bass.replace(' ', "_"));
    assert_eq!(
        files(&dir),
        [
            "mix.wav",
            "set-Keys_2-S1-Riff.wav",
            "stem-01-Keys_2.wav",
            &bass
        ]
    );

    // An error is a notice, and the result of the last export stays.
    let blocked = dir.join("blocked");
    fs::write(&blocked, "").unwrap();
    told(&mut c);
    c.start_export(request(blocked.join("mix"), ExportContent::Mix))
        .unwrap();
    c.wait_export(false);
    let last = c.take_notices().pop().unwrap();
    assert_eq!(last.kind, NoticeKind::Error);
    assert!(last.text.starts_with("Cannot write"), "{}", last.text);
    let first = dir.join("set-Keys_2-S1-Riff.wav");
    assert_eq!(c.last_export_file(), Some(first.as_path()));
}

/// D104: a stop of Sounder during an export leaves no file.
#[test]
fn a_stop_during_an_export_leaves_no_file() {
    let dir = TestDir::new("export-stop");
    let mut c = offline_controller();
    c.stop_autosave();
    let mut long = request(dir.join("long"), ExportContent::Mix);
    long.range = ExportRange::Bars(1, 2_000);
    c.start_export(long).unwrap();
    c.shutdown();
    assert!(files(&dir).is_empty());
}

#[test]
fn an_undo_keeps_the_arm_and_the_monitor_of_each_track() {
    let mut c = offline_controller();
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    c.rename_track(track, "Voice").unwrap();
    let state = |c: &mut Controller, armed, monitor| {
        let track = c.project.track_mut(track).unwrap();
        (track.armed, track.monitor) = (armed, monitor);
    };
    state(&mut c, true, Monitor::In);
    c.undo().unwrap();
    assert_eq!(c.track_flags(), [(track, true, Monitor::In)]);
    state(&mut c, false, Monitor::Off);
    c.redo().unwrap();
    assert_eq!(c.track_flags(), [(track, false, Monitor::Off)]);
    assert_eq!(c.project().track(track).unwrap().name, "Voice");
}

/// Set in the process that runs [`the_files_in_the_data_folder`].
const DATA_FOLDER_TEST: &str = "SOUNDER_DATA_FOLDER_TEST";

/// The tests of one process share the data folder. So this test has its own process.
#[test]
fn the_data_folder_has_the_recent_projects_the_templates_and_the_autosave() {
    let name = "controller::project::file_tests::the_files_in_the_data_folder";
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--ignored", "--nocapture"])
        .env(DATA_FOLDER_TEST, "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}\n{error}");
    assert!(text.contains("1 passed"), "{text}");
}

#[test]
#[ignore = "runs in its own process, see the test before it"]
fn the_files_in_the_data_folder() {
    if std::env::var_os(DATA_FOLDER_TEST).is_none() {
        return;
    }
    let data = project_io::data_dir();
    let dir = TestDir::new("recent");

    // The newest project is first, each project is one time in the list, the list has a limit.
    let (mut c, ..) = saved_edit_project();
    assert!(project_io::recent_projects().is_empty());
    let paths: Vec<PathBuf> = (0..10)
        .map(|n| c.save_project(Some(dir.join(format!("{n}")))).unwrap())
        .collect();
    let newest: Vec<PathBuf> = paths.iter().rev().take(8).cloned().collect();
    assert_eq!(project_io::recent_projects(), newest);
    c.open_project(&paths[5]).unwrap();
    assert_eq!(
        project_io::recent_projects()[..3],
        [5, 9, 8].map(|n| paths[n].clone())
    );
    fs::remove_file(&paths[9]).unwrap();
    assert_eq!(
        project_io::recent_projects()[..3],
        [5, 8, 7].map(|n| paths[n].clone())
    );
    assert_eq!(files(&data), ["recent.txt"]);

    // A template keeps the file of the project. "Default" starts each new project.
    assert_eq!(project_io::default_template(), None);
    let path = c.project_path().unwrap().to_owned();
    c.save_template(" My/Song ").unwrap();
    let default = c.save_template("Default").unwrap();
    assert_eq!(c.project_path(), Some(path.as_path()));
    assert_eq!(
        files(&data),
        [
            "recent.txt",
            "templates/Default.sounder",
            "templates/My_Song.sounder"
        ]
    );
    assert_eq!(project_io::templates().len(), 2);
    assert_eq!(project_io::default_template(), Some(default.clone()));
    let tracks = c.project().tracks().len();
    c.new_default_project();
    assert_eq!((c.project_path(), c.project_name()), (None, "Untitled"));
    assert_eq!(c.project().tracks().len(), tracks);
    assert!(!c.is_dirty());

    // A damaged template gives a message and an empty project with one scene.
    fs::write(&default, "no project").unwrap();
    c.new_default_project();
    assert!(told(&mut c).pop().unwrap().contains("Default.sounder"));
    assert!(c.project().tracks().is_empty());
    assert_eq!(c.project().scenes().len(), 1);

    // A project without a file has its autosave in the data folder. A clean stop removes it.
    change(&mut c);
    c.file.autosave.set_due();
    c.tick();
    let autosave = ["untitled.sounder", "untitled.sounder.lock"];
    assert_eq!(files(&data.join("autosave")), autosave);
    assert_eq!(
        project_io::recovery_candidate(None),
        Some(autosave_path(None))
    );
    c.shutdown();
    assert!(files(&data.join("autosave")).is_empty());
}

#[test]
fn a_song_with_sounds_of_a_deleted_installation_uses_the_sounds_of_this_program() {
    let dir = TestDir::new("old installation");
    let gone = dir.join("sounder-0.6.2-linux-x86_64/impulses/Hall.wav");
    let song = song_with_clip(&gone)
        .save_project(Some(dir.join("song")))
        .unwrap();
    let mut c = offline_controller();
    c.open_project(&song).unwrap();
    c.stop_autosave();
    let hall = crate::impulses::find_dir().unwrap().join("Hall.wav");
    assert_eq!(clip_file(c.project()), Some(hall.clone()));
    assert!(told(&mut c).iter().any(|t| t.contains("old folder")));
    // The save keeps the new place: the next open finds the file at once.
    c.save_project(None).unwrap();
    c.open_project(&song).unwrap();
    c.stop_autosave();
    assert_eq!(clip_file(c.project()), Some(hall));
    assert!(!told(&mut c).iter().any(|t| t.contains("old folder")));
}

#[test]
fn a_song_of_the_installation_opens_as_a_copy() {
    let dir = TestDir::new("installed song");
    let (mut c, ..) = saved_edit_project();
    let song = c
        .save_project(Some(dir.join("app/1/demo/song")))
        .unwrap_err();
    assert!(song.contains("Cannot save"), "{song}");
    fs::create_dir_all(dir.join("app/1/demo")).unwrap();
    let song = c.save_project(Some(dir.join("app/1/demo/song"))).unwrap();
    fs::write(dir.join("app/INSTALLED_BY_SOUNDER.txt"), "").unwrap();

    let mut c = offline_controller();
    c.open_project(&song).unwrap();
    c.stop_autosave();
    assert_eq!((c.project_path(), c.project_name()), (None, "song"));
    assert!(told(&mut c).iter().any(|t| t.contains("as a copy")));
    let refused = c.save_project(Some(song)).unwrap_err();
    assert!(refused.contains("Save into another folder"), "{refused}");
    c.save_project(Some(dir.join("mine"))).unwrap();
}
