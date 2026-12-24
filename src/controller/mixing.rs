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
pub(super) mod tests {
    use super::*;

    #[test]
    fn live_tracks_are_the_tracks_that_a_change_can_reach() {
        let mut project = Project::new();
        let kick = project.add_track("Kick");
        let bass = project.add_track("Bass");
        let lead = project.add_track("Lead");
        let pad = project.add_track("Pad");
        let group = project.add_group("Keys", 4, &[pad]);
        let comp = project
            .add_device(
                ChannelTarget::Track(bass),
                DeviceKind::Compressor,
                Vec::new(),
            )
            .unwrap();
        project
            .set_sidechain(
                comp,
                Some(Sidechain {
                    track: kick,
                    tap: sounder_model::Tap::PostMixer,
                }),
            )
            .unwrap();
        let mut kick_live = live_tracks(&project, kick);
        kick_live.sort();
        // The bass ducks on the kick: a kick change reaches the bass.
        assert_eq!(kick_live, vec![kick, bass]);
        // A bass change plays the kick that it ducks on, with the drum group
        // of the kick and the other drums of that group.
        let snare = project.add_track("Snare");
        let drums = project.add_group("Drums", 0, &[kick, snare]);
        let mut bass_live = live_tracks(&project, bass);
        bass_live.sort();
        assert_eq!(bass_live, vec![kick, bass, snare, drums]);
        assert_eq!(live_tracks(&project, lead), vec![lead]);
        // A change inside a group plays with the group and its members.
        let mut pad_live = live_tracks(&project, pad);
        pad_live.sort();
        assert_eq!(pad_live, vec![pad, group]);
        let rest = rest_project(&project, &kick_live);
        assert!(rest.track(lead).is_some() && rest.track(kick).is_none());
        let live = live_project(&project, &[lead], None);
        assert_eq!(live.tracks().len(), 1);
        // A stem keeps only the tracks that feed it.
        let stem = stem_project(&project, Stem::Track(bass));
        assert!(stem.track(kick).is_some() && stem.track(lead).is_none());
    }

    #[test]
    fn render_project_keeps_only_the_track_signal() {
        let mut project = Project::new();
        let a = project.add_track("A");
        let b = project.add_track("B");
        let c = project.add_track("C");
        let group = project.add_group("G", 0, &[b, c]);
        let comp = project
            .add_device(ChannelTarget::Track(a), DeviceKind::Compressor, Vec::new())
            .unwrap();
        project
            .set_sidechain(
                comp,
                Some(Sidechain {
                    track: group,
                    tap: sounder_model::Tap::PostMixer,
                }),
            )
            .unwrap();
        project.add_return("FX");
        let render = render_project(&project, a, RenderMode::Bounce);
        let track = render.track(a).unwrap();
        assert_eq!(track.routing.output, None);
        assert!(!track.channel.solo && !track.channel.mute);
        // The side-chain group and its members play into a muted group
        // track: no solo, so their taps after the mixer keep their signal.
        let sink = render
            .track(group)
            .unwrap()
            .routing
            .output
            .expect("the sink");
        assert_eq!(render.track(b).unwrap().routing.output, Some(group));
        assert!(render.track(sink).unwrap().channel.mute);
        assert!(render.tracks().iter().all(|t| !t.channel.solo));
        assert!(render.returns()[0].channel.mute);
    }

    /// D91: a render plays only the tracks that feed the track (members,
    /// side-chain sources, audio and MIDI inputs), not the whole song.
    #[test]
    fn render_project_keeps_only_the_tracks_that_feed_the_track() {
        let mut project = Project::new();
        let a = project.add_track("A");
        let kick = project.add_track("Kick");
        let other = project.add_track("Other");
        let source = project.add_track("Source");
        let comp = project
            .add_device(ChannelTarget::Track(a), DeviceKind::Compressor, Vec::new())
            .unwrap();
        project
            .set_sidechain(
                comp,
                Some(Sidechain {
                    track: kick,
                    tap: sounder_model::Tap::PostMixer,
                }),
            )
            .unwrap();
        project.track_mut(a).unwrap().midi_input.track = Some(source);
        let render = render_project(&project, a, RenderMode::Freeze);
        assert!(render.track(a).is_some());
        assert!(render.track(kick).is_some(), "the side-chain source plays");
        assert!(render.track(source).is_some(), "the MIDI source plays");
        assert!(render.track(other).is_none(), "an unrelated track does not");
    }

