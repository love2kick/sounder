//! The device chains of the render graph.
//!
//! A chain processes the devices of one channel in order. Each device has a
//! bypass crossfade: a bypass change fades between the device output and the
//! input in 10 ms, so it has no click. A bypassed device continues to process
//! its input: its tail (reverb, delay) continues when it comes back. The dry
//! path of each device has the same delay as the device, so a bypass does not
//! move the signal in time, and the latency of the chain stays the same.
//!
//! The chain processes a block one device after the other, and measures the
//! time of each device with one clock read for each device and block. Each
//! device keeps its output peak, its gain reduction and its time for the
//! meters. One device can also send its output to the spectrum display.

use sounder_dsp::{DelayLine, SmoothedValue, TransportInfo};
use sounder_model::{DeviceId, DeviceModel};

use crate::modulation::ModOutput;
use crate::plugins::PluginProvider;
use create::{create_processor, full_params};
use node::{DeviceNode, Processor};

mod create;
mod node;
mod params;
mod process;
mod reports;
mod side_inputs;
mod specs;
mod take_state;

pub(crate) use node::DeviceMeter;
pub use specs::{IdleParam, device_latency, device_params, idle_param, param_changes_latency};

/// The length of a bypass crossfade in seconds.
const BYPASS_FADE_SECONDS: f32 = 0.01;

/// The number of ticks in one quarter note, for the tempo from the samples per tick.
const TICKS_PER_QUARTER: f64 = sounder_core::time::TICKS_PER_QUARTER as f64;

/// The device chain of one channel.
#[derive(Default)]
pub(crate) struct DeviceChain {
    nodes: Vec<DeviceNode>,
    latency: u32,
    /// The next frame of the side-chain buffers in the current block.
    side_position: usize,
}

impl DeviceChain {
    /// Make the chain for the devices `models` at a sample rate in Hz. Call this in the UI thread.
    ///
    /// `plugins` makes the instances of plugin devices. The MIDI effects are not in the chain.
    pub(crate) fn new(
        models: &[DeviceModel],
        sample_rate: u32,
        plugins: &mut dyn PluginProvider,
    ) -> Self {
        let rate = sample_rate as f32;
        let fade = SmoothedValue::ramp_samples_for(BYPASS_FADE_SECONDS, rate);
        let nodes: Vec<DeviceNode> = models
            .iter()
            .filter(|model| !model.kind.is_midi())
            .map(|model| {
                let device = create_processor(model, sample_rate, plugins);
                DeviceNode {
                    id: model.id,
                    kind: model.kind,
                    params: full_params(model),
                    dry: DelayLine::new(device.device().latency() as usize),
                    device,
                    active: SmoothedValue::new(if model.bypass { 0.0 } else { 1.0 }, fade),
                    meter: DeviceMeter::default(),
                    scope: None,
                    trace: None,
                    sidechain: model.sidechain.filter(|_| model.kind.takes_sidechain()),
                    side: None,
                    lead: 0,
                }
            })
            .collect();
        let latency = nodes.iter().map(|n| n.device.device().latency()).sum();
        Self {
            nodes,
            latency,
            side_position: 0,
        }
    }

    /// The latency of the chain in frames: the sum of the device latencies.
    pub(crate) fn latency(&self) -> u32 {
        self.latency
    }

