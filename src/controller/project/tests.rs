use sounder_io::export::{FileType, WavFormat};

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_io::import::ImportOptions;
use sounder_model::{ProjectFile, TimelineContent};

use super::exports::{export_name, export_text};
use super::{read_project, transport_file};
use crate::controller::{Controller, NoticeKind};
use crate::project_io::{self, ExportRequest};

#[test]
fn the_default_export_file_is_the_project_name_in_its_folder() {
    let mut c = crate::controller::offline_controller();
    c.stop_autosave();
    let folder = sounder_test_dir::TestDir::new("export-path");
    c.set_project_file(Some(folder.join("my beat.sounder")));
    assert_eq!(c.default_export_path("wav"), folder.join("my beat.wav"));
    std::fs::write(folder.join("my beat.wav"), b"x").unwrap();
    assert_eq!(c.default_export_path("wav"), folder.join("my beat 2.wav"));
    assert_eq!(export_name(" a/b:c? "), "a_b_c_");
    assert_eq!(export_name("a \"b\" <c>|*?"), "a _b_ _c____");
    assert_eq!(export_name("con"), "con_");
    assert_eq!(export_name(".."), "export");
}

#[test]
fn a_new_default_project_has_one_scene() {
    let mut c = crate::controller::offline_controller();
    c.stop_autosave();
    c.new_default_project();
    assert_eq!(c.project().scenes().len(), 1);
    assert!(c.project().tracks().is_empty());
    assert!(!c.is_dirty());
}

/// Measure the costs of a big project (phase 83). Run with
/// `SOUNDER_STRESS=<project file> cargo test --release -p sounder big_project_costs -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn big_project_costs() {
    use std::time::Instant;
    let Some(path) = std::env::var_os("SOUNDER_STRESS").map(PathBuf::from) else {
        return;
    };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    let mut c = crate::controller::offline_controller();
    c.stop_autosave();
    let t = Instant::now();
    let loaded = read_project(&path).unwrap();
    println!("read_project: {:.1} ms", ms(t));
    let t = Instant::now();
    c.apply_loaded(loaded);
    c.set_project_file(Some(path.clone()));
    println!("apply and set file: {:.1} ms", ms(t));
    let t = Instant::now();
    c.start_waiting_imports(48_000);
    while c.importer.pending() > 0 {
        c.tick();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    c.tick();
    println!("all audio: {:.1} ms", ms(t));
    for _ in 0..3 {
        let t = Instant::now();
        let copy = c.project.clone();
        let clone = ms(t);
        drop(copy);
        let t = Instant::now();
        let saved = c.project_to_save();
        let to_save = ms(t);
        let t = Instant::now();
        let (file, _) = ProjectFile::new(&saved, transport_file(&c.settings), path.parent());
        let new = ms(t);
        let t = Instant::now();
        let text = file.to_text().unwrap();
        let to_text = ms(t);
        let t = Instant::now();
        c.checkpoint("x", None);
        let checkpoint = ms(t);
        let t = Instant::now();
        c.forget_dirty_check();
        let _ = c.is_dirty();
        let dirty = ms(t);
        // The part of the window thread: the copy for the worker.
        let t = Instant::now();
        let maker = c.text_maker(path.parent());
        println!("text_maker on the window thread: {:.2} ms", ms(t));
        drop(maker);
        println!(
            "clone {clone:.2} ms, project_to_save {to_save:.2}, ProjectFile::new {new:.2}, \
             to_text {to_text:.2} ({} kB), checkpoint {checkpoint:.2}, is_dirty with text {dirty:.2}",
            text.len() / 1024
        );
    }
}
use sounder_model::{ChannelTarget, ClipId, DeviceId, ProjectFileError, TrackId};

use crate::controller::{ClipRef, NewTrack, offline_controller};
use crate::project_io::{ExportContent, ExportRange};

