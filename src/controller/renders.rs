//! The render of a track into audio: bounce, freeze and flatten.
//!
//! A render runs on a worker thread. Its files go on an audio track when it is ready.

mod bounce;
mod files;
mod heavy;
mod place;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Instant;

use sounder_engine::TrackId;
use sounder_model::{AutomationLane, AutomationTarget, Project, SlotClip, TrackModel};

use super::render_project::{render_project, slot_render_project};
use super::{Controller, NoticeKind, RenderRegion};
use crate::importer::ImportKind;
use crate::project_io::{self, EXPORT_RATE, ExportContent, ExportRange, ExportRequest};
use files::{TAIL_SECONDS, clip_regions, find_tails};

pub use bounce::RangeBounce;

/// What a render of a track does with the result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderMode {
    /// Put the audio on a new audio track after the source track and mute the source.
    Bounce,
    /// Put an audio track in place of the source. Unfreeze gives the source back.
    Freeze,
    /// Put an audio track in place of the source for good.
    Flatten,
    /// Put the audio of a time range on an audio track below the source.
    Range(RangeBounce),
}

impl RenderMode {
    fn label(self) -> &'static str {
        match self {
            Self::Bounce => "Bounce track",
            Self::Freeze => "Freeze track",
            Self::Flatten => "Convert to audio",
            Self::Range(_) => "Bounce to audio",
        }
    }

    /// The word for the end of a batch: "All 9 tracks are frozen".
    fn past(self) -> &'static str {
        match self {
            Self::Bounce | Self::Range(_) => "bounced",
            Self::Freeze => "frozen",
            Self::Flatten => "converted to audio",
        }
    }

    /// The word for the progress text in the status bar.
    fn verb(self) -> &'static str {
        match self {
            Self::Bounce | Self::Range(_) => "Bouncing",
            Self::Freeze => "Freezing",
            Self::Flatten => "Converting",
        }
    }
}

/// The progress of the renders of tracks that run or wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderProgress {
    /// The tracks that are on their audio tracks (or failed).
    pub done: usize,
    /// All tracks of the batch.
    pub total: usize,
    /// The renders that run now.
    pub running: usize,
    /// What the renders do: "Freezing", "Converting" or "Bouncing".
    pub verb: &'static str,
}

/// The most renders of tracks at the same time. Each render plays only the
/// tracks that feed its track, on its own thread.
fn render_threads() -> usize {
    thread::available_parallelism()
        .map_or(2, |n| n.get() / 2)
        .clamp(2, 4)
}

/// The undo step label of "Freeze all MIDI tracks".
const FREEZE_ALL: &str = "Freeze all MIDI tracks";

/// A render of a track in a worker thread.
pub(super) struct RenderJob {
    source: TrackId,
    mode: RenderMode,
    /// The file of the arrangement, or `None` if the track has no timeline clips.
    file: Option<PathBuf>,
    /// The places of the timeline clips (a freeze or a conversion), or empty.
    regions: Vec<RenderRegion>,
    /// The files of the MIDI slot clips (scene index, file).
    slots: Vec<(usize, PathBuf)>,
    /// The label of the undo step, or `None` for a later track of a batch:
    /// the first track of the batch made the step.
    label: Option<&'static str>,
    /// The regions with their tails, or the error of the render.
    done: Receiver<Result<Vec<RenderRegion>, String>>,
    /// The result after the thread ended: the job waits for the jobs before it.
    result: Option<Result<Vec<RenderRegion>, String>>,
}

/// A batch of renders: one track, or all MIDI tracks of "Freeze all".
struct RenderBatch {
    total: usize,
    done: usize,
    verb: &'static str,
    past: &'static str,
    started: Instant,
}

/// A render that waits for the render before it.
struct QueuedRender {
    source: TrackId,
    mode: RenderMode,
    /// The project at the start of the batch: each track renders with the
    /// same side-chain sources as before the first freeze.
    project: Arc<Project>,
    label: Option<&'static str>,
}

/// The routing state of the controller.
#[derive(Default)]
pub(super) struct MixState {
    /// The renders that run, in the order of the batch. A finished render
    /// waits for the renders before it, so the tracks change in order and
    /// the first one makes the undo step.
    renders: VecDeque<RenderJob>,
    /// The batch of the renders, or `None`.
    batch: Option<RenderBatch>,
    /// The renders that wait, the next first.
    queue: VecDeque<QueuedRender>,
    /// The rendered files that wait for their import onto the audio track.
    importing: usize,
    /// The time since the engine load is over [`HEAVY_LOAD`], or `None`.
    heavy_since: Option<Instant>,
    /// The time of the last "heavy project" notice, or `None`.
    heavy_told: Option<Instant>,
}

