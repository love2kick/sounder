//! The worker tools of the hearing aids: `render` with stems, numbers over
//! time and pictures, `analyze_file`, `render_diff` and `arrangement_map`.
//!
//! Each function runs on the controller thread only to read the project and
//! to make copies: it gives a [`Task`] for a worker thread with a low
//! priority. The project of the person never changes: stems, A/B states and
//! bypassed devices are offline copies. [`finish`] writes the pictures into
//! the agent folder and makes the answer.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_engine::{DeviceId, TrackId};
use sounder_io::export::{FileType, WavFormat};
use sounder_io::import::ImportOptions;

use super::Answer;
use super::agent::{
    AGENT_FOLDER, MAX_RENDER_FILES, MAX_TAIL_SECONDS, RENDER_FOLDER, check_render_length,
    remove_old_files, unix_seconds,
};
use super::analysis::{self, Analysis};
use super::hearing::Strip;
use super::hearing::{self, Activity, BarClock, Hearing, Row};
use super::paths::agent_dir;
use super::tools::{
    AnalyzeArgs, DEFAULT_VIEWS, MapArgs, RenderArgs, RenderContent, RenderDiffArgs, StemsArg,
    StemsMode, View,
};
use super::{repetition, rhythm};
use crate::controller::{Controller, Exporter, Stem, transport_file};
use crate::project_io::{
    EXPORT_RATE, ExportContent, ExportProgress, ExportRange, ExportRequest, ExportSummary,
    range_ticks,
};
use sounder_engine::EngineSettings;
use sounder_model::{Project, ProjectFile};

/// The pictures of an answer: a short name and the PNG file data.
pub type Pictures = Vec<(String, Vec<u8>)>;

/// A tool that runs on a worker thread and gives JSON and pictures.
pub type Task = Box<dyn FnOnce() -> Result<(Value, Pictures), String> + Send>;

/// An export that runs on a worker thread.
pub(super) type Export = Box<dyn FnOnce() -> Result<ExportSummary, String> + Send>;

/// The folder for the pictures in the agent folder.
const PICTURE_FOLDER: &str = "Pictures";
/// The folder of the render cache in the agent folder.
const CACHE_FOLDER: &str = "Cache";
/// The most files in the render cache folder.
const MAX_CACHE_FILES: usize = 40;
/// The most bytes of the files in the render cache folder (1 GB).
const MAX_CACHE_BYTES: u64 = 1 << 30;
/// The most renders that the cache remembers.
const MAX_CACHE_ENTRIES: usize = 200;
/// The most pictures that stay in the picture folder.
const MAX_PICTURES: usize = 20;
/// The punch in dB at the top of the punch row of the song map.
const MAP_PUNCH_DB: f64 = 12.0;
/// The default and the limits of the picture size in pixels.
const WIDTH: (u32, u32, u32) = (1_200, 400, 2_400);
const HEIGHT: (u32, u32, u32) = (520, 240, 1_400);

/// Give a new number for the files of one call.
pub(super) fn next_call() -> usize {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    CALLS.fetch_add(1, Ordering::Relaxed) + 1
}

/// Give the agent folder of the project (or of Sounder for a new project).
pub fn agent_folder(c: &Controller) -> PathBuf {
    match c.project_path().and_then(Path::parent) {
        Some(folder) => folder.join(AGENT_FOLDER),
        None => agent_dir(),
    }
}

