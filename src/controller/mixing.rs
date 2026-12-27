//! Track routing in the mix: group tracks, track outputs, audio inputs from
//! other tracks, side-chains, track delay, the crossfader, track moves and
//! the render of a track into audio (bounce, freeze, flatten).
//!
//! Each change is one undo step. A change that makes a cycle in the routing
//! gives an error and changes nothing.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use sounder_engine::{
    ChannelTarget, Command, DeviceId, DeviceKind, EngineSettings, LoopRange, TrackId,
};
use sounder_model::{
    AudioInput, AutomationLane, AutomationTarget, ChannelModel, Crossfade, Project, Sidechain,
    SlotClip, SlotModel, TrackModel,
};

use super::{Controller, DropPlan, NoticeKind};
use crate::importer::ImportKind;
use crate::project_io::{self, EXPORT_RATE, ExportContent, ExportRange, ExportRequest};

mod bounce;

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

/// The longest release tail after a MIDI clip of a frozen or converted
/// track, in seconds: the tail of the instrument and the effects.
const TAIL_SECONDS: f64 = 10.0;

/// The level under which the tail after a MIDI clip ends (−90 dBFS).
const TAIL_LEVEL: f32 = 3.2e-5;

/// The place of a MIDI clip on the timeline of a track that renders. The
/// render of a freeze becomes one audio clip for each place.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRegion {
    /// The start in ticks.
    pub start: f64,
    /// The name of the clip.
    pub name: String,
    /// The color index of the clip, or `None` for the color of the track.
    pub color: Option<u8>,
    /// The first frame of the clip in the render.
    pub from: u64,
    /// The frame after the clip end in the render.
    pub to: u64,
    /// The frame after the tail: the last frame over [`TAIL_LEVEL`] before
    /// the next clip, at least `to`. The render thread finds it.
    pub end: u64,
    /// The short file of the clip and its tail (D94), or `None` before the
    /// render thread writes it. Its frames start at `from`.
    pub file: Option<PathBuf>,
    /// The fade at the end of the audio clip in frames.
    pub fade_out: u32,
}

impl RenderRegion {
    /// Give the region in its own file: its frames start at 0.
    fn in_own_file(&self) -> Self {
        Self {
            from: 0,
            to: self.to - self.from,
            end: self.end - self.from,
            ..self.clone()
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

/// The place where the user drops a dragged track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackDrop {
    /// The track goes before the track that is at this place of the track list now.
    pub index: usize,
    /// The group that holds the track then, or `None` for no group.
    pub group: Option<TrackId>,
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

/// The engine load from which the project is heavy.
const HEAVY_LOAD: f32 = 0.7;
/// The time over [`HEAVY_LOAD`] before the notice.
const HEAVY_TIME: Duration = Duration::from_secs(5);
/// The shortest time between two "heavy project" notices.
const HEAVY_REPEAT: Duration = Duration::from_secs(120);

impl Controller {
    /// Put tracks into a new group track before the first of them. Give the group ID.
    ///
    /// # Errors
    ///
    /// Gives a message if `members` is empty or a track does not exist.
    pub fn group_tracks(&mut self, members: &[TrackId]) -> Result<TrackId, String> {
        let first = members.first().ok_or("Select a track to group.")?;
        let index = self
            .project
            .track_index(*first)
            .ok_or_else(|| format!("Track {first} is gone. Select another track."))?;
        if let Some(missing) = members.iter().find(|m| self.project.track(**m).is_none()) {
            return Err(format!("Track {missing} is gone. Select another track."));
        }
        self.checkpoint("Group tracks", None);
        let name = format!(
            "Group {}",
            self.project
                .tracks()
                .iter()
                .filter(|t| t.routing.group)
                .count()
                + 1
        );
        let id = self.project.add_group(name, index, members);
        self.rebuild_graph();
        Ok(id)
    }

    /// Remove a group track. Its member tracks send their output to the output of the group.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn ungroup(&mut self, group: TrackId) -> Result<(), String> {
        if !self.project.track(group).is_some_and(|t| t.routing.group) {
            return Err(format!("Track {group} is not a group track."));
        }
        self.remove_track(group)
    }

    /// Fold or unfold a group track: the views hide or show its members.
    /// The fold is not an undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn set_folded(&mut self, group: TrackId, folded: bool) -> Result<(), String> {
        match self.project.track_mut(group) {
            Some(track) if track.routing.group => {
                track.routing.folded = folded;
                Ok(())
            }
            _ => Err(format!("Track {group} is not a group track.")),
        }
    }

    /// Set the heights of the clip rows of tracks in the Arrangement view
    /// (`None`: the default height). A height goes into the limits of
    /// [`sounder_model::MIN_TRACK_HEIGHT`] and
    /// [`sounder_model::MAX_TRACK_HEIGHT`]. The project keeps the heights,
    /// but a height is not an undo step, as a fold. A gone track is skipped.
    pub fn set_track_heights(&mut self, heights: &[(TrackId, Option<f32>)]) {
        for &(id, height) in heights {
            if let Some(track) = self.project.track_mut(id) {
                track.height = height.and_then(sounder_model::clamp_track_height);
            }
        }
    }

    /// Arm or disarm all MIDI tracks inside a group track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a group track.
    pub fn arm_group(&mut self, group: TrackId, armed: bool) -> Result<(), String> {
        if !self.project.track(group).is_some_and(|t| t.routing.group) {
            return Err(format!("Track {group} is not a group track."));
        }
        let inside: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.is_midi() && self.is_inside(t.id, group))
            .map(|t| t.id)
            .collect();
        for track in inside {
            self.set_armed(track, armed)?;
        }
        Ok(())
    }

