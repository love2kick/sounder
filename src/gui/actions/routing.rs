//! The changes of the routing of the mix.

use sounder_engine::TrackId;

use crate::controller::Controller;

/// A change of the routing of the mix.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutingAction {
    /// Put a track into a new group track.
    Group(TrackId),
    /// Remove a group track.
    Ungroup(TrackId),
    /// Fold or unfold a group track.
    Fold(TrackId, bool),
    /// Arm or disarm the MIDI tracks inside a group track.
    ArmGroup(TrackId, bool),
    /// Send the output of a track to the master (`None`) or a track.
    Output(TrackId, Option<TrackId>),
    /// Set or remove the audio input of a track.
    Input(TrackId, Option<sounder_model::AudioInput>),
    /// Take the master output as the input of an audio track, or stop it.
    Resample(TrackId, bool),
    /// Set or remove the side-chain input of a device.
    Sidechain(sounder_engine::DeviceId, Option<sounder_model::Sidechain>),
    /// Set the track delay in milliseconds.
    Delay(TrackId, f32),
    /// Assign a track to a side of the crossfader.
    Crossfade(TrackId, sounder_model::Crossfade),
    /// Move the crossfader.
    Crossfader(f32),
    /// Render a track into audio.
    Render(TrackId, crate::controller::RenderMode),
    /// Render a time range of tracks into audio.
    BounceRange(Vec<TrackId>, crate::controller::RangeBounce),
    /// Put the original track back in place of a frozen track.
    Unfreeze(TrackId),
}

impl RoutingAction {
    /// Do the change in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Group(track) => controller.group_tracks(&[track]).map(|_| ()),
            Self::Ungroup(group) => controller.ungroup(group),
            Self::Fold(group, folded) => controller.set_folded(group, folded),
            Self::ArmGroup(group, armed) => controller.arm_group(group, armed),
            Self::Output(track, output) => controller.set_track_output(track, output),
            Self::Input(track, input) => controller.set_audio_input(track, input),
            Self::Resample(track, on) => controller.set_resample(track, on),
            Self::Sidechain(device, sidechain) => controller.set_sidechain(device, sidechain),
            Self::Delay(track, ms) => controller.set_track_delay(track, ms),
            Self::Crossfade(track, side) => controller.set_crossfade(track, side),
            Self::Crossfader(position) => {
                controller.set_crossfader(position);
                Ok(())
            }
            Self::Render(track, mode) => controller.render_track(track, mode),
            Self::BounceRange(tracks, bounce) => {
                controller.bounce_range(&tracks, bounce).map(|_| ())
            }
            Self::Unfreeze(track) => controller.unfreeze(track),
        }
    }
}