/// Give a folder in the agent folder, made if it is missing.
pub(super) fn folder(c: &Controller, name: &str) -> Result<PathBuf, String> {
    let dir = agent_folder(c).join(name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Read a range text: `all`, `loop` or bars such as `5-8`.
pub(super) fn range_of(text: Option<&str>) -> Result<(ExportRange, String), String> {
    let text = text.unwrap_or("all");
    let range = ExportRange::parse(text)
        .ok_or_else(|| format!("`{text}` is not a range. Use all, loop or bars such as 5-8."))?;
    let name = match range {
        ExportRange::Arrangement => "all".to_owned(),
        ExportRange::Loop => "loop".to_owned(),
        ExportRange::Bars(a, b) => format!("bars {a}-{b}"),
        ExportRange::Ticks(a, b) => format!("ticks {a}-{b}"),
    };
    Ok((range, name))
}

/// Check a tail length in seconds.
pub(super) fn tail_of(tail: Option<f64>, default: f64) -> Result<f64, String> {
    let tail = tail.unwrap_or(default);
    if (0.0..=MAX_TAIL_SECONDS).contains(&tail) {
        Ok(tail)
    } else {
        Err(format!("The tail must be 0 to {MAX_TAIL_SECONDS} seconds."))
    }
}

/// Give the picture size from the input, with the defaults and the limits.
pub(super) fn size_of(width: Option<u32>, height: Option<u32>) -> (usize, usize) {
    let w = width.unwrap_or(WIDTH.0).clamp(WIDTH.1, WIDTH.2);
    let h = height.unwrap_or(HEIGHT.0).clamp(HEIGHT.1, HEIGHT.2);
    (w as usize, h as usize)
}

/// Give the pictures of the input `images` and `views`: the views if given,
/// else the default views with `images`.
fn views_of(images: bool, views: Option<&[View]>) -> Vec<View> {
    match views {
        Some(views) => views.to_vec(),
        None if images => DEFAULT_VIEWS.to_vec(),
        None => Vec::new(),
    }
}

/// Give the height of a stem panel with `stems` stems: the input height,
/// else 72 pixels for each stem, with the limits of the pictures.
fn panel_height(height: Option<u32>, stems: usize) -> usize {
    let default = (98 + 72 * stems as u32).max(HEIGHT.1);
    height.unwrap_or(default).clamp(HEIGHT.1, HEIGHT.2) as usize
}

/// Give the sample rate of the renders.
pub(super) fn rate_of(c: &Controller) -> u32 {
    c.sample_rate().unwrap_or(EXPORT_RATE)
}

/// Give the bar grid of a render that starts at `start_tick`.
pub(super) fn clock_at(c: &Controller, start_tick: f64) -> BarClock {
    let rate = f64::from(rate_of(c));
    BarClock::new(
        c.tempo_timeline(rate),
        rate,
        start_tick,
        &c.project().song().locators,
    )
}

/// Give the request of a WAV render of the mix.
pub(super) fn request(
    path: PathBuf,
    range: ExportRange,
    tail: f64,
    content: ExportContent,
) -> ExportRequest {
    ExportRequest {
        path,
        file_type: FileType::Wav,
        format: WavFormat::Float32,
        dither: false,
        range,
        tail_seconds: tail,
        content,
        mp3: Default::default(),
        target: None,
    }
}

/// Prepare `render`: the render of the mix or of one track, its analysis,
/// and on request the stems, the numbers over time and the pictures.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn render(
    c: &mut Controller,
    args: RenderArgs,
    progress: Arc<ExportProgress>,
) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    let tail = tail_of(args.tail_seconds, 2.0)?;
    let content = match args.content {
        RenderContent::Mix => ExportContent::Mix,
        RenderContent::SessionClips => ExportContent::SessionClips,
    };
    let views = views_of(args.images, args.views.as_deref());
    let panel = views.contains(&View::StemPanel);
    // The stem panel needs the stems: each track alone if no stems are asked.
    let stems_arg = if panel && !args.stems.on() {
        StemsArg::Mode(StemsMode::Leaf)
    } else {
        args.stems
    };
    let extras = stems_arg.on() || args.detail || !views.is_empty() || args.track.is_some();
    if content == ExportContent::SessionClips && extras {
        return Err(
            "`track`, `stems`, `detail`, `images` and `views` work with the mix only.".into(),
        );
    }
    check_render_length(c, range, content, tail)?;
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "render-", ".wav", MAX_RENDER_FILES - 1);
    // The plugins of the copies start from the current plugin states.
    c.store_plugin_states();
    let settings = *c.settings();
    let (project, what) = match args.track {
        Some(n) => (
            c.stem_project(Stem::Track(TrackId(n)))
                .ok_or_else(|| format!("Track {n} does not exist."))?,
            format!("track {n}"),
        ),
        None => (c.project().clone(), "mix".to_owned()),
    };
    let path = renders.join(format!("render-{}-{}.wav", unix_seconds(), next_call()));
    let main: Export = Box::new(c.export_task_of(
        project,
        settings,
        request(path, range, tail, content),
        progress,
    ));
    let (stem_groups, stems) = if stems_arg.on() {
        let leaf = stems_arg.leaf();
        (stem_groups(c, leaf), stem_exports(c, range, tail, leaf)?)
    } else {
        (Vec::new(), Vec::new())
    };
    let options = c.import_options(rate_of(c));
    let clock = clock_at(c, range_ticks(c.project(), c.settings(), range).0);
    let (width, height) = size_of(args.image_width, args.image_height);
    let panel_height = panel_height(args.image_height, stems.len());
    let detail = args.detail;
    Ok(Box::new(move || {
        let summary = main()?;
        let files: Vec<Value> = summary
            .files
            .iter()
            .map(|file| match analysis::analyze_file(file, &options) {
                Ok(mut a) => {
                    a.fit_tempo(settings.tempo);
                    json!({ "file": file, "analysis": a })
                }
                Err(e) => json!({ "file": file, "error": e }),
            })
            .collect();
        let line = match files.first().map(|f| &f["analysis"]) {
            Some(a) if a.is_object() => format!(
                "The render of the {what} ({range_name}, {} s): {} LUFS, peak {} dBFS, RMS {} dBFS.",
                summary.seconds, a["loudness_lufs"], a["peak_dbfs"], a["rms_dbfs"]
            ),
            _ => format!(
                "The render of the {what} ({range_name}) has {} files.",
                files.len()
            ),
        };
        let mut value = json!({ "summary": line, "seconds": summary.seconds, "files": files });
        let mut pictures = Pictures::new();
        let mut mix = None;
        if (detail || !views.is_empty())
            && let Some(file) = summary.files.first()
        {
            let buffer = analysis::read_file(file, &options)?;
            let hearing = hearing::listen(&buffer, clock);
            if detail {
                value["detail"] = json!(hearing.detail);
            }
            let size = (width, height);
            pictures.extend(pictures_of(
                &hearing,
                &buffer,
                &views,
                size,
                &what,
                &range_name,
            )?);
            mix = Some(hearing);
        }
        if !stems.is_empty() {
            let strip_axis = mix.as_ref().filter(|_| panel).map(|mix| (width, mix));
            let strips = stems_answer(stems, &stem_groups, &options, strip_axis, &mut value)?;
            if let Some(mix) = mix.as_ref().filter(|_| panel) {
                let title = format!("Stem panel - {range_name}");
                let picture = mix.stem_panel(&strips, width, panel_height, &title);
                pictures.push(("stem_panel".to_owned(), picture.png()?));
            }
        }
        Ok((value, pictures))
    }))
}

