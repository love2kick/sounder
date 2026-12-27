//! Racks in the render graph: parallel chains with macros.
//!
//! One type, [`Rack`], has three uses:
//!
//! - An audio effect rack in a device chain: all chains get the input of the
//!   rack, and the rack mixes the sum of the chains with its input.
//! - An instrument rack: each chain has an instrument and effects. A note goes
//!   to the chains with the pitch in the key zone, the velocity in the
//!   velocity zone and the chain selector in the selector zone.
//! - A drum machine with pad chains: a pad that plays to its chain goes
//!   through the devices of the pad chain. The other pads go to the main output.
//!
//! An instrument (or a drum machine) gives its frames one at a time:
//! [`Instrument::next_frame`] keeps them, and [`Instrument::render_block`]
//! processes the chains over the kept frames. So the devices in the chains
//! process blocks, as in the other chains of the graph.
//!
//! The mix of an audio rack fades between the input and the chains. In an
//! instrument rack, the mix is the output level of the chains.
//!
//! Latency: each chain gets a delay to the latency of the slowest chain. The
//! rack has that latency. The main output of a drum machine gets the same delay.

use sounder_core::level::db_to_gain;
use sounder_core::midi::{ControlKind, NoteOffsets};
use sounder_dsp::rack::{MACROS, MIX, PARAMS, SELECTOR};
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::{
    DelayLine, Device, DrumMachine, Instrument, Sampler, SmoothedValue, Synth, Synth2,
    TransportInfo, constant_power_pan,
};
use sounder_model::{
    ChainInstrument, DeviceId, InstrumentKind, MacroMap, MacroTarget, RackChain, RackModel, Zone,
};

use crate::chain_patch::{self, ChainPatch, patch_synth};
use crate::devices::{DeviceChain, DeviceMeter};
use crate::graph::MAX_BLOCK;
use crate::plugins::PluginProvider;

/// The length of a chain gain ramp (volume, pan, mute, solo, selector) in seconds.
const GAIN_RAMP_SECONDS: f32 = 0.01;

/// The number of drum machine pads.
const PADS: usize = sounder_dsp::drums::PADS;

/// The parameter list of a rack.
pub fn rack_params() -> &'static [sounder_dsp::ParamInfo] {
    &PARAMS
}

/// The sound source of a rack.
enum Source {
    /// An audio effect rack: the input of the rack.
    Effects,
    /// An instrument rack: the instruments of the chains.
    Instruments,
    /// A drum machine. Chain `pad_chain[p]` gets pad `p`.
    Drums(Box<DrumMachine>),
}

/// One chain of a rack.
struct ChainNode {
    instrument: Option<Box<dyn Instrument>>,
    /// The kind of the chain instrument, for the state swap.
    kind: Option<InstrumentKind>,
    /// The address of the sample of a chain sampler (0 for none): a new sample
    /// needs a new sampler.
    sample: usize,
    /// The parameter values of the instrument from the model.
    instrument_params: Vec<f32>,
    /// The ID and the meter of a Sounder Patch, or `None` for another instrument.
    patch: Option<ChainPatch>,
    devices: DeviceChain,
    keys: Zone,
    velocities: Zone,
    selector: Zone,
    volume: f32,
    pan: f32,
    mute: bool,
    solo: bool,
    left: SmoothedValue,
    right: SmoothedValue,
    /// The delay to the latency of the slowest chain.
    compensation: DelayLine,
    /// The frames of the current block.
    buffer: Box<[(f32, f32)]>,
    /// The pitches that the chain plays now, one bit for each pitch.
    held: u128,
}

impl ChainNode {
    fn latency(&self) -> u32 {
        self.devices.latency() + self.instrument.as_ref().map_or(0, |i| i.latency())
    }

    /// Set the gain targets from the chain settings and the selector.
    fn update_gain(&mut self, selector: u8, any_solo: bool) {
        let on = !self.mute && (!any_solo || self.solo) && self.selector.contains(selector);
        let (left, right) = if on {
            let gain = db_to_gain(self.volume);
            let (l, r) = constant_power_pan(self.pan);
            (gain * l, gain * r)
        } else {
            (0.0, 0.0)
        };
        self.left.set_target(left);
        self.right.set_target(right);
    }

    /// Tell if the instrument of the chain is the Sounder Patch `id`.
    fn has_patch(&self, id: DeviceId) -> bool {
        self.patch.as_ref().is_some_and(|patch| patch.id == id)
    }

    /// Set a parameter of the instrument. `store` keeps it as the model value.
    fn set_instrument_param(&mut self, index: usize, value: f32, store: bool) {
        if store && let Some(stored) = self.instrument_params.get_mut(index) {
            *stored = value;
        }
        if let Some(instrument) = &mut self.instrument {
            instrument.set_param(index, value);
        }
    }

    /// Process the frames of the current block: the block of a patch, then the devices.
    fn process_block(&mut self, count: usize) {
        if let (Some(patch), Some(instrument)) = (&mut self.patch, &mut self.instrument) {
            patch.render(instrument.as_mut(), &mut self.buffer[..count]);
        }
        self.devices.process_block(&mut self.buffer[..count]);
    }