#[test]
fn an_edit_is_unsaved_at_once_and_its_undo_is_not() {
    let mut controller = offline_controller();
    controller.new_project();
    assert!(!controller.is_dirty());
    controller.add_track(NewTrack::Audio, None).unwrap();
    // No wait: the old check gave the old result for 500 ms.
    assert!(controller.is_dirty());
    controller.undo().unwrap();
    assert!(!controller.is_dirty());
    controller.set_tempo(140.0);
    assert!(controller.is_dirty());
}

/// Make a controller with a MIDI track, a timeline MIDI clip, an audio
/// track with an EQ and a second audio track, saved state. Give the clip,
/// the EQ and the two audio tracks.
pub(super) fn saved_edit_project() -> (Controller, ClipId, DeviceId, TrackId, TrackId) {
    let mut c = offline_controller();
    c.new_project();
    let midi = c.add_track(NewTrack::Midi(None), None).unwrap();
    let clip = c.insert_timeline_midi_clip(midi, 0.0, 3_840.0).unwrap();
    let audio = c.add_track(NewTrack::Audio, None).unwrap();
    let other = c.add_track(NewTrack::Audio, None).unwrap();
    let eq = c
        .insert_device(
            ChannelTarget::Track(audio),
            None,
            &crate::controller::DeviceChoice::Builtin(sounder_model::DeviceKind::Eq),
        )
        .unwrap();
    c.set_project_file(None);
    assert!(!c.is_dirty());
    (c, clip, eq, audio, other)
}

