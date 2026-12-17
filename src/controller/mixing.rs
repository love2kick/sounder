//! Track routing in the mix: group tracks, track outputs, audio inputs from
//! other tracks, side-chains, track delay, the crossfader, track moves and
//! the render of a track into audio (bounce, freeze, flatten).
//!
//! Each change is one undo step. A change that makes a cycle in the routing
//! gives an error and changes nothing.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use sounder_engine::{ChannelTarget, Command, DeviceId, DeviceKind, TrackId};
use sounder_model::{
    AudioInput, AutomationTarget, ChannelModel, Crossfade, Project, Sidechain, TrackModel,
};

use super::{Controller, NoticeKind};
use crate::importer::{ClipPlacement, ImportKind};
use crate::project_io::{self, EXPORT_RATE, ExportContent, ExportRange, ExportRequest};

/// What a render of a track does with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Put the audio on a new audio track after the source track and mute the source.
    Bounce,
    /// Put an audio track in place of the source. Unfreeze gives the source back.
    Freeze,
    /// Put an audio track in place of the source for good.
    Flatten,
}

impl RenderMode {
    fn label(self) -> &'static str {
        match self {
            Self::Bounce => "Bounce track",
            Self::Freeze => "Freeze track",
            Self::Flatten => "Flatten track",
        }
    }
}

/// A render of a track in a worker thread.
pub(super) struct RenderJob {
    source: TrackId,
    mode: RenderMode,
    file: PathBuf,
    done: Receiver<Result<(), String>>,
}