    /// D91: "Freeze all MIDI tracks" renders more than one track at a time
    /// and tells its progress.
    #[test]
    fn freeze_all_renders_tracks_at_the_same_time_and_tells_the_progress() {
        let (mut c, a, b) = midi_setup();
        c.freeze_all_midi().unwrap();
        assert_eq!(c.renders_running(), 2, "both tracks render at once");
        let progress = c.render_progress().expect("a batch runs");
        assert_eq!((progress.done, progress.total), (0, 2));
        assert!(c.is_track_rendering(a) && c.is_track_rendering(b));
        wait_render(&mut c);
        assert!(c.render_progress().is_none());
        assert!(c.is_frozen(a) && c.is_frozen(b));
    }

    #[test]
    fn routing_error_changes_nothing_and_group_undo_works() {
        let mut controller = crate::controller::offline_controller();
        let a = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        let group = controller.group_tracks(&[a]).unwrap();
        let label = controller.history.undo_label().map(str::to_owned);
        assert!(controller.set_track_output(group, Some(a)).is_err());
        assert_eq!(controller.history.undo_label().map(str::to_owned), label);
        assert_eq!(
            controller.project().track(a).unwrap().routing.output,
            Some(group)
        );
        controller.undo().unwrap();
        assert!(controller.project().track(group).is_none());
        assert_eq!(controller.project().track(a).unwrap().routing.output, None);
    }

    #[test]
    fn unfreeze_gives_back_the_original_and_save_keeps_the_freeze() {
        let mut controller = crate::controller::offline_controller();
        let original = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        controller.rename_track(original, "Lead").unwrap();
        let channel = ChannelTarget::Track(original);
        controller.set_lanes_folded(channel, true).unwrap();
        let model = controller.project().track(original).unwrap().clone();
        // Freeze without the render: the frozen track replaces the original.
        let frozen = controller.put_render_track(&model, 0, RenderMode::Freeze);
        assert_eq!(frozen, original);
        let folded = |c: &Controller| c.project().track(original).unwrap().lanes_folded;
        assert!(
            folded(&controller),
            "the freeze keeps the strip of the lanes"
        );
        controller.set_lanes_folded(channel, false).unwrap();
        controller
            .set_channel(
                ChannelTarget::Track(frozen),
                sounder_engine::ChannelParam::Volume(0.5),
            )
            .unwrap();
        let saved = controller.project_to_save();
        assert_eq!(
            saved.frozen_originals().len(),
            1,
            "the file keeps the freeze"
        );
        assert_eq!(saved.frozen_original(original).unwrap().name, "Lead");
        assert!(controller.is_frozen(frozen));
        controller.unfreeze(frozen).unwrap();
        assert!(controller.project().track(original).is_some());
        assert!(!controller.is_frozen(frozen));
        assert!(!folded(&controller), "the unfreeze keeps the last state");
        assert_eq!(
            controller.project().track(original).unwrap().channel.volume,
            0.5
        );
    }

    /// Give a controller with the tracks 0 to 5: track 0 is a group of 1 and 2,
    /// track 3 is a group of 4. Track 5 is free.
    fn two_groups() -> (Controller, Vec<TrackId>) {
        use crate::controller::{NewTrack, offline_controller};

        let mut c = offline_controller();
        let mut add = |name: &str| {
            let id = c.add_track(NewTrack::Audio, None).unwrap();
            c.rename_track(id, name).unwrap();
            id
        };
        let [kick, snare, bass, free] = ["Kick", "Snare", "Bass", "Free"].map(&mut add);
        let drums = c.group_tracks(&[kick, snare]).unwrap();
        c.rename_track(drums, "Drums").unwrap();
        let low = c.group_tracks(&[bass]).unwrap();
        c.rename_track(low, "Low").unwrap();
        (c, vec![drums, kick, snare, low, bass, free])
    }