    /// Tell if track `id` sends its output into `group`, directly or through other tracks.
    pub fn is_inside(&self, id: TrackId, group: TrackId) -> bool {
        self.project.is_inside(id, group)
    }

    /// Send the output of a track to the master (`None`) or to another track.
    ///
    /// # Errors
    ///
    /// Gives a message if a track does not exist or the change makes a cycle.
    pub fn set_track_output(&mut self, id: TrackId, output: Option<TrackId>) -> Result<(), String> {
        self.routing_edit("Track output", |project| project.set_output(id, output))
    }

    /// Set the audio input of an audio track from another track, or remove it (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the change is not possible (see [`Project::set_audio_input`]).
    pub fn set_audio_input(
        &mut self,
        id: TrackId,
        input: Option<AudioInput>,
    ) -> Result<(), String> {
        self.routing_edit("Audio input", |project| project.set_audio_input(id, input))
    }

    /// Let an audio track take the master output as its input (resampling), or stop it.
    ///
    /// # Errors
    ///
    /// Gives a message if the change is not possible (see [`Project::set_resample`]).
    pub fn set_resample(&mut self, id: TrackId, on: bool) -> Result<(), String> {
        self.routing_edit("Resampling", |project| project.set_resample(id, on))
    }

    /// Set the side-chain input of a compressor or a gate, or remove it (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the device takes no side-chain or the change makes a cycle.
    pub fn set_sidechain(
        &mut self,
        device: DeviceId,
        sidechain: Option<Sidechain>,
    ) -> Result<(), String> {
        let kind = self
            .project
            .device(device)
            .map(|d| d.kind)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if sidechain.is_some() && !kind.takes_sidechain() {
            return Err(format!("A {} takes no side-chain.", kind.name()));
        }
        if sidechain.is_some() && kind == DeviceKind::Plugin && !self.plugin_takes_sidechain(device)
        {
            return Err("The plugin has no side-chain input.".into());
        }
        self.routing_edit("Side-chain", |project| {
            project.set_sidechain(device, sidechain)
        })
    }

