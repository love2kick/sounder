//! The clip slots: their state, their edits, and the launch and stop of their clips.

use std::path::PathBuf;

use sounder_engine::{
    Command, FULL_VELOCITY, LaneStatus, LaunchMode, Quantization, Queued, TrackId,
};
use sounder_model::{SlotModel, SlotState};

use super::undo::Step;
use super::{Controller, scenes};
use crate::importer::ImportKind;

impl Controller {
    /// The session state of a track from the engine, or `None` before the first report.
    pub fn lane_status(&self, track: TrackId) -> Option<LaneStatus> {
        self.session.get(&track).copied()
    }

    /// Tell if a launch or a stop waits for the launch grid on any track.
    pub fn has_queued_actions(&self) -> bool {
        self.session.values().any(|lane| lane.queued.is_some())
    }

    /// Tell if any track does not play its arrangement clip.
    pub fn is_off_arrangement(&self) -> bool {
        self.session.values().any(|lane| !lane.arrangement)
    }

    /// The state of a clip slot for the user.
    pub fn slot_state(&self, track: TrackId, scene: usize) -> SlotState {
        let lane = self.session.get(&track);
        if let Some(lane) = lane {
            if lane.recording == Some(scene) {
                return SlotState::Recording;
            }
            if lane.queued == Some(Queued::Record(scene)) {
                return SlotState::Queued;
            }
        }
        if self.project.slot(track, scene).is_none() {
            // The recording ended and its clip plays, but the project does not have it yet.
            let ends = (self.record.prepared.get(&track)).is_some_and(|(slot, _)| *slot == scene)
                && lane.is_some_and(|lane| lane.playing == Some(scene));
            return if ends {
                SlotState::Recording
            } else {
                SlotState::Empty
            };
        }
        let Some(lane) = lane else {
            return SlotState::Stopped;
        };
        match (lane.playing == Some(scene), lane.queued) {
            (false, Some(Queued::Launch(slot))) if slot == scene => SlotState::Queued,
            (true, Some(Queued::Launch(slot))) if slot == scene => SlotState::Queued,
            (true, Some(_)) => SlotState::Stopping,
            (true, None) => SlotState::Playing,
            (false, _) => SlotState::Stopped,
        }
    }

    /// Start the import of an audio file into a clip slot.
    ///
    /// The clip goes into the slot when the import is complete. A looped clip
    /// fills its line ([`ClipRepeat::Fill`]). A clip that is not looped plays one time.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist or the audio output does not run.
    pub fn load_into_slot(
        &mut self,
        path: PathBuf,
        track: TrackId,
        scene: usize,
        looped: bool,
    ) -> Result<(), String> {
        if crate::midi_file::is_midi_file(&path) {
            return self.load_midi_into_slot(&path, track, scene);
        }
        self.check_slot(track, scene)?;
        if self.project.track(track).is_some_and(|t| t.routing.group) {
            return Err(scenes::GROUP_HAS_NO_CLIPS.into());
        }
        let rate = self.import_rate();
        let kind = ImportKind::Slot {
            track,
            scene,
            looped,
        };
        self.importer.start(path, kind, rate);
        Ok(())
    }

    /// Remove the clip from a clip slot. An empty slot stays as it is, without an undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot does not exist.
    pub fn clear_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.check_slot(track, scene)?;
        if self.project.slot(track, scene).is_none() {
            return Ok(());
        }
        self.edit(Step::graph("Clear slot"), |project| {
            let _ = project.set_slot(track, scene, None);
        });
        Ok(())
    }

    /// Set the launch mode of a clip slot.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn set_slot_mode(
        &mut self,
        track: TrackId,
        scene: usize,
        mode: LaunchMode,
    ) -> Result<(), String> {
        self.slot_mut(track, scene)?;
        self.checkpoint("Launch mode", None);
        self.slot_mut(track, scene)?.mode = mode;
        self.send(Command::SetSlotMode(track, scene, mode));
        Ok(())
    }

    /// Launch the clip of a slot, not as a button: a clip in the toggle mode that
    /// plays or waits already goes on. Give `false` then. On a slot that
    /// records, end the recording. On an empty slot, stop the track.
    pub fn launch_slot(&mut self, track: TrackId, scene: usize) -> bool {
        let toggles =
            (self.project.slot(track, scene)).is_some_and(|s| s.mode == LaunchMode::Toggle);
        let on = matches!(
            self.slot_state(track, scene),
            SlotState::Playing | SlotState::Queued
        );
        if toggles && on {
            return false;
        }
        self.press_slot(track, scene);
        true
    }

    /// Press a clip slot. The launch mode of the slot gives the effect.
    pub fn press_slot(&mut self, track: TrackId, scene: usize) {
        self.send(Command::PressSlot(track, scene));
    }

    /// Release a clip slot. Gate and repeat slots stop.
    pub fn release_slot(&mut self, track: TrackId, scene: usize) {
        self.send(Command::ReleaseSlot(track, scene));
    }

    /// Launch all clips of a scene. Tracks with an empty slot stop, and no
    /// track plays the arrangement. With the transport stopped, an empty scene
    /// gives a message and starts nothing.
    ///
    /// # Errors
    ///
    /// Gives a message if the scene does not exist.
    pub fn launch_scene(&mut self, scene: usize) -> Result<(), String> {
        self.launch_scene_with_velocity(scene, FULL_VELOCITY)
    }

    /// Stop the session clip of a track, or of all tracks for `None`, at the
    /// next grid step. The tracks are silent then: they do not go back to the arrangement.
    pub fn stop_clips(&mut self, track: Option<TrackId>) {
        self.send(Command::StopClips(track));
    }

    /// Stop all session clips now and give all tracks back to the arrangement.
    /// If the transport plays, the arrangement plays from the song position.
    pub fn back_to_arrangement(&mut self) {
        self.send(Command::BackToArrangement);
    }

    /// Set the grid for clip launches and clip stops.
    pub fn set_launch_quantization(&mut self, quantization: Quantization) {
        self.settings.launch_quantization = quantization;
        self.send(Command::SetLaunchQuantization(quantization));
    }

    /// Check that the track and the scene exist.
    pub(super) fn check_slot(&self, track: TrackId, scene: usize) -> Result<(), String> {
        let track_model = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        if scene >= track_model.slots.len() {
            return Err(format!(
                "Scene {} is gone. Select another scene.",
                scene + 1
            ));
        }
        Ok(())
    }

    pub(super) fn slot_mut(
        &mut self,
        track: TrackId,
        scene: usize,
    ) -> Result<&mut SlotModel, String> {
        self.check_slot(track, scene)?;
        self.project
            .slot_mut(track, scene)
            .ok_or_else(|| format!("The slot of track {track} in scene {} is empty.", scene + 1))
    }
}
