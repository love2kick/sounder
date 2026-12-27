//! What a chain gives to the window: meters, traces and the scope.

use rtrb::Producer;
use sounder_dsp::TracePoint;
use sounder_model::DeviceId;

use super::DeviceChain;
use super::node::DeviceMeter;
use crate::rack::Rack;
use crate::trace::TracedDevices;

impl DeviceChain {
    /// Give the meter values of each device (also of the devices in racks) to
    /// `report` and start a new meter interval.
    pub(crate) fn take_meters(&mut self, mut report: impl FnMut(DeviceId, DeviceMeter)) {
        self.take_meters_dyn(&mut report);
    }

    fn take_meters_dyn(&mut self, report: &mut dyn FnMut(DeviceId, DeviceMeter)) {
        for node in &mut self.nodes {
            report(node.id, std::mem::take(&mut node.meter));
            if let Some(rack) = node.device.rack_mut() {
                rack.take_meters(report);
            }
        }
    }

    /// Trace the devices of `traced` and no other one, also in the racks.
    /// `rate` is the sample rate in Hz. Does not allocate.
    pub(crate) fn set_traced(&mut self, traced: &TracedDevices, rate: f32) {
        self.for_each_node(&mut |node| node.set_traced(traced.contains(&Some(node.id)), rate));
    }

    /// Give the points of the traced devices to `report`.
    pub(crate) fn take_traces(&mut self, report: &mut dyn FnMut(DeviceId, TracePoint)) {
        self.for_each_node(&mut |node| {
            if let Some(trace) = &mut node.trace {
                trace.take(|point| report(node.id, point));
            }
        });
    }

    /// Send the output of device `id`, also in a rack, to the spectrum queue `scope`.
    ///
    /// # Errors
    ///
    /// Gives the queue back if the device is not in this chain.
    pub(crate) fn set_scope(
        &mut self,
        id: DeviceId,
        scope: Producer<[f32; 2]>,
    ) -> Result<(), Producer<[f32; 2]>> {
        match self.nodes.iter_mut().find(|n| n.id == id) {
            Some(node) => {
                node.scope = Some(scope);
                Ok(())
            }
            None => {
                let racks = self.nodes.iter_mut().filter_map(|n| n.device.rack_mut());
                (racks.flat_map(Rack::chain_devices_mut))
                    .try_fold(scope, |scope, chain| {
                        match chain.set_scope(id, scope) {
                            // The error stops the search: the queue has its place.
                            Ok(()) => Err(()),
                            Err(scope) => Ok(scope),
                        }
                    })
                    .map_or(Ok(()), Err)
            }
        }
    }

    /// Take the spectrum queue back from the device that has it.
    pub(crate) fn take_scope(&mut self) -> Option<Producer<[f32; 2]>> {
        self.nodes.iter_mut().find_map(|n| {
            let scope = n.scope.take();
            scope.or_else(|| {
                let mut chains = n.device.rack_mut()?.chain_devices_mut();
                chains.find_map(DeviceChain::take_scope)
            })
        })
    }

    /// Start the loudness values of device `id` again, also in a rack.
    pub(crate) fn reset_loudness(&mut self, id: DeviceId) {
        self.for_each_node(&mut |node| {
            if node.id == id {
                node.device.device_mut().reset_loudness();
            }
        });
    }
}
