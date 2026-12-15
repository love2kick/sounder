//! Project files on disk: the data folder, autosave files, recent projects,
//! and the export of the mix and the stems.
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
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Instant, SystemTime};

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{ChannelTarget, ClipSource, EngineSettings, RenderSettings, render_with};
use sounder_io::export::{WavExport, WavFormat};
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_model::{ClipModel, PROJECT_EXTENSION, Project, SlotClip, TimelineContent};
use sounder_plugin::{Catalog, PluginHost};

/// The file name extension of an autosave file, after the project extension.
const AUTOSAVE_SUFFIX: &str = ".autosave";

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

/// Give the autosave file to offer after a crash, or `None`.
///
/// For a project file, the autosave file must be newer than the project file.
pub fn recovery_candidate(project: Option<&Path>) -> Option<PathBuf> {
    let autosave = autosave_path(project);
    let saved = modified(&autosave)?;
    match project {
        Some(path) if modified(path).is_some_and(|project| project >= saved) => None,
        _ => Some(autosave),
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

/// Give the audio files of a project: the timeline clips, the clip slots and the samples, each one time.
pub fn used_files(project: &Project) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for track in project.tracks() {
        let clips = track.clips.iter().filter_map(|c| c.file.as_ref());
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
        track.clips.iter_mut().for_each(|c| replace(&mut c.file));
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
        let tempo = timeline.tempo_at(clip.start());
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
        let ready = audio.is_rendered(tempo)
            && audio
                .stretched
                .as_ref()
                .is_some_and(|s| matches!(s.source, ClipSource::Memory(_)));
        if audio.needs_render() && !ready && original.frames() > 0 {
            let original = Arc::clone(original);
            audio.stretched = Some(crate::warp_render::render(audio, &original, tempo));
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
            if let SlotClip::Audio(clip) = &mut slot.clip
                && matches!(clip.source, ClipSource::Stream(_))
            {
                clip.source = ClipSource::placeholder(clip.sample_rate);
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportRange {
    /// From the start of the timeline to the end of the last clip.
    #[default]
    Arrangement,
    /// The loop range of the transport.
    Loop,
}

impl ExportRange {
    /// Read a short name: `all` (or `arrangement`) or `loop`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" | "arrangement" => Some(Self::Arrangement),
            "loop" => Some(Self::Loop),
            _ => None,
        }
    }
}

/// The settings of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    /// The WAV file of the mix. The stems go next to it: `<name>-01-<track>.wav`.
    pub path: PathBuf,
    /// The sample format.
    pub format: WavFormat,
    /// The range.
    pub range: ExportRange,
    /// The tail after the range in seconds: the end of the reverb and the delay.
    pub tail_seconds: f64,
    /// Tells if the export makes one file for each track instead of the mix.
    pub stems: bool,
}

/// The result of an export.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSummary {
    /// The files that the export wrote.
    pub files: Vec<PathBuf>,
    /// The length of the audio in each file, in seconds.
    pub seconds: f64,
    /// The time that the export took, in seconds.
    pub elapsed: f64,
}

impl ExportSummary {
    /// The speed of the export as a multiple of real time.
    pub fn speed(&self) -> f64 {
        let files = self.files.len().max(1) as f64;
        self.seconds * files / self.elapsed.max(1e-6)
    }
}

/// Export the arrangement of a project with all audio in memory (see [`memory_project`]).
///
/// `progress` gets the part of the work that is done as `f32` bits, from 0 to 1.
///
/// # Errors
///
/// Gives a message if the range is empty or a file cannot be written.
pub fn export(
    project: &Project,
    settings: &EngineSettings,
    request: &ExportRequest,
    sample_rate: u32,
    plugins: &Catalog,
    progress: &AtomicU32,
) -> Result<ExportSummary, String> {
    let started = Instant::now();
    let (start, end) = match request.range {
        ExportRange::Arrangement => (0.0, project.arrangement_end(settings.tempo)),
        ExportRange::Loop => (settings.loop_range.start(), settings.loop_range.end()),
    };
    if end <= start {
        return Err("The arrangement is empty: there is nothing to export.".into());
    }
    let mut render_settings = RenderSettings {
        sample_rate,
        start,
        end,
        tail_seconds: request.tail_seconds,
        limiter: true,
    };
    let timeline = project.song().timeline(
        f64::from(sample_rate),
        settings.tempo,
        settings.time_signature,
    );
    let seconds = (render_settings.range_frames_in(&timeline) + render_settings.tail_frames())
        as f64
        / f64::from(sample_rate);

    let jobs: Vec<(PathBuf, Project)> = if request.stems {
        render_settings.limiter = false;
        let tracks = project.tracks();
        tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                (
                    stem_path(&request.path, index + 1, &track.name),
                    stem_project(project, track.id),
                )
            })
            .collect()
    } else {
        vec![(request.path.clone(), project.clone())]
    };
    if jobs.is_empty() {
        return Err("The project has no tracks: there are no stems.".into());
    }

    let count = jobs.len() as f32;
    let mut files = Vec::new();
    for (index, (path, job)) in jobs.iter().enumerate() {
        let mut wav = WavExport::create(path, request.format, sample_rate, EXPORT_CHANNELS)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        // The export has its own plugin instances: the live engine keeps its instances.
        let mut host = PluginHost::new(plugins.clone());
        render_with(
            job,
            settings,
            &render_settings,
            &mut host,
            |block| wav.write(block),
            |done| {
                let total = (index as f32 + done) / count;
                progress.store(total.to_bits(), Ordering::Relaxed);
            },
        )
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        wav.finish()
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        files.push(path.clone());
    }
    Ok(ExportSummary {
        files,
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
    })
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

/// Give the file of a stem: `<dir>/<name>-<NN>-<track>.wav` for the mix file `<dir>/<name>.wav`.
fn stem_path(mix: &Path, number: usize, track: &str) -> PathBuf {
    let stem = mix
        .file_stem()
        .map_or_else(|| "export".to_owned(), |s| s.to_string_lossy().into_owned());
    let track: String = track
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    mix.with_file_name(format!("{stem}-{number:02}-{track}.wav"))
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
    fn stem_paths_follow_the_mix_name() {
        assert_eq!(
            stem_path(Path::new("/out/song.wav"), 3, "Bass / Sub"),
            PathBuf::from("/out/song-03-Bass___Sub.wav")
        );
    }
}