/// Give the pictures of `views` of a hearing and its `buffer`, without the
/// stem panel (it needs the stems). `size` is the width and the height.
fn pictures_of(
    hearing: &Hearing,
    buffer: &AudioBuffer,
    views: &[View],
    (width, height): (usize, usize),
    what: &str,
    range: &str,
) -> Result<Pictures, String> {
    let mut pictures = Pictures::new();
    for view in views {
        let (name, picture) = match view {
            View::Spectrogram => (
                "spectrogram",
                hearing.spectrogram(width, height, &format!("Spectrogram - {what} - {range}")),
            ),
            View::Loudness => (
                "loudness",
                hearing.loudness_picture(
                    width,
                    height,
                    &format!("Waveform and loudness - {what} - {range}"),
                ),
            ),
            View::LowEnd => (
                "low_end",
                hearing.low_end_picture(
                    buffer,
                    width,
                    height,
                    &format!("Low end 20-300 Hz - {what} - {range}"),
                ),
            ),
            View::StemPanel => continue,
        };
        pictures.push((name.to_owned(), picture.png()?));
    }
    Ok(pictures)
}

/// Give the exports of all stems of the project. A stem whose copy did not
/// change since an earlier call comes from the render cache.
pub(super) fn stem_exports(
    c: &mut Controller,
    range: ExportRange,
    tail: f64,
    leaf: bool,
) -> Result<Vec<(String, Export)>, String> {
    let dir = cache_folder(c)?;
    let settings = *c.settings();
    let mut exports = Vec::new();
    for (name, stem) in c.stems_of(leaf) {
        let Some(project) = c.stem_project(stem) else {
            continue;
        };
        exports.push((name, cached_export(c, &dir, project, settings, range, tail)));
    }
    Ok(exports)
}

/// The cache folders that this run of Sounder used.
static CACHE_FOLDERS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Give the render cache folder, without its oldest files: at most
/// [`MAX_CACHE_FILES`] files and [`MAX_CACHE_BYTES`] bytes. The first use in
/// a run removes the files of an earlier run: the cache lives for one run.
pub(super) fn cache_folder(c: &Controller) -> Result<PathBuf, String> {
    let dir = folder(c, CACHE_FOLDER)?;
    let mut used = CACHE_FOLDERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !used.contains(&dir) {
        trim_cache(&dir, 0, 0);
        used.push(dir.clone());
    }
    trim_cache(&dir, MAX_CACHE_FILES, MAX_CACHE_BYTES);
    Ok(dir)
}

/// Remove the render cache files of this run. Call it when Sounder exits.
pub fn clear_cache() {
    let used = CACHE_FOLDERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for dir in used.iter() {
        trim_cache(dir, 0, 0);
    }
}

/// Remove the oldest cache files of `dir` until at most `files` files with
/// at most `bytes` bytes stay.
fn trim_cache(dir: &Path, files: usize, bytes: u64) {
    remove_old_files(dir, "cache-", ".wav", files);
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut cached: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("cache-") && name.ends_with(".wav")
        })
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), e.path()))
        })
        .collect();
    // The newest first: the files after the size limit go away.
    cached.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (_, len, path) in cached {
        total += len;
        if total > bytes
            && let Err(e) = std::fs::remove_file(&path)
        {
            tracing::warn!("Cannot remove the cache file {}: {e}", path.display());
        }
    }
}

/// Give an export of `project` that a later call reuses while the copy, the
/// range and the tail stay the same (see [`render_cached`]).
pub(super) fn cached_export(
    c: &Controller,
    dir: &Path,
    project: Project,
    settings: EngineSettings,
    range: ExportRange,
    tail: f64,
) -> Export {
    let (exporter, dir) = (c.exporter(), dir.to_path_buf());
    Box::new(move || render_cached(&exporter, &dir, &project, &settings, range, tail))
}

