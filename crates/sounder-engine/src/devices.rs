//! The device chains of the render graph.
//!
//! A chain processes the devices of one channel in order. Each device has a
//! bypass crossfade: a bypass change fades between the device output and the
//! input in 10 ms, so it has no click. A bypassed device continues to process
//! its input: its tail (reverb, delay) continues when it comes back. The dry
//! path of each device has the same delay as the device, so a bypass does not
//! move the signal in time, and the latency of the chain stays the same.

use sounder_dsp::effects::{compressor, echo, eq, filter, reverb, utility};
use sounder_dsp::{
    Compressor, DelayLine, Device, Echo, Eq, FilterEffect, ParamInfo, Reverb, SmoothedValue,
    TransportInfo, Utility,
};
use sounder_model::{DeviceId, DeviceKind, DeviceModel};

use crate::plugins::PluginProvider;

/// The length of a bypass crossfade in seconds.
const BYPASS_FADE_SECONDS: f32 = 0.01;

/// The number of ticks in one quarter note, for the tempo from the samples per tick.
const TICKS_PER_QUARTER: f64 = sounder_core::time::TICKS_PER_QUARTER as f64;

/// Give the parameter list of a device kind.
pub fn device_params(kind: DeviceKind) -> &'static [ParamInfo] {
    match kind {
        DeviceKind::Eq => &eq::PARAMS,
        DeviceKind::Compressor => &compressor::PARAMS,
        DeviceKind::Delay => &echo::PARAMS,
        DeviceKind::Reverb => &reverb::PARAMS,
        DeviceKind::Filter => &filter::PARAMS,
        DeviceKind::Utility => &utility::PARAMS,
        // The plugin has the list: see `crate::model_params`.
        DeviceKind::Plugin => &[],
        _ => crate::midi_fx::midi_effect_params(kind).unwrap_or_default(),
    }
}

/// Give the latency in frames of a device with the values `params` at a sample rate in Hz.
pub fn device_latency(kind: DeviceKind, params: &[f32], sample_rate: u32) -> u32 {
    match kind {
        DeviceKind::Compressor => compressor::latency(params, sample_rate as f32),
        _ => 0,
    }
}

/// Tell if a parameter changes the latency of the device. A change needs a new render graph.
pub fn param_changes_latency(kind: DeviceKind, index: usize) -> bool {
    kind == DeviceKind::Compressor && index == compressor::LOOKAHEAD
}