/// Phase 83: the worker threads make the texts. The check gives "changed"
/// at once and the true answer when the worker ends, and the autosave
/// lands in the file without a wait of the window.
#[test]
fn the_texts_of_the_check_and_the_autosave_come_from_a_worker() {
    let dir = sounder_test_dir::TestDir::new("texts");
    let (mut c, ..) = saved_edit_project();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let autosave = project_io::autosave_path(Some(&path));
    c.file.inline_texts = false;
    let settle = |c: &mut Controller| {
        for _ in 0..2_000 {
            let dirty = c.is_dirty();
            if !c.file.unsaved.is_checking() {
                return dirty;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("the worker does not end");
    };
    assert!(!c.is_dirty());
    c.add_track(NewTrack::Audio, None).unwrap();
    assert!(c.is_dirty(), "a new key is a change until the worker ends");
    assert!(settle(&mut c));
    // An undo back to the saved text: the worker finds no change.
    c.undo().unwrap();
    assert!(!settle(&mut c));
    // The autosave of a change: the worker writes the file.
    c.add_track(NewTrack::Midi(None), None).unwrap();
    c.file.autosave.set_due();
    c.autosave_tick();
    c.finish_autosave_job();
    assert!(autosave.is_file());
    assert_eq!(
        *c.file.autosave.text(),
        *fs::read_to_string(&autosave).unwrap()
    );
    // A save waits for a running autosave, and a clean stop removes the file.
    c.file.autosave.set_due();
    c.autosave_tick();
    c.save_project(None).unwrap();
    assert!(!c.file.autosave.is_running());
    c.remove_autosave_at_stop();
    assert!(!autosave.exists());
}

/// Phase 83: the project opens at once and its audio comes later. A play,
/// an edit and a save while the audio loads keep the clips of the file.
#[test]
fn a_play_an_edit_and_a_save_while_the_audio_loads_keep_the_clips() {
    let dir = sounder_test_dir::TestDir::new("loading");
    let demo = crate::demo::find_dir().expect("the source tree has the demo");
    let mut c = offline_controller();
    c.open_template(&demo.join(crate::demo::PROJECT_FILE), crate::demo::NAME)
        .unwrap();
    c.stop_autosave();
    c.start_waiting_imports(48_000);
    // Nothing waits for the audio: the clips are placeholders now.
    let placeholders = |c: &Controller| {
        c.project()
            .tracks()
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| match &clip.content {
                TimelineContent::Audio(audio) => audio.clip.source.is_placeholder(),
                TimelineContent::Midi(_) => false,
            })
            .count()
    };
    assert!(placeholders(&c) > 0, "the audio loads after the open");
    c.play();
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let early = c.save_project(Some(dir.join("early"))).unwrap();
    for _ in 0..5_000 {
        c.tick();
        if c.importer.pending() == 0 && placeholders(&c) == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(placeholders(&c), 0, "all audio came");
    assert!(c.project().track(track).is_some());
    let late = c.save_project(Some(dir.join("late"))).unwrap();
    // The same folder gives the same relative paths: the two files have
    // the same clips, and the early save lost nothing of the file.
    assert_eq!(
        fs::read_to_string(&early).unwrap(),
        fs::read_to_string(&late).unwrap()
    );
}

/// Phase 194: the file keeps the notes and the names of the last edits. An open and a
/// save without an edit change nothing, and a recovered autosave has the notes.
#[test]
fn the_notes_and_the_last_edits_go_through_the_files() {
    let dir = sounder_test_dir::TestDir::new("notes");
    let mut c = crate::controller::offline_controller();
    let track = c.add_track(NewTrack::Midi(None), None).unwrap();
    for bpm in [100.0, 101.0, 102.0, 103.0, 104.0] {
        c.set_tempo(bpm);
        c.rename_track(track, &format!("Bass {bpm}")).unwrap();
    }
    let place = c.note_place(Some(3840.0 * 32.0), Some(track));
    c.add_note("hat too loud", place).unwrap();
    let labels: Vec<String> = c.history.undo_labels().map(Into::into).collect();
    let labels: Vec<String> = labels.into_iter().rev().take(5).collect();
    assert_eq!(labels.len(), 5);
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    assert!(!c.is_dirty(), "the save has the names of the last edits");
    assert_eq!(c.last_edits().unwrap().names, labels);

    // A new note alone is a change. The file on the disk stays.
    c.add_note("a second idea", crate::controller::NotePlace::default())
        .unwrap();
    assert!(c.is_dirty());
    c.autosave_now();
    c.open_project(&path).unwrap();
    assert!(!c.is_dirty(), "an open is no change");
    assert_eq!(c.open_notes(), 1);
    let messages: Vec<String> = c.take_notices().into_iter().map(|n| n.text).collect();
    let told = messages
        .iter()
        .any(|m| m.starts_with("1 open note. Opened"));
    assert!(told, "{messages:?}");
    assert_eq!(
        c.note_place_text(c.place_of_note(c.notes()[0]), false),
        "bar 33 · Bass 104"
    );

    // A save without an edit keeps the names and their time.
    let old = sounder_model::LastEdits {
        time: 7,
        names: labels,
    };
    c.notes.replace_last_edits(Some(old.clone()));
    let last = Some(old);
    c.set_note_done(1, true).unwrap();
    c.save_project(None).unwrap();
    assert_eq!(c.last_edits(), last.as_ref());

    // A copy has the notes. A template has none.
    c.save_project(Some(dir.join("copy"))).unwrap();
    assert_eq!(c.notes().len(), 1);
    let (template, _) = c.template_document(&dir);
    assert!(template.notes.is_empty() && template.last_edits.is_none());

    // A recovery has the notes of the autosave.
    c.add_note("lost?", crate::controller::NotePlace::default())
        .unwrap();
    c.autosave_now();
    let autosave = project_io::autosave_path(c.project_path());
    let mut other = crate::controller::offline_controller();
    other.set_recovery(Some(autosave));
    other.recover().unwrap();
    let texts: Vec<&str> = other.notes().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["lost?", "hat too loud"]);
    other.stop_autosave();
    c.new_default_project();
    assert!(c.notes().is_empty() && c.last_edits().is_none());
    c.stop_autosave();
}

/// D72: a stop by `SIGTERM` keeps the autosave of unsaved changes.
#[test]
fn a_stop_by_sigterm_keeps_the_autosave_of_unsaved_changes() {
    let dir = sounder_test_dir::TestDir::new("sigterm");
    let (mut c, ..) = saved_edit_project();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    c.add_track(NewTrack::Audio, None).unwrap();
    c.autosave_now();
    let autosave = project_io::autosave_path(Some(&path));
    assert!(autosave.is_file());
    c.shutdown();
    assert!(autosave.is_file(), "the stop deleted the autosave");
}

#[test]
fn each_save_makes_a_version_that_opens_as_a_copy() {
    let dir = sounder_test_dir::TestDir::new("versions");
    let (mut c, ..) = saved_edit_project();
    assert!(c.versions().is_empty());
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    let tracks = c.project().tracks().len();
    c.add_track(NewTrack::Audio, None).unwrap();
    c.save_project(None).unwrap();
    let versions = c.versions();
    assert_eq!(versions.len(), 2);
    assert!(
        versions
            .iter()
            .all(|v| v.starts_with(project_io::backups_dir(&path)))
    );
    // The older version has one track less. It opens without a file.
    c.open_version(&versions[1]).unwrap();
    assert_eq!(c.project().tracks().len(), tracks);
    assert_eq!(c.project_path(), None);
    assert!(
        c.project_name().starts_with("song ("),
        "{}",
        c.project_name()
    );
    assert!(path.exists());
}

#[test]
fn a_project_open_in_another_sounder_opens_as_a_copy_or_stays() {
    let dir = sounder_test_dir::TestDir::new("elsewhere");
    let (mut c, ..) = saved_edit_project();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    c.set_open_elsewhere(path.clone(), 4_194_303);
    assert_eq!(c.open_elsewhere(), Some((path.as_path(), 4_194_303)));
    c.answer_open_elsewhere(true).unwrap();
    assert_eq!(c.open_elsewhere(), None);
    assert_eq!(c.project_path(), None);
    assert_eq!(c.project_name(), "song (copy)");
    c.open_project(&path).unwrap();
    c.set_open_elsewhere(path.clone(), 4_194_303);
    c.answer_open_elsewhere(false).unwrap();
    assert_eq!(c.project_path(), Some(path.as_path()));
}

/// D83: a project that another running Sounder has open asks the question
/// also for File → Open, and this Sounder does not write or delete its autosave.
#[cfg(target_os = "linux")]
#[test]
fn file_open_of_a_project_of_another_sounder_asks_and_keeps_its_autosave() {
    let dir = sounder_test_dir::TestDir::new("open-lock");
    let (mut first, ..) = saved_edit_project();
    let path = first.save_project(Some(dir.join("song"))).unwrap();
    drop(first);
    // The other Sounder: a process with a "sounder" name that holds the lock.
    // A link, not a copy: a copy is open for writing while a parallel test
    // forks, and the spawn then fails with "text file busy".
    let other_bin = dir.join("sounder-other");
    std::os::unix::fs::symlink("/bin/sleep", &other_bin).unwrap();
    let mut other = std::process::Command::new(&other_bin)
        .arg("30")
        .spawn()
        .unwrap();
    // Until the exec, the child has the name of the test thread.
    let start = std::time::Instant::now();
    while !crate::process_mark::ProcessMark::parse(&other.id().to_string())
        .unwrap()
        .runs()
        && start.elapsed().as_secs() < 5
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let autosave = project_io::autosave_path(Some(&path));
    std::fs::write(project_io::lock_path(&autosave), other.id().to_string()).unwrap();
    std::fs::write(&autosave, "the autosave of the other Sounder").unwrap();
    let (mut c, ..) = saved_edit_project();
    c.open_project(&path).unwrap();
    assert_eq!(c.open_elsewhere().map(|(_, pid)| pid), Some(other.id()));
    c.add_track(NewTrack::Audio, None).unwrap();
    c.autosave_now();
    c.shutdown();
    let text = std::fs::read_to_string(&autosave);
    let _ = other.kill();
    let _ = other.wait();
    assert_eq!(text.unwrap(), "the autosave of the other Sounder");
}

#[test]
fn a_version_that_cannot_be_written_does_not_stop_the_save() {
    let dir = sounder_test_dir::TestDir::new("noversion");
    // A file with the name of the backups folder: the folder cannot exist.
    std::fs::write(dir.join("song.sounder.backups"), "mine").unwrap();
    let (mut c, ..) = saved_edit_project();
    let path = c.save_project(Some(dir.join("song"))).unwrap();
    assert!(path.exists());
    assert_eq!(c.project_path(), Some(path.as_path()));
    assert!(c.versions().is_empty());
    assert_eq!(
        std::fs::read_to_string(dir.join("song.sounder.backups")).unwrap(),
        "mine"
    );
}

#[test]
fn each_edit_of_a_clip_a_route_or_a_rack_is_unsaved() {
    use sounder_model::routing::{AudioInput, Tap};
    use sounder_model::{FULL_CHANCE, Note};

    type Edit = fn(&mut Controller, ClipId, DeviceId, TrackId, TrackId);
    let edits: [(&str, Edit); 6] = [
        ("rename", |c, clip, _, _, _| {
            c.rename_clip(ClipRef::Timeline(clip), "New name").unwrap();
        }),
        ("trim", |c, clip, _, _, _| {
            c.trim_clip_end(clip, 1_920.0).unwrap();
        }),
        ("loop", |c, clip, _, _, _| {
            c.set_clip_loop(clip, Some(7_680.0)).unwrap();
        }),
        ("notes", |c, clip, _, _, _| {
            let note = Note {
                start: 0.0,
                length: 480.0,
                pitch: 60,
                velocity: 100,
                chance: FULL_CHANCE,
                ..Default::default()
            };
            c.set_notes(ClipRef::Timeline(clip), vec![note], "Add note")
                .unwrap();
        }),
        ("audio input", |c, _, _, audio, other| {
            let input = AudioInput {
                track: other,
                tap: Tap::PostFx,
            };
            c.set_audio_input(audio, Some(input)).unwrap();
        }),
        ("group into rack", |c, _, eq, _, _| {
            c.group_into_rack(eq).unwrap();
        }),
    ];
    for (name, edit) in edits {
        let (mut c, clip, eq, audio, other) = saved_edit_project();
        edit(&mut c, clip, eq, audio, other);
        assert_ne!(
            c.document_text().unwrap().as_str(),
            &**c.file.unsaved.saved_text(),
            "{name}"
        );
        assert!(c.is_dirty(), "{name} is not shown as unsaved");
    }
}

#[test]
fn the_check_for_changes_makes_the_text_only_after_a_change() {
    let mut controller = offline_controller();
    controller.new_project();
    for _ in 0..100 {
        assert!(!controller.is_dirty());
    }
    assert_eq!(controller.file.unsaved.checks(), 0);
    controller.add_track(NewTrack::Audio, None).unwrap();
    assert!(controller.is_dirty());
    assert!(controller.is_dirty());
    assert_eq!(controller.file.unsaved.checks(), 1);
    // A drag of a value changes the project each frame: one compare in 500 ms.
    for _ in 0..50 {
        controller.set_crossfader(0.5);
        assert!(controller.is_dirty());
    }
    assert_eq!(controller.file.unsaved.checks(), 1);
    // An undo compares one time, then the result stays.
    controller.undo().unwrap();
    controller.undo().unwrap();
    assert!(!controller.is_dirty());
    assert!(!controller.is_dirty());
    assert_eq!(controller.file.unsaved.checks(), 2);
}

#[test]
fn cancel_stops_a_long_export_without_a_file() {
    let mut controller = offline_controller();
    let dir = sounder_test_dir::TestDir::new("cancel");
    let path = dir.join("long.wav");
    controller
        .start_export(ExportRequest {
            path: path.clone(),
            file_type: FileType::Wav,
            format: WavFormat::Int24,
            dither: false,
            range: ExportRange::Bars(1, 2000),
            tail_seconds: 0.0,
            content: ExportContent::default(),
            mp3: Default::default(),
            target: None,
        })
        .unwrap();
    controller.cancel_export();
    let start = Instant::now();
    while controller.export_progress().is_some() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the export did not stop"
        );
        std::thread::sleep(Duration::from_millis(10));
        controller.tick();
    }
    let notices = controller.take_notices();
    assert!(
        notices
            .iter()
            .any(|n| n.kind == NoticeKind::Info && n.text == project_io::EXPORT_CANCELLED),
        "{notices:?}"
    );
    assert!(!path.exists());
}

