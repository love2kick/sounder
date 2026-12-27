//! The modulators of the channels in the render graph: which channels they move
//! now, and the change of a route without a new graph.

use sounder_model::{DeviceId, ModulationTarget};

use super::{RenderGraph, ReturnNode, TrackNode};
use crate::devices::DeviceChain;
use crate::modulation::ModNode;

/// Tell if the modulators in `devices` move a parameter of `mods` now, or if a
/// parameter still waits for its value without modulation: the fade of a modulator can
/// end after the last automation read of a block.
fn moves(mods: &[ModNode], devices: &DeviceChain) -> bool {
    !mods.is_empty() && (devices.has_running_modulator() || !mods.iter().all(ModNode::is_at_rest))
}

impl TrackNode {
    /// Tell if a modulator moves a parameter of the track now. Modulators that are
    /// off cost no automation reads.
    pub(super) fn is_modulated(&self) -> bool {
        moves(&self.lanes.mods, &self.devices)
    }
}

impl ReturnNode {
    /// Tell if a modulator moves a parameter of the return track now.
    pub(super) fn is_modulated(&self) -> bool {
        moves(&self.mods, &self.devices)
    }
}

impl RenderGraph {
    /// Tell if a modulator moves a parameter of the master now.
    pub(super) fn master_is_modulated(&self) -> bool {
        moves(&self.master_mods, &self.master_devices)
    }

    /// Set the amount and the polarity of a target of the modulator `device`. Give
    /// `false` if the graph does not have the target: it needs a new graph then.
    /// Does not allocate.
    pub(crate) fn set_modulation(&mut self, device: DeviceId, route: &ModulationTarget) -> bool {
        let tracks = self.tracks.iter_mut().flat_map(|t| t.lanes.mods.iter_mut());
        let returns = self.returns.iter_mut().flat_map(|r| r.mods.iter_mut());
        let mut nodes = tracks.chain(returns).chain(self.master_mods.iter_mut());
        nodes.any(|node| node.set_route(device, route))
    }
}