/// The renders of this run of Sounder: the key of a project copy with its
/// range and tail, and the result of its render.
static CACHE: Mutex<Vec<(u64, ExportSummary)>> = Mutex::new(Vec::new());

/// Render a project copy into the cache folder `dir`, or give the earlier
/// render of the same copy, range and tail if its file is still there. The
/// cache lives only while Sounder runs: a new build can sound different.
/// A copy with audio that is not in a file (a new recording) is not kept.
///
/// # Errors
///
/// Gives a message if the render fails.
pub(super) fn render_cached(
    exporter: &Exporter,
    dir: &Path,
    project: &Project,
    settings: &EngineSettings,
    range: ExportRange,
    tail: f64,
) -> Result<ExportSummary, String> {
    let lock = || {
        CACHE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let (start, end) = range_ticks(project, settings, range);
    let key = cache_key(project, settings, (start, end, tail));
    let hit = key.and_then(|key| {
        lock()
            .iter()
            .find(|(k, summary)| *k == key && summary.files.iter().all(|f| f.is_file()))
            .map(|(_, summary)| summary.clone())
    });
    if let Some(summary) = hit {
        // A used file is new again for the clean-up of the oldest files.
        for file in &summary.files {
            let touched = std::fs::File::options()
                .append(true)
                .open(file)
                .and_then(|f| f.set_modified(std::time::SystemTime::now()));
            if let Err(e) = touched {
                tracing::warn!("Cannot touch {}: {e}", file.display());
            }
        }
        return Ok(summary);
    }
    // The render goes to a file of its own first: a broken render never has
    // the name of a cache entry.
    let call = next_call();
    let part = dir.join(format!("cache-part-{call}.wav"));
    let request = request(part.clone(), range, tail, ExportContent::Mix);
    let mut summary = exporter.export(project, settings, &request, &ExportProgress::default())?;
    let Some(key) = key else {
        return Ok(summary);
    };
    let file = dir.join(format!("cache-{key:016x}.wav"));
    std::fs::rename(&part, &file).map_err(|e| format!("Cannot rename {}: {e}", part.display()))?;
    summary.files = vec![file];
    let mut cache = lock();
    cache.retain(|(k, _)| *k != key);
    cache.push((key, summary.clone()));
    if cache.len() > MAX_CACHE_ENTRIES {
        cache.remove(0);
    }
    Ok(summary)
}

/// Give the cache key of a project copy with its transport settings and its
/// range and tail, or `None` if the project file cannot hold the copy.
fn cache_key(project: &Project, settings: &EngineSettings, range: (f64, f64, f64)) -> Option<u64> {
    let (file, warnings) = ProjectFile::new(project, transport_file(settings), None);
    let text = file.to_text().ok().filter(|_| warnings.is_empty())?;
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    for value in [range.0, range.1, range.2] {
        value.to_bits().hash(&mut hasher);
    }
    Some(hasher.finish())
}

/// Run exports on a few threads at the same time. Give the results in the
/// order of the input.
pub(super) fn run_exports(
    exports: Vec<(String, Export)>,
) -> Vec<(String, Result<ExportSummary, String>)> {
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get() / 2)
        .clamp(1, 4);
    let queue = Mutex::new(exports.into_iter().enumerate().collect::<Vec<_>>());
    let results = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            // The threads inherit the low priority of the agent thread.
            scope.spawn(|| {
                loop {
                    let job = queue
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pop();
                    let Some((index, (name, export))) = job else {
                        break;
                    };
                    let result = export();
                    results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .push((index, name, result));
                }
            });
        }
    });
    let mut results = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    results.sort_by_key(|(index, ..)| *index);
    results
        .into_iter()
        .map(|(_, name, result)| (name, result))
        .collect()
}

/// The kind of each stem of [`Controller::stems_of`] and the group of a
/// track inside a group, in the order of the stems.
pub(super) fn stem_groups(c: &Controller, leaf: bool) -> Vec<(&'static str, Option<String>)> {
    let project = c.project();
    c.stems_of(leaf)
        .into_iter()
        .map(|(_, stem)| match stem {
            Stem::Track(id) => {
                let track = project.track(id);
                let kind = if track.is_some_and(|t| t.routing.group) {
                    "group"
                } else {
                    "track"
                };
                let group = track
                    .and_then(|t| t.routing.output)
                    .and_then(|g| project.track(g))
                    .map(|g| g.name.clone());
                (kind, group)
            }
            Stem::Return(_) => ("return", None),
        })
        .collect()
}

/// The note of a stem with most of its energy under 100 Hz.
pub(super) const LOW_SOUND: &str = "low sound: LUFS reads it low";