    /// Set the track delay in milliseconds: a positive value plays the track
    /// later, a negative value earlier. The value is clamped.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_track_delay(&mut self, id: TrackId, ms: f32) -> Result<(), String> {
        let limit = sounder_model::MAX_TRACK_DELAY_MS;
        let ms = ms.clamp(-limit, limit);
        self.routing_edit("Track delay", |project| {
            let track = project
                .track_mut(id)
                .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
            track.routing.delay_ms = ms;
            Ok(())
        })
    }

    /// Assign a track to a side of the crossfader.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_crossfade(&mut self, id: TrackId, crossfade: Crossfade) -> Result<(), String> {
        self.routing_edit("Crossfade", |project| {
            let track = project
                .track_mut(id)
                .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
            track.routing.crossfade = crossfade;
            Ok(())
        })
    }

    /// Move the crossfader: -1 is side A, 1 is side B. Changes in a row are one undo step.
    pub fn set_crossfader(&mut self, position: f32) {
        self.checkpoint("Crossfader", Some("crossfader"));
        self.project.set_crossfader(position);
        let position = self.project.crossfader();
        self.send(Command::SetCrossfader(position));
        self.touch_parameter(
            ChannelTarget::Master,
            AutomationTarget::Crossfader,
            position,
        );
    }

    /// The crossfader position: -1 is side A, 1 is side B.
    pub fn crossfader(&self) -> f32 {
        self.project.crossfader()
    }

    /// Move a track to `index` in the track list.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn move_track(&mut self, id: TrackId, index: usize) -> Result<(), String> {
        let from = self
            .project
            .track_index(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if from == index || from + 1 == index {
            return Ok(());
        }
        self.checkpoint("Move track", None);
        // An index after the track counts without the track.
        let to = if index > from { index - 1 } else { index };
        self.project.move_track(id, to);
        self.rebuild_graph();
        Ok(())
    }

    /// Tell what a drop of the dragged track `id` at `drop` does, without a change.
    ///
    /// # Errors
    ///
    /// Gives the reason if the track cannot go there: a group into itself, or a
    /// track that takes a signal from the group.
    pub fn plan_track_drop(&self, id: TrackId, drop: TrackDrop) -> Result<DropPlan, String> {
        let project = &self.project;
        let track = project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let name = self.track_name(id);
        let group_name = |id: TrackId| project.track(id).map_or("", |t| t.name.as_str());
        let from = project.group_of(id);
        if from == drop.group {
            return Ok(DropPlan {
                doing: format!("Move {name}"),
                done: format!("{name} moved"),
            });
        }
        let way = match (from, drop.group) {
            (_, Some(group)) => {
                let into = group_name(group);
                if group == id || project.is_inside(group, id) {
                    return Err(format!("The group {} cannot go into itself.", track.name));
                }
                if project.takes_signal_of(id, group) {
                    return Err(format!(
                        "{name} cannot go into {into}: it takes a signal of the group."
                    ));
                }
                format!("into the group {into}")
            }
            (Some(group), None) => format!("out of the group {}", group_name(group)),
            (None, None) => String::new(),
        };
        // A track with a chosen output that is no group loses it: name it.
        let chosen = track
            .routing
            .output
            .filter(|output| Some(*output) != from)
            .map(|output| format!(". Its output was {}", self.track_name(output)))
            .unwrap_or_default();
        Ok(DropPlan {
            doing: format!("Move {name} {way}{chosen}"),
            done: format!("{name} moved {way}{chosen}"),
        })
    }

    /// Move a dragged track to `drop`: the place in the track list and the group.
    /// A group track takes all its tracks along. The output changes only if the
    /// group changes. This is one undo step. Give the text for the status bar, or
    /// `None` if nothing changes.
    ///
    /// # Errors
    ///
    /// See [`Self::plan_track_drop`]: nothing changes then.
    pub fn drop_track(&mut self, id: TrackId, drop: TrackDrop) -> Result<Option<String>, String> {
        let plan = self.plan_track_drop(id, drop)?;
        let project = &self.project;
        let from = project.group_of(id);
        let whole = project.track(id).is_some_and(|t| t.routing.group);
        let moved: Vec<TrackId> = project
            .tracks()
            .iter()
            .map(|t| t.id)
            .filter(|t| *t == id || whole && project.is_inside(*t, id))
            .collect();
        let regroup = from != drop.group;
        let order =
            |project: &Project| -> Vec<TrackId> { project.tracks().iter().map(|t| t.id).collect() };
        let mut next = project.clone();
        next.move_tracks(&moved, drop.index);
        if !regroup && order(&next) == order(project) {
            return Ok(None);
        }
        if regroup {
            next.set_output(id, drop.group)?;
        }
        let label = match (regroup, drop.group) {
            (false, _) => "Move track",
            (true, Some(_)) => "Move track into group",
            (true, None) => "Move track out of group",
        };
        self.checkpoint(label, None);
        self.project = next;
        self.rebuild_graph();
        Ok(Some(plan.done))
    }

    /// Change the routing of the project with `edit` as one undo step.
    /// Nothing changes if `edit` gives an error.
    fn routing_edit(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Project) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut project = self.project.clone();
        edit(&mut project)?;
        self.checkpoint(label, None);
        self.project = project;
        self.rebuild_graph();
        Ok(())
    }

    // --- Render a track into audio ---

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

    /// Give a notice when the engine load stays over [`HEAVY_LOAD`] for
    /// [`HEAVY_TIME`] while the transport plays: it names the three tracks
    /// with the highest load and the way to freeze them.
    pub(super) fn check_heavy(&mut self, now: Instant) {
        let load = &self.load;
        if !load.playing || load.average < HEAVY_LOAD {
            self.mix.heavy_since = None;
            return;
        }
        let since = *self.mix.heavy_since.get_or_insert(now);
        let told_lately = self
            .mix
            .heavy_told
            .is_some_and(|told| now.duration_since(told) < HEAVY_REPEAT);
        if now.duration_since(since) < HEAVY_TIME || told_lately {
            return;
        }
        self.mix.heavy_told = Some(now);
        let names: Vec<String> = self
            .heaviest_tracks(3)
            .into_iter()
            .filter_map(|id| {
                let name = &self.project.track(id)?.name;
                Some(format!("{name} {}", super::load::whole(load.track(id))))
            })
            .collect();
        let costly = if names.is_empty() {
            String::new()
        } else {
            format!(" The costly tracks: {}.", names.join(", "))
        };
        let text = format!(
            "The project is heavy: CPU {:.0} %.{costly} Freeze them in the track menu, \
             or use Edit → Freeze all MIDI tracks.",
            load.average * 100.0
        );
        self.notice(NoticeKind::Info, text);
    }

    /// Give at most `count` tracks that use the most CPU, the heaviest first.
    /// Frozen tracks and tracks without a load are not in the list.
    pub fn heaviest_tracks(&self, count: usize) -> Vec<TrackId> {
        let mut tracks: Vec<(f32, TrackId)> = self
            .project
            .tracks()
            .iter()
            .filter(|track| !self.is_frozen(track.id))
            .map(|track| (self.load.track(track.id), track.id))
            .filter(|(load, _)| *load > 0.0)
            .collect();
        tracks.sort_by(|a, b| b.0.total_cmp(&a.0));
        tracks.into_iter().take(count).map(|(_, id)| id).collect()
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

    /// Give the project to save. The file keeps the frozen tracks with their
    /// originals, so a frozen track stays frozen after a load. It has no try.
    pub(super) fn project_to_save(&self) -> Project {
        self.saved_project().clone()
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

    /// Put the rendered files of `job` on a new audio track.
    fn place_render(&mut self, job: &RenderJob) -> Result<(), String> {
        let source = self
            .project
            .track(job.source)
            .ok_or("The rendered track is gone.")?
            .clone();
        let index = self
            .project
            .track_index(job.source)
            .ok_or("The rendered track is gone.")?;
        if let Some(label) = job.label {
            self.checkpoint(label, None);
        }
        let id = match job.mode {
            RenderMode::Range(bounce) => {
                let end = self.region_end(job).unwrap_or(bounce.end);
                self.put_bounce_track(&source, index, &bounce, end)
            }
            _ => self.put_render_track(&source, index, job.mode),
        };
        self.rebuild_graph();
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        // A freeze gives one short file for each clip (D94): the clips load
        // into memory like a normal sample. A bounce gives one clip.
        let own_files: Vec<(PathBuf, RenderRegion)> = job
            .regions
            .iter()
            .filter_map(|r| Some((r.file.clone()?, r.in_own_file())))
            .collect();
        if !own_files.is_empty() && own_files.len() == job.regions.len() {
            for (file, region) in own_files {
                self.mix.importing += 1;
                self.importer.start(
                    file,
                    ImportKind::Render {
                        track: id,
                        slot: None,
                        regions: vec![region],
                    },
                    rate,
                );
            }
        } else if let Some(file) = &job.file {
            self.mix.importing += 1;
            self.importer.start(
                file.clone(),
                ImportKind::Render {
                    track: id,
                    slot: None,
                    regions: job.regions.clone(),
                },
                rate,
            );
        }
        for (scene, file) in &job.slots {
            let Some(template) = source.slots.get(*scene).cloned().flatten() else {
                continue;
            };
            let looped = match &template.clip {
                SlotClip::Midi(clip) => clip.looped,
                SlotClip::Audio(audio) => audio.clip.params.looped,
            };
            self.mix.importing += 1;
            self.importer.start(
                file.clone(),
                ImportKind::Render {
                    track: id,
                    slot: Some((
                        *scene,
                        looped,
                        crate::importer::SlotTemplate(Box::new(template)),
                    )),
                    regions: Vec::new(),
                },
                rate,
            );
        }
        let what = if job.slots.is_empty() {
            String::new()
        } else {
            format!(" and {} session clips", job.slots.len())
        };
        self.notice(
            NoticeKind::Info,
            format!("{}: {}{what}.", job.mode.label(), source.name),
        );
        Ok(())
    }

    /// Give the tick where the audio of the render ends, with its tail.
    fn region_end(&self, job: &RenderJob) -> Option<f64> {
        let region = job.regions.last()?;
        let rate = f64::from(self.sample_rate().unwrap_or(EXPORT_RATE));
        let map = self.tempo_timeline(rate);
        let start = map.ticks_to_samples(region.start);
        Some(map.samples_to_ticks(start + (region.end - region.from) as f64))
    }

    /// Put a rendered file onto the audio track `track` with no undo step:
    /// the render made the step. `slot` is the scene index, the loop and the
    /// MIDI slot that the audio replaces, or `None` for the timeline.
    pub(super) fn place_rendered_audio(
        &mut self,
        track: TrackId,
        slot: Option<(usize, bool, SlotModel)>,
        regions: &[RenderRegion],
        file: PathBuf,
        clip: sounder_model::ClipModel,
        frames: u64,
    ) {
        self.render_import_done();
        if self.project.track(track).is_none_or(TrackModel::is_midi) {
            // The user took the render back before its audio came.
            return;
        }
        let name = super::file_name(&file);
        match slot {
            None if !regions.is_empty() => {
                self.place_render_regions(track, regions, &file, &clip, frames);
            }
            None => {
                let params = sounder_model::ClipParams::full(frames, 0.0, clip.sample_rate as f32);
                let clip_id = self.project.new_clip_id();
                self.project.insert_clip(
                    track,
                    sounder_model::TimelineClip {
                        id: clip_id,
                        name,
                        file: Some(file),
                        content: sounder_model::TimelineContent::Audio(
                            sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                                params,
                                ..clip
                            }),
                        ),
                        color: None,
                        envelopes: Vec::new(),
                    },
                );
            }
            Some((scene, looped, template)) => {
                let params = sounder_model::ClipParams {
                    looped,
                    ..sounder_model::ClipParams::full(frames, 0.0, clip.sample_rate as f32)
                };
                let audio = sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                    params,
                    ..clip
                });
                let slot = SlotModel {
                    file: Some(file),
                    clip: SlotClip::Audio(audio),
                    envelopes: template
                        .envelopes
                        .into_iter()
                        .filter(|lane| is_channel_lane(lane.target))
                        .collect(),
                    ..template
                };
                let _ = self.project.set_slot(track, scene, Some(slot));
            }
        }
        self.rebuild_graph();
    }

    /// Put one audio clip for each MIDI clip place of a render onto track
    /// `track`: the clip from its start, then the tail of the instrument and
    /// the effects until it falls under [`TAIL_LEVEL`] or the next place
    /// starts. The bars without clips get no audio, so no silence plays.
    fn place_render_regions(
        &mut self,
        track: TrackId,
        regions: &[RenderRegion],
        file: &Path,
        clip: &sounder_model::ClipModel,
        frames: u64,
    ) {
        let rate = clip.sample_rate;
        for region in regions {
            let start = region.from.min(frames);
            let source_end = region.end.max(region.to).min(frames);
            if source_end <= start {
                continue;
            }
            let params = sounder_model::ClipParams {
                source_start: start,
                source_end,
                fade_in: 0,
                fade_out: region.fade_out,
                ..sounder_model::ClipParams::full(frames, region.start, rate as f32)
            };
            let clip_id = self.project.new_clip_id();
            self.project.insert_clip(
                track,
                sounder_model::TimelineClip {
                    id: clip_id,
                    name: region.name.clone(),
                    file: Some(file.to_path_buf()),
                    content: sounder_model::TimelineContent::Audio(
                        sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                            params,
                            ..clip.clone()
                        }),
                    ),
                    color: region.color,
                    envelopes: Vec::new(),
                },
            );
        }
    }

    /// Make the audio track for a render of `source` (at `index` in the track
    /// list) and put it in its place. Give its ID. The caller makes the undo step.
    fn put_render_track(&mut self, source: &TrackModel, index: usize, mode: RenderMode) -> TrackId {
        let id = self.project.add_track(match mode {
            RenderMode::Freeze | RenderMode::Flatten => source.name.clone(),
            RenderMode::Bounce | RenderMode::Range(_) => format!("{} (bounce)", source.name),
        });
        if let Some(track) = self.project.track_mut(id) {
            track.color = source.color;
            track.routing.output = source.routing.output;
            track.routing.crossfade = source.routing.crossfade;
            if matches!(mode, RenderMode::Freeze | RenderMode::Flatten) {
                track.channel = source.channel;
                track.sends.clone_from(&source.sends);
                // The render is before the fader: the mixer automation stays.
                track.automation = channel_lanes(&source.automation);
                track.lanes_folded = source.lanes_folded;
                // The audio slots stay. The MIDI slots get their renders.
                track.slots = source
                    .slots
                    .iter()
                    .map(|slot| {
                        slot.clone()
                            .filter(|s| matches!(s.clip, SlotClip::Audio(_)))
                    })
                    .collect();
            }
        }
        match mode {
            RenderMode::Bounce | RenderMode::Range(_) => {
                // The copy of a group goes after its tracks.
                let place = self.project.block_end(source.id).unwrap_or(index + 1);
                self.project.move_track(id, place);
                if let Some(channel) = self.project.channel_mut(ChannelTarget::Track(source.id)) {
                    channel.mute = true;
                }
            }
            RenderMode::Freeze | RenderMode::Flatten => {
                // The new track takes the ID and the place of the source, so
                // the side-chains and audio inputs from the source stay.
                if let Some(mut track) = self.project.remove_track(id) {
                    track.id = source.id;
                    self.project.replace_track(track);
                }
                if mode == RenderMode::Freeze {
                    self.project.set_frozen_original(source.clone());
                }
                return source.id;
            }
        }
        id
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

/// Give the places of the timeline clips of a track at `tempo` (BPM), with
/// their frames in a render with the tempo map `timeline`: sorted, and the
/// places that overlap joined into one.
fn clip_regions(
    track: &TrackModel,
    tempo: f64,
    timeline: &sounder_core::time::TempoTimeline,
) -> Vec<RenderRegion> {
    // The cast is exact for a position in frames.
    let frame = |tick: f64| timeline.ticks_to_samples(tick).round().max(0.0) as u64;
    let mut places: Vec<(f64, f64, &str, Option<u8>)> = track
        .clips
        .iter()
        .map(|clip| {
            (
                clip.start(),
                clip.end(tempo),
                clip.name.as_str(),
                clip.color,
            )
        })
        .collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut regions: Vec<RenderRegion> = Vec::new();
    for (start, end, name, color) in places {
        match regions.last_mut() {
            Some(last) if frame(start) < last.to => last.to = last.to.max(frame(end)),
            _ => regions.push(RenderRegion {
                start,
                name: name.to_owned(),
                color,
                from: frame(start),
                to: frame(end),
                end: frame(end),
                file: None,
                fade_out: 0,
            }),
        }
    }
    regions
}

/// Load the render `path` and give `regions` with the end of each tail: the
/// frame after the last frame over [`TAIL_LEVEL`] after the clip end and
/// before the next clip.
fn find_tails(
    path: &Path,
    mut regions: Vec<RenderRegion>,
    options: &sounder_io::import::ImportOptions,
) -> Result<Vec<RenderRegion>, String> {
    let options = sounder_io::import::ImportOptions {
        stream_threshold: u64::MAX,
        ..options.clone()
    };
    let audio = sounder_io::import::import_audio_file(path, &options)
        .map_err(|e| format!("Cannot read the render {}: {e}", path.display()))?;
    let sounder_io::import::ImportedSource::Memory(buffer) = audio.source else {
        return Ok(regions);
    };
    let frames = buffer.frames() as u64;
    let starts: Vec<u64> = regions.iter().map(|r| r.from).collect();
    for (index, region) in regions.iter_mut().enumerate() {
        let limit = starts.get(index + 1).copied().unwrap_or(frames).min(frames);
        region.end = sound_end(&buffer, region.to, limit).max(region.to);
    }
    // One short file for each clip and its tail (D94). Then the long render
    // is not needed.
    let stem = path.with_extension("");
    for (index, region) in regions.iter_mut().enumerate() {
        let file = PathBuf::from(format!("{}-{}.wav", stem.display(), index + 1));
        write_frames(&file, &buffer, region.from, region.end.min(frames))
            .map_err(|e| format!("Cannot write {}: {e}", file.display()))?;
        region.file = Some(file);
    }
    let _ = std::fs::remove_file(path);
    Ok(regions)
}

/// Write the frames `from..to` of `buffer` to a 32-bit float WAV file.
fn write_frames(
    path: &Path,
    buffer: &sounder_core::buffer::AudioBuffer,
    from: u64,
    to: u64,
) -> std::io::Result<()> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    // The casts are exact for positions in a buffer in memory.
    let (from, to) = (from as usize, (to as usize).min(buffer.frames()));
    let mut wav = sounder_io::export::WavExport::create(
        path,
        sounder_io::export::WavFormat::Float32,
        buffer.sample_rate(),
        channels.len().max(1) as u16,
    )?;
    let mut interleaved = Vec::with_capacity((to.saturating_sub(from)) * channels.len());
    for frame in from..to.max(from) {
        interleaved.extend(channels.iter().map(|c| c[frame]));
    }
    // A clip of no frames still gets a valid file of one silent frame.
    if interleaved.is_empty() {
        interleaved.resize(channels.len().max(1), 0.0);
    }
    wav.write(&interleaved)?;
    wav.finish()
}