    /// The order of the tracks as places in `ids`.
    fn order(c: &Controller, ids: &[TrackId]) -> Vec<usize> {
        let place = |t: &TrackModel| ids.iter().position(|id| *id == t.id).unwrap();
        c.project().tracks().iter().map(place).collect()
    }

    #[test]
    fn a_drop_changes_the_place_and_the_group_in_one_undo_step() {
        let (mut c, ids) = two_groups();
        let [drums, kick, _, low, _, free] = ids[..] else {
            unreachable!()
        };
        let into = TrackDrop {
            index: 2,
            group: Some(drums),
        };
        let plan = c.plan_track_drop(free, into).unwrap();
        assert!(plan.doing.ends_with("into the group Drums"), "{plan:?}");
        let text = c.drop_track(free, into).unwrap();
        assert_eq!(text, Some(plan.done));
        assert_eq!(order(&c, &ids), [0, 1, 5, 2, 3, 4]);
        assert_eq!(c.project().group_of(free), Some(drums));
        c.undo().unwrap();
        assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
        assert_eq!(c.project().group_of(free), None);
        // The same place out of the group: only the output changes.
        let out = TrackDrop {
            index: 1,
            group: None,
        };
        let text = c.drop_track(kick, out).unwrap().unwrap();
        assert!(text.ends_with("moved out of the group Drums"), "{text}");
        assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
        assert_eq!(c.project().track(kick).unwrap().routing.output, None);
        c.undo().unwrap();
        // Nothing changes: no undo step.
        let same = TrackDrop {
            index: 1,
            group: Some(drums),
        };
        assert_eq!(c.drop_track(kick, same).unwrap(), None);
        // A group goes with all its tracks, also into another group.
        let nested = TrackDrop {
            index: 4,
            group: Some(low),
        };
        c.drop_track(drums, nested).unwrap();
        assert_eq!(order(&c, &ids), [3, 0, 1, 2, 4, 5]);
        assert!(c.project().is_inside(kick, low));
        assert_eq!(c.project().group_of(kick), Some(drums));
    }

    #[test]
    fn a_drop_keeps_or_names_a_chosen_output_and_refuses_loops() {
        let (mut c, ids) = two_groups();
        let [drums, kick, snare, low, _, free] = ids[..] else {
            unreachable!()
        };
        // The snare plays through the kick track, inside the group: a move in the group
        // keeps this output.
        c.set_track_output(snare, Some(kick)).unwrap();
        let inside = TrackDrop {
            index: 1,
            group: Some(drums),
        };
        c.drop_track(snare, inside).unwrap();
        let output = |c: &Controller| c.project().track(snare).unwrap().routing.output;
        assert_eq!(output(&c), Some(kick));
        // Another group takes the output, and the text names the old one.
        let other = TrackDrop {
            index: 5,
            group: Some(low),
        };
        let text = c.drop_track(snare, other).unwrap().unwrap();
        assert!(text.contains("Low. Its output was"), "{text}");
        assert!(text.contains("Kick"), "{text}");
        assert_eq!(output(&c), Some(low));
        // A group into itself.
        let own = TrackDrop {
            index: 1,
            group: Some(drums),
        };
        let error = c.drop_track(drums, own).unwrap_err();
        assert!(error.contains("into itself"), "{error}");
        // A track that takes the sound of the group.
        let input = AudioInput {
            track: drums,
            tap: Default::default(),
        };
        c.set_audio_input(free, Some(input)).unwrap();
        let before = order(&c, &ids);
        let error = c.drop_track(free, own).unwrap_err();
        assert!(error.contains("takes a signal"), "{error}");
        assert_eq!(order(&c, &ids), before);
        assert_eq!(c.project().group_of(free), None);
    }