/// Render the stems and put the list of the stems with their numbers, the
/// table and the note into `value`. With `strip_axis` (a width and the
/// hearing of the mix), give the strip of each stem for a stem panel of that
/// width on the time axis of the mix. `groups` has the kind and the group
/// of each stem.
fn stems_answer(
    stems: Vec<(String, Export)>,
    groups: &[(&'static str, Option<String>)],
    options: &ImportOptions,
    strip_axis: Option<(usize, &Hearing)>,
    value: &mut Value,
) -> Result<Vec<(String, Strip)>, String> {
    let mut rows = Vec::new();
    let mut strips = Vec::new();
    for (index, (name, summary)) in run_exports(stems).into_iter().enumerate() {
        let summary = summary?;
        let Some(file) = summary.files.into_iter().next() else {
            continue;
        };
        let buffer = analysis::read_file(&file, options)?;
        if let Some((width, mix)) = strip_axis {
            strips.push((name.clone(), Strip::new(&buffer, width, mix)));
        }
        let energy: f64 = (0..buffer.channel_count())
            .filter_map(|ch| buffer.channel(ch))
            .flat_map(|samples| samples.iter())
            .map(|x| f64::from(*x) * f64::from(*x))
            .sum();
        let (kind, group) = groups.get(index).cloned().unwrap_or(("track", None));
        rows.push((name, file, analysis::analyze(&buffer), energy, kind, group));
    }
    let total: f64 = rows.iter().map(|r| r.3).sum();
    let mut table = String::from(
        "stem | LUFS | RMS dBFS | peak dBFS | share of the mix | strongest band | note\n",
    );
    let stems: Vec<Value> = rows
        .iter()
        .map(|(name, file, a, energy, kind, group)| {
            let share = if total > 0.0 {
                (1_000.0 * energy / total).round() / 10.0
            } else {
                0.0
            };
            let strongest = a
                .bands
                .iter()
                .max_by(|x, y| x.percent.total_cmp(&y.percent))
                .map_or(String::new(), |b| format!("{} ({}%)", b.band, b.percent));
            let low = a.under_100hz_percent > 50.0;
            let note = if low { LOW_SOUND } else { "" };
            table.push_str(&format!(
                "{name} | {} | {} | {} | {share}% | {strongest} | {note}\n",
                a.loudness_lufs, a.rms_dbfs, a.peak_dbfs
            ));
            json!({
                "name": name,
                "kind": kind,
                "group": group,
                "file": file,
                "share_percent": share,
                "loudness_lufs": a.loudness_lufs,
                "rms_dbfs": a.rms_dbfs,
                "peak_dbfs": a.peak_dbfs,
                "under_100hz_percent": a.under_100hz_percent,
                "note": low.then_some(LOW_SOUND),
                "true_peak_dbtp": a.true_peak_dbtp,
                "bands": a.bands,
                "pitch_note": a.pitch_note,
                "stereo_correlation": a.stereo_correlation,
            })
        })
        .collect();
    value["stems"] = Value::Array(stems);
    value["stems_table"] = json!(table);
    value["stems_note"] = json!(
        "Each stem is one track (after its devices, volume and sends) or one return \
         track, without the master effects. A track inside a group (`stems: \"leaf\"`) \
         plays without the devices of its group. The share is the share of the signal \
         energy: low sounds (kick, bass) have much energy. The shares add up to 100 %. \
         LUFS reads a sound with most energy under 100 Hz low: compare such a stem by \
         RMS and peak."
    );
    Ok(strips)
}

/// Prepare `analyze_file` for a file in an allowed folder.
///
/// # Errors
///
/// Gives a message for an incorrect input.
pub fn analyze(c: &Controller, path: PathBuf, args: &AnalyzeArgs) -> Result<Task, String> {
    let options = c.import_options(rate_of(c));
    let start_bar = args.start_bar.unwrap_or(1).max(1);
    if start_bar > sounder_model::MAX_BARS {
        return Err(format!("Bars must be {} or less.", sounder_model::MAX_BARS));
    }
    let timeline = c.tempo_timeline(f64::from(rate_of(c)));
    let clock = clock_at(c, timeline.bar_tick(start_bar));
    let size = size_of(args.image_width, args.image_height);
    let views = views_of(args.images, args.views.as_deref());
    if views.contains(&View::StemPanel) {
        return Err("`stem_panel` works with `render` only.".into());
    }
    let detail = args.detail;
    let tempo = c.settings().tempo;
    Ok(Box::new(move || {
        let buffer = analysis::read_file(&path, &options)?;
        let mut analysis = analysis::analyze(&buffer);
        analysis.fit_tempo(tempo);
        let mut value = json!(analysis);
        let mut pictures = Pictures::new();
        if detail || !views.is_empty() {
            let hearing = hearing::listen(&buffer, clock);
            if detail {
                value["detail"] = json!(hearing.detail);
            }
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            pictures.extend(pictures_of(&hearing, &buffer, &views, size, &name, "file")?);
        }
        Ok((value, pictures))
    }))
}

/// Prepare `render_diff`: two renders of the same range, now and in the
/// other state, and their difference.
///
/// # Errors
///
/// Gives a message for an incorrect input.
pub fn render_diff(c: &mut Controller, args: RenderDiffArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    let tail = tail_of(args.tail_seconds, 0.0)?;
    check_render_length(c, range, ExportContent::Mix, tail)?;
    c.store_plugin_states();
    let (other, other_settings, compared) = match (args.undo_steps, args.bypass_device) {
        (Some(steps), None) => {
            let (project, settings, label) = c.project_back(steps as usize).ok_or_else(|| {
                format!(
                    "The undo history has {} steps: give `undo_steps` from 1 to that number.",
                    c.history_depth()
                )
            })?;
            (
                project,
                settings,
                format!("{steps} undo steps back (before `{label}`)"),
            )
        }
        (None, Some(id)) => {
            let mut project = c.project().clone();
            let device = project
                .device_mut(DeviceId(id))
                .ok_or_else(|| format!("Device {id} does not exist."))?;
            device.bypass = !device.bypass;
            let state = if device.bypass { "bypassed" } else { "on" };
            (project, *c.settings(), format!("device {id} {state}"))
        }
        _ => return Err("Give `undo_steps` or `bypass_device` (one of them).".into()),
    };
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "diff-", ".wav", 4);
    let call = next_call();
    let now: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("diff-{call}-now.wav")),
            range,
            tail,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let before: Export = Box::new(c.export_task_of(
        other,
        other_settings,
        request(
            renders.join(format!("diff-{call}-other.wav")),
            range,
            tail,
            ExportContent::Mix,
        ),
        Arc::default(),
    ));
    let options = c.import_options(rate_of(c));
    let start = range_ticks(c.project(), c.settings(), range).0;
    let (clock_now, clock_other) = (clock_at(c, start), clock_at(c, start));
    let image = args.image.unwrap_or(true);
    let (width, height) = size_of(args.image_width, args.image_height);
    Ok(Box::new(move || {
        let listen = |export: Export, clock: BarClock| -> Result<(Analysis, Hearing), String> {
            let summary = export()?;
            let file = summary.files.first().ok_or("The render gave no file.")?;
            let buffer = analysis::read_file(file, &options)?;
            Ok((analysis::analyze(&buffer), hearing::listen(&buffer, clock)))
        };
        let (a_now, h_now) = listen(now, clock_now)?;
        let (a_other, h_other) = listen(before, clock_other)?;
        let mut pictures = Pictures::new();
        if image {
            let title = format!("Now minus the other state - {range_name}");
            pictures.push((
                "difference".to_owned(),
                h_now
                    .difference_picture(&h_other, width, height, &title)
                    .png()?,
            ));
        }
        Ok((
            diff_answer(&a_now, &h_now, &a_other, &h_other, &compared, &range_name),
            pictures,
        ))
    }))
}