/// Give the frame after the last frame over [`TAIL_LEVEL`] in the frames
/// `from..to` of `buffer`, or `from` if all are under it.
fn sound_end(buffer: &sounder_core::buffer::AudioBuffer, from: u64, to: u64) -> u64 {
    // The casts are exact for positions in a buffer in memory.
    let (from, to) = (from as usize, (to as usize).min(buffer.frames()));
    let mut end = from;
    for channel in 0..buffer.channel_count() {
        if let Some(samples) = buffer.channel(channel).and_then(|c| c.get(from..to))
            && let Some(last) = samples.iter().rposition(|s| s.abs() > TAIL_LEVEL)
        {
            end = end.max(from + last + 1);
        }
    }
    end as u64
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
fn is_channel_lane(target: AutomationTarget) -> bool {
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

/// One stem: a part of the mix that an agent can render alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// A track: its signal after its devices, volume, pan and sends.
    Track(TrackId),
    /// A return track: its signal from the sends of all tracks.
    Return(sounder_model::ReturnId),
}

impl Controller {
    /// Give the stems of the project with their names and each return
    /// track. Without `leaf`, each track that plays into the master (not the
    /// members of a group). With `leaf`, each track that is not a group,
    /// also inside a group: its signal before the devices of the group.
    pub fn stems_of(&self, leaf: bool) -> Vec<(String, Stem)> {
        let tracks = self.project.tracks();
        let mut stems: Vec<(String, Stem)> = tracks
            .iter()
            .filter(|t| {
                if leaf {
                    !t.routing.group
                } else {
                    t.routing.output.is_none()
                }
            })
            .map(|t| (t.name.clone(), Stem::Track(t.id)))
            .collect();
        stems.extend(
            self.project
                .returns()
                .iter()
                .map(|r| (r.name.clone(), Stem::Return(r.id))),
        );
        stems
    }

    /// Give a copy of the project in which only `stem` plays, without the
    /// master effects, or `None` for an unknown track or return track.
    pub fn stem_project(&self, stem: Stem) -> Option<Project> {
        match stem {
            Stem::Track(id) => self.project.track(id)?,
            Stem::Return(id) => {
                self.project.returns().iter().find(|r| r.id == id)?;
                self.project.tracks().first()?
            }
        };
        Some(stem_project(&self.project, stem))
    }

    /// Give the project `steps` undo steps back, with the transport settings
    /// of that state and the label of the oldest edit after it, or `None`
    /// if the history is shorter.
    pub fn project_back(&self, steps: usize) -> Option<(Project, EngineSettings, String)> {
        let (project, label) = self.history.state_back(steps)?;
        let mut settings = self.settings;
        let transport = project.transport;
        settings.tempo = transport.tempo;
        settings.time_signature = transport.signature;
        settings.loop_enabled = transport.loop_enabled;
        if let Some(range) = LoopRange::new(transport.loop_range.0, transport.loop_range.1) {
            settings.loop_range = range;
        }
        Some((project.clone(), settings, label.to_owned()))
    }
}

/// Give the project in which only `stem` reaches the master.
///
/// The other tracks play into a muted group track (their side-chain taps
/// still work, see [`render_project`]). Only the sends of the stem reach the
/// return tracks. The master has no effects and no automation, so the stems
/// add up to the mix before the master effects.
///
/// Only the tracks that feed the stem stay (see [`feeding_tracks`]): the
/// copy of a stem does not change when another track changes, so the render
/// cache of the agent tools keeps it (see `mcp::ears`).
pub fn stem_project(project: &Project, stem: Stem) -> Project {
    let mut render = project.clone();
    let mut roots = return_sources(project);
    match stem {
        Stem::Track(id) => roots.push(id),
        Stem::Return(id) => roots.extend(
            project
                .tracks()
                .iter()
                .filter(|t| t.sends.iter().any(|send| send.target == id))
                .map(|t| t.id),
        ),
    }
    keep_tracks(&mut render, &feeding_tracks(project, &roots));
    let others: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| Stem::Track(*t) != stem)
        .collect();
    let sink = render.add_track("Stem sink");
    if let Some(track) = render.track_mut(sink) {
        track.routing.group = true;
        track.channel.mute = true;
    }
    for other in &others {
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(*other)) {
            channel.solo = false;
        }
        let member = match stem {
            Stem::Track(id) => render
                .track(*other)
                .is_some_and(|t| t.routing.output == Some(id)),
            Stem::Return(_) => false,
        };
        if !member {
            let _ = render.set_output(*other, Some(sink));
        }
        if let Some(track) = render.track_mut(*other) {
            match stem {
                Stem::Return(id) => track.sends.retain(|send| send.target == id),
                Stem::Track(_) if !member => track.sends.clear(),
                Stem::Track(_) => {}
            }
        }
    }
    if let Stem::Track(id) = stem {
        let _ = render.set_output(id, None);
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(id)) {
            channel.solo = false;
            channel.mute = false;
        }
    }
    let returns: Vec<_> = render.returns().iter().map(|r| r.id).collect();
    for ret in returns {
        if let Some(channel) = render.channel_mut(ChannelTarget::Return(ret)) {
            channel.solo = false;
            if let Stem::Return(id) = stem
                && id != ret
            {
                channel.mute = true;
            }
            if Stem::Return(ret) == stem {
                channel.mute = false;
            }
        }
    }
    strip_master(&mut render);
    render
}

