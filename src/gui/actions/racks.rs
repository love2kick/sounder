//! The changes of the racks.

use std::path::PathBuf;

use sounder_engine::{DeviceId, TrackId};
use sounder_model::{ChainRef, InstrumentKind, MacroTarget, RackOwner};

use crate::controller::{ChainChange, Controller, DeviceChoice};

/// A change of a rack: its chains and its macros.
#[derive(Debug, Clone, PartialEq)]
pub enum RackAction {
    /// Put a device into a new rack at its place.
    Group(DeviceId),
    /// Add a chain to a rack.
    AddChain(RackOwner),
    /// Remove a chain of a rack (chain index).
    RemoveChain(RackOwner, usize),
    /// Change a setting of a rack chain (chain index).
    ChangeChain(RackOwner, usize, ChainChange),
    /// Insert a device into a chain of a rack or a drum pad (chain, position or `None` for the end).
    InsertDevice(ChainRef, Option<usize>, DeviceChoice),
    /// Put an instrument into a chain of an instrument rack, or remove it (track, chain index).
    ChainInstrument(TrackId, usize, Option<InstrumentKind>),
    /// Change a parameter of the instrument of a rack chain (track, chain, parameter, value).
    ChainInstrumentParam(TrackId, usize, usize, f32),
    /// Put an instrument plugin into a chain of an instrument rack (track, chain index, plugin ID).
    ChainPlugin(TrackId, usize, String),
    /// Change a parameter of a plugin chain instrument (plugin ID, parameter, value).
    ChainPluginParam(DeviceId, usize, f32),
    /// Load an audio file into the sampler of a rack chain (track, chain index, file).
    ChainSample(TrackId, usize, PathBuf),
    /// Connect a macro of a rack to a parameter (macro index, target).
    MapMacro(RackOwner, usize, MacroTarget),
    /// Remove a macro mapping (index in the mapping list).
    UnmapMacro(RackOwner, usize),
    /// Give a rack macro a name (an empty name gives the default name).
    RenameMacro(RackOwner, usize, String),
    /// Change the range of a macro mapping (index in the mapping list, min, max).
    MacroRange(RackOwner, usize, f32, f32),
}

impl RackAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::InsertDevice(chain, position, choice) => {
                controller.insert_chain_device(chain, position, &choice)?;
            }
            Self::Group(id) => {
                controller.group_into_rack(id)?;
            }
            Self::AddChain(owner) => {
                controller.add_rack_chain(owner)?;
            }
            Self::RemoveChain(owner, index) => controller.remove_rack_chain(owner, index)?,
            Self::ChangeChain(owner, index, change) => {
                controller.change_rack_chain(owner, index, change)?;
            }
            Self::ChainInstrument(track, index, kind) => {
                controller.set_chain_instrument(track, index, kind)?;
            }
            Self::ChainInstrumentParam(track, chain, index, value) => {
                controller.set_chain_instrument_param(track, chain, index, value)?;
            }
            Self::ChainPlugin(track, chain, plugin) => {
                controller.set_chain_plugin(track, chain, &plugin)?;
            }
            Self::ChainPluginParam(id, index, value) => {
                controller.set_chain_plugin_param(id, index, value)?;
            }
            Self::ChainSample(track, chain, path) => {
                controller.load_chain_sample(track, chain, path)?;
            }
            Self::MapMacro(owner, index, target) => controller.map_macro(owner, index, target)?,
            Self::UnmapMacro(owner, map) => controller.unmap_macro(owner, map)?,
            Self::RenameMacro(owner, index, name) => {
                controller.rename_macro(owner, index, &name)?
            }
            Self::MacroRange(owner, map, min, max) => {
                controller.set_macro_range(owner, map, min, max)?;
            }
        }
        Ok(())
    }

    /// Tell if a new plugin can come with this action.
    pub(super) fn adds_plugin(&self) -> bool {
        matches!(self, Self::InsertDevice(..) | Self::ChainPlugin(..))
    }
}