/// The start of the summary of [`diff_answer`] when two renders sound the same.
pub(super) const NO_DIFFERENCE: &str = "No audible difference";

/// Give the difference of two renders: now minus the other state.
pub(super) fn diff_answer(
    a_now: &Analysis,
    h_now: &Hearing,
    a_other: &Analysis,
    h_other: &Hearing,
    compared: &str,
    range: &str,
) -> Value {
    let d = |x: f64, y: f64| (10.0 * (x - y)).round() / 10.0;
    let levels = |a: &Analysis| {
        json!({
            "loudness_lufs": a.loudness_lufs,
            "true_peak_dbtp": a.true_peak_dbtp,
            "peak_dbfs": a.peak_dbfs,
            "rms_dbfs": a.rms_dbfs,
        })
    };
    let bands: Vec<Value> = h_now
        .detail
        .bands_db
        .iter()
        .zip(&h_other.detail.bands_db)
        .map(|(n, o)| json!({ "band": n.band, "db": d(n.db, o.db) }))
        .collect();
    let thirds: Vec<(f64, f64)> = h_now
        .detail
        .third_octaves
        .iter()
        .zip(&h_other.detail.third_octaves)
        // Bands that are silent in both states do not count.
        .filter(|(n, o)| n.db > -90.0 || o.db > -90.0)
        .map(|(n, o)| (n.hz, d(n.db, o.db)))
        .collect();
    let loudness = d(a_now.loudness_lufs, a_other.loudness_lufs);
    let mut largest = thirds.clone();
    largest.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let changes: Vec<String> = largest
        .iter()
        .take(3)
        .filter(|(_, db)| db.abs() >= 0.5)
        .map(|(hz, db)| format!("{db:+} dB at {}", hz_text(*hz)))
        .collect();
    let summary = if loudness.abs() < 0.1 && changes.is_empty() {
        format!("{NO_DIFFERENCE}: the loudness and all bands are within 0.5 dB.")
    } else {
        let level = if loudness.abs() < 0.1 {
            "The same loudness.".to_owned()
        } else if loudness > 0.0 {
            format!("Louder by {loudness} LU.")
        } else {
            format!("Quieter by {} LU.", -loudness)
        };
        if changes.is_empty() {
            level
        } else {
            format!("{level} The largest changes: {}.", changes.join(", "))
        }
    };
    json!({
        "compared": format!("now minus the project {compared}"),
        "range": range,
        "summary": summary,
        "now": levels(a_now),
        "other": levels(a_other),
        "difference": {
            "loudness_lu": loudness,
            "true_peak_db": d(a_now.true_peak_dbtp, a_other.true_peak_dbtp),
            "peak_db": d(a_now.peak_dbfs, a_other.peak_dbfs),
            "rms_db": d(a_now.rms_dbfs, a_other.rms_dbfs),
            "bands_db": bands,
            "third_octaves_db": thirds
                .iter()
                .map(|(hz, db)| json!({ "hz": hz, "db": db }))
                .collect::<Vec<_>>(),
        },
    })
}