/// Remove the effects, the channel settings and the automation of the master.
fn strip_master(render: &mut Project) {
    let master: Vec<_> = render
        .devices(ChannelTarget::Master)
        .unwrap_or_default()
        .iter()
        .map(|d| d.id)
        .collect();
    for device in master {
        render.remove_device(device);
    }
    if let Some(channel) = render.channel_mut(ChannelTarget::Master) {
        *channel = ChannelModel::default();
    }
    render.song_mut().master_automation.clear();
}

/// Remove each track that is not in `keep`.
fn keep_tracks(render: &mut Project, keep: &[TrackId]) {
    let unneeded: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| !keep.contains(t))
        .collect();
    for track in unneeded {
        render.remove_track(track);
    }
}

/// Give the side-chain sources of the devices of the return tracks: they
/// play in each render that has the return tracks.
fn return_sources(project: &Project) -> Vec<TrackId> {
    project
        .returns()
        .iter()
        .flat_map(|r| sounder_model::rack::sidechains(&r.devices))
        .map(|sidechain| sidechain.track)
        .collect()
}

/// Give the tracks that a change on track `id` can change: the outermost
/// group of the track, the tracks that feed it, and the tracks that its
/// signal or notes reach (side-chains, audio and MIDI inputs), each with its
/// outermost group and its feeders, without end. The other tracks sound the
/// same after the change. A feeder inside a group (a kick in a drum group)
/// brings its group: the mix hears the feeder through the group.
pub fn live_tracks(project: &Project, id: TrackId) -> Vec<TrackId> {
    let outermost = |mut track: TrackId| {
        while let Some(group) = project.track(track).and_then(|t| t.routing.output) {
            track = group;
        }
        track
    };
    let mut live = vec![outermost(id)];
    loop {
        live = feeding_tracks(project, &live);
        let more: Vec<TrackId> = project
            .tracks()
            .iter()
            .filter(|t| live.contains(&t.id) || sources_of(t).any(|s| live.contains(&s)))
            .map(|t| outermost(t.id))
            .filter(|t| !live.contains(t))
            .collect();
        if more.is_empty() {
            return live;
        }
        live.extend(more);
    }
}