    fn accepts(&self, pitch: u8, velocity: u8, selector: u8) -> bool {
        self.keys.contains(pitch)
            && self.velocities.contains(velocity)
            && self.selector.contains(selector)
    }
}

/// A rack in the render graph. See the module documentation.
pub(crate) struct Rack {
    source: Source,
    chains: Vec<ChainNode>,
    /// The chain index of each drum pad, or `None` for the main output.
    pad_chain: [Option<usize>; PADS],
    /// The rack parameters from the model: macros, selector, mix.
    params: [f32; MACROS + 2],
    maps: Vec<MacroMap>,
    mix: SmoothedValue,
    /// The input (audio rack) or the main output (drum machine), with the latency of the rack.
    dry: DelayLine,
    /// The input of the current block (audio rack) or the main drum output.
    input: Box<[(f32, f32)]>,
    /// The number of frames that the instruments gave since the last block.
    frames: usize,
    latency: u32,
}

impl Rack {
    /// Make an audio effect rack. Call this in the UI thread: it allocates.
    pub(crate) fn effects(
        model: &RackModel,
        params: &[f32],
        sample_rate: u32,
        plugins: &mut dyn PluginProvider,
    ) -> Self {
        let chains = model
            .chains
            .iter()
            .map(|c| chain_node(c, None, sample_rate, plugins))
            .collect();
        Self::new(Source::Effects, chains, model, params, sample_rate)
    }

    /// Make an instrument rack. `samples` are the samples of the track
    /// instrument: a chain sampler plays the one at its index. Call this in
    /// the UI thread: it allocates.
    pub(crate) fn instruments(
        model: &RackModel,
        params: &[f32],
        samples: &[Option<Arc<AudioBuffer>>],
        sample_rate: u32,
        plugins: &mut dyn PluginProvider,
    ) -> Self {
        let chains = model
            .chains
            .iter()
            .map(|c| {
                let sample = c
                    .instrument
                    .as_ref()
                    .and_then(|i| i.sample)
                    .and_then(|index| samples.get(index)?.clone());
                let instrument = c
                    .instrument
                    .as_ref()
                    .and_then(|i| chain_instrument(i, samples, sample_rate, plugins));
                let mut node = chain_node(c, instrument, sample_rate, plugins);
                node.sample = sample.map_or(0, |s| Arc::as_ptr(&s) as usize);
                node
            })
            .collect();
        Self::new(Source::Instruments, chains, model, params, sample_rate)
    }

    /// Make a drum machine with pad chains. `chains` has the device list of
    /// each pad: an empty list plays to the main output. Call this in the UI thread.
    pub(crate) fn drums(
        machine: DrumMachine,
        chains: &[Vec<sounder_model::DeviceModel>],
        sample_rate: u32,
        plugins: &mut dyn PluginProvider,
    ) -> Self {
        let mut pad_chain = [None; PADS];
        let mut nodes = Vec::new();
        for (pad, devices) in chains.iter().enumerate().take(PADS) {
            if devices.is_empty() {
                continue;
            }
            let mut chain = RackChain::new(String::new());
            chain.devices.clone_from(devices);
            pad_chain[pad] = Some(nodes.len());
            nodes.push(chain_node(&chain, None, sample_rate, plugins));
        }
        let mut rack = Self::new(
            Source::Drums(Box::new(machine)),
            nodes,
            &RackModel::default(),
            &[],
            sample_rate,
        );
        rack.pad_chain = pad_chain;
        rack.params[MIX] = 1.0;
        rack.mix = SmoothedValue::new(1.0, 0);
        rack
    }

    fn new(
        source: Source,
        mut chains: Vec<ChainNode>,
        model: &RackModel,
        params: &[f32],
        sample_rate: u32,
    ) -> Self {
        let mut values = [0.0; MACROS + 2];
        for (index, value) in values.iter_mut().enumerate() {
            *value = params.get(index).copied().unwrap_or(PARAMS[index].default);
        }
        let latency = chains.iter().map(ChainNode::latency).max().unwrap_or(0);
        for chain in &mut chains {
            chain.compensation = DelayLine::new((latency - chain.latency()) as usize);
        }
        let ramp = SmoothedValue::ramp_samples_for(GAIN_RAMP_SECONDS, sample_rate as f32);
        let mut rack = Self {
            source,
            chains,
            pad_chain: [None; PADS],
            params: values,
            maps: model.maps.clone(),
            mix: SmoothedValue::new(values[MIX], ramp),
            dry: DelayLine::new(latency as usize),
            input: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
            frames: 0,
            latency,
        };
        rack.update_gains();
        for chain in &mut rack.chains {
            // The chains start at their gains: no fade in at the start.
            chain.left = SmoothedValue::new(chain.left.target(), ramp);
            chain.right = SmoothedValue::new(chain.right.target(), ramp);
        }
        rack
    }

    fn selector(&self) -> u8 {
        self.params[SELECTOR].round().clamp(0.0, 127.0) as u8
    }

    fn update_gains(&mut self) {
        let selector = self.selector();
        let any_solo = self.chains.iter().any(|c| c.solo);
        for chain in &mut self.chains {
            chain.update_gain(selector, any_solo);
        }
    }