/// Read an exported file at 48 kHz and give its loudness and its frame count.
fn file_loudness(path: &Path) -> (sounder_engine::Loudness, usize) {
    let options = ImportOptions {
        sample_rate: 48_000,
        cache_dir: sounder_test_dir::process_dir().join("cache"),
        stream_threshold: u64::MAX,
    };
    let audio = sounder_io::import::import_audio_file(path, &options).unwrap();
    let sounder_io::import::ImportedSource::Memory(buffer) = audio.source else {
        panic!("the file is not in memory");
    };
    let (left, right) = (buffer.channel(0).unwrap(), buffer.channel(1).unwrap());
    (
        sounder_dsp::loudness::LoudnessMeter::measure(left, right, 48_000.0),
        left.len(),
    )
}

#[test]
fn an_mp3_export_has_the_length_and_the_loudness_of_the_wav_export() {
    let mut controller = offline_controller();
    let demo = crate::demo::find_dir()
        .unwrap()
        .join(crate::demo::PROJECT_FILE);
    controller.open_template(&demo, "Demo").unwrap();
    let dir = sounder_test_dir::TestDir::new("mp3");
    let mut export = |file_type, content, last_bar, margin_db| {
        let request = ExportRequest {
            path: dir.join("mix"),
            file_type,
            format: WavFormat::Float32,
            dither: false,
            range: ExportRange::Bars(3, last_bar),
            tail_seconds: 0.5,
            content,
            mp3: crate::project_io::Mp3Options {
                sample_rate: 48_000,
                margin_db,
                ..Default::default()
            },
            target: None,
        };
        controller.export_task(request, Arc::default())().unwrap()
    };
    let wav = export(FileType::Wav, ExportContent::Mix, 4, 1.0);
    let mp3 = export(FileType::Mp3, ExportContent::Mix, 4, 0.0);
    assert_eq!(mp3.files, [dir.join("mix.mp3")]);
    let (wav_loudness, wav_frames) = file_loudness(&wav.files[0]);
    let (mp3_loudness, mp3_frames) = file_loudness(&mp3.files[0]);
    // The gapless header gives the exact length of the range and the tail.
    assert_eq!(mp3_frames, wav_frames);
    let difference = mp3_loudness.integrated - wav_loudness.integrated;
    assert!(difference.abs() < 0.3, "{difference:.2} LU");
    assert!(mp3_loudness.true_peak < 0.0, "{mp3_loudness:?}");
    // D127: the answer gives the true peak of the decoded MP3, not of its input.
    let reported = mp3.loudness.unwrap();
    assert!((reported.true_peak - mp3_loudness.true_peak).abs() < 0.05);
    assert!(mp3.encoder_input.is_some());
    assert!(export_text(&mp3).contains("the decoded MP3"));
    // The margin does not change a WAV. It lowers the MP3 by its value (D118).
    assert_eq!(wav.encoder_input, None);
    let wav_reported = wav.loudness.unwrap().integrated;
    assert!((wav_reported - wav_loudness.integrated).abs() < 0.05);
    let lower = export(FileType::Mp3, ExportContent::Mix, 4, 1.5);
    let drop = reported.true_peak - lower.loudness.unwrap().true_peak;
    assert!((drop - 1.5).abs() < 0.3, "{drop:.2} dB");

    // Stems of one bar and the tail: 48 kHz, 120 BPM in the demo.
    let stems = export(FileType::Mp3, ExportContent::Stems, 3, 0.0);
    assert!(stems.files.len() > 1);
    for file in &stems.files {
        assert_eq!(file.extension().unwrap(), "mp3");
        assert_eq!(file_loudness(file).1, wav_frames / 2 + 12_000);
    }
}