    /// Give a controller with track A and track B. A compressor on B takes
    /// its side-chain from A.
    fn sidechain_setup() -> (Controller, TrackId, TrackId, DeviceId) {
        use crate::controller::{DeviceChoice, NewTrack, offline_controller};

        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Audio, None).unwrap();
        let b = controller.add_track(NewTrack::Audio, None).unwrap();
        let comp = controller
            .insert_device(
                ChannelTarget::Track(b),
                None,
                &DeviceChoice::Builtin(DeviceKind::Compressor),
            )
            .unwrap();
        let sidechain = Sidechain {
            track: a,
            tap: sounder_model::Tap::PostFx,
        };
        controller.set_sidechain(comp, Some(sidechain)).unwrap();
        (controller, a, b, comp)
    }

    fn sidechain_of(controller: &Controller, comp: DeviceId) -> Option<TrackId> {
        controller
            .project()
            .device(comp)
            .and_then(|d| d.sidechain)
            .map(|s| s.track)
    }

    #[test]
    fn freeze_save_and_unfreeze_keep_the_sidechain() {
        // D35: the swap of a frozen track was a remove and an insert, and the
        // remove cleared the side-chains that point to the track.
        let (mut controller, a, _, comp) = sidechain_setup();
        let source = controller.project().track(a).unwrap().clone();
        controller.checkpoint("Freeze", None);
        let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
        assert!(controller.is_frozen(frozen));
        assert_eq!(sidechain_of(&controller, comp), Some(frozen));
        let saved = controller.project_to_save();
        assert_eq!(
            saved
                .device(comp)
                .and_then(|d| d.sidechain)
                .map(|s| s.track),
            Some(source.id)
        );
        controller.unfreeze(frozen).unwrap();
        assert_eq!(sidechain_of(&controller, comp), Some(source.id));
    }

    #[test]
    fn undo_of_a_freeze_forgets_the_frozen_track() {
        // D36: the frozen tracks were outside the undo history.
        let (mut controller, a, _, _) = sidechain_setup();
        let source = controller.project().track(a).unwrap().clone();
        controller.checkpoint("Freeze", None);
        let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
        controller.undo().unwrap();
        assert!(!controller.is_frozen(frozen));
        controller.redo().unwrap();
        assert!(controller.is_frozen(frozen));
        controller.undo().unwrap();
        assert!(controller.project_to_save().track(a).is_some());
        // A new track can get the next ID: it is not frozen.
        let new = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        assert!(!controller.is_frozen(new));
        // A new project has no frozen tracks.
        controller.redo().unwrap_err();
        let source = controller.project().track(a).unwrap().clone();
        let frozen = controller.put_render_track(&source, 0, RenderMode::Freeze);
        controller.new_project();
        let new = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        assert_eq!(new, frozen, "the IDs start again");
        assert!(!controller.is_frozen(new));
    }

    /// Give a controller with one MIDI track of the default synth and an EQ
    /// with a cut. The track has two clips of one bar with a note: at bar 1
    /// and at bar 5.
    fn two_clip_setup() -> (Controller, TrackId) {
        use crate::controller::{ClipRef, NewTrack, offline_controller};
        use sounder_model::Note;

        let mut c = offline_controller();
        let synth =
            crate::controller::InstrumentChoice::Builtin(sounder_model::InstrumentKind::Synth2);
        let a = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
        for start in [0.0, 15_360.0] {
            let clip = c.insert_timeline_midi_clip(a, start, 3840.0).unwrap();
            c.set_notes(
                ClipRef::Timeline(clip),
                vec![Note::new(0.0, 1920.0, 60, 100)],
                "Notes",
            )
            .unwrap();
        }
        let eq = c
            .insert_device(
                ChannelTarget::Track(a),
                None,
                &crate::controller::DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        c.set_device_param(eq, 1, -12.0).unwrap();
        (c, a)
    }

    /// Render the mix and give its left channel.
    fn mix_samples(c: &mut Controller, name: &str) -> Vec<f32> {
        mix_frames(c, name).into_iter().step_by(2).collect()
    }

    /// Render the mix of the arrangement of the controller to a 32-bit float
    /// WAV file and give its stereo samples.
    pub(super) fn mix_frames(c: &mut Controller, name: &str) -> Vec<f32> {
        let path =
            std::env::temp_dir().join(format!("sounder-freeze-{}-{name}.wav", std::process::id()));
        let request = ExportRequest {
            path: path.clone(),
            file_type: sounder_io::export::FileType::Wav,
            format: sounder_io::export::WavFormat::Float32,
            dither: false,
            range: ExportRange::Arrangement,
            tail_seconds: 3.0,
            content: ExportContent::Mix,
            mp3: Default::default(),
            target: None,
        };
        let task = c.export_task(request, Arc::new(project_io::ExportProgress::default()));
        task().unwrap();
        let mut reader = hound::WavReader::open(&path).unwrap();
        let samples: Vec<f32> = reader.samples::<f32>().map(Result::unwrap).collect();
        let _ = std::fs::remove_file(&path);
        samples
    }

    /// D-4: an export and a freeze follow the pad mutes, and the export tells
    /// about them, also when the track is frozen. The mute of an old audio does
    /// not stay: after the unfreeze the pad plays again.
    #[test]
    fn exports_and_freezes_follow_the_pad_mutes_and_the_export_tells_them() {
        use crate::controller::{ClipRef, InstrumentChoice, NewTrack, offline_controller};
        use sounder_model::{InstrumentKind, Note};
        let mut c = offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
        let clip = c.insert_timeline_midi_clip(track, 0.0, 3840.0).unwrap();
        // The kick on beat 1, the snare on beat 3.
        let notes = vec![
            Note::new(0.0, 240.0, 36, 100),
            Note::new(1920.0, 240.0, 38, 100),
        ];
        c.set_notes(ClipRef::Timeline(clip), notes, "Notes")
            .unwrap();
        let hits = |c: &mut Controller, name: &str| {
            let out = mix_samples(c, name);
            [0, 48_000].map(|at| out[at..at + 6_000].iter().any(|s| s.abs() > 0.01))
        };
        assert_eq!(hits(&mut c, "pads-all"), [true, true]);
        assert_eq!(project_io::silent_pads_warning(c.project()), None);
        c.set_pad_mute(track, 0, true).unwrap();
        assert_eq!(hits(&mut c, "pads-mute"), [false, true]);
        c.set_pad_mute(track, 0, false).unwrap();
        c.set_pad_solo(track, 0, true).unwrap();
        assert_eq!(hits(&mut c, "pads-solo"), [true, false]);
        c.render_track(track, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        assert!(c.is_frozen(track), "{:?}", c.take_notices());
        assert_eq!(hits(&mut c, "pads-frozen"), [true, false]);
        let warning = project_io::silent_pads_warning(c.project()).unwrap();
        assert!(warning.contains("(pad 1 soloed)"), "{warning}");
        c.unfreeze(track).unwrap();
        c.clear_pad_mutes(track).unwrap();
        assert_eq!(hits(&mut c, "pads-clear"), [true, true]);
    }

    /// Phase 93: a freeze makes the track an audio track with one audio clip
    /// in the place of each MIDI clip, the clip and its tail, with no audio
    /// over the empty bars, and the mix sounds the same.
    #[test]
    fn a_freeze_puts_one_audio_clip_in_the_place_of_each_midi_clip() {
        let (mut c, a) = two_clip_setup();
        let before = mix_samples(&mut c, "midi");
        c.render_track(a, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        assert!(c.is_frozen(a), "{:?}", c.take_notices());
        let tempo = c.settings.tempo;
        let track = c.project().track(a).unwrap();
        assert!(!track.is_midi());
        assert!(track.devices.is_empty(), "the effects are in the audio");
        let places: Vec<(f64, f64)> = track
            .clips
            .iter()
            .map(|clip| (clip.start(), clip.end(tempo)))
            .collect();
        assert_eq!(places.len(), 2, "{places:?}");
        assert_eq!(places[0].0, 0.0);
        assert_eq!(places[1].0, 15_360.0);
        for (start, end) in &places {
            // The clip and a release tail, far less than the 3 empty bars.
            assert!(
                end - start >= 3830.0 && end - start < 3840.0 + 1920.0,
                "{places:?}"
            );
        }
        let after = mix_samples(&mut c, "frozen");
        let length = before.len().min(after.len());
        assert!(length > 48_000 * 8, "both renders have the song");
        let peak = before.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        let error = before[..length]
            .iter()
            .zip(&after[..length])
            .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(peak > 0.01, "the song has sound");
        assert!(
            error < peak * 1e-4,
            "the frozen track sounds the same: error {error}, peak {peak}"
        );
    }

    /// D94: a freeze writes one short file for each clip and its tail. The
    /// clips load into memory, and each has a waveform overview with the
    /// peaks of its audio: the note at the clip start, silence at the end.
    #[test]
    fn a_frozen_clip_has_its_own_file_in_memory_and_an_overview_with_its_peaks() {
        let (mut c, a) = two_clip_setup();
        c.render_track(a, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        let track = c.project().track(a).unwrap();
        let mut files = Vec::new();
        for clip in &track.clips {
            let sounder_model::TimelineContent::Audio(audio) = &clip.content else {
                panic!("an audio clip");
            };
            assert!(
                matches!(audio.clip.source, sounder_model::ClipSource::Memory(_)),
                "a frozen clip is in memory"
            );
            assert_eq!(audio.clip.params.source_start, 0, "its own file");
            let file = clip.file.clone().unwrap();
            assert!(file.exists());
            files.push(file);
            let peaks = crate::overview::Peaks::of_source(&audio.clip.source).unwrap();
            assert!(peaks.max(0, 24_000) > 0.01, "the note is in the overview");
            let frames = audio.clip.params.source_end;
            assert!(peaks.max(frames - 256, 256) < 0.01, "the tail ends");
        }
        assert_eq!(files.len(), 2);
        assert_ne!(files[0], files[1], "one file for each clip");
        // The long render of the track is gone.
        let renders = std::fs::read_dir(files[0].parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = files[0].file_stem().unwrap().to_string_lossy().into_owned();
                stem.strip_suffix("-1")
                    .is_some_and(|s| name == format!("{s}.wav"))
            })
            .count();
        assert_eq!(renders, 0, "no long render stays");
        // Transpose and reverse work on a frozen clip (D78).
        let first = track.clips[0].id;
        c.set_clip_reverse(first, true).unwrap();
    }

    /// Phase 93: a frozen audio clip is a normal audio clip: a split cuts it.
    #[test]
    fn a_frozen_clip_can_be_cut_and_the_unfreeze_gives_the_midi_back() {
        let (mut c, a) = two_clip_setup();
        c.render_track(a, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        let first = c.project().track(a).unwrap().clips[0].id;
        c.split_clip(first, 1920.0).unwrap();
        assert_eq!(c.project().track(a).unwrap().clips.len(), 3);
        c.unfreeze(a).unwrap();
        let track = c.project().track(a).unwrap();
        assert!(track.is_midi());
        let starts: Vec<f64> = track.clips.iter().map(|clip| clip.start()).collect();
        assert_eq!(starts, [0.0, 15_360.0]);
        assert!(
            track
                .clips
                .iter()
                .all(|clip| matches!(clip.content, sounder_model::TimelineContent::Midi(_)))
        );
    }

    /// Tick the controller until the renders and their imports end.
    pub(in crate::controller) fn wait_render(controller: &mut Controller) {
        let start = Instant::now();
        while controller.is_rendering() || controller.importer.pending() > 0 {
            controller.tick();
            assert!(
                start.elapsed() < Duration::from_secs(60),
                "the render hangs"
            );
            thread::sleep(Duration::from_millis(5));
        }
        controller.tick();
    }

    /// Give a controller with two MIDI tracks of the default synth. Each has
    /// a timeline clip of one bar with a note. Track A also has a session
    /// clip and a volume lane.
    fn midi_setup() -> (Controller, TrackId, TrackId) {
        use crate::controller::{ClipRef, NewTrack, offline_controller};
        use sounder_model::{AutomationOwner, Note};

        let mut c = offline_controller();
        let a = c.add_track(NewTrack::Midi(None), None).unwrap();
        let b = c.add_track(NewTrack::Midi(None), None).unwrap();
        c.add_scene("Scene");
        for track in [a, b] {
            let clip = c.insert_timeline_midi_clip(track, 0.0, 3840.0).unwrap();
            c.set_notes(
                ClipRef::Timeline(clip),
                vec![Note::new(0.0, 1920.0, 60, 100)],
                "Notes",
            )
            .unwrap();
        }
        c.insert_midi_clip(a, 0, Some(1)).unwrap();
        c.set_notes(
            ClipRef::Slot(a, 0),
            vec![Note::new(0.0, 960.0, 64, 100)],
            "Notes",
        )
        .unwrap();
        let owner = AutomationOwner::of_channel(ChannelTarget::Track(a));
        c.add_automation_point(owner, AutomationTarget::Volume, 0.0, 0.5)
            .unwrap();
        (c, a, b)
    }

    #[test]
    fn freeze_renders_clips_and_slots_and_keeps_the_mixer_lanes() {
        let (mut c, a, _) = midi_setup();
        c.render_track(a, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        assert!(c.is_frozen(a), "{:?}", c.take_notices());
        let track = c.project().track(a).unwrap();
        assert!(!track.is_midi());
        assert_eq!(track.clips.len(), 1, "the timeline render");
        let slot = track.slots[0].as_ref().expect("the slot render");
        assert!(matches!(slot.clip, SlotClip::Audio(_)));
        assert!(
            track
                .automation
                .iter()
                .any(|lane| lane.target == AutomationTarget::Volume),
            "the volume lane stays on the audio track"
        );
        // An edit of the lane goes back with the unfreeze.
        let owner = sounder_model::AutomationOwner::of_channel(ChannelTarget::Track(a));
        c.add_automation_point(owner, AutomationTarget::Volume, 1920.0, 0.25)
            .unwrap();
        c.unfreeze(a).unwrap();
        let original = c.project().track(a).unwrap();
        assert!(original.is_midi());
        assert!(matches!(
            original.slots[0].as_ref().unwrap().clip,
            SlotClip::Midi(_)
        ));
        let points = original
            .automation
            .iter()
            .find(|lane| lane.target == AutomationTarget::Volume)
            .map(|lane| lane.envelope.points().len());
        assert_eq!(points, Some(2));
    }

    #[test]
    fn freeze_all_is_one_undo_step() {
        let (mut c, a, b) = midi_setup();
        let depth = c.history_depth();
        assert_eq!(c.freeze_all_midi().unwrap(), 2);
        assert!(
            c.render_track(a, RenderMode::Freeze).is_err(),
            "one render at a time"
        );
        wait_render(&mut c);
        assert!(c.is_frozen(a) && c.is_frozen(b));
        assert_eq!(c.history_depth(), depth + 1);
        assert_eq!(c.history.undo_label(), Some(FREEZE_ALL));
        assert!(c.freeze_all_midi().is_err(), "nothing is left to freeze");
        c.undo().unwrap();
        assert!(!c.is_frozen(a) && !c.is_frozen(b));
        assert!(c.project().track(a).unwrap().is_midi());
        assert!(c.project().track(b).unwrap().is_midi());
    }

    #[test]
    fn a_frozen_track_stays_frozen_after_a_save_and_a_load() {
        let (mut c, a, _) = midi_setup();
        c.render_track(a, RenderMode::Freeze).unwrap();
        wait_render(&mut c);
        let folder = std::env::temp_dir().join(format!("sounder-freeze-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("frozen.sounder");
        c.save_project(Some(path.clone())).unwrap();
        c.open_project(&path).unwrap();
        wait_render(&mut c);
        assert!(c.is_frozen(a), "the file keeps the freeze");
        assert!(!c.project().track(a).unwrap().is_midi());
        c.unfreeze(a).unwrap();
        assert!(c.project().track(a).unwrap().is_midi());
        // A new device does not take an ID of the original.
        let ids: Vec<_> = c
            .project()
            .track(a)
            .unwrap()
            .devices
            .iter()
            .map(|d| d.id)
            .collect();
        let new = c
            .insert_device(
                ChannelTarget::Track(a),
                None,
                &crate::controller::DeviceChoice::Builtin(DeviceKind::Utility),
            )
            .unwrap();
        assert!(!ids.contains(&new));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_heavy_project_names_the_costly_tracks_once() {
        let (mut c, a, b) = midi_setup();
        c.take_notices();
        c.load.playing = true;
        c.load.average = 0.9;
        c.load.add_track(a, 0.3, Instant::now());
        c.load.add_track(b, 0.5, Instant::now());
        let start = Instant::now();
        c.check_heavy(start);
        c.check_heavy(start + Duration::from_secs(4));
        assert!(c.take_notices().is_empty(), "under 5 s");
        c.check_heavy(start + Duration::from_secs(6));
        let notices = c.take_notices();
        assert_eq!(notices.len(), 1);
        let name_b = &c.project().track(b).unwrap().name;
        assert!(
            notices[0].text.contains(&format!("{name_b} 50 %")),
            "{}",
            notices[0].text
        );
        c.check_heavy(start + Duration::from_secs(20));
        assert!(c.take_notices().is_empty(), "one notice in two minutes");
        assert_eq!(c.heaviest_tracks(3), [b, a]);
        assert_eq!(c.heaviest_tracks(1), [b]);
        assert_eq!(c.freeze_problem(b), None);
        let audio = c.project.add_track("audio");
        assert!(c.freeze_problem(audio).unwrap().contains("MIDI track"));
    }

    #[test]
    fn convert_to_audio_has_no_original() {
        let (mut c, a, _) = midi_setup();
        c.render_track(a, RenderMode::Flatten).unwrap();
        wait_render(&mut c);
        assert!(!c.is_frozen(a));
        assert!(!c.project().track(a).unwrap().is_midi());
        assert_eq!(c.project().track(a).unwrap().clips.len(), 1);
    }

    #[test]
    fn sanitize_keeps_a_file_name() {
        assert_eq!(sanitize("Lead 1/2"), "Lead_1_2");
        assert_eq!(sanitize(""), "track");
    }

    #[test]
    fn ctrl_click_solo_keeps_one_track_and_a_second_click_ends_it() {
        use sounder_engine::ChannelParam;

        use crate::controller::{NewTrack, offline_controller};

        let mut controller = offline_controller();
        let tracks: Vec<TrackId> = (0..3)
            .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
            .collect();
        let ret = controller.add_return("");
        let solo = |c: &Controller, t: TrackId| c.project().track(t).unwrap().channel.solo;
        for track in &tracks[..2] {
            controller
                .set_channel(ChannelTarget::Track(*track), ChannelParam::Solo(true))
                .unwrap();
        }
        controller
            .set_channel(ChannelTarget::Return(ret), ChannelParam::Solo(true))
            .unwrap();
        let steps = controller.history_depth();
        controller
            .solo_exclusive(ChannelTarget::Track(tracks[2]))
            .unwrap();
        assert_eq!(controller.history_depth(), steps + 1);
        assert_eq!(
            tracks
                .iter()
                .map(|t| solo(&controller, *t))
                .collect::<Vec<_>>(),
            [false, false, true]
        );
        assert!(
            controller.project().returns()[0].channel.solo,
            "the return tracks are a separate group"
        );
        controller
            .solo_exclusive(ChannelTarget::Track(tracks[2]))
            .unwrap();
        assert!(!solo(&controller, tracks[2]), "the only solo goes off");
        assert!(controller.solo_exclusive(ChannelTarget::Master).is_err());
    }

    #[test]
    fn solo_safe_of_a_return_track_is_an_undo_step() {
        use sounder_engine::ReturnId;

        use crate::controller::offline_controller;

        let mut controller = offline_controller();
        let ret = controller.add_return("");
        controller.set_solo_safe(ret, true).unwrap();
        assert!(controller.project().returns()[0].channel.solo_safe);
        assert_eq!(controller.undo().unwrap(), "Solo safe");
        assert!(!controller.project().returns()[0].channel.solo_safe);
        assert!(controller.set_solo_safe(ReturnId(99), true).is_err());
    }
}