    /// The device chains of the rack chains, in chain order.
    pub(crate) fn chain_devices(&self) -> impl Iterator<Item = &DeviceChain> {
        self.chains.iter().map(|c| &c.devices)
    }

    /// The device chains of the rack chains, for a change.
    pub(crate) fn chain_devices_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.chains.iter_mut().map(|c| &mut c.devices)
    }

    /// Process a block of an audio effect rack in place. Does not allocate.
    pub(crate) fn process_block(&mut self, frames: &mut [(f32, f32)]) {
        for part in frames.chunks_mut(MAX_BLOCK) {
            let count = part.len();
            self.input[..count].copy_from_slice(part);
            for chain in &mut self.chains {
                chain.buffer[..count].copy_from_slice(part);
                chain.devices.process_block(&mut chain.buffer[..count]);
            }
            for (index, frame) in part.iter_mut().enumerate() {
                let input = self.input[index];
                let dry = self.dry.process(input.0, input.1);
                // A rack without chains lets the input pass.
                let wet = if self.chains.is_empty() {
                    dry
                } else {
                    self.mix_frame(index)
                };
                let mix = self.mix.next_value();
                *frame = (dry.0 + (wet.0 - dry.0) * mix, dry.1 + (wet.1 - dry.1) * mix);
            }
        }
    }

    /// Give the sum of the chains at frame `index` of their buffers, after the
    /// latency compensation and the chain gains.
    fn mix_frame(&mut self, index: usize) -> (f32, f32) {
        let mut sum = (0.0, 0.0);
        for chain in &mut self.chains {
            let (left, right) = chain.buffer[index];
            let (left, right) = chain.compensation.process(left, right);
            sum.0 += left * chain.left.next_value();
            sum.1 += right * chain.right.next_value();
        }
        sum
    }

    /// Set a rack parameter or, through the macro mappings, the mapped
    /// parameters. `store` keeps the value as the model value: automation
    /// does not store it, so [`Rack::restore_param`] can bring it back.
    fn apply_param(&mut self, index: usize, value: f32, store: bool) {
        if let Source::Drums(machine) = &mut self.source {
            // The parameters of a drum machine track are the ones of the machine.
            machine.set_param(index, value);
            return;
        }
        if store && let Some(stored) = self.params.get_mut(index) {
            *stored = value;
        }
        match index {
            SELECTOR => {
                let previous = self.params[SELECTOR];
                self.params[SELECTOR] = value;
                self.update_gains();
                if !store {
                    self.params[SELECTOR] = previous;
                    // Automation: the gains follow the automated value. The
                    // model value comes back with `restore_param`.
                }
            }
            MIX => self.mix.set_target(value.clamp(0.0, 1.0)),
            index if index < MACROS => {
                for map_index in 0..self.maps.len() {
                    let map = self.maps[map_index];
                    if map.index == index {
                        self.set_target(map.target, map.value(value));
                    }
                }
            }
            _ => {}
        }
    }

    fn set_target(&mut self, target: MacroTarget, value: f32) {
        match target {
            MacroTarget::Device(id, param) => {
                for chain in &mut self.chains {
                    if chain.devices.set_param(id, param, value) {
                        return;
                    }
                }
            }
            MacroTarget::ChainInstrument(chain, param) => {
                if let Some(chain) = self.chains.get_mut(chain) {
                    chain.set_instrument_param(param, value, true);
                }
            }
        }
    }

    /// Set a rack parameter from automation.
    pub(crate) fn automate_param(&mut self, index: usize, value: f32) {
        self.apply_param(index, value, false);
    }

    /// Set a rack parameter back to its model value after automation.
    pub(crate) fn restore_param(&mut self, index: usize) {
        if let Some(value) = self.params.get(index).copied() {
            self.apply_param(index, value, true);
        }
    }

    /// The chain whose instrument is the Sounder Patch `id`.
    fn patch_chain_mut(&mut self, id: DeviceId) -> Option<&mut ChainNode> {
        self.chains.iter_mut().find(|c| c.has_patch(id))
    }

    /// Give the model value of a parameter of a device in a chain, or of the
    /// Sounder Patch of a chain.
    pub(crate) fn device_param(&self, id: DeviceId, index: usize) -> Option<f32> {
        self.chains.iter().find_map(|chain| {
            if chain.has_patch(id) {
                return chain.instrument_params.get(index).copied();
            }
            chain.devices.param(id, index)
        })
    }

    /// Change a parameter of a device in a chain, or of the Sounder Patch of a
    /// chain. Give `false` if no chain has it.
    pub(crate) fn set_device_param(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        if let Some(chain) = self.patch_chain_mut(id) {
            chain.set_instrument_param(index, value, true);
            return true;
        }
        self.chains
            .iter_mut()
            .any(|c| c.devices.set_param(id, index, value))
    }

    /// Give a device of a new graph a value that the project does not have
    /// (see [`DeviceChain::add_value`]).
    pub(crate) fn add_device_value(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        self.chains
            .iter_mut()
            .any(|c| c.devices.add_value(id, index, value))
    }

    /// Store the value of a parameter that a plugin in a chain changed itself.
    pub(crate) fn note_device_param(&mut self, id: DeviceId, index: usize, value: f32) -> bool {
        self.chains
            .iter_mut()
            .any(|c| c.devices.note_param(id, index, value))
    }

    /// Set a parameter of a device in a chain (or of the Sounder Patch of a
    /// chain) from automation, or back to the model value.
    pub(crate) fn automate_device_param(
        &mut self,
        id: DeviceId,
        index: usize,
        value: Option<f32>,
    ) -> bool {
        if let Some(chain) = self.patch_chain_mut(id) {
            if let Some(value) = value.or(chain.instrument_params.get(index).copied()) {
                chain.set_instrument_param(index, value, false);
            }
            return true;
        }
        for chain in &mut self.chains {
            if chain.devices.has_device(id) {
                match value {
                    Some(value) => chain.devices.automate_param(id, index, value),
                    None => chain.devices.restore_param(id, index),
                }
                return true;
            }
        }
        false
    }

    /// Turn the bypass of a device in a chain on or off. Give `false` if no chain has it.
    pub(crate) fn set_device_bypass(&mut self, id: DeviceId, bypass: bool) -> bool {
        self.chains
            .iter_mut()
            .any(|c| c.devices.set_bypass(id, bypass))
    }

    /// Tell if a chain has the device.
    pub(crate) fn has_device(&self, id: DeviceId) -> bool {
        self.chains.iter().any(|c| c.devices.has_device(id))
    }

    /// Tell if a chain has a device or an instrument that must run on the audio thread.
    pub(crate) fn needs_audio_thread(&self) -> bool {
        self.chains.iter().any(|c| {
            c.devices.needs_audio_thread()
                || c.instrument
                    .as_ref()
                    .is_some_and(|i| i.needs_audio_thread())
        })
    }

    /// Tell if a chain has a plugin instance.
    pub(crate) fn has_plugin(&self) -> bool {
        self.chains
            .iter()
            .any(|c| c.devices.has_plugin() || c.instrument.as_ref().is_some_and(|i| i.is_plugin()))
    }

    /// Give the meter values of the devices and the patches in the chains to `report`.
    pub(crate) fn take_meters(&mut self, report: &mut dyn FnMut(DeviceId, DeviceMeter)) {
        for chain in &mut self.chains {
            chain.devices.take_meters(&mut *report);
            if let Some(patch) = &mut chain.patch {
                report(patch.id, patch.take_meter());
            }
        }
    }

    /// Tell all chains the tempo in beats per minute.
    pub(crate) fn set_bpm(&mut self, bpm: f64) {
        for chain in &mut self.chains {
            chain.devices.set_bpm(bpm);
            if let Some(instrument) = &mut chain.instrument {
                instrument.set_tempo(bpm);
            }
        }
        if let Source::Drums(machine) = &mut self.source {
            machine.set_tempo(bpm);
        }
    }

    /// Tell all chains the transport.
    pub(crate) fn tell_transport(&mut self, transport: &TransportInfo) {
        for chain in &mut self.chains {
            chain.devices.set_transport(transport);
            if let Some(instrument) = &mut chain.instrument {
                instrument.set_transport(transport);
            }
        }
        if let Source::Drums(machine) = &mut self.source {
            machine.set_transport(transport);
        }
    }

    /// Give the device chains of the rack chains.
    pub(crate) fn device_chains_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.chains.iter_mut().map(|chain| &mut chain.devices)
    }

    /// Continue the state of `old`: the voices, the chain devices and the delays.
    ///
    /// Chains match by their index. A chain instrument of the same kind moves
    /// with its voices. A drum machine moves with its voices: only the hits of a pad
    /// with another sample fade out. Does not
    /// allocate: the instances swap, and the UI thread frees `old`.
    pub(crate) fn take_state_from(&mut self, old: &mut Rack) {
        if let (Source::Drums(new), Source::Drums(previous)) = (&mut self.source, &mut old.source) {
            std::mem::swap(new, previous);
            new.take_samples_from(previous);
            sounder_dsp::load_params(new.as_mut(), previous.params());
        }
        for (index, chain) in self.chains.iter_mut().enumerate() {
            let Some(previous) = old.chains.get_mut(index) else {
                continue;
            };
            chain.devices.take_state_from(&mut previous.devices);
            if chain.compensation.frames() == previous.compensation.frames() {
                chain.compensation.copy_state_from(&previous.compensation);
            }
            chain.left = crate::mixer::continued(previous.left, chain.left.target());
            chain.right = crate::mixer::continued(previous.right, chain.right.target());
        }
        for (index, chain) in self.chains.iter_mut().enumerate() {
            let Some(new) = &mut chain.instrument else {
                continue;
            };
            // A plugin and a patch move to the chain with the same instance, also after a
            // chain move. Another instrument moves to the chain at the same place.
            let key = new.instance_key();
            let patch = chain.patch.as_ref().map(|patch| patch.id);
            let same = |previous: &ChainNode| {
                previous.instrument.as_ref().is_some_and(|old| {
                    old.instance_key() == key
                        && previous.patch.as_ref().map(|patch| patch.id) == patch
                        && previous.kind == chain.kind
                        && previous.sample == chain.sample
                        && previous.instrument_params.len() == chain.instrument_params.len()
                })
            };
            let previous = if key == 0 && patch.is_none() {
                old.chains.get_mut(index).filter(|previous| same(previous))
            } else {
                old.chains.iter_mut().find(|previous| same(previous))
            };
            let Some(previous) = previous else {
                continue;
            };
            if let Some(instrument) = &mut previous.instrument {
                std::mem::swap(new, instrument);
                if let (Some(running), Some(fresh)) = (new.voice_route(), instrument.voice_route())
                {
                    running.take_from(fresh);
                }
                // A running patch takes the program of the new one.
                if let (Some(running), Some(fresh)) =
                    (patch_synth(new.as_mut()), patch_synth(instrument.as_mut()))
                {
                    running.take_from(fresh);
                }
                new.set_params(&chain.instrument_params);
                chain.held = previous.held;
            }
        }
        if self.dry.frames() == old.dry.frames() {
            self.dry.copy_state_from(&old.dry);
        }
        self.mix = crate::mixer::continued(old.mix, self.mix.target());
    }
}

