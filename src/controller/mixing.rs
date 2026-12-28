//! Track routing in the mix: track outputs, audio inputs from other tracks,
//! side-chains, track delay and the crossfader.
//!
//! Each change is one undo step. A change that makes a cycle in the routing
//! gives an error and changes nothing.

use sounder_engine::{ChannelTarget, Command, DeviceId, DeviceKind, TrackId};
use sounder_model::{AudioInput, AutomationTarget, Crossfade, Project, Sidechain};

use super::Controller;
use super::undo::Step;

impl Controller {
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
        let step = Step::quiet("Crossfader").merge("crossfader".to_owned());
        let position = self.edit(step, |project| {
            project.set_crossfader(position);
            project.crossfader()
        });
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

    /// Change the routing of the project with `edit` as one undo step.
    /// Nothing changes if `edit` gives an error.
    fn routing_edit(
        &mut self,
        label: &str,
        edit: impl FnOnce(&mut Project) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut project = self.project.clone();
        edit(&mut project)?;
        self.edit(Step::graph(label), |old| *old = project);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