/// Give the copy of the project in which only the tracks outside `live`
/// play, before the master: no master effects. The return tracks play the
/// sends of these tracks.
pub fn rest_project(project: &Project, live: &[TrackId]) -> Project {
    let mut render = project.clone();
    let rest: Vec<TrackId> = project
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| !live.contains(t))
        .collect();
    keep_tracks(&mut render, &rest);
    strip_master(&mut render);
    render
}

/// Give the copy of the project with only the tracks of `live`, and a track
/// "Rest" that plays `rest` into the master from tick `start`: the render
/// of [`rest_project`]. The master keeps its effects.
pub fn live_project(
    project: &Project,
    live: &[TrackId],
    rest: Option<(Arc<sounder_core::buffer::AudioBuffer>, f64)>,
) -> Project {
    let mut render = project.clone();
    keep_tracks(&mut render, live);
    if let Some((buffer, start)) = rest {
        let track = render.add_track("Rest");
        let rate = buffer.sample_rate();
        let frames = buffer.frames() as u64;
        let id = render.new_clip_id();
        render.insert_clip(
            track,
            sounder_model::TimelineClip {
                id,
                name: "Rest".into(),
                file: None,
                content: sounder_model::TimelineContent::Audio(
                    sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
                        source: sounder_model::ClipSource::Memory(buffer),
                        sample_rate: rate,
                        params: sounder_model::ClipParams {
                            fade_in: 0,
                            fade_out: 0,
                            ..sounder_model::ClipParams::full(frames, start, rate as f32)
                        },
                    }),
                ),
                color: None,
                envelopes: Vec::new(),
            },
        );
    }
    render
}

