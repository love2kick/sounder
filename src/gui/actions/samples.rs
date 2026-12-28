//! The changes of the samplers and the drum machines.

use std::path::PathBuf;

use sounder_engine::TrackId;

use crate::controller::Controller;

/// A change of a sampler or of a drum machine.
#[derive(Debug, Clone, PartialEq)]
pub enum SampleAction {
    /// Load a sample into the sampler of a track (index 0) or into a drum pad.
    Load(PathBuf, TrackId, usize),
    /// Map the audio files of a folder to the zones of the sampler of a track.
    LoadFolder(TrackId, PathBuf),
    /// Remove the sample of a sampler (index 0) or of a drum pad.
    Clear(TrackId, usize),
    /// Set the zones of the sampler of a track (an empty list: one sample on all keys).
    Zones(TrackId, Vec<sounder_model::SampleZone>),
    /// Set the warp of the first sample of the sampler of a track, or turn it off.
    Warp(TrackId, Option<sounder_model::SampleWarp>),
    /// Turn the warp of the first sample of the sampler of a track on with its tempo.
    WarpOn(TrackId),
    /// Play a drum pad (track, pad, velocity), or end it (velocity 0).
    PreviewPad(TrackId, usize, u8),
    /// Let the person hear a new step (track, pad, velocity). It is silent while the transport runs.
    HearStep(TrackId, usize, u8),
    /// Turn the mute of a drum pad (track, pad) on or off.
    PadMute(TrackId, usize, bool),
    /// Turn the solo of a drum pad (track, pad) on or off.
    PadSolo(TrackId, usize, bool),
    /// Turn off all mutes and solos of the pads of a drum machine.
    ClearPadMutes(TrackId),
    /// Copy a drum pad (track, pad) onto another drum pad (track, pad).
    CopyPad((TrackId, usize), (TrackId, usize)),
    /// Turn the note repeat of a track on with a step length in ticks, or off (`None`).
    NoteRepeat(TrackId, Option<f64>),
    /// Load a drum kit file into the drum machine of a track.
    LoadKit(PathBuf, TrackId),
    /// Save the drum machine of a track as a kit file.
    SaveKit(PathBuf, TrackId),
}

impl SampleAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Load(path, track, index) => controller.load_sample(track, index, path)?,
            Self::LoadFolder(track, folder) => {
                controller.load_sample_folder(track, &folder)?;
            }
            Self::Zones(track, zones) => controller.set_sample_zones(track, zones)?,
            Self::Clear(track, index) => controller.clear_sample(track, index)?,
            Self::PreviewPad(track, pad, velocity) => controller.preview_pad(track, pad, velocity),
            Self::HearStep(track, pad, velocity) => controller.hear_step(track, pad, velocity),
            Self::NoteRepeat(track, rate) => controller.set_note_repeat(track, rate)?,
            Self::PadMute(track, pad, on) => controller.set_pad_mute(track, pad, on)?,
            Self::PadSolo(track, pad, on) => controller.set_pad_solo(track, pad, on)?,
            Self::ClearPadMutes(track) => controller.clear_pad_mutes(track)?,
            Self::CopyPad(from, to) => controller.copy_pad(from, to)?,
            Self::LoadKit(path, track) => controller.load_kit(track, &path)?,
            Self::SaveKit(path, track) => controller.save_kit(track, &path)?,
            Self::Warp(track, warp) => controller.set_sample_warp(track, 0, warp)?,
            Self::WarpOn(track) => {
                controller.turn_sample_warp_on(track, 0)?;
            }
        }
        Ok(())
    }
}
