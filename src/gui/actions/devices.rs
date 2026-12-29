//! The changes of the effect devices.

use std::path::PathBuf;

use sounder_engine::{ChannelTarget, DeviceId};
use sounder_model::{ChainRef, Project};

use crate::controller::{Controller, DeviceChoice};

/// A change of an effect device or of its place in a chain.
#[derive(Debug, Clone, PartialEq)]
pub enum DeviceAction {
    /// Insert an effect device at a position (from 0) in the chain of a channel, or at the end (`None`).
    Insert(ChannelTarget, Option<usize>, DeviceChoice),
    /// Put a new effect device in the place of a device.
    Replace(DeviceId, DeviceChoice),
    /// Remove an effect device.
    Remove(DeviceId),
    /// Move an effect device to a position (from 0) in its chain.
    Move(DeviceId, usize),
    /// Move a device, or a copy of it (`copy`), to a position in any chain: a
    /// channel, a rack chain or a pad chain (`None`: the end). The position is
    /// the index before the move.
    MoveToChain {
        /// The device.
        device: DeviceId,
        /// The chain of the new place.
        chain: ChainRef,
        /// The position in the chain, or `None` for the end.
        position: Option<usize>,
        /// Tells if a copy goes to the new place and the device stays.
        copy: bool,
    },
    /// Put a copy of a device directly after it.
    Duplicate(DeviceId),
    /// Copy a device for a paste.
    Copy(DeviceId),
    /// Copy a device for a paste and remove it.
    Cut(DeviceId),
    /// Insert the copied device into the chain of a channel at a position (`None`: the end).
    Paste(ChannelTarget, Option<usize>),
    /// Turn the bypass of an effect device on or off.
    Bypass(DeviceId, bool),
    /// Set a parameter of an effect device (device, parameter index, value).
    Param(DeviceId, usize, f32),
    /// Set more than one parameter of an effect device in one undo step (parameter index, value).
    Params(DeviceId, Vec<(usize, f32)>),
    /// Set parameters of an effect device in an undo step of its own with this label.
    Edit(DeviceId, &'static str, Vec<(usize, f32)>),
    /// Set parameters of an effect device while the user draws over them: the whole drag is one
    /// undo step with this label, also if each step changes other parameters.
    Draw(DeviceId, &'static str, Vec<(usize, f32)>),
    /// Set parameters of a device that a drag with a number draws one after the other (see
    /// [`Controller::draw_device_params`]).
    DrawStroke(DeviceId, u64, Vec<(usize, f32)>),
    /// Add a point to an EQ at a frequency in Hz and a gain in dB.
    AddEqPoint(DeviceId, f32, f32),
    /// Split the band of a distortion at a frequency in Hz.
    SplitBand(DeviceId, f32),
    /// Remove a band (from 0) of a distortion.
    RemoveBand(DeviceId, usize),
    /// Copy the values of a band (from 0) of a distortion to its other bands.
    CopyBand(DeviceId, usize),
    /// Set the impulse file of a convolution reverb, or its factory space (`None`).
    Impulse(DeviceId, Option<PathBuf>),
    /// Show a box of the device panel collapsed (`true`) or open.
    SetCollapsed(sounder_model::CollapsedBox, bool),
}

impl DeviceAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Impulse(device, file) => controller.set_impulse(device, file)?,
            Self::Insert(target, position, choice) => {
                controller.insert_device(target, position, &choice)?;
            }
            Self::Replace(id, choice) => {
                controller.replace_device(id, &choice)?;
            }
            Self::Remove(id) => controller.remove_device(id)?,
            Self::Move(id, position) => controller.move_device(id, position)?,
            Self::MoveToChain {
                device,
                chain,
                position,
                copy,
            } => {
                controller.move_device_to_chain(device, chain, position, copy)?;
            }
            Self::Duplicate(id) => {
                controller.duplicate_device(id)?;
            }
            Self::Copy(id) => controller.copy_device(id)?,
            Self::Cut(id) => {
                controller.cut_device(id)?;
            }
            Self::Paste(target, position) => {
                controller.paste_device(target, position)?;
            }
            Self::Bypass(id, bypass) => controller.set_device_bypass(id, bypass)?,
            Self::Param(id, index, value) => {
                controller.set_device_param(id, index, value)?;
            }
            // A handle that waits for the next step of its values makes no undo step.
            Self::Params(id, changes) if has_values(controller, id, &changes) => {}
            Self::Params(id, changes) => controller.set_device_params(id, &changes)?,
            Self::DrawStroke(id, stroke, changes) => {
                controller.draw_device_params(id, stroke, &changes)?;
            }
            Self::Edit(id, label, changes) => controller.edit_device(id, label, &changes)?,
            Self::Draw(id, label, changes) => controller.draw_device(id, label, &changes)?,
            Self::AddEqPoint(id, hz, gain) => {
                controller.add_eq_point(id, hz, gain)?;
            }
            Self::SplitBand(id, hz) => {
                controller.split_distortion_band(id, hz)?;
            }
            Self::RemoveBand(id, band) => controller.remove_distortion_band(id, band)?,
            Self::CopyBand(id, band) => controller.copy_distortion_band(id, band)?,
            Self::SetCollapsed(key, collapsed) => controller.set_collapsed(key, collapsed),
        }
        Ok(())
    }

    /// Tell if a new plugin can come with this action.
    pub(super) fn adds_plugin(&self) -> bool {
        matches!(self, Self::Insert(..) | Self::Replace(..))
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Remove(id) => Some(format!("{} deleted.", project.device(*id)?.name())),
            _ => None,
        }
    }
}

/// Tell if device `id` has all values of `changes` now.
fn has_values(controller: &Controller, id: DeviceId, changes: &[(usize, f32)]) -> bool {
    controller.device_param_values(id).is_some_and(|values| {
        changes
            .iter()
            .all(|(index, value)| values.get(*index) == Some(value))
    })
}
