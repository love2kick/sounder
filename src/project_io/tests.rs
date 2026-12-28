use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use sounder_engine::EngineSettings;
use sounder_io::export::{FileType, WavFormat};
use sounder_io::import::ImportOptions;
use sounder_model::{Project, SlotClip};
use sounder_plugin::Catalog;

use super::autosave_lock::{
    AutosaveLock, lock_owner, lock_path, process_runs, read_lock, recovery_candidate, recovery_with,
};
use super::backups::{
    MAX_BACKUPS, MAX_REPLACE_COPIES, backup_label, backup_name, backups, backups_dir,
    is_backup_name, replace_copies, replace_copy_label, write_backup, write_replace_copy,
};
use super::collect::{copy_files, free_name, replace_files, used_files};
use super::export::{EXPORT_CANCELLED, ExportContext, ExportProgress, export, export_in};
use super::export_jobs::{range_ticks, session_jobs, stem_path};
use super::export_render::decoded_loudness;
use super::export_request::{ExportContent, ExportRange, ExportRequest, Mp3Options};
use super::export_summary::ExportSummary;
use super::loudness::LoudnessTarget;
use super::memory::memory_project;
use super::times::{local_date, local_time_text, time_text};
use super::{autosave_path, template_path, templates_dir, with_project_extension};
use crate::process_mark::ProcessMark;

use sounder_test_dir::TestDir;

fn dir(name: &str) -> TestDir {
    TestDir::new(&format!("project-io-{name}"))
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
    assert_eq!(read_lock(&lock_path(&autosave)), Some(ProcessMark::own()));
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
        lock_owner(&autosave, |mark| mark.pid == 4_194_303),
        Some(4_194_303)
    );
    // A crash leaves the lock, but its process does not run.
    assert_eq!(lock_owner(&autosave, |_| false), None);
    // No running process has this ID: the real check finds no Sounder.
    assert_eq!(lock_owner(&autosave, process_runs), None);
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
    assert_eq!(
        read_lock(&lock_path(&autosave)).map(|mark| mark.pid),
        Some(4_194_303)
    );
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
fn copies_get_names_for_all_systems() {
    let dir = dir("copy-names");
    let target = dir.join("audio");
    // No file has the name on the disk: Windows cannot make it.
    let name = |file: &str| {
        let path = free_name(&target, Path::new(file), &[]).unwrap();
        path.file_name().unwrap().to_string_lossy().into_owned()
    };
    assert_eq!(name("/x/aux.wav"), "aux_.wav");
    assert_eq!(name("/x/kick 1.WAV"), "kick 1.WAV");
    if cfg!(unix) {
        assert_eq!(name("/x/what?.wav"), "what_.wav");
        assert_eq!(name("/x/...wav"), "file.wav");
    }
}

#[test]
fn a_copy_before_replace_has_a_name_for_all_systems() {
    let dir = dir("replace-names");
    let time = SystemTime::UNIX_EPOCH;
    let path = write_replace_copy(&dir, " a:b? ", "text", time).unwrap();
    assert_eq!(
        path.file_name().unwrap(),
        "1970-01-01_00-00-00 a-b- before Replace.sounder"
    );
    assert!(replace_copy_label(&path).unwrap().starts_with("a-b-, "));
}

#[test]
fn template_names_are_safe_file_names() {
    let path = template_path("My / set");
    assert_eq!(path.file_name().unwrap(), "My _ set.sounder");
    assert!(path.starts_with(templates_dir()));
    assert_eq!(template_path("  ").file_name().unwrap(), "Template.sounder");
    assert_eq!(template_path("Nul").file_name().unwrap(), "Nul_.sounder");
}

fn demo_options() -> ImportOptions {
    ImportOptions {
        sample_rate: 48_000,
        cache_dir: sounder_test_dir::process_dir().join("cache"),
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
            crate::controller::NewTrack::Midi(Some(crate::controller::InstrumentChoice::Builtin(
                sounder_model::InstrumentKind::Synth2,
            ))),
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
}