/// Give a frequency for people, for example `63 Hz` or `2.5 kHz`.
fn hz_text(hz: f64) -> String {
    if hz >= 1_000.0 {
        format!("{} kHz", (hz / 100.0).round() / 10.0)
    } else {
        format!("{hz} Hz")
    }
}

/// Prepare `arrangement_map`: the tracks that play in each bar from the
/// project, and the loudness and the transients of each bar from a render.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn arrangement_map(
    c: &mut Controller,
    args: MapArgs,
    progress: Arc<ExportProgress>,
) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    let bars = repetition::bars_of(c, (start, end));
    let tracks = repetition::track_bars(c.project(), c.settings().tempo, &bars, (start, end));
    c.store_plugin_states();
    let renders = folder(c, RENDER_FOLDER)?;
    remove_old_files(&renders, "map-", ".wav", 2);
    let call = next_call();
    let export: Export = Box::new(c.export_task_of(
        c.project().clone(),
        *c.settings(),
        request(
            renders.join(format!("map-{call}.wav")),
            range,
            0.0,
            ExportContent::Mix,
        ),
        progress,
    ));
    let options = c.import_options(rate_of(c));
    let clock = clock_at(c, start);
    let image = args.image.unwrap_or(true);
    let (width, _) = size_of(args.image_width, None);
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let hearing = hearing::listen(&buffer, clock.clone());
        let index_of = |bar: u64| bars.iter().position(|(b, ..)| *b == bar);
        // A short piece of the next bar at the end of the render does not
        // count: the map has the columns of `repetition_check`.
        let numbers: Vec<_> = hearing
            .detail
            .bars
            .iter()
            .filter(|n| index_of(n.bar).is_some())
            .cloned()
            .collect();
        let numbers = &numbers;
        // The punch of the hits of the mix and the novelty of each bar of `bars`.
        let bar_numbers: Vec<u64> = bars.iter().map(|(b, ..)| *b).collect();
        let punch = rhythm::punch_by_bar(&buffer, &clock, &bar_numbers);
        let prints = repetition::prints(&buffer, &repetition::spans_of(&bars, &clock));
        let novelty = repetition::Bars::new(prints, &tracks).novelty();
        let mut table =
            String::from("bar | section | LUFS | transients | punch dB | new % | notes | tracks\n");
        let rows: Vec<Value> = numbers
            .iter()
            .map(|n| {
                let index = index_of(n.bar);
                let playing: Vec<&str> = tracks
                    .iter()
                    .filter(|t| index.is_some_and(|i| t.activity[i] != Activity::Rest))
                    .map(|t| t.name.as_str())
                    .collect();
                let notes: usize = tracks
                    .iter()
                    .filter_map(|t| match index.map(|i| t.activity[i]) {
                        Some(Activity::Notes(k)) => Some(k),
                        _ => None,
                    })
                    .sum();
                let punch = index.and_then(|i| punch[i]);
                let new = index.and_then(|i| novelty[i]);
                let text = |v: Option<f64>| v.map_or("-".to_owned(), |v| v.to_string());
                table.push_str(&format!(
                    "{} | {} | {} | {} | {} | {} | {} | {}\n",
                    n.bar,
                    n.section.as_deref().unwrap_or("-"),
                    n.loudness_lufs,
                    n.onsets,
                    text(punch),
                    text(new),
                    notes,
                    playing.join(", ")
                ));
                json!({
                    "bar": n.bar,
                    "section": n.section,
                    "loudness_lufs": n.loudness_lufs,
                    "transients": n.onsets,
                    "punch_db": punch,
                    "novelty_percent": new,
                    "notes": notes,
                    "tracks": playing,
                })
            })
            .collect();
        let value = json!({
            "range": range_name,
            "summary": map_summary(&bar_numbers, &punch, &novelty),
            "table": table,
            "bars": rows,
            "note": "`punch_db` is the mean level of the first 30 ms of the hits of the mix \
                     against their body (see `rhythm_check`): low in a bar where the drums do \
                     not stand out. `novelty_percent` is 100 % minus the similarity of the bar \
                     to the most similar of the 8 bars before it (see `repetition_check`).",
        });
        let mut pictures = Pictures::new();
        if image {
            let row = |label, values: &[Option<f64>], scale: f64, color| Row {
                label,
                values: numbers
                    .iter()
                    .map(|n| index_of(n.bar).and_then(|i| values[i]).map(|v| v / scale))
                    .collect(),
                color,
            };
            let rows = [
                row("Punch", &punch, MAP_PUNCH_DB, [240, 100, 100]),
                row("New %", &novelty, 100.0, repetition::NOVELTY_COLOR),
            ];
            pictures.push((
                "map".to_owned(),
                hearing::map_picture(
                    &tracks,
                    numbers,
                    &rows,
                    width,
                    &format!("Song map - {range_name}"),
                )
                .png()?,
            ));
        }
        Ok((value, pictures))
    }))
}

