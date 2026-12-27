//! The new chain takes the state of the old chain.

use sounder_model::DeviceKind;

use super::DeviceChain;
use super::node::Processor;

impl DeviceChain {
    /// Continue the state of the same devices in `old`.
    ///
    /// A device with the same ID and kind moves from `old` to this chain with
    /// its state (filter memory, delay lines, reverb tail), and gets the
    /// parameter values of this chain. Does not allocate: the instances swap,
    /// and the UI thread frees `old`.
    pub(crate) fn take_state_from(&mut self, old: &mut DeviceChain) {
        for node in &mut self.nodes {
            let Some(previous) = old
                .nodes
                .iter_mut()
                .find(|n| n.id == node.id && n.kind == node.kind)
            else {
                continue;
            };
            if let (Processor::Rack(rack), Processor::Rack(old_rack)) =
                (&mut node.device, &mut previous.device)
            {
                // A rack keeps its structure from the new model: the chains continue their state.
                rack.take_state_from(old_rack);
                if node.dry.frames() == previous.dry.frames() {
                    node.dry.copy_state_from(&previous.dry);
                }
                node.active = crate::mixer::continued(previous.active, node.active.target());
                node.meter = previous.meter;
                continue;
            }
            // A device with a new latency (a new lookahead) starts new.
            // A new plugin instance must not get the old instance. A convolution
            // reverb goes on and takes the new impulse.
            let (new, running) = (node.device.device(), previous.device.device());
            if running.latency() != new.latency()
                || node.kind != DeviceKind::Convolution
                    && running.instance_key() != new.instance_key()
            {
                continue;
            }
            node.continue_from(previous);
        }
    }

    /// Move running plugins from `old` into the stand-ins of this chain.
    ///
    /// A plugin can move to another place in the graph and keep its device
    /// ID, for example into a new rack. [`Self::take_state_from`] matches
    /// only the places, so the stand-in stays. This pass matches the plugin
    /// instance over all devices of both chains and their racks. Does not
    /// allocate.
    pub(crate) fn take_plugins_from(&mut self, old: &mut DeviceChain) {
        self.for_each_node(&mut |node| {
            let device = node.device.device();
            if !device.is_stand_in() {
                return;
            }
            let (key, latency) = (device.instance_key(), device.latency());
            old.for_each_node(&mut |previous| {
                let running = previous.device.device();
                if node.device.device().is_stand_in()
                    && !running.is_stand_in()
                    && running.instance_key() == key
                    && running.latency() == latency
                {
                    node.continue_from(previous);
                }
            });
        });
    }
}
