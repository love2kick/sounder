//! The changes of the mixer.

use sounder_engine::{ChannelParam, ChannelTarget, DeviceId, ReturnId, TrackId};
use sounder_model::Project;

use crate::controller::Controller;

/// A change of the mixer: channels, sends, return tracks and meters.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerAction {
    /// Change a mixer channel.
    Channel(ChannelTarget, ChannelParam),
    /// Set a send.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
    /// Add a return track.
    AddReturn,
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Solo one channel only: the other channels of its group lose the solo.
    SoloExclusive(ChannelTarget),
    /// Turn "solo safe" of a return track on or off.
    SoloSafe(ReturnId, bool),
    /// Clear the held peak of a channel, or of all channels (`None`).
    ResetPeaks(Option<ChannelTarget>),
    /// Clear a loudness meter device, or the master loudness (`None`).
    ResetLoudness(Option<DeviceId>),
    /// Set the volume of the cue output in dB. The settings file keeps it.
    CueVolume(f32),
}

impl MixerAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Channel(target, param) => controller.set_channel(target, param)?,
            Self::ResetPeaks(Some(target)) => controller.clear_channel_hold(target),
            Self::ResetPeaks(None) => controller.clear_meter_hold(),
            Self::Send {
                track,
                target,
                level,
                pre_fader,
            } => controller.set_send(track, target, level, pre_fader)?,
            Self::AddReturn => {
                controller.add_return("");
            }
            Self::RemoveReturn(id) => controller.remove_return(id)?,
            Self::SoloExclusive(target) => controller.solo_exclusive(target)?,
            Self::SoloSafe(id, safe) => controller.set_solo_safe(id, safe)?,
            Self::ResetLoudness(device) => controller.reset_loudness(device),
            Self::CueVolume(db) => controller.set_cue(Some(db)),
        }
        Ok(())
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::RemoveReturn(id) => Some(format!(
                "Return track \"{}\" deleted.",
                project.return_track(*id)?.name
            )),
            _ => None,
        }
    }
}