/// Give the summary of the song map: the number of bars, the bar with the
/// least punch and the bar with the most novelty.
fn map_summary(bars: &[u64], punch: &[Option<f64>], novelty: &[Option<f64>]) -> String {
    let extreme = |values: &[Option<f64>], most: bool| {
        bars.iter()
            .zip(values)
            .filter_map(|(bar, v)| v.map(|v| (*bar, v)))
            .reduce(|a, b| {
                if (b.1 > a.1) == most && b.1 != a.1 {
                    b
                } else {
                    a
                }
            })
    };
    let mut text = format!("{} bars.", bars.len());
    if let Some((bar, db)) = extreme(punch, false) {
        text.push_str(&format!(" The least punch: bar {bar} ({db} dB)."));
    }
    if let Some((bar, percent)) = extreme(novelty, true) {
        text.push_str(&format!(" The most novelty: bar {bar} ({percent} %)."));
    }
    text
}

/// Make the answer of a worker tool: write the pictures into the picture
/// folder `dir`, add their files to the JSON, and attach them.
pub fn finish(result: Result<(Value, Pictures), String>, dir: &Path) -> Answer {
    let (mut value, pictures) = match result {
        Ok(done) => done,
        Err(message) => return Answer::Error(message),
    };
    if pictures.is_empty() {
        return Answer::Json(value);
    }
    let mut files = Vec::new();
    if std::fs::create_dir_all(dir).is_ok() {
        remove_old_files(
            dir,
            "picture-",
            ".png",
            MAX_PICTURES.saturating_sub(pictures.len()),
        );
        // The call number keeps apart the pictures of two answers in one second.
        let (time, call) = (unix_seconds(), next_call());
        for (k, (name, png)) in pictures.iter().enumerate() {
            let path = dir.join(format!("picture-{time}-{call}-{k}-{name}.png"));
            match std::fs::write(&path, png) {
                Ok(()) => files.push(json!({ "name": name, "file": path })),
                Err(e) => tracing::warn!("Cannot write {}: {e}", path.display()),
            }
        }
    }
    if let Value::Object(map) = &mut value {
        map.insert("pictures".into(), json!(files));
    }
    Answer::Pictures(value, pictures.into_iter().map(|(_, png)| png).collect())
}

/// Give the picture folder of the project.
pub fn picture_folder(c: &Controller) -> PathBuf {
    agent_folder(c).join(PICTURE_FOLDER)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;

    #[test]
    fn two_answers_in_one_second_keep_both_pictures() {
        let dir = std::env::temp_dir().join(format!("sounder-picture-test-{}", std::process::id()));
        let answer = |png: u8| finish(Ok((json!({}), vec![("tone".into(), vec![png])])), &dir);
        let files: Vec<PathBuf> = [1, 2]
            .into_iter()
            .map(|png| match answer(png) {
                Answer::Pictures(value, _) => {
                    PathBuf::from(value["pictures"][0]["file"].as_str().unwrap())
                }
                other => panic!("{other:?}"),
            })
            .collect();
        assert_ne!(files[0], files[1]);
        assert_eq!(std::fs::read(&files[0]).unwrap(), [1]);
        assert_eq!(std::fs::read(&files[1]).unwrap(), [2]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_cache_keeps_the_newest_files_under_the_size_limit() {
        let dir = std::env::temp_dir().join(format!("sounder-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = SystemTime::now() - Duration::from_secs(100);
        for k in 0..4_u64 {
            let path = dir.join(format!("cache-{k}.wav"));
            std::fs::write(&path, vec![0_u8; 1_000]).unwrap();
            let file = std::fs::File::options().append(true).open(&path).unwrap();
            file.set_modified(start + Duration::from_secs(k)).unwrap();
        }
        std::fs::write(dir.join("other.wav"), [0_u8; 10]).unwrap();
        // 2500 bytes keep the two newest files of 1000 bytes.
        trim_cache(&dir, 10, 2_500);
        let left = |name: &str| dir.join(name).is_file();
        assert!(!left("cache-0.wav") && !left("cache-1.wav"));
        assert!(left("cache-2.wav") && left("cache-3.wav") && left("other.wav"));
        // A clear removes only the cache files.
        trim_cache(&dir, 0, 0);
        assert!(!left("cache-3.wav") && left("other.wav"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
