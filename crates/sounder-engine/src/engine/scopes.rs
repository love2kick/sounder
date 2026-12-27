//! The displays that the graph fills: the spectrum, the traces and the instrument scope.

use rtrb::Producer;
use sounder_model::{DeviceId, TrackId};

use super::Engine;
use crate::trace::TracedDevices;

impl Engine {
    /// Move the spectrum queue to `device`, or take it back with `None`.
    pub(super) fn set_scope_device(&mut self, device: Option<DeviceId>) {
        self.scope_device = device;
        if let Some(scope) = self.scope.take().or_else(|| self.graph.take_scope()) {
            self.place_scope(scope);
        }
    }

    /// Send the history of these devices.
    pub(super) fn set_traced(&mut self, devices: TracedDevices) {
        self.traced = devices;
        self.graph.set_traced(&devices, self.sample_rate as f32);
    }

    /// Move the instrument scope queue to `track`, or take it back with `None`.
    pub(super) fn set_scope_track(&mut self, track: Option<TrackId>) {
        self.scope_track = track;
        if let Some(scope) = self
            .instrument_scope
            .take()
            .or_else(|| self.graph.take_instrument_scope())
        {
            self.place_instrument_scope(scope);
        }
    }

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
