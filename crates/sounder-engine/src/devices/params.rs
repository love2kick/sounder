//! The changes of the parameters in a chain.

use sounder_model::DeviceId;

use super::DeviceChain;
use super::node::Processor;
use crate::rack::Rack;

impl DeviceChain {
    /// Change a parameter. Give `false` if the device is not in this chain.
    ///
    /// Also finds the devices in the racks of the chain.
    pub(crate) fn set_param(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return self
                .racks_mut()
                .any(|rack| rack.set_device_param(id, index, value));
        };
        if let Some(stored) = node.params.get_mut(index) {
            *stored = value;
        }
        node.device.device_mut().set_param(index, value);
        true
    }

    /// Store the value of a parameter that a plugin device changed itself,
    /// without a call of the device: [`DeviceChain::restore_param`] and the
    /// modulators use it. Give `false` if the device is not in this chain.
    pub(crate) fn note_param(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return self
                .racks_mut()
                .any(|rack| rack.note_device_param(id, index, value));
        };
        if let Some(stored) = node.params.get_mut(index) {
            *stored = value;
        }
        true
    }

    /// Give a device of a new graph a value that is not a parameter of the
    /// project, for example the solo of a band. The value is after the
    /// parameters, so the device keeps it when it takes the state of the old
    /// graph. Call this in the UI thread. Give `false` if the device is not in this chain.
    pub(crate) fn add_value(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return self
                .racks_mut()
                .any(|rack| rack.add_device_value(id, index, value));
        };
        if node.params.len() <= index {
            node.params.resize(index + 1, 0.0);
        }
        node.params[index] = value;
        node.device.device_mut().set_param(index, value);
        true
    }

    /// The racks in the chain.
    fn racks_mut(&mut self) -> impl Iterator<Item = &mut Rack> {
        self.nodes.iter_mut().filter_map(|n| n.device.rack_mut())
    }

    /// Set a parameter from automation. The value from the model stays stored,
    /// so [`DeviceChain::restore_param`] can bring it back.
    pub(crate) fn automate_param(&mut self, id: DeviceId, index: usize, value: f32) {
        match self.nodes.iter_mut().find(|n| n.id == id) {
            Some(node) => match &mut node.device {
                Processor::Rack(rack) => rack.automate_param(index, value),
                Processor::Device(device) => device.set_param(index, value),
            },
            None => {
                for rack in self.racks_mut() {
                    if rack.automate_device_param(id, index, Some(value)) {
                        return;
                    }
                }
            }
        }
    }

    /// Set a parameter back to its value from the model after automation.
    pub(crate) fn restore_param(&mut self, id: DeviceId, index: usize) {
        match self.nodes.iter_mut().find(|n| n.id == id) {
            Some(node) => match &mut node.device {
                Processor::Rack(rack) => rack.restore_param(index),
                Processor::Device(device) => {
                    if let Some(value) = node.params.get(index) {
                        device.set_param(index, *value);
                    }
                }
            },
            None => {
                for rack in self.racks_mut() {
                    if rack.automate_device_param(id, index, None) {
                        return;
                    }
                }
            }
        }
    }

    /// Turn the bypass of a device on or off. Give `false` if the device is not in this chain.
    pub(crate) fn set_bypass(&mut self, id: DeviceId, bypass: bool) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return self
                .racks_mut()
                .any(|rack| rack.set_device_bypass(id, bypass));
        };
        if !bypass && node.is_idle_modulator() {
            // An envelope follower must not start from the level of an old sound.
            node.device.device_mut().reset();
        }
        node.active.set_target(if bypass { 0.0 } else { 1.0 });
        true
    }

    /// Give the model value of parameter `index` of device `id`, also in a
    /// rack, or `None` if the chain does not have it.
    pub(crate) fn param(&self, id: DeviceId, index: usize) -> Option<f32> {
        match self.nodes.iter().find(|n| n.id == id) {
            Some(node) => node.params.get(index).copied(),
            None => self.nodes.iter().find_map(|n| match &n.device {
                Processor::Rack(rack) => rack.chain_devices().find_map(|c| c.param(id, index)),
                Processor::Device(_) => None,
            }),
        }
    }
}