#[test]
fn a_mix_export_gives_its_loudness_and_true_peak() {
    let mut controller = offline_controller();
    let demo = crate::demo::find_dir()
        .unwrap()
        .join(crate::demo::PROJECT_FILE);
    controller.open_template(&demo, "Demo").unwrap();
    let dir = sounder_test_dir::TestDir::new("loudness");
    let path = dir.join("mix.wav");
    controller
        .start_export(ExportRequest {
            path: path.clone(),
            file_type: FileType::Wav,
            format: WavFormat::Int24,
            dither: false,
            range: ExportRange::Bars(3, 4),
            tail_seconds: 0.0,
            content: ExportContent::Mix,
            mp3: Default::default(),
            target: None,
        })
        .unwrap();
    let start = Instant::now();
    while controller.export_progress().is_some() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the export did not end"
        );
        std::thread::sleep(Duration::from_millis(10));
        controller.tick();
    }
    let loudness = controller.last_export_loudness().unwrap();
    assert!((-40.0..0.0).contains(&loudness.integrated), "{loudness:?}");
    assert!((-30.0..=1.0).contains(&loudness.true_peak), "{loudness:?}");
    let notices = controller.take_notices();
    assert!(
        notices.iter().any(|n| n.text.contains("LUFS")),
        "{notices:?}"
    );
}