/// Give the project for the render of track `id`: only the signal of the
/// track after its device chain reaches the master.
///
/// The other tracks play into a muted group track, so the side-chain taps
/// after their mixer still work (a solo would silence them). The group
/// members of the track still play into it. The return tracks are muted and
/// the master has no effects.
///
/// All tracks stay: the offline render plays no MIDI clip that starts after
/// bar 1 when no other track has a clip at bar 1 (D89, see the plan).
fn render_project(project: &Project, id: TrackId, mode: RenderMode) -> Project {
    let mut render = project.clone();
    // Only the tracks that feed the track play: a render of the whole song for
    // each track made "Freeze all" take minutes.
    keep_tracks(&mut render, &feeding_tracks(project, &[id]));
    if mode != RenderMode::Bounce
        && let Some(track) = render.track_mut(id)
    {
        // The audio track keeps these lanes and plays them.
        track
            .automation
            .retain(|lane| !is_channel_lane(lane.target));
    }
    let others: Vec<TrackId> = render
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|t| *t != id)
        .collect();
    let sink = render.add_track("Render sink");
    if let Some(track) = render.track_mut(sink) {
        track.routing.group = true;
        track.channel.mute = true;
    }
    for other in &others {
        // A solo of the user must not silence the render.
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(*other)) {
            channel.solo = false;
        }
        // A track that plays into another track of the render (a member of
        // a group) keeps its output: the group sums it. The rest goes to the sink.
        let to_master = render
            .track(*other)
            .is_some_and(|t| t.routing.output.is_none());
        if to_master {
            let _ = render.set_output(*other, Some(sink));
        }
    }
    let _ = render.set_output(id, None);
    if let Some(track) = render.track_mut(id) {
        track.channel = ChannelModel::default();
        track.sends.clear();
        track.routing.delay_ms = 0.0;
        track.routing.crossfade = Crossfade::None;
    }
    let returns: Vec<_> = render.returns().iter().map(|r| r.id).collect();
    for ret in returns {
        if let Some(channel) = render.channel_mut(ChannelTarget::Return(ret)) {
            channel.mute = true;
        }
    }
    strip_master(&mut render);
    render
}