/// Make the processing instance of a device. Call this in the UI thread: it allocates.
fn create_device(
    model: &DeviceModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Box<dyn Device> {
    let rate = sample_rate as f32;
    let params = &model.params;
    match model.kind {
        DeviceKind::Plugin => plugins.effect(model, sample_rate),
        DeviceKind::Eq => Box::new(Eq::new(rate, params)),
        DeviceKind::Compressor => Box::new(Compressor::new(rate, params)),
        DeviceKind::Delay => Box::new(Echo::new(rate, params)),
        DeviceKind::Reverb => Box::new(Reverb::new(rate, params)),
        DeviceKind::Filter => Box::new(FilterEffect::new(rate, params)),
        DeviceKind::Utility => Box::new(Utility::new(rate, params)),
        // `DeviceChain::new` leaves the MIDI effects out: `MidiChain` has them.
        kind => unreachable!("{kind:?} is a MIDI effect"),
    }
}

/// One device of a chain.
struct DeviceNode {
    id: DeviceId,
    kind: DeviceKind,
    params: Vec<f32>,
    device: Box<dyn Device>,
    /// The part of the device output in the result: 1 is on, 0 is bypassed.
    active: SmoothedValue,
    /// The dry path, with the latency of the device.
    dry: DelayLine,
}

/// The device chain of one channel.
pub(crate) struct DeviceChain {
    nodes: Vec<DeviceNode>,
    latency: u32,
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
                let device = create_device(model, sample_rate, plugins);
                DeviceNode {
                    id: model.id,
                    kind: model.kind,
                    params: model.params.clone(),
                    dry: DelayLine::new(device.latency() as usize),
                    device,
                    active: SmoothedValue::new(if model.bypass { 0.0 } else { 1.0 }, fade),
                }
            })
            .collect();
        let latency = nodes.iter().map(|n| n.device.latency()).sum();
        Self { nodes, latency }
    }

    /// The latency of the chain in frames: the sum of the device latencies.
    pub(crate) fn latency(&self) -> u32 {
        self.latency
    }

    /// Tell if the chain has a plugin instance. A plugin runs only on the audio thread.
    pub(crate) fn has_plugin(&self) -> bool {
        self.nodes
            .iter()
            .any(|node| node.device.instance_key() != 0)
    }

    /// Process one frame through all devices.
    pub(crate) fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = (left, right);
        for node in &mut self.nodes {
            let wet = node.device.process(frame.0, frame.1);
            let dry = node.dry.process(frame.0, frame.1);
            let active = node.active.next_value();
            frame = (
                dry.0 + (wet.0 - dry.0) * active,
                dry.1 + (wet.1 - dry.1) * active,
            );
        }
        frame
    }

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
            // A device with a new latency (a new lookahead) starts new.
            // A new plugin instance must not get the old instance.
            if previous.device.latency() != node.device.latency()
                || previous.device.instance_key() != node.device.instance_key()
            {
                continue;
            }
            std::mem::swap(&mut node.device, &mut previous.device);
            for (index, value) in node.params.iter().enumerate() {
                node.device.set_param(index, *value);
            }
            node.dry.copy_state_from(&previous.dry);
            node.active = crate::mixer::continued(previous.active, node.active.target());
        }
    }

    /// Change a parameter. Give `false` if the device is not in this chain.
    pub(crate) fn set_param(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        if let Some(stored) = node.params.get_mut(index) {
            *stored = value;
        }
        node.device.set_param(index, value);
        true
    }

    /// Set a parameter from automation. The value from the model stays stored,
    /// so [`DeviceChain::restore_param`] can bring it back.
    pub(crate) fn automate_param(&mut self, id: DeviceId, index: usize, value: f32) {
        if let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) {
            node.device.set_param(index, value);
        }
    }

    /// Set a parameter back to its value from the model after automation.
    pub(crate) fn restore_param(&mut self, id: DeviceId, index: usize) {
        if let Some(node) = self.nodes.iter_mut().find(|n| n.id == id)
            && let Some(value) = node.params.get(index)
        {
            node.device.set_param(index, *value);
        }
    }

    /// Turn the bypass of a device on or off. Give `false` if the device is not in this chain.
    pub(crate) fn set_bypass(&mut self, id: DeviceId, bypass: bool) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        node.active.set_target(if bypass { 0.0 } else { 1.0 });
        true
    }

    /// Tell all devices the tempo from the samples per tick of the transport.
    pub(crate) fn set_tempo(&mut self, samples_per_tick: f64, sample_rate: f64) {
        let bpm = sample_rate * 60.0 / (samples_per_tick * TICKS_PER_QUARTER);
        for node in &mut self.nodes {
            node.device.set_tempo(bpm);
        }
    }

    /// Tell all devices the transport.
    pub(crate) fn set_transport(&mut self, transport: &TransportInfo) {
        for node in &mut self.nodes {
            node.device.set_transport(transport);
        }
    }

    /// Tell if the chain has the device.
    pub(crate) fn has_device(&self, id: DeviceId) -> bool {
        self.nodes.iter().any(|n| n.id == id)
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::param::defaults;

    use super::*;
    use crate::plugins::NoPlugins;

    const RATE: u32 = 48_000;

    fn model(id: u32, kind: DeviceKind, changes: &[(usize, f32)]) -> DeviceModel {
        let mut params = defaults(device_params(kind));
        for (index, value) in changes {
            params[*index] = *value;
        }
        DeviceModel {
            id: DeviceId(id),
            kind,
            params,
            bypass: false,
            plugin: None,
        }
    }

    #[test]
    fn all_kinds_make_devices_with_their_parameters() {
        for kind in DeviceKind::ALL {
            let params = defaults(device_params(kind));
            let model = DeviceModel {
                id: DeviceId(1),
                kind,
                params: params.clone(),
                bypass: false,
                plugin: None,
            };
            let mut device = create_device(&model, RATE, &mut NoPlugins);
            let (l, r) = device.process(0.1, 0.1);
            assert!(l.is_finite() && r.is_finite(), "{kind:?}");
            assert_eq!(
                device_latency(kind, &params, RATE),
                device.latency(),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn chain_latency_is_sum_of_lookaheads() {
        let lookahead = (compressor::LOOKAHEAD, 0.001);
        let chain = DeviceChain::new(
            &[
                model(1, DeviceKind::Compressor, &[lookahead]),
                model(2, DeviceKind::Eq, &[]),
                model(3, DeviceKind::Compressor, &[lookahead]),
            ],
            RATE,
            &mut NoPlugins,
        );
        assert_eq!(chain.latency(), 96);
        assert!(param_changes_latency(
            DeviceKind::Compressor,
            compressor::LOOKAHEAD
        ));
        assert!(!param_changes_latency(DeviceKind::Eq, 0));
    }

    #[test]
    fn bypass_fades_to_dry_signal() {
        // A utility at -6 dB: active gives 0.5, bypassed gives the input.
        let mut chain = DeviceChain::new(
            &[model(1, DeviceKind::Utility, &[(utility::GAIN, -6.0206)])],
            RATE,
            &mut NoPlugins,
        );
        for _ in 0..2_000 {
            chain.process(1.0, 1.0);
        }
        assert!((chain.process(1.0, 1.0).0 - 0.5).abs() < 1e-3);
        assert!(chain.set_bypass(DeviceId(1), true));
        let fade: Vec<f32> = (0..1_000).map(|_| chain.process(1.0, 1.0).0).collect();
        let steps = fade
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(steps < 0.01, "the bypass fades: {steps}");
        assert_eq!(fade[999], 1.0);
        assert!(!chain.set_bypass(DeviceId(7), true));
    }

    #[test]
    fn bypass_keeps_lookahead_delay() {
        let lookahead = (compressor::LOOKAHEAD, 0.001); // 48 frames
        let mut params = model(
            1,
            DeviceKind::Compressor,
            &[lookahead, (compressor::THRESHOLD, 0.0)],
        );
        params.bypass = true;
        let mut chain = DeviceChain::new(&[params], RATE, &mut NoPlugins);
        let out: Vec<f32> = (0..49).map(|_| chain.process(0.25, 0.25).0).collect();
        assert_eq!(out[47], 0.0);
        assert_eq!(out[48], 0.25);
    }

    #[test]
    fn swap_moves_device_state_and_new_params() {
        let reverb = model(5, DeviceKind::Reverb, &[(reverb::MIX, 1.0)]);
        let mut old = DeviceChain::new(std::slice::from_ref(&reverb), RATE, &mut NoPlugins);
        old.process(1.0, 1.0);
        for _ in 0..4_800 {
            old.process(0.0, 0.0);
        }
        let mut new = DeviceChain::new(&[reverb], RATE, &mut NoPlugins);
        new.take_state_from(&mut old);
        // The tail continues in the new chain.
        let tail: f32 = (0..4_800).map(|_| new.process(0.0, 0.0).0.abs()).sum();
        assert!(tail > 0.0);
    }

    #[test]
    fn set_param_reaches_device() {
        let mut chain =
            DeviceChain::new(&[model(2, DeviceKind::Utility, &[])], RATE, &mut NoPlugins);
        assert!(chain.set_param(DeviceId(2), utility::GAIN, -6.0206));
        for _ in 0..2_000 {
            chain.process(1.0, 1.0);
        }
        assert!((chain.process(1.0, 1.0).0 - 0.5).abs() < 1e-3);
        assert!(!chain.set_param(DeviceId(3), 0, 0.0));
        assert!(chain.has_device(DeviceId(2)));
    }
}