/// Give the byte ranges of the numbers with a decimal point outside the
/// strings of a RON text.
fn float_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut in_string = false;
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if in_string {
            match byte {
                b'\\' => index += 1,
                b'"' => in_string = false,
                _ => {}
            }
            index += 1;
            continue;
        }
        if byte == b'"' {
            in_string = true;
            index += 1;
            continue;
        }
        let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.';
        let starts =
            (byte.is_ascii_digit() || byte == b'-') && (index == 0 || !word(bytes[index - 1]));
        if !starts {
            index += 1;
            continue;
        }
        let mut end = index + usize::from(byte == b'-');
        let digits = |from: usize| (from..bytes.len()).find(|&i| !bytes[i].is_ascii_digit());
        let Some(point) = digits(end) else { break };
        end = point;
        if bytes[end] == b'.' && digits(end + 1).is_some_and(|after| after > end + 1) {
            end = digits(end + 1).unwrap_or(bytes.len());
            if end == bytes.len() || !word(bytes[end]) {
                spans.push((index, end));
            }
        }
        index = end.max(index + 1);
    }
    spans
}

#[test]
fn a_number_that_is_not_finite_refuses_the_file_with_its_line() {
    let text =
        std::fs::read_to_string(crate::demo::find_dir().unwrap().join("demo.sounder")).unwrap();
    let spans = float_spans(&text);
    assert!(spans.len() > 500, "{}", spans.len());
    for &(start, end) in &spans {
        let line =
            text[..start].lines().count().max(1) + usize::from(text[..start].ends_with('\n'));
        for value in ["NaN", "inf", "-inf"] {
            let damaged = format!("{}{value}{}", &text[..start], &text[end..]);
            match ProjectFile::from_text(&damaged) {
                Err(ProjectFileError::NotFinite(at)) => assert_eq!(at, line, "{value}"),
                other => panic!("{value} at line {line}: {:?}", other.err()),
            }
        }
    }
    // The demo itself has only finite numbers.
    ProjectFile::from_text(&text).unwrap();
}

#[test]
fn a_tempo_that_is_not_finite_does_not_reach_the_engine() {
    let mut controller = offline_controller();
    controller.apply_tempo(f64::NAN);
    assert!(controller.settings().tempo.is_finite());
    controller.apply_tempo(f64::INFINITY);
    assert!(controller.settings().tempo.is_finite());
}