/// Give the project for the render of one MIDI slot clip of track `id`: the
/// clip plays one pass on the timeline from tick 0, and no other clip plays.
fn slot_render_project(project: &Project, id: TrackId, slot: &SlotModel) -> Project {
    let mut render = render_project(project, id, RenderMode::Freeze);
    let ids: Vec<TrackId> = render.tracks().iter().map(|t| t.id).collect();
    for track in ids {
        if let Some(model) = render.track_mut(track) {
            model.clips.clear();
            if track == id {
                model.automation.clear();
            }
        }
    }
    let content = project_io::slot_content(&slot.clip);
    let _ = render.add_clip(id, slot.name.clone(), None, content);
    render
}

/// Give the tracks of `roots` and the tracks whose signal or notes reach
/// them: the member tracks of a group, the side-chain sources of its
/// devices, its audio input and its MIDI input, and the tracks that feed
/// those, without end.
fn feeding_tracks(project: &Project, roots: &[TrackId]) -> Vec<TrackId> {
    let mut needed: Vec<TrackId> = Vec::new();
    for root in roots {
        if !needed.contains(root) {
            needed.push(*root);
        }
    }
    let mut next = 0;
    while let Some(&current) = needed.get(next) {
        next += 1;
        let Some(track) = project.track(current) else {
            continue;
        };
        let members = project
            .tracks()
            .iter()
            .filter(|t| t.routing.output == Some(current))
            .map(|t| t.id);
        for source in members.chain(sources_of(track)).collect::<Vec<_>>() {
            if !needed.contains(&source) {
                needed.push(source);
            }
        }
    }
    needed
}

/// Give the tracks whose signal or notes a track takes: the side-chain
/// sources of its devices, its audio input and its MIDI input.
fn sources_of(track: &TrackModel) -> impl Iterator<Item = TrackId> + use<> {
    sounder_model::rack::sidechains(&track.devices)
        .into_iter()
        .map(|sidechain| sidechain.track)
        .chain(track.routing.audio_input.map(|input| input.track))
        .chain(track.midi_input.track)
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
