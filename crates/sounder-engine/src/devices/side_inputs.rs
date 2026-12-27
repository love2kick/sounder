//! The side-chain inputs of the devices of a chain.

use sounder_dsp::DelayLine;
use sounder_model::{Sidechain, Tap};

use super::DeviceChain;
use super::node::{Processor, SideInput};

impl DeviceChain {
    /// Give the side-chain sources of the devices, also of the devices in
    /// the chains of audio racks: the path of the device (see
    /// [`DeviceChain::connect_sidechain`]), the source and the latency of the
    /// chain before the device.
    pub(crate) fn sidechains(&self) -> Vec<(Vec<usize>, Sidechain, u32)> {
        let mut found = Vec::new();
        self.collect_sidechains(&mut Vec::new(), 0, &mut found);
        found
    }

    /// Add the side-chain sources of this chain to `found`. `path` is the
    /// path of the chain, `before` the latency before its first device.
    fn collect_sidechains(
        &self,
        path: &mut Vec<usize>,
        mut before: u32,
        found: &mut Vec<(Vec<usize>, Sidechain, u32)>,
    ) {
        for (index, node) in self.nodes.iter().enumerate() {
            path.push(index);
            if let Some(sidechain) = node.sidechain {
                found.push((path.clone(), sidechain, before));
            }
            if let Processor::Rack(rack) = &node.device {
                for (chain, devices) in rack.chain_devices().enumerate() {
                    path.push(chain);
                    devices.collect_sidechains(path, before, found);
                    path.pop();
                }
            }
            path.pop();
            before += node.device.device().latency();
        }
    }

    /// Connect the side-chain input of the device at `path` to the track at
    /// graph index `source`, with a delay in frames. The path is the device
    /// index in this chain, then for each audio rack on the way the chain
    /// index and the device index in that chain. Call this in the UI thread:
    /// it allocates.
    pub(crate) fn connect_sidechain(
        &mut self,
        path: &[usize],
        source: usize,
        tap: Tap,
        delay: u32,
    ) {
        let Some((&index, rest)) = path.split_first() else {
            return;
        };
        let Some(node) = self.nodes.get_mut(index) else {
            return;
        };
        match (rest.split_first(), &mut node.device) {
            (None, _) => {
                node.side = Some(SideInput {
                    source,
                    tap,
                    delay: DelayLine::new(delay as usize),
                    buffer: vec![(0.0, 0.0); crate::graph::MAX_BLOCK].into_boxed_slice(),
                });
            }
            (Some((&chain, rest)), Processor::Rack(rack)) => {
                if let Some(devices) = rack.chain_devices_mut().nth(chain) {
                    devices.connect_sidechain(rest, source, tap, delay);
                }
            }
            _ => {}
        }
    }

    /// Tell if a device of the chain, or of a rack in it, has a connected side-chain input.
    pub(crate) fn has_side_inputs(&self) -> bool {
        self.nodes.iter().any(|n| {
            n.side.is_some()
                || matches!(&n.device, Processor::Rack(rack)
                    if rack.chain_devices().any(DeviceChain::has_side_inputs))
        })
    }

    /// Fill the side-chain buffers of a new block with `read`, which gives
    /// the source frames of a track index and a tap. The chains of the racks
    /// in this chain get their buffers too.
    pub(crate) fn fill_side_inputs<'a>(
        &mut self,
        frames: usize,
        read: &dyn Fn(usize, Tap) -> &'a [(f32, f32)],
    ) {
        self.side_position = 0;
        for node in &mut self.nodes {
            if let Some(side) = node.side.as_mut() {
                let source = read(side.source, side.tap);
                for (frame, out) in side.buffer[..frames].iter_mut().enumerate() {
                    let (left, right) = source.get(frame).copied().unwrap_or_default();
                    *out = side.delay.process(left, right);
                }
            }
            if let Processor::Rack(rack) = &mut node.device {
                for devices in rack.chain_devices_mut() {
                    if devices.has_side_inputs() {
                        devices.fill_side_inputs(frames, read);
                    }
                }
            }
        }
    }
}
