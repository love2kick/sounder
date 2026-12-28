//! The mixer channels, the return tracks and the sends.

use serde::{Deserialize, Serialize};

use crate::automation::{AutomationLane, AutomationTarget};
use crate::device::DeviceModel;

use super::Project;
use super::ids::{ChannelTarget, ReturnId, TrackId};

/// The settings of a mixer channel.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelModel {
    /// The volume as a linear gain.
    pub volume: f32,
    /// The pan position: -1 is left, 0 is center, 1 is right.
    pub pan: f32,
    /// Tells if the channel is muted.
    pub mute: bool,
    /// Tells if the channel is soloed.
    pub solo: bool,
    /// Tells if the channel keeps playing when other channels of its group
    /// are soloed ("solo safe"). The window offers it for return tracks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub solo_safe: bool,
}

impl Default for ChannelModel {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
            solo_safe: false,
        }
    }
}

/// A send from a track to a return track.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SendModel {
    /// The return track.
    pub target: ReturnId,
    /// The send level as a linear gain.
    pub level: f32,
    /// Tells if the send takes the signal before the volume, pan and mute.
    pub pre_fader: bool,
}

/// A return track. Sends from the tracks feed it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnModel {
    /// The return ID.
    pub id: ReturnId,
    /// The name for people.
    pub name: String,
    /// The mixer channel.
    pub channel: ChannelModel,
    /// The effect devices before the channel, in signal order.
    pub devices: Vec<DeviceModel>,
    /// The arrangement automation of the return track (version 9 and later).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub automation: Vec<AutomationLane>,
    /// Tells if the automation lanes show as one thin strip (version 30 and later).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lanes_folded: bool,
}

impl Project {
    /// The return tracks in the order of creation.
    pub fn returns(&self) -> &[ReturnModel] {
        &self.returns
    }

    /// The master channel.
    pub fn master(&self) -> &ChannelModel {
        &self.master
    }

    /// Add a return track. Give its ID.
    pub fn add_return(&mut self, name: impl Into<String>) -> ReturnId {
        self.touch();
        let id = ReturnId(self.next_return);
        self.next_return += 1;
        self.returns.push(ReturnModel {
            id,
            name: name.into(),
            channel: ChannelModel::default(),
            devices: Vec::new(),
            automation: Vec::new(),
            lanes_folded: false,
        });
        id
    }

    /// Remove a return track and all sends to it. Give the removed return track.
    pub fn remove_return(&mut self, id: ReturnId) -> Option<ReturnModel> {
        self.touch();
        let index = self.returns.iter().position(|r| r.id == id)?;
        for track in &mut self.tracks {
            track.sends.retain(|send| send.target != id);
        }
        self.retain_lanes(|target| target != AutomationTarget::Send(id));
        Some(self.returns.remove(index))
    }

    /// The return track with the ID `id`.
    pub fn return_track(&self, id: ReturnId) -> Option<&ReturnModel> {
        self.returns.iter().find(|r| r.id == id)
    }

    /// Tell if the mixer channel exists.
    pub fn has_channel(&self, target: ChannelTarget) -> bool {
        match target {
            ChannelTarget::Track(id) => self.track(id).is_some(),
            ChannelTarget::Return(id) => self.return_track(id).is_some(),
            ChannelTarget::Master => true,
        }
    }

    /// The settings of a mixer channel. `None` if the channel does not exist.
    pub fn channel(&self, target: ChannelTarget) -> Option<&ChannelModel> {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| &t.channel),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| &r.channel),
            ChannelTarget::Master => Some(&self.master),
        }
    }

    /// The settings of a mixer channel, for a change. `None` if the channel does not exist.
    pub fn channel_mut(&mut self, target: ChannelTarget) -> Option<&mut ChannelModel> {
        self.touch();
        match target {
            ChannelTarget::Track(id) => self.track_mut(id).map(|t| &mut t.channel),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.channel),
            ChannelTarget::Master => Some(&mut self.master),
        }
    }

    /// Give the name of a channel for a title: "Bass", "Reverb", "Master". A
    /// channel that is gone has an empty name.
    pub fn channel_label(&self, target: ChannelTarget) -> String {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| t.name.clone()),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| r.name.clone()),
            ChannelTarget::Master => Some("Master".to_owned()),
        }
        .unwrap_or_default()
    }

    /// Set a send from a track to a return track. Give the new send.
    ///
    /// Gives `None` if the track or the return track does not exist.
    pub fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> Option<SendModel> {
        self.return_track(target)?;
        let track = self.track_mut(track)?;
        let send = SendModel {
            target,
            level,
            pre_fader,
        };
        match track.sends.iter_mut().find(|s| s.target == target) {
            Some(existing) => *existing = send,
            None => track.sends.push(send),
        }
        Some(send)
    }
}