    /// Tell if the chain has a plugin instance.
    pub(crate) fn has_plugin(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.device.device().is_plugin())
    }

    /// Tell if a device of the chain must run on the audio thread (see
    /// [`Device::needs_audio_thread`](sounder_dsp::Device::needs_audio_thread)).
    pub(crate) fn needs_audio_thread(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.device.device().needs_audio_thread())
    }

    /// Tell if the chain can skip blocks of silence: no plugin, no rack, no
    /// meter that measures the silence and no scope or history that shows it.
    pub(crate) fn can_sleep(&self) -> bool {
        self.nodes.iter().all(|node| match &node.device {
            Processor::Device(device) => {
                !device.is_plugin()
                    && device.loudness().is_none()
                    && node.scope.is_none()
                    && node.trace.is_none()
                    && !device.has_echo()
            }
            Processor::Rack(_) => false,
        })
    }

    /// Tell if each device of the chain is at rest (see [`Device::at_rest`](sounder_dsp::Device::at_rest)):
    /// a skip of silent blocks while the song plays changes no sound.
    pub(crate) fn at_rest(&self) -> bool {
        self.nodes.iter().all(|node| match &node.device {
            Processor::Device(device) => device.at_rest(),
            Processor::Rack(_) => false,
        })
    }

    /// Call `f` for each device that is not a rack, also in the chains of the racks.
    fn for_each_node(&mut self, f: &mut dyn FnMut(&mut DeviceNode)) {
        for node in &mut self.nodes {
            match &mut node.device {
                Processor::Rack(rack) => {
                    for chain in rack.device_chains_mut() {
                        chain.for_each_node(f);
                    }
                }
                Processor::Device(_) => f(node),
            }
        }
    }

    /// End the processing of all devices (see [`Device::stop_processing`](sounder_dsp::Device::stop_processing)).
    pub(crate) fn stop_processing(&mut self) {
        for node in &mut self.nodes {
            node.device.device_mut().stop_processing();
        }
    }

    /// Tell all devices the tempo from the samples per tick of the transport.
    pub(crate) fn set_tempo(&mut self, samples_per_tick: f64, sample_rate: f64) {
        self.set_bpm(sample_rate * 60.0 / (samples_per_tick * TICKS_PER_QUARTER));
    }

    /// Tell all devices the tempo in beats per minute.
    pub(crate) fn set_bpm(&mut self, bpm: f64) {
        for node in &mut self.nodes {
            node.device.device_mut().set_tempo(bpm);
        }
    }

    /// Tell all devices the transport.
    pub(crate) fn set_transport(&mut self, transport: &TransportInfo) {
        for node in &mut self.nodes {
            node.device.device_mut().set_transport(transport);
        }
    }

    /// Tell the devices that a note of the track starts `frames` frames after the first frame of
    /// the next [`DeviceChain::process_block`]. A modulator that is off does not run, so it takes
    /// no notes. A modulator in a rack moves nothing.
    pub(crate) fn note_start(&mut self, frames: usize) {
        for node in &mut self.nodes {
            if let Processor::Device(device) = &mut node.device
                && node.kind.is_modulator()
                && (node.active.current() > 0.0 || node.active.is_moving())
            {
                device.note_start(frames);
            }
        }
    }

    /// Tell all devices how many frames the transport of
    /// [`DeviceChain::set_transport`] is ahead of the input of the chain. Each
    /// device gets this less the latency of the devices before it.
    pub(crate) fn set_transport_lead(&mut self, mut frames: i64) {
        for node in &mut self.nodes {
            node.lead = frames;
            let device = node.device.device_mut();
            device.set_transport_lead(frames);
            frames -= i64::from(device.latency());
        }
    }

    /// Give the output of the modulator `id` at the top level of the chain, or
    /// `None` if the chain has no such modulator. The bypass fades it out.
    pub(crate) fn modulation(&self, id: DeviceId) -> Option<ModOutput> {
        let node = self.nodes.iter().find(|n| n.id == id)?;
        let device = node.device.device();
        Some(ModOutput {
            value: device.modulation()?,
            is_bipolar: device.modulation_is_bipolar(),
            active: node.active.current(),
        })
    }

    /// Tell if a modulator at the top level of the chain runs: it is on, or it
    /// still fades out.
    pub(crate) fn has_running_modulator(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.kind.is_modulator() && !node.is_idle_modulator())
    }

    /// Tell if the chain has the device, also in a rack.
    pub(crate) fn has_device(&self, id: DeviceId) -> bool {
        self.nodes.iter().any(|n| {
            n.id == id || matches!(&n.device, Processor::Rack(rack) if rack.has_device(id))
        })
    }
}

#[cfg(test)]
mod tests;
