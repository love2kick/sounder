//! The render of a track into audio: bounce, freeze and flatten.
//!
//! A render runs on a worker thread. Its files go on an audio track when it is ready.

mod bounce;
mod files;
mod heavy;
mod place;
mod queue;

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::thread;

use sounder_engine::TrackId;
use sounder_model::{AutomationLane, AutomationTarget, Project, SlotClip, TrackModel};

use super::render_project::{render_project, slot_render_project};
use super::undo::Step;
use super::{Controller, NoticeKind};
use crate::importer::ImportKind;
use crate::project_io::{EXPORT_RATE, ExportRange};
use files::{RenderNames, RenderTask, TAIL_SECONDS, clip_regions};
use queue::{RenderJob, render_threads};

pub use bounce::RangeBounce;
pub(super) use queue::RenderState;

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

/// The undo step label of "Freeze all MIDI tracks".
const FREEZE_ALL: &str = "Freeze all MIDI tracks";

impl Controller {
    /// Tell if a render of a track runs or waits.
    pub fn is_rendering(&self) -> bool {
        self.renders.is_active()
    }

    /// Give the progress of the renders of tracks, or `None` if none runs.
    pub fn render_progress(&self) -> Option<RenderProgress> {
        self.renders.progress()
    }

    /// Tell if track `id` renders or waits for its render.
    pub fn is_track_rendering(&self, id: TrackId) -> bool {
        self.renders.has(id)
    }

    /// Count one rendered file as on its track (or failed).
    pub(super) fn render_import_done(&mut self) {
        self.renders.end_import();
        self.end_batch();
    }

    /// End the batch when no render runs or waits: tell the time it took.
    fn end_batch(&mut self) {
        let Some(batch) = self.renders.end_batch() else {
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
        self.renders.begin_batch(1, mode);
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
        self.start_batch(&tracks, RenderMode::Freeze, FREEZE_ALL);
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

    /// Render `tracks` with `mode` as one batch, some at the same time. The first track that is
    /// ready makes the undo step `label`.
    fn start_batch(&mut self, tracks: &[TrackId], mode: RenderMode, label: &'static str) {
        self.store_plugin_states();
        let project = Arc::new(self.project.clone());
        self.renders.wait(tracks, mode, &project, label);
        self.renders.begin_batch(tracks.len(), mode);
        self.start_next_render();
    }

    /// Start the renders that wait while there are free threads. A render that cannot start
    /// gives a notice, and the next one starts.
    fn start_next_render(&mut self) {
        while let Some(next) = self.renders.next_waiting() {
            let label = next.label;
            if let Err(message) = self.start_render(next.source, next.mode, &next.project, label) {
                self.notice(NoticeKind::Error, message);
                self.renders.count_done();
                self.renders.pass_label_to_waiting(label);
            }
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
        let names = RenderNames::new(self.render_folder(), &track.name)?;
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        let map = self.tempo_timeline(f64::from(rate));
        let mut task = RenderTask::new(self.settings, self.exporter(), self.importer.options(rate));
        let mut slots = Vec::new();
        match mode {
            RenderMode::Range(bounce) => {
                let render = bounce::BounceRender::new(project, id, &bounce, &map, rate);
                task.range = ExportRange::Ticks(render.range.0, render.range.1);
                task.regions.push(render.region);
                task.add_arrangement(render.project, names.arrangement());
            }
            RenderMode::Bounce | RenderMode::Freeze | RenderMode::Flatten => {
                if !track.clips.is_empty() {
                    let arrangement = render_project(project, id, mode);
                    task.add_arrangement(arrangement, names.arrangement());
                }
            }
        }
        if matches!(mode, RenderMode::Freeze | RenderMode::Flatten) {
            task.regions = clip_regions(track, self.settings.tempo, &map);
            task.tail_seconds = TAIL_SECONDS;
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(slot) = slot
                    && let SlotClip::Midi(_) = slot.clip
                {
                    let file = names.slot(scene);
                    task.add(slot_render_project(project, id, slot), file.clone());
                    slots.push((scene, file));
                }
            }
        }
        let file = task.arrangement().cloned();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(task.run());
        });
        self.renders.add_running(RenderJob {
            source: id,
            mode,
            file,
            slots,
            label,
            done: rx,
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
        self.edit(Step::graph("Unfreeze track"), |project| {
            project.take_frozen_original(id);
            project.replace_track(original);
        });
        for (index, file) in reloads {
            if let Err(message) =
                self.start_project_import(file, ImportKind::ReloadSample(id, index))
            {
                tracing::debug!(message, "Sample load waits for the audio output");
            }
        }
        Ok(())
    }

    /// Put the finished renders on their tracks and start the next ones. Call this in each tick.
    pub(super) fn poll_render(&mut self) {
        self.renders.poll();
        while let Some((job, result)) = self.renders.next_finished() {
            if let Err(message) = result.and_then(|regions| self.place_render(&job, &regions)) {
                self.notice(NoticeKind::Error, message);
                self.renders.pass_label(job.label);
            }
            self.renders.count_done();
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