impl Controller {
    /// Tell if a render of a track runs or waits.
    pub fn is_rendering(&self) -> bool {
        !self.mix.renders.is_empty() || !self.mix.queue.is_empty() || self.mix.importing > 0
    }

    /// Count the renders of tracks that run now.
    pub fn renders_running(&self) -> usize {
        self.mix
            .renders
            .iter()
            .filter(|job| job.result.is_none())
            .count()
    }

    /// Give the progress of the renders of tracks, or `None` if none runs.
    pub fn render_progress(&self) -> Option<RenderProgress> {
        self.mix.batch.as_ref().map(|batch| RenderProgress {
            done: batch.done,
            total: batch.total,
            running: self.renders_running(),
            verb: batch.verb,
        })
    }

    /// Tell if track `id` renders or waits for its render.
    pub fn is_track_rendering(&self, id: TrackId) -> bool {
        self.mix.renders.iter().any(|job| job.source == id)
            || self.mix.queue.iter().any(|job| job.source == id)
    }

    /// Count one rendered file as on its track (or failed).
    pub(super) fn render_import_done(&mut self) {
        self.mix.importing = self.mix.importing.saturating_sub(1);
        self.end_batch();
    }

    /// End the batch when no render runs or waits: tell the time it took.
    fn end_batch(&mut self) {
        if self.is_rendering() {
            return;
        }
        let Some(batch) = self.mix.batch.take() else {
            return;
        };
        if batch.total > 1 {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The {} tracks are {} ({:.0} s).",
                    batch.total,
                    batch.past,
                    batch.started.elapsed().as_secs_f32()
                ),
            );
        }
    }

    /// Start a batch of `total` renders.
    fn begin_batch(&mut self, total: usize, mode: RenderMode) {
        self.mix.batch = Some(RenderBatch {
            total,
            done: 0,
            verb: mode.verb(),
            past: mode.past(),
            started: Instant::now(),
        });
    }

    /// Tell why "Freeze to audio" does not work for a track now, or `None`
    /// if it works.
    pub fn freeze_problem(&self, id: TrackId) -> Option<String> {
        if self.is_rendering() {
            return Some("A render runs. Wait for it to end".to_owned());
        }
        if self.project.track(id).is_some_and(|track| !track.is_midi()) {
            return Some(
                "Only a MIDI track can be frozen. Bypass effects of this track".to_owned(),
            );
        }
        self.check_render(id, RenderMode::Freeze).err()
    }

    /// Tell if a track is a frozen track: an audio track with an original to unfreeze.
    pub fn is_frozen(&self, id: TrackId) -> bool {
        self.project.frozen_original(id).is_some()
    }

    /// Start a render of a track into audio files in a worker thread. The
    /// result goes to a track when it is ready (see [`RenderMode`]).
    ///
    /// The render takes the signal after the device chain, before the volume,
    /// pan and sends. Its member tracks (of a group) and the side-chain
    /// sources play too, but only the track goes into the file. A freeze or
    /// a conversion also renders each MIDI clip of the Session view, and the
    /// automation of the volume, the pan, the mute and the sends stays on
    /// the audio track.
    ///
    /// # Errors
    ///
    /// Gives a message if a render runs, the track does not exist or has no
    /// clips.
    pub fn render_track(&mut self, id: TrackId, mode: RenderMode) -> Result<(), String> {
        if self.is_rendering() {
            return Err("A render runs already. Wait for it to end.".into());
        }
        self.stop_try();
        self.check_render(id, mode)?;
        self.store_plugin_states();
        let project = Arc::new(self.project.clone());
        self.start_render(id, mode, &project, Some(mode.label()))?;
        self.begin_batch(1, mode);
        self.notice(NoticeKind::Info, format!("{} started.", mode.label()));
        Ok(())
    }

    /// Freeze each MIDI track that is not frozen, one after the other, as one
    /// undo step. Give the number of tracks.
    ///
    /// # Errors
    ///
    /// Gives a message if a render runs or no MIDI track has clips.
    pub fn freeze_all_midi(&mut self) -> Result<usize, String> {
        if self.is_rendering() {
            return Err("A render runs already. Wait for it to end.".into());
        }
        self.stop_try();
        let tracks: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.is_midi())
            .map(|t| t.id)
            .filter(|id| self.check_render(*id, RenderMode::Freeze).is_ok())
            .collect();
        if tracks.is_empty() {
            return Err("No MIDI track with clips to freeze.".into());
        }
        self.store_plugin_states();
        let project = Arc::new(self.project.clone());
        for (index, &source) in tracks.iter().enumerate() {
            self.mix.queue.push_back(QueuedRender {
                source,
                mode: RenderMode::Freeze,
                project: Arc::clone(&project),
                label: (index == 0).then_some(FREEZE_ALL),
            });
        }
        self.begin_batch(tracks.len(), RenderMode::Freeze);
        self.start_next_render();
        self.notice(
            NoticeKind::Info,
            format!(
                "Freeze of {} MIDI tracks started: up to {} at a time. \
                 The status bar shows the progress.",
                tracks.len(),
                render_threads()
            ),
        );
        Ok(tracks.len())
    }

    /// Check that track `id` can render with `mode`.
    fn check_render(&self, id: TrackId, mode: RenderMode) -> Result<(), String> {
        let track = self
            .project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if track.routing.group && mode != RenderMode::Bounce {
            // The members would play into the new track and double the sound.
            return Err("A group track cannot be frozen or converted. Bounce it instead.".into());
        }
        if mode != RenderMode::Bounce && self.is_frozen(id) {
            return Err(format!("Track {id} is frozen already. Unfreeze it first."));
        }
        let slots = mode != RenderMode::Bounce && track.slots.iter().flatten().next().is_some();
        if track.clips.is_empty() && !slots {
            return Err(format!(
                "Track {id} has no clips: there is nothing to render. Add a clip first."
            ));
        }
        Ok(())
    }

    /// Start the next waiting render, if any. A render that cannot start
    /// gives a notice, and the next one starts.
    fn start_next_render(&mut self) {
        while self.mix.renders.len() < render_threads()
            && let Some(next) = self.mix.queue.pop_front()
        {
            let label = next.label;
            if let Err(message) = self.start_render(next.source, next.mode, &next.project, label) {
                self.notice(NoticeKind::Error, message);
                self.count_render_done();
                // The undo step label goes to the next track of the batch.
                if let (Some(label), Some(after)) = (label, self.mix.queue.front_mut()) {
                    after.label.get_or_insert(label);
                }
            }
        }
    }

    /// Count one track of the batch as done.
    fn count_render_done(&mut self) {
        if let Some(batch) = &mut self.mix.batch {
            batch.done = (batch.done + 1).min(batch.total);
        }
    }

    /// Start the worker thread of a render of track `id` of `project`.
    fn start_render(
        &mut self,
        id: TrackId,
        mode: RenderMode,
        project: &Project,
        label: Option<&'static str>,
    ) -> Result<(), String> {
        let track = project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let folder = self.render_folder();
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
        // Two renders in one second must not share a file.
        static RENDERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let count = RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = format!("{}-{count}", chrono_stamp());
        let name = sanitize(&track.name);
        let mut jobs = Vec::new();
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        let map = self.tempo_timeline(f64::from(rate));
        let file = folder.join(format!("{name}-{stamp}.wav"));
        let mut range = ExportRange::Arrangement;
        let mut regions = Vec::new();
        let mut tail_seconds = 0.0;
        let mut arrangement = None;
        match mode {
            RenderMode::Range(bounce) => {
                let render = bounce::BounceRender::new(project, id, &bounce, &map, rate);
                range = ExportRange::Ticks(render.range.0, render.range.1);
                regions.push(render.region);
                arrangement = Some(render.project);
            }
            _ if track.clips.is_empty() => {}
            _ => arrangement = Some(render_project(project, id, mode)),
        }
        if matches!(mode, RenderMode::Freeze | RenderMode::Flatten) {
            regions = clip_regions(track, self.settings.tempo, &map);
            tail_seconds = TAIL_SECONDS;
        }
        let file = arrangement.map(|project| {
            jobs.push((project, file.clone()));
            file
        });
        let mut slots = Vec::new();
        if matches!(mode, RenderMode::Freeze | RenderMode::Flatten) {
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(slot) = slot
                    && let SlotClip::Midi(_) = slot.clip
                {
                    let file = folder.join(format!("{name}-S{}-{stamp}.wav", scene + 1));
                    jobs.push((slot_render_project(project, id, slot), file.clone()));
                    slots.push((scene, file));
                }
            }
        }
        let plugins = self.plugins.catalog().clone();
        let settings = self.settings;
        let options = self.importer.options(rate);
        let arrangement = file.clone();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let result = jobs.into_iter().try_for_each(|(project, path)| {
                let request = ExportRequest {
                    path,
                    file_type: sounder_io::export::FileType::Wav,
                    format: sounder_io::export::WavFormat::Float32,
                    dither: false,
                    range,
                    tail_seconds,
                    content: ExportContent::Track,
                    mp3: Default::default(),
                    target: None,
                };
                let progress = project_io::ExportProgress::default();
                project_io::export(
                    &project, &settings, &request, rate, &plugins, &options, &progress,
                )
                .map(|_| ())
            });
            let result = result.and_then(|()| match &arrangement {
                Some(path) if !regions.is_empty() => find_tails(path, regions, &options),
                _ => Ok(regions),
            });
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(result);
        });
        self.mix.renders.push_back(RenderJob {
            source: id,
            mode,
            file,
            regions: Vec::new(),
            slots,
            label,
            done: rx,
            result: None,
        });
        Ok(())
    }

    /// Put the original track back in place of a frozen track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not frozen.
    pub fn unfreeze(&mut self, id: TrackId) -> Result<(), String> {
        let mut original = self
            .project
            .frozen_original(id)
            .cloned()
            .ok_or_else(|| format!("Track {id} is not frozen."))?;
        let frozen = self
            .project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        keep_mixer_settings(&mut original, frozen);
        self.checkpoint("Unfreeze track", None);
        self.project.take_frozen_original(id);
        // An original from a project file has no sample audio yet.
        let reloads: Vec<(usize, PathBuf)> = original
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().enumerate())
            .filter_map(|(index, sample)| {
                let sample = sample.as_ref()?;
                (sample.buffer.frames() == 0).then(|| Some((index, sample.file.clone()?)))?
            })
            .collect();
        self.project.replace_track(original);
        self.rebuild_graph();
        for (index, file) in reloads {
            if let Err(message) =
                self.start_project_import(file, ImportKind::ReloadSample(id, index))
            {
                tracing::debug!(message, "Sample load waits for the audio output");
            }
        }
        Ok(())
    }

    /// Check the render job. Call this in each tick.
    pub(super) fn poll_render(&mut self) {
        for job in &mut self.mix.renders {
            if job.result.is_none() {
                job.result = match job.done.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        Some(Err("The render stopped with an error.".into()))
                    }
                };
            }
        }
        // The tracks change in the order of the batch.
        while self
            .mix
            .renders
            .front()
            .is_some_and(|job| job.result.is_some())
        {
            let Some(mut job) = self.mix.renders.pop_front() else {
                break;
            };
            let result = job.result.take().unwrap_or(Ok(Vec::new()));
            if let Err(message) = result.and_then(|regions| {
                job.regions = regions;
                self.place_render(&job)
            }) {
                self.notice(NoticeKind::Error, message);
                // The undo step label goes to the next track of the batch.
                if let Some(label) = job.label {
                    match self.mix.renders.front_mut() {
                        Some(next) => {
                            next.label.get_or_insert(label);
                        }
                        None => {
                            if let Some(next) = self.mix.queue.front_mut() {
                                next.label.get_or_insert(label);
                            }
                        }
                    }
                }
            }
            self.count_render_done();
        }
        self.start_next_render();
        self.end_batch();
    }

    /// The folder of the rendered files: `Renders` next to the project file,
    /// or in the recording folder for a project without a file.
    pub(super) fn render_folder(&self) -> PathBuf {
        self.project_path()
            .and_then(|p| p.parent())
            .map_or_else(|| self.timeline.record_dir.clone(), Path::to_path_buf)
            .join("Renders")
    }
}

