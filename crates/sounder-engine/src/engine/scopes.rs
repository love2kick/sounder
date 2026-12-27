//! The displays that the graph fills: the spectrum, the traces and the instrument scope.

use rtrb::Producer;

use super::Engine;

impl Engine {
    /// Give the spectrum queue to the device of the spectrum display, or keep it.
    pub(super) fn place_scope(&mut self, scope: Producer<[f32; 2]>) {
        self.scope = match self.scope_device {
            Some(device) => self.graph.set_scope(device, scope).err(),
            None => Some(scope),
        };
    }

    /// Tell if the engine sends the history of a device.
    pub(super) fn is_tracing(&self) -> bool {
        self.traced.iter().any(Option::is_some)
    }

    /// Give the instrument scope queue to the instrument of the scope track, or keep it.
    pub(super) fn place_instrument_scope(&mut self, scope: Producer<f32>) {
        self.instrument_scope = match self.scope_track {
            Some(track) => self.graph.set_instrument_scope(track, scope).err(),
            None => Some(scope),
        };
    }
}