/// The routing state of the controller.
#[derive(Default)]
pub(super) struct MixState {
    /// The render that runs, or `None`.
    render: Option<RenderJob>,
}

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
        let mut current = self.project.track(id).and_then(|t| t.routing.output);
        for _ in 0..self.project.tracks().len() {
            match current {
                Some(parent) if parent == group => return true,
                Some(parent) => {
                    current = self.project.track(parent).and_then(|t| t.routing.output);
                }
                None => return false,
            }
        }
        false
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

    /// Tell if a render of a track runs.
    pub fn is_rendering(&self) -> bool {
        self.mix.render.is_some()
    }

    /// Tell if a track is a frozen track: an audio track with an original to unfreeze.
    pub fn is_frozen(&self, id: TrackId) -> bool {
        self.project.frozen_original(id).is_some()
    }

    /// Start a render of the arrangement of a track into an audio file in a
    /// worker thread. The result goes to a track when it is ready (see [`RenderMode`]).
    ///
    /// The render takes the signal after the device chain, before the volume,
    /// pan and sends. Its member tracks (of a group) and the side-chain
    /// sources play too, but only the track goes into the file.
    ///
    /// # Errors
    ///
    /// Gives a message if a render runs, the track does not exist or the
    /// arrangement is empty.
    pub fn render_track(&mut self, id: TrackId, mode: RenderMode) -> Result<(), String> {
        if self.mix.render.is_some() {
            return Err("A render runs already.".into());
        }
        let track = self
            .project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if track.routing.group && mode != RenderMode::Bounce {
            // The members would play into the new track and double the sound.
            return Err("A group track cannot be frozen or flattened. Bounce it instead.".into());
        }
        if self.project.arrangement_end(self.settings.tempo) <= 0.0 {
            return Err("The arrangement is empty: there is nothing to render.".into());
        }
        let folder = self.render_folder();
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make {}: {e}", folder.display()))?;
        let file = folder.join(format!("{}-{}.wav", sanitize(&track.name), chrono_stamp()));
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        self.store_plugin_states();
        let project = render_project(&self.project, id);
        let plugins = self.plugins.catalog().clone();
        let settings = self.settings;
        let options = self.importer.options(rate);
        let request = ExportRequest {
            path: file.clone(),
            file_type: sounder_io::export::FileType::Wav,
            format: sounder_io::export::WavFormat::Float32,
            dither: false,
            range: ExportRange::Arrangement,
            tail_seconds: 0.0,
            content: ExportContent::Mix,
        };
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let progress = project_io::ExportProgress::default();
            let result = project_io::export(
                &project, &settings, &request, rate, &plugins, &options, &progress,
            )
            .map(|_| ());
            // The receiver is gone only when Sounder stops.
            let _ = tx.send(result);
        });
        self.mix.render = Some(RenderJob {
            source: id,
            mode,
            file,
            done: rx,
        });
        self.notice(NoticeKind::Info, format!("{} started.", mode.label()));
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
        self.project.replace_track(original);
        self.rebuild_graph();
        Ok(())
    }

    /// Give the project to save: each frozen track goes back to its original,
    /// so the file never loses the instrument, the clips and the devices.
    pub(super) fn project_to_save(&self) -> Project {
        let mut project = self.project.clone();
        let originals = project.frozen_originals().to_vec();
        for mut original in originals {
            project.take_frozen_original(original.id);
            if let Some(frozen) = project.track(original.id) {
                keep_mixer_settings(&mut original, frozen);
                project.replace_track(original);
            }
        }
        project
    }

    /// Check the render job. Call this in each tick.
    pub(super) fn poll_render(&mut self) {
        let Some(job) = &self.mix.render else {
            return;
        };
        let result = match job.done.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The render stopped with an error.".into())
            }
        };
        let Some(job) = self.mix.render.take() else {
            return;
        };
        if let Err(message) = result.and_then(|()| self.place_render(&job)) {
            self.notice(NoticeKind::Error, message);
        }
    }

    /// Put the rendered file of `job` on a new audio track.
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
        self.checkpoint(job.mode.label(), None);
        let id = self.put_render_track(&source, index, job.mode);
        self.rebuild_graph();
        let rate = self.sample_rate().unwrap_or(EXPORT_RATE);
        let placement = ClipPlacement {
            start: 0.0,
            loop_length: None,
            skip_seconds: 0.0,
            max_seconds: None,
        };
        self.importer.start(
            job.file.clone(),
            ImportKind::Place {
                track: id,
                placements: vec![placement],
                replace: false,
                takes: false,
            },
            rate,
        );
        self.notice(
            NoticeKind::Info,
            format!("{}: {}.", job.mode.label(), job.file.display()),
        );
        Ok(())
    }

    /// Make the audio track for a render of `source` (at `index` in the track
    /// list) and put it in its place. Give its ID. The caller makes the undo step.
    fn put_render_track(&mut self, source: &TrackModel, index: usize, mode: RenderMode) -> TrackId {
        let id = self.project.add_track(match mode {
            RenderMode::Bounce => format!("{} (bounce)", source.name),
            RenderMode::Freeze | RenderMode::Flatten => source.name.clone(),
        });
        if let Some(track) = self.project.track_mut(id) {
            track.color = source.color;
            track.routing.output = source.routing.output;
            track.routing.crossfade = source.routing.crossfade;
            if mode != RenderMode::Bounce {
                track.channel = source.channel;
                track.sends.clone_from(&source.sends);
            }
        }
        match mode {
            RenderMode::Bounce => {
                self.project.move_track(id, index + 1);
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

/// Give `original` the mixer settings of its frozen track: the user can
/// change them while the track is frozen.
fn keep_mixer_settings(original: &mut TrackModel, frozen: &TrackModel) {
    original.channel = frozen.channel;
    original.sends.clone_from(&frozen.sends);
    original.routing.output = frozen.routing.output;
}

/// Give the project for the render of track `id`: only the signal of the
/// track after its device chain reaches the master.
///
/// The track sends its output to the master with a neutral channel and solo.
/// The other tracks stay, so the members of a group and the side-chain
/// sources play, but solo silences their outputs. The return tracks are
/// muted and the master has no effects.
fn render_project(project: &Project, id: TrackId) -> Project {
    let mut render = project.clone();
    let others: Vec<TrackId> = render.tracks().iter().map(|t| t.id).collect();
    for other in others {
        if let Some(channel) = render.channel_mut(ChannelTarget::Track(other)) {
            channel.solo = other == id;
        }
    }
    let _ = render.set_output(id, None);
    if let Some(track) = render.track_mut(id) {
        track.channel = ChannelModel {
            solo: true,
            ..ChannelModel::default()
        };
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
    render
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
mod tests {
    use super::*;

    #[test]
    fn render_project_keeps_only_the_track_signal() {
        let mut project = Project::new();
        let a = project.add_track("A");
        let b = project.add_track("B");
        let group = project.add_group("G", 0, &[a, b]);
        project.add_return("FX");
        let render = render_project(&project, a);
        let track = render.track(a).unwrap();
        assert_eq!(track.routing.output, None);
        assert!(track.channel.solo);
        assert!(!render.track(b).unwrap().channel.solo);
        assert!(!render.track(group).unwrap().channel.solo);
        assert!(render.returns()[0].channel.mute);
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
    fn unfreeze_gives_back_the_original_and_save_writes_it() {
        let mut controller = crate::controller::offline_controller();
        let original = controller
            .add_track(crate::controller::NewTrack::Audio, None)
            .unwrap();
        controller.rename_track(original, "Lead").unwrap();
        let model = controller.project().track(original).unwrap().clone();
        // Freeze without the render: the frozen track replaces the original.
        let frozen = controller.put_render_track(&model, 0, RenderMode::Freeze);
        assert_eq!(frozen, original);
        controller
            .set_channel(
                ChannelTarget::Track(frozen),
                sounder_engine::ChannelParam::Volume(0.5),
            )
            .unwrap();
        let saved = controller.project_to_save();
        assert!(saved.frozen_originals().is_empty());
        assert_eq!(saved.track(original).unwrap().name, "Lead");
        assert_eq!(saved.track(original).unwrap().channel.volume, 0.5);
        assert!(controller.is_frozen(frozen));
        controller.unfreeze(frozen).unwrap();
        assert!(controller.project().track(original).is_some());
        assert!(!controller.is_frozen(frozen));
        assert_eq!(
            controller.project().track(original).unwrap().channel.volume,
            0.5
        );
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
