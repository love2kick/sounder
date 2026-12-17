//! Project files on disk: the data folder, autosave files, recent projects,
//! templates, and the export of the mix, the stems and the session clips.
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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread;
use std::time::{Instant, SystemTime};

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{ChannelTarget, ClipSource, EngineSettings, RenderSettings, render_with};
use sounder_io::export::{AudioExport, FileType, WavFormat};
use sounder_io::import::{ImportOptions, ImportedSource, import_audio_file};
use sounder_model::{
    AudioTimelineClip, ClipId, ClipModel, MidiArrangementClip, PROJECT_EXTENSION, Project,
    SlotClip, TimelineClip, TimelineContent,
};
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportRange {
    /// From the start of the timeline to the end of the last clip.
    #[default]
    Arrangement,
    /// The loop range of the transport.
    Loop,
    /// From the start of the first bar to the end of the last bar (bars from 1).
    Bars(u64, u64),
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
}

/// What an export renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportContent {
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
}

impl ExportSummary {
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
}

/// Export a project. The audio of each rendered project loads into memory
/// first (see [`memory_project`]).
///
/// `progress` gets the part of the work that is done. If its owner cancels
/// it, the export stops, removes the file that it writes and gives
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
    let started = Instant::now();
    let jobs = export_jobs(project, settings, request)?;
    let count = jobs.len() as f32;
    let mut files = Vec::new();
    let mut seconds = 0.0;
    for (index, job) in jobs.into_iter().enumerate() {
        let (memory, warnings) = memory_project(&job.project, settings.tempo, sample_rate, options);
        for warning in &warnings {
            tracing::warn!(warning, "Export");
        }
        let render_settings = RenderSettings {
            sample_rate,
            start: job.start,
            end: job.end,
            tail_seconds: request.tail_seconds,
            limiter: request.content == ExportContent::Mix,
        };
        let timeline = memory.song().timeline(
            f64::from(sample_rate),
            settings.tempo,
            settings.time_signature,
        );
        seconds += (render_settings.range_frames_in(&timeline) + render_settings.tail_frames())
            as f64
            / f64::from(sample_rate);
        let path = &job.path;
        let error = |e: std::io::Error| format!("Cannot write {}: {e}", path.display());
        let mut file = AudioExport::create(
            path,
            request.file_type,
            request.format,
            request.dither,
            sample_rate,
            EXPORT_CHANNELS,
        )
        .map_err(error)?;
        // The export has its own plugin instances: the live engine keeps its instances.
        let mut host = PluginHost::new(plugins.clone());
        let rendered = render_with(
            &memory,
            settings,
            &render_settings,
            &mut host,
            |block| {
                if progress.cancelled() {
                    return Err(std::io::Error::from(std::io::ErrorKind::Interrupted));
                }
                file.write(block)
            },
            |done| progress.set((index as f32 + done) / count),
        );
        if progress.cancelled() {
            drop(file);
            // The file is not complete. A failed removal leaves a broken file, which
            // is no worse than the cancel itself.
            let _ = fs::remove_file(path);
            return Err(EXPORT_CANCELLED.into());
        }
        rendered.map_err(error)?;
        file.finish().map_err(error)?;
        files.push(job.path);
    }
    Ok(ExportSummary {
        files,
        seconds,
        elapsed: started.elapsed().as_secs_f64(),
    })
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
        ExportContent::Mix => {
            vec![ExportJob {
                path,
                project: project.clone(),
                start,
                end,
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
fn slot_content(clip: &SlotClip) -> TimelineContent {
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
}