/// Make a chain node. Call this in the UI thread.
fn chain_node(
    chain: &RackChain,
    instrument: Option<Box<dyn Instrument>>,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> ChainNode {
    let ramp = SmoothedValue::ramp_samples_for(GAIN_RAMP_SECONDS, sample_rate as f32);
    ChainNode {
        instrument,
        kind: chain.instrument.as_ref().map(|i| i.kind),
        sample: 0,
        instrument_params: chain
            .instrument
            .as_ref()
            .map_or_else(Vec::new, |i| i.params.clone()),
        patch: chain.instrument.as_ref().and_then(ChainPatch::of),
        devices: DeviceChain::new(&chain.devices, sample_rate, plugins),
        keys: chain.keys,
        velocities: chain.velocities,
        selector: chain.selector,
        volume: chain.volume_db,
        pan: chain.pan,
        mute: chain.mute,
        solo: chain.solo,
        left: SmoothedValue::new(0.0, ramp),
        right: SmoothedValue::new(0.0, ramp),
        compensation: DelayLine::new(0),
        buffer: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
        held: 0,
    }
}

/// Make the instrument of a chain, or `None` for a kind that a chain cannot have.
///
/// `samples` are the samples of the track instrument: a sampler plays the one
/// at its index, a patch plays the ones of its slots. A plugin needs its plugin ID: without it the chain is silent.
fn chain_instrument(
    model: &ChainInstrument,
    samples: &[Option<Arc<AudioBuffer>>],
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Option<Box<dyn Instrument>> {
    let rate = sample_rate as f32;
    match model.kind {
        InstrumentKind::Synth => Some(Box::new(Synth::new(rate, &model.params))),
        InstrumentKind::Synth2 => Some(Box::new(Synth2::with_route(
            rate,
            &model.params,
            &model.mods,
            &model.waves,
            &model.route,
        ))),
        InstrumentKind::Sampler => {
            let sample = (model.sample).and_then(|index| samples.get(index)?.clone());
            Some(Box::new(Sampler::new(rate, &model.params, sample)))
        }
        InstrumentKind::Plugin => {
            let id = model.id?;
            Some(plugins.chain_instrument(id, model, sample_rate))
        }
        InstrumentKind::Patch => Some(chain_patch::instrument(model, samples, rate)),
        InstrumentKind::Drums | InstrumentKind::Rack | InstrumentKind::External => None,
    }
}

impl Device for Rack {
    fn set_param(&mut self, index: usize, value: f32) {
        self.apply_param(index, value, true);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_block(&mut frame);
        frame[0]
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.set_bpm(bpm);
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.tell_transport(transport);
    }

    fn set_transport_lead(&mut self, frames: i64) {
        for chain in &mut self.chains {
            chain.devices.set_transport_lead(frames);
        }
    }

    fn instance_key(&self) -> u64 {
        // A rack is never the same instance as a plugin.
        u64::from(self.has_plugin())
    }

    fn is_plugin(&self) -> bool {
        self.has_plugin()
    }

    fn needs_audio_thread(&self) -> bool {
        Rack::needs_audio_thread(self)
    }
}

impl Instrument for Rack {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        self.note_on_offsets(pitch, velocity, NoteOffsets::default());
    }

    fn note_on_offsets(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Source::Drums(machine) = &mut self.source {
            machine.note_on_offsets(pitch, velocity, offsets);
            return;
        }
        let selector = self.selector();
        let bit = 1u128 << (pitch & 0x7f);
        for chain in &mut self.chains {
            if !chain.accepts(pitch, velocity, selector) {
                continue;
            }
            if let Some(instrument) = &mut chain.instrument {
                instrument.note_on(pitch, velocity);
                chain.held |= bit;
            }
        }
    }

    fn test_note_on(&mut self, pitch: u8, velocity: u8, offsets: NoteOffsets) {
        if let Source::Drums(machine) = &mut self.source {
            machine.test_note_on(pitch, velocity, offsets);
        } else {
            self.note_on_offsets(pitch, velocity, offsets);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        if let Source::Drums(machine) = &mut self.source {
            machine.note_off(pitch);
            return;
        }
        let bit = 1u128 << (pitch & 0x7f);
        for chain in &mut self.chains {
            if chain.held & bit != 0 {
                chain.held &= !bit;
                if let Some(instrument) = &mut chain.instrument {
                    instrument.note_off(pitch);
                }
            }
        }
    }

    fn release_all(&mut self) {
        if let Source::Drums(machine) = &mut self.source {
            machine.release_all();
        }
        for chain in &mut self.chains {
            chain.held = 0;
            if let Some(instrument) = &mut chain.instrument {
                instrument.release_all();
            }
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.next_frame_aux(&mut [])
    }

    fn next_frame_aux(&mut self, aux: &mut [(f32, f32)]) -> (f32, f32) {
        let index = self.frames;
        if index >= MAX_BLOCK {
            // The graph calls `render_block` at least every `MAX_BLOCK` frames.
            return (0.0, 0.0);
        }
        self.frames += 1;
        match &mut self.source {
            Source::Effects => {}
            Source::Instruments => {
                for chain in &mut self.chains {
                    chain.buffer[index] = match &mut chain.instrument {
                        Some(instrument) => instrument.next_frame(),
                        None => (0.0, 0.0),
                    };
                }
            }
            Source::Drums(machine) => {
                let mut pads = [(0.0, 0.0); PADS];
                let mut main = machine.next_frame_pads(aux, &mut pads);
                for (pad, output) in pads.iter().enumerate() {
                    match self.pad_chain[pad] {
                        Some(chain) => self.chains[chain].buffer[index] = *output,
                        None => {
                            main.0 += output.0;
                            main.1 += output.1;
                        }
                    }
                }
                self.input[index] = main;
            }
        }
        (0.0, 0.0)
    }

    /// Only a drum machine without a sounding voice skips: the frames of the
    /// pad chains and of the main output are then silence.
    fn skip_silence_frames(&mut self, frames: usize) -> bool {
        let Source::Drums(machine) = &mut self.source else {
            return false;
        };
        let end = self.frames + frames;
        if end > MAX_BLOCK || !machine.skip_silence_frames(frames) {
            return false;
        }
        for chain in &mut self.chains {
            chain.buffer[self.frames..end].fill((0.0, 0.0));
        }
        self.input[self.frames..end].fill((0.0, 0.0));
        self.frames = end;
        true
    }

    fn render_block(&mut self, out: &mut [(f32, f32)]) {
        let count = self.frames.min(out.len());
        self.frames = 0;
        let drums = matches!(self.source, Source::Drums(_));
        for chain in &mut self.chains {
            chain.process_block(count);
        }
        for (index, frame) in out.iter_mut().enumerate().take(count) {
            let (left, right) = self.mix_frame(index);
            // In an instrument rack, the mix is the output level of the chains.
            let level = if drums { 1.0 } else { self.mix.next_value() };
            frame.0 += left * level;
            frame.1 += right * level;
            if drums {
                let main = self.input[index];
                let (left, right) = self.dry.process(main.0, main.1);
                frame.0 += left;
                frame.1 += right;
            }
        }
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        if let Source::Drums(machine) = &mut self.source {
            machine.control(kind, value);
        }
        for instrument in self.chains.iter_mut().filter_map(|c| c.instrument.as_mut()) {
            instrument.control(kind, value);
        }
    }

    fn active_voices(&self) -> usize {
        let chains: usize = self
            .chains
            .iter()
            .filter_map(|c| c.instrument.as_ref())
            .map(|i| i.active_voices())
            .sum();
        match &self.source {
            Source::Drums(machine) => chains + machine.active_voices(),
            _ => chains,
        }
    }

    fn take_pad_hits(&mut self) -> u16 {
        match &mut self.source {
            Source::Drums(machine) => machine.take_pad_hits(),
            Source::Effects | Source::Instruments => 0,
        }
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::effects::utility;
    use sounder_dsp::param::defaults;
    use sounder_model::{DeviceKind, DeviceModel};

    use super::*;
    use crate::devices::device_params;
    use crate::plugins::NoPlugins;

    const RATE: u32 = 48_000;

    fn utility(id: u32, gain_db: f32) -> DeviceModel {
        let mut params = defaults(device_params(DeviceKind::Utility));
        params[utility::GAIN] = gain_db;
        DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(id),
            kind: DeviceKind::Utility,
            params,
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        }
    }

    fn chain(devices: Vec<DeviceModel>) -> RackChain {
        let mut chain = RackChain::new("c");
        chain.devices = devices;
        chain
    }

    fn settle(rack: &mut Rack, input: f32) -> f32 {
        let mut out = 0.0;
        for _ in 0..20 {
            let mut block = [(input, input); 128];
            rack.process_block(&mut block);
            out = block[127].0;
        }
        out
    }

    #[test]
    fn audio_rack_adds_chains_and_mixes_with_input() {
        // Two chains at -6 dB each: 0.5 + 0.5 = 1.
        let model = RackModel {
            chains: vec![
                chain(vec![utility(1, -6.0206)]),
                chain(vec![utility(2, -6.0206)]),
            ],
            ..RackModel::default()
        };
        let mut params = defaults(&PARAMS);
        let mut rack = Rack::effects(&model, &params, RATE, &mut NoPlugins);
        assert!((settle(&mut rack, 0.5) - 0.5).abs() < 1e-3);
        // Mix 0 gives the input.
        params[MIX] = 0.0;
        rack.set_param(MIX, 0.0);
        assert!((settle(&mut rack, 0.25) - 0.25).abs() < 1e-4);
    }

    #[test]
    fn rack_without_chains_passes_the_input() {
        let mut rack = Rack::effects(
            &RackModel::default(),
            &defaults(&PARAMS),
            RATE,
            &mut NoPlugins,
        );
        assert_eq!(settle(&mut rack, 0.3), 0.3);
    }

    #[test]
    fn selector_and_solo_choose_chains() {
        let mut low = chain(vec![utility(1, 0.0)]);
        low.selector = Zone { low: 0, high: 63 };
        let mut high = chain(vec![utility(2, -6.0206)]);
        high.selector = Zone { low: 64, high: 127 };
        let model = RackModel {
            chains: vec![low, high],
            ..RackModel::default()
        };
        let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
        assert!((settle(&mut rack, 1.0) - 1.0).abs() < 1e-3);
        rack.set_param(SELECTOR, 100.0);
        assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
        // Automation moves the selector, and the restore gives the model value back.
        rack.automate_param(SELECTOR, 10.0);
        assert!((settle(&mut rack, 1.0) - 1.0).abs() < 1e-3);
        rack.restore_param(SELECTOR);
        assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn macro_sets_mapped_parameter() {
        let model = RackModel {
            chains: vec![chain(vec![utility(7, 0.0)])],
            maps: vec![MacroMap {
                index: 2,
                target: MacroTarget::Device(DeviceId(7), utility::GAIN),
                min: 0.0,
                max: -12.041,
            }],
            ..RackModel::default()
        };
        let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
        rack.set_param(2, 0.5);
        assert!((settle(&mut rack, 1.0) - 0.5).abs() < 1e-3);
    }

    #[test]
    fn latency_compensation_aligns_chains() {
        use sounder_dsp::effects::compressor;
        let mut params = defaults(device_params(DeviceKind::Compressor));
        params[compressor::LOOKAHEAD] = 0.001; // 48 frames
        params[compressor::THRESHOLD] = 0.0;
        let slow = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(3),
            kind: DeviceKind::Compressor,
            params,
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        };
        let model = RackModel {
            chains: vec![chain(vec![slow]), chain(Vec::new())],
            ..RackModel::default()
        };
        let mut rack = Rack::effects(&model, &defaults(&PARAMS), RATE, &mut NoPlugins);
        assert_eq!(rack.latency(), 48);
        let mut block = [(0.0, 0.0); 64];
        block[0] = (0.25, 0.25);
        rack.process_block(&mut block);
        // Both chains give the impulse at frame 48: the sum, not two echoes.
        assert_eq!(block[47].0, 0.0);
        assert!(block[48].0 > 0.4, "{}", block[48].0);
    }

    #[test]
    fn instrument_rack_routes_notes_by_zones() {
        let synth = ChainInstrument {
            kind: InstrumentKind::Synth,
            params: defaults(&sounder_dsp::synth::PARAMS),
            plugin: None,
            id: None,
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        };
        let mut low = RackChain::new("low");
        low.instrument = Some(synth.clone());
        low.keys = Zone { low: 0, high: 59 };
        let mut high = RackChain::new("high");
        high.instrument = Some(synth);
        high.keys = Zone { low: 60, high: 127 };
        let model = RackModel {
            chains: vec![low, high],
            ..RackModel::default()
        };
        let mut rack = Rack::instruments(&model, &defaults(&PARAMS), &[], RATE, &mut NoPlugins);
        rack.note_on(48, 100);
        assert_eq!(rack.chains[0].held, 1 << 48);
        assert_eq!(rack.chains[1].held, 0);
        let mut peak = 0.0_f32;
        for _ in 0..10 {
            for _ in 0..MAX_BLOCK {
                assert_eq!(rack.next_frame(), (0.0, 0.0));
            }
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            rack.render_block(&mut out);
            peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
        }
        assert!(peak > 0.01);
        assert_eq!(rack.active_voices(), 1);
        rack.note_off(48);
        assert_eq!(rack.chains[0].held, 0);
    }

    #[test]
    fn chain_sampler_plays_its_sample_and_a_new_sample_makes_a_new_sampler() {
        let sampler = ChainInstrument {
            kind: InstrumentKind::Sampler,
            params: defaults(&sounder_dsp::sampler::PARAMS),
            plugin: None,
            id: None,
            sample: Some(1),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        };
        let mut chain = RackChain::new("sampler");
        chain.instrument = Some(sampler);
        let model = RackModel {
            chains: vec![chain],
            ..RackModel::default()
        };
        let buffer = |value: f32| {
            Some(Arc::new(AudioBuffer::new(
                RATE,
                vec![vec![value; 4_800], vec![value; 4_800]],
            )))
        };
        let samples = [None, buffer(0.5)];
        let play = |rack: &mut Rack| {
            rack.note_on(60, 127);
            let mut peak = 0.0_f32;
            for _ in 0..2 {
                for _ in 0..MAX_BLOCK {
                    rack.next_frame();
                }
                let mut out = [(0.0, 0.0); MAX_BLOCK];
                rack.render_block(&mut out);
                peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
            }
            peak
        };
        let mut rack =
            Rack::instruments(&model, &defaults(&PARAMS), &samples, RATE, &mut NoPlugins);
        assert!(play(&mut rack) > 0.1);
        let mut silent =
            Rack::instruments(&model, &defaults(&PARAMS), &[None], RATE, &mut NoPlugins);
        assert_eq!(play(&mut silent), 0.0);
        // A graph with another sample keeps its own sampler.
        let other = [None, buffer(0.25)];
        let mut next = Rack::instruments(&model, &defaults(&PARAMS), &other, RATE, &mut NoPlugins);
        let sampler = next.chains[0].sample;
        next.take_state_from(&mut rack);
        assert_eq!(next.chains[0].sample, sampler);
        assert_ne!(next.chains[0].sample, rack.chains[0].sample);
    }

    #[test]
    fn chain_plugin_without_an_id_is_silent_and_not_a_plugin() {
        let mut chain = RackChain::new("plugin");
        chain.instrument = Some(ChainInstrument {
            kind: InstrumentKind::Plugin,
            params: Vec::new(),
            plugin: None,
            id: None,
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        });
        let model = RackModel {
            chains: vec![chain],
            ..RackModel::default()
        };
        let rack = Rack::instruments(&model, &defaults(&PARAMS), &[], RATE, &mut NoPlugins);
        assert!(rack.chains[0].instrument.is_none());
        assert!(!rack.has_plugin());
    }

    /// Before phase 138 a parameter change did not reach the drum machine: a
    /// knob, MIDI learn and automation worked only after the next graph build.
    #[test]
    fn a_parameter_change_reaches_the_drum_machine() {
        use sounder_dsp::drums::{LEVEL, mute_param, pad_param, params};
        let machine = DrumMachine::new(RATE as f32, &defaults(params()), Default::default());
        let mut rack = Rack::drums(machine, &[], RATE, &mut NoPlugins);
        let hit = |rack: &mut Rack| {
            rack.note_on(36, 127);
            let mut out = [(0.0, 0.0); MAX_BLOCK];
            for _ in 0..MAX_BLOCK {
                rack.next_frame();
            }
            rack.render_block(&mut out);
            out.iter().fold(0.0_f32, |p, f| p.max(f.0.abs()))
        };
        let full = hit(&mut rack);
        rack.set_param(pad_param(0, LEVEL), -40.0);
        assert!(hit(&mut rack) < full * 0.5);
        rack.release_all();
        rack.set_param(mute_param(0), 1.0);
        for _ in 0..8 {
            hit(&mut rack);
        }
        assert_eq!(hit(&mut rack), 0.0);
    }

    #[test]
    fn a_silent_drum_machine_skips_the_rest_of_the_block() {
        use sounder_dsp::drums::{OUTPUT, pad_param, params};
        let play = |skips: bool| {
            let mut values = defaults(params());
            values[pad_param(0, OUTPUT)] = 1.0;
            let machine = DrumMachine::new(RATE as f32, &values, std::array::from_fn(|_| None));
            let chains = vec![vec![utility(1, -6.0)]];
            let mut rack = Rack::drums(machine, &chains, RATE, &mut NoPlugins);
            let (mut samples, mut skipped) = (Vec::new(), 0);
            for block in 0..600 {
                if block == 0 || block == 590 {
                    rack.note_on(36, 127);
                }
                rack.next_frame();
                if skips && rack.skip_silence_frames(MAX_BLOCK - 1) {
                    skipped += 1;
                } else {
                    (1..MAX_BLOCK).for_each(|_| _ = rack.next_frame());
                }
                let mut out = [(0.0, 0.0); MAX_BLOCK];
                rack.render_block(&mut out);
                samples.extend(out);
            }
            (samples, skipped)
        };
        let ((full, _), (skipping, skipped)) = (play(false), play(true));
        assert!(skipped > 100, "{skipped}");
        assert!(full == skipping);
    }

    #[test]
    fn drum_pad_chain_changes_only_its_pad() {
        use sounder_dsp::drums::{OUTPUT, pad_param, params};
        let peak_of = |chains: &[Vec<DeviceModel>], note: u8| {
            let mut values = defaults(params());
            values[pad_param(0, OUTPUT)] = 1.0;
            let machine = DrumMachine::new(RATE as f32, &values, std::array::from_fn(|_| None));
            let mut rack = Rack::drums(machine, chains, RATE, &mut NoPlugins);
            rack.note_on(note, 127);
            let mut peak = 0.0_f32;
            for _ in 0..8 {
                for _ in 0..MAX_BLOCK {
                    rack.next_frame();
                }
                let mut out = [(0.0, 0.0); MAX_BLOCK];
                rack.render_block(&mut out);
                peak = out.iter().fold(peak, |p, f| p.max(f.0.abs()));
            }
            peak
        };
        // Pad 1 has a chain at -36 dB.
        let quiet = vec![vec![utility(1, -36.0)]];
        let kick = peak_of(&[], 36);
        assert!(kick > 0.05);
        assert!(
            peak_of(&quiet, 36) < kick * 0.05,
            "the kick goes through its chain"
        );
        let snare = peak_of(&[], 38);
        assert!(
            (peak_of(&quiet, 38) - snare).abs() < 1e-6,
            "the snare plays to the main output"
        );
    }
}