/// Give `original` the mixer settings of its frozen track: the user can
/// change them while the track is frozen.
fn keep_mixer_settings(original: &mut TrackModel, frozen: &TrackModel) {
    original.channel = frozen.channel;
    original.sends.clone_from(&frozen.sends);
    original.routing.output = frozen.routing.output;
    original
        .automation
        .retain(|lane| !is_channel_lane(lane.target));
    original
        .automation
        .extend(channel_lanes(&frozen.automation));
    original.lanes_folded = frozen.lanes_folded;
}

/// Tell if an automation target is a setting of the mixer channel: the
/// volume, the pan, the mute or a send. A freeze renders before the channel.
pub(super) fn is_channel_lane(target: AutomationTarget) -> bool {
    matches!(
        target,
        AutomationTarget::Volume
            | AutomationTarget::Pan
            | AutomationTarget::Mute
            | AutomationTarget::Send(_)
    )
}

/// Give the automation lanes of the mixer channel.
fn channel_lanes(lanes: &[AutomationLane]) -> Vec<AutomationLane> {
    lanes
        .iter()
        .filter(|lane| is_channel_lane(lane.target))
        .cloned()
        .collect()
}

/// Give a file name part from a track name: letters, digits, `-` and `_`.
pub(super) fn sanitize(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "track".into()
    } else {
        clean
    }
}

/// Give a time stamp for a file name: seconds since 1970.
pub(super) fn chrono_stamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
pub(super) mod tests;
