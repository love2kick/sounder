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

use sounder_dsp::effects::{
    auto_filter, auto_pan, beat_repeat, clipper, compressor, convolution, distortion, echo,
    ensemble, eq, filter, filter_delay, gate, glue, grain_delay, limiter, multiband, overdrive,
    phaser, redux, reverb, saturator, time_shaper, tools, utility, vocoder,
};
use sounder_dsp::loudness::Loudness;
use sounder_dsp::modulator;
use sounder_dsp::silence;
use sounder_dsp::{
    AutoFilter, AutoPan, BeatRepeat, Clipper, Compressor, Convolution, DelayLine, Device,
    Distortion, Echo, Ensemble, EnvelopeFollower, Eq, FilterDelay, FilterEffect, Gate, Glue,
    GrainDelay, LfoModulator, LimiterEffect, LoudnessDevice, Multiband, Overdrive, ParamInfo,
    PassThrough, Phaser, RandomModulator, Redux, Reverb, Saturator, SmoothedValue, StepModulator,
    TimeShaper, TracePoint, TransportInfo, TunerDevice, Utility, Vocoder,
};
use std::time::Instant;

use rtrb::Producer;
use sounder_model::{DeviceId, DeviceKind, DeviceModel, Sidechain, Tap};
use sounder_patch::PatchEffect;

use crate::modulation::ModOutput;
use crate::plugins::PluginProvider;
use crate::rack::Rack;
use crate::trace::{Trace, TracedDevices};

/// The length of a bypass crossfade in seconds.
const BYPASS_FADE_SECONDS: f32 = 0.01;

/// The number of ticks in one quarter note, for the tempo from the samples per tick.
const TICKS_PER_QUARTER: f64 = sounder_core::time::TICKS_PER_QUARTER as f64;

/// Give the parameter list of a device kind.
pub fn device_params(kind: DeviceKind) -> &'static [ParamInfo] {
    match kind {
        DeviceKind::Eq => &eq::PARAMS,
        DeviceKind::Compressor => &compressor::PARAMS,
        DeviceKind::Gate => &gate::PARAMS,
        DeviceKind::Delay => &echo::PARAMS,
        DeviceKind::Reverb => &reverb::PARAMS,
        DeviceKind::Filter => &filter::PARAMS,
        DeviceKind::Utility => &utility::PARAMS,
        DeviceKind::Limiter => &limiter::PARAMS,
        DeviceKind::Glue => &glue::PARAMS,
        DeviceKind::Multiband => &multiband::PARAMS,
        DeviceKind::Saturator => &saturator::PARAMS,
        DeviceKind::Clipper => &clipper::PARAMS,
        DeviceKind::Overdrive => &overdrive::PARAMS,
        DeviceKind::Distortion => &distortion::PARAMS,
        DeviceKind::Redux => &redux::PARAMS,
        DeviceKind::AutoFilter => &auto_filter::PARAMS,
        DeviceKind::AutoPan => &auto_pan::PARAMS,
        DeviceKind::Chorus => &ensemble::PARAMS,
        DeviceKind::Phaser => &phaser::PARAMS,
        DeviceKind::BeatRepeat => &beat_repeat::PARAMS,
        DeviceKind::TimeShaper => &time_shaper::PARAMS,
        DeviceKind::GrainDelay => &grain_delay::PARAMS,
        DeviceKind::FilterDelay => &filter_delay::PARAMS,
        DeviceKind::Vocoder => &vocoder::PARAMS,
        DeviceKind::Spectrum => &tools::SPECTRUM_PARAMS,
        DeviceKind::Tuner => &tools::TUNER_PARAMS,
        DeviceKind::Loudness => &tools::LOUDNESS_PARAMS,
        DeviceKind::Convolution => &convolution::PARAMS,
        // The plugin has the list: see `crate::model_params`.
        DeviceKind::Plugin => &[],
        DeviceKind::AudioRack | DeviceKind::MidiRack => crate::rack::rack_params(),
        DeviceKind::Lfo => &modulator::lfo::PARAMS,
        DeviceKind::EnvelopeFollower => &modulator::follower::PARAMS,
        DeviceKind::StepModulator => &modulator::steps::PARAMS,
        DeviceKind::RandomModulator => &modulator::random::PARAMS,
        DeviceKind::Patch => &sounder_patch::library::DEVICE_PARAMS,
        _ => crate::midi_fx::midi_effect_params(kind).unwrap_or_default(),
    }
}

/// Give the latency in frames of a device with the values `params` at a sample rate in Hz.
pub fn device_latency(kind: DeviceKind, params: &[f32], sample_rate: u32) -> u32 {
    match kind {
        DeviceKind::Compressor => compressor::latency(params, sample_rate as f32),
        DeviceKind::Limiter => limiter::latency(params, sample_rate as f32),
        DeviceKind::Saturator => saturator::LATENCY,
        DeviceKind::Clipper => clipper::latency(params),
        DeviceKind::Overdrive => overdrive::LATENCY,
        DeviceKind::Distortion => distortion::LATENCY,
        DeviceKind::Convolution => convolution::BLOCK as u32,
        _ => 0,
    }
}

/// Tell if a parameter changes the latency of the device, or another part that
/// the device makes at its start (the impulse of a convolution reverb).
/// A change needs a new render graph.
pub fn param_changes_latency(kind: DeviceKind, index: usize) -> bool {
    match kind {
        DeviceKind::Compressor => index == compressor::LOOKAHEAD,
        DeviceKind::Limiter => index == limiter::LOOKAHEAD || index == limiter::TRUE_PEAK,
        DeviceKind::Clipper => index == clipper::OVERSAMPLING,
        DeviceKind::Convolution => convolution::changes_impulse(index),
        _ => false,
    }
}

/// A parameter of a part of a device that is not there now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleParam {
    /// The index of the parameter that turns the part on.
    pub switch: usize,
    /// Why the parameter does nothing and how to change this, for people and agents.
    pub reason: String,
}

/// Tell if parameter `index` of a device with the values `params` belongs to
/// a part that is not there: a band or a split of the distortion over the
/// number of bands, or a point that the EQ or a drawn curve of the time shaper does not
/// have. `None` for a
/// parameter of a part that is there, also if the part is off.
pub fn idle_param(kind: DeviceKind, params: &[f32], index: usize) -> Option<IdleParam> {
    let value = |index: usize| {
        let value = params.get(index).copied();
        value.unwrap_or_else(|| device_params(kind)[index].default)
    };
    match kind {
        DeviceKind::Distortion => {
            let split = index.checked_sub(distortion::SPLIT);
            let split = split.filter(|n| *n + 1 < distortion::BANDS);
            // Split 1 is between band 1 and band 2.
            let (part, needed) = match (distortion::band_of(index), split) {
                (Some(band), _) => (format!("Band {} does", band + 1), band + 1),
                (None, Some(split)) => (format!("Split {} does", split + 1), split + 2),
                (None, None) => return None,
            };
            let count = distortion::bands_of_value(value(distortion::COUNT));
            (needed > count).then(|| IdleParam {
                switch: distortion::COUNT,
                reason: format!(
                    "{part} not run: `Bands` is {count}. Set `Bands` to {needed} or more."
                ),
            })
        }
        DeviceKind::Eq => {
            let point = eq::point_of(index)?;
            let switch = eq::POINT[point].state;
            (value(switch) == eq::STATE_NONE).then(|| IdleParam {
                switch,
                reason: format!(
                    "The EQ has no point {0}. Set `Point {0} state` to `On` to add it.",
                    point + 1
                ),
            })
        }
        DeviceKind::TimeShaper => {
            let curves = [time_shaper::TIME_CURVE, time_shaper::VOLUME_CURVE];
            let (curve, point) =
                (curves.iter()).find_map(|curve| Some((curve, curve.point_of(index)?)))?;
            let count = value(curve.count).round();
            (point as f32 >= count).then(|| {
                let name = device_params(kind)[curve.count].name;
                IdleParam {
                    switch: curve.count,
                    reason: format!(
                        "The curve has no point {0}. Set `{name}` to {0} or more to add it.",
                        point + 1
                    ),
                }
            })
        }
        _ => None,
    }
}

/// The patch of a device: a Sounder Patch effect.
fn patch_effect(device: &mut dyn Device) -> Option<&mut PatchEffect> {
    device.device_any_mut()?.downcast_mut::<PatchEffect>()
}

/// The convolution reverb of a device.
fn convolution_reverb(device: &mut dyn Device) -> Option<&mut Convolution> {
    device.device_any_mut()?.downcast_mut::<Convolution>()
}

/// The processing instance of a device: a device or an audio effect rack.
enum Processor {
    Device(Box<dyn Device>),
    Rack(Box<Rack>),
}

impl Processor {
    fn device(&self) -> &dyn Device {
        match self {
            Self::Device(device) => device.as_ref(),
            Self::Rack(rack) => rack.as_ref(),
        }
    }

    fn device_mut(&mut self) -> &mut dyn Device {
        match self {
            Self::Device(device) => device.as_mut(),
            Self::Rack(rack) => rack.as_mut(),
        }
    }

    fn rack_mut(&mut self) -> Option<&mut Rack> {
        match self {
            Self::Rack(rack) => Some(rack),
            Self::Device(_) => None,
        }
    }
}

/// Make the processing instance of a device. Call this in the UI thread: it allocates.
fn create_processor(
    model: &DeviceModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Processor {
    match (&model.rack, model.kind) {
        (Some(rack), DeviceKind::AudioRack) => Processor::Rack(Box::new(Rack::effects(
            rack,
            &model.params,
            sample_rate,
            plugins,
        ))),
        _ => Processor::Device(create_device(model, sample_rate, plugins)),
    }
}

/// Make the processing instance of a device that is not a rack. Call this in the UI thread.
fn create_device(
    model: &DeviceModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Box<dyn Device> {
    let rate = sample_rate as f32;
    let params = &model.params;
    let is_old = model.old_ranges;
    match model.kind {
        DeviceKind::Plugin => plugins.effect(model, sample_rate),
        // A rack without chains: the input passes.
        DeviceKind::AudioRack => Box::new(Utility::new(
            rate,
            &sounder_dsp::param::defaults(&utility::PARAMS),
        )),
        DeviceKind::Eq => Box::new(Eq::new(rate, params)),
        DeviceKind::Compressor => Box::new(Compressor::new(rate, params)),
        DeviceKind::Gate => Box::new(Gate::new(rate, params).keep_hold(is_old)),
        DeviceKind::Delay => Box::new(Echo::new(rate, params)),
        DeviceKind::Reverb => Box::new(Reverb::new(rate, params)),
        DeviceKind::Filter => Box::new(FilterEffect::new(rate, params)),
        DeviceKind::Utility => Box::new(Utility::new(rate, params)),
        DeviceKind::Limiter => Box::new(LimiterEffect::new(rate, params)),
        DeviceKind::Glue => Box::new(Glue::new(rate, params)),
        DeviceKind::Multiband => Box::new(Multiband::new(rate, params)),
        DeviceKind::Saturator => Box::new(Saturator::new(rate, params)),
        DeviceKind::Clipper => Box::new(Clipper::new(rate, params)),
        DeviceKind::Overdrive => Box::new(Overdrive::new(rate, params)),
        DeviceKind::Distortion => Box::new(Distortion::new(rate, params)),
        DeviceKind::Redux => Box::new(Redux::new(rate, params)),
        DeviceKind::AutoFilter => Box::new(AutoFilter::new(rate, params)),
        DeviceKind::AutoPan => Box::new(AutoPan::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Chorus => Box::new(Ensemble::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Phaser => Box::new(Phaser::new(rate, params).keep_jumps(is_old)),
        DeviceKind::BeatRepeat => Box::new(BeatRepeat::new(rate, params)),
        DeviceKind::TimeShaper => Box::new(TimeShaper::new(rate, params)),
        DeviceKind::GrainDelay => Box::new(GrainDelay::new(rate, params)),
        DeviceKind::FilterDelay => Box::new(FilterDelay::new(rate, params)),
        DeviceKind::Vocoder => Box::new(Vocoder::new(rate, params).keep_jumps(is_old)),
        DeviceKind::Spectrum => Box::new(PassThrough),
        DeviceKind::Tuner => Box::new(TunerDevice::new(rate)),
        DeviceKind::Loudness => Box::new(LoudnessDevice::new(rate, params)),
        DeviceKind::Convolution => Box::new(crate::impulse::convolution_device(model, sample_rate)),
        DeviceKind::Lfo => Box::new(LfoModulator::new(rate, params)),
        DeviceKind::EnvelopeFollower => Box::new(EnvelopeFollower::new(rate, params)),
        DeviceKind::StepModulator => Box::new(StepModulator::new(rate, params)),
        DeviceKind::RandomModulator => Box::new(RandomModulator::new(rate, params)),
        DeviceKind::Patch => {
            let extras = sounder_patch::runtime::Extras {
                probes: Some(sounder_patch::probe::probes(
                    sounder_patch::probe::ProbeKey::Device(model.id.0),
                )),
                ..Default::default()
            };
            Box::new(match &model.patch {
                Some(patch) => PatchEffect::with_extras(patch, rate, params, &extras),
                None => PatchEffect::with_extras(
                    &sounder_patch::factory::init_effect(),
                    rate,
                    params,
                    &extras,
                ),
            })
        }
        // `DeviceChain::new` leaves the MIDI effects out: `MidiChain` has them.
        kind => unreachable!("{kind:?} is a MIDI effect"),
    }
}

/// The meter values of one device over one meter interval.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct DeviceMeter {
    /// The highest absolute output sample, as a linear gain.
    pub peak: f32,
    /// The largest gain reduction in dB: 0 or less. Only dynamics devices reduce the gain.
    pub reduction: f32,
    /// The processing time of the device in nanoseconds.
    pub nanos: u64,
    /// The last display value of the device (see `Device::display_value`).
    pub display: f32,
    /// The values of a loudness meter, or `None` for other devices.
    pub loudness: Option<Loudness>,
}

/// The side-chain input of a device: a copy of the signal of a source track for each block.
pub(crate) struct SideInput {
    /// The index of the source track in the render graph.
    pub source: usize,
    /// The point in the source track that gives the signal.
    pub tap: Tap,
    /// The delay that brings the source signal to the time of the device input.
    pub delay: DelayLine,
    /// The side-chain frames of the current block.
    pub buffer: Box<[(f32, f32)]>,
}

/// One device of a chain.
struct DeviceNode {
    id: DeviceId,
    kind: DeviceKind,
    params: Vec<f32>,
    device: Processor,
    /// The part of the device output in the result: 1 is on, 0 is bypassed.
    active: SmoothedValue,
    /// The dry path, with the latency of the device.
    dry: DelayLine,
    meter: DeviceMeter,
    /// The queue of the spectrum display, if the display shows this device.
    scope: Option<Producer<[f32; 2]>>,
    /// The points for the history on the panel, while the engine traces this device.
    trace: Option<Trace>,
    /// The side-chain source of the model: the track and the tap.
    sidechain: Option<Sidechain>,
    /// The side-chain input, after [`DeviceChain::connect_sidechain`].
    side: Option<SideInput>,
    /// The frames that the transport is ahead of the input of the device.
    lead: i64,
}

impl DeviceNode {
    /// Take the processor and its state from `previous`, and give it the
    /// parameter values of this node. `previous` gets the processor of this node.
    fn continue_from(&mut self, previous: &mut DeviceNode) {
        std::mem::swap(&mut self.device, &mut previous.device);
        // A running patch takes the program of the new one.
        if let (Some(running), Some(fresh)) = (
            patch_effect(self.device.device_mut()),
            patch_effect(previous.device.device_mut()),
        ) {
            running.take_from(fresh);
        }
        // A running reverb fades to the impulse of the new one.
        if self.device.device().instance_key() != previous.device.device().instance_key()
            && let (Some(running), Some(fresh)) = (
                convolution_reverb(self.device.device_mut()),
                convolution_reverb(previous.device.device_mut()),
            )
        {
            running.take_from(fresh);
        }
        self.device.device_mut().set_params(&self.params);
        // The running device has the lead of its old place in the chain.
        self.device.device_mut().set_transport_lead(self.lead);
        self.dry.copy_state_from(&previous.dry);
        self.active = crate::mixer::continued(previous.active, self.active.target());
        self.meter = previous.meter;
        self.trace = previous.trace.take();
    }

    /// Tell if the node is a modulator that is off, after its fade: the audio
    /// passes and nothing reads its output, so it does not run.
    fn is_idle_modulator(&self) -> bool {
        self.kind.is_modulator() && self.active.current() <= 0.0 && !self.active.is_moving()
    }

    /// Start or end the trace of the device. Does not allocate.
    fn set_traced(&mut self, on: bool, rate: f32) {
        if on != self.trace.is_some() {
            self.trace = on.then(|| Trace::new(rate));
            self.device.device_mut().set_traced(on);
        }
    }
}

/// The device chain of one channel.
#[derive(Default)]
pub(crate) struct DeviceChain {
    nodes: Vec<DeviceNode>,
    latency: u32,
    /// The next frame of the side-chain buffers in the current block.
    side_position: usize,
}

/// Send frames to the spectrum queue. A full queue drops the last ones: the display is slow.
fn send_scope(scope: &mut Producer<[f32; 2]>, frames: &[(f32, f32)]) {
    let count = frames.len().min(scope.slots());
    if let Ok(chunk) = scope.write_chunk_uninit(count) {
        chunk.fill_from_iter(frames.iter().map(|frame| [frame.0, frame.1]));
    }
}

/// Give the highest absolute sample of `frames` and `peak`.
fn level_of(frames: &[(f32, f32)], peak: f32) -> f32 {
    frames.iter().fold(peak, |peak, frame| {
        peak.max(frame.0.abs()).max(frame.1.abs())
    })
}

/// Give the parameter values of a device. A built-in device of an older
/// project has fewer values: the new ones have their defaults, so automation
/// of a new parameter finds the value to go back to.
fn full_params(model: &DeviceModel) -> Vec<f32> {
    let mut params = model.params.clone();
    if model.plugin.is_none()
        && let Some(new) = crate::plugins::model_params(model).get(params.len()..)
    {
        params.extend(new.iter().map(|info| info.default));
    }
    params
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
    /// [`Device::needs_audio_thread`]).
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

    /// Tell if each device of the chain is at rest (see [`Device::at_rest`]):
    /// a skip of silent blocks while the song plays changes no sound.
    pub(crate) fn at_rest(&self) -> bool {
        self.nodes.iter().all(|node| match &node.device {
            Processor::Device(device) => device.at_rest(),
            Processor::Rack(_) => false,
        })
    }

    /// Process a block of frames in place through all devices.
    ///
    /// Each device processes all frames before the next device starts. The
    /// result is the same as frame by frame: the devices do not share state.
    /// The parameters must not change inside the block: the caller splits the
    /// blocks at automation reads.
    pub(crate) fn process_block(&mut self, frames: &mut [(f32, f32)]) {
        if self.nodes.is_empty() {
            return;
        }
        let mut last = Instant::now();
        let offset = self.side_position;
        self.side_position = self.side_position.wrapping_add(frames.len());
        for node in &mut self.nodes {
            let mut peak = node.meter.peak;
            // A tuner can be silent while a person tunes: its display gets the input.
            let is_tuner = node.kind == DeviceKind::Tuner;
            if let Some(scope) = node.scope.as_mut().filter(|_| is_tuner) {
                send_scope(scope, frames);
            }
            // Silence in and no tail: the result and the state are the same as
            // with the calls (see `Device::skip_silence`).
            let quiet = silence::skips()
                && node.side.is_none()
                && !node.active.is_smoothing()
                && silence::is_silence(frames)
                && node.dry.is_clear();
            let is_idle = node.is_idle_modulator();
            let skipped = match &mut node.device {
                _ if is_idle => {
                    peak = level_of(frames, peak);
                    true
                }
                Processor::Device(device) => quiet && device.skip_silence(frames.len()),
                Processor::Rack(_) => false,
            };
            match &mut node.device {
                _ if skipped => {}
                Processor::Device(device) if node.side.is_none() && !node.active.is_smoothing() => {
                    // The bypass does not move: the device takes the whole part.
                    if node.active.current() >= 1.0 {
                        if node.dry.frames() > 0 {
                            // Keep the dry path filled for a later bypass fade.
                            for frame in frames.iter() {
                                node.dry.process(frame.0, frame.1);
                            }
                        }
                        device.process_frames(frames);
                    } else {
                        for part in frames.chunks_mut(crate::graph::MAX_BLOCK) {
                            let mut wet = [(0.0, 0.0); crate::graph::MAX_BLOCK];
                            let wet = &mut wet[..part.len()];
                            wet.copy_from_slice(part);
                            device.process_frames(wet);
                            let active = node.active.current();
                            for (frame, wet) in part.iter_mut().zip(wet.iter()) {
                                let dry = node.dry.process(frame.0, frame.1);
                                *frame = (
                                    dry.0 + (wet.0 - dry.0) * active,
                                    dry.1 + (wet.1 - dry.1) * active,
                                );
                            }
                        }
                    }
                    peak = level_of(frames, peak);
                }
                Processor::Device(device) => {
                    for (index, frame) in frames.iter_mut().enumerate() {
                        if let Some(side) = &node.side {
                            let (left, right) =
                                side.buffer.get(offset + index).copied().unwrap_or_default();
                            device.set_sidechain(left, right);
                        }
                        let wet = device.process(frame.0, frame.1);
                        let dry = node.dry.process(frame.0, frame.1);
                        let active = node.active.next_value();
                        *frame = (
                            dry.0 + (wet.0 - dry.0) * active,
                            dry.1 + (wet.1 - dry.1) * active,
                        );
                        peak = peak.max(frame.0.abs()).max(frame.1.abs());
                    }
                }
                Processor::Rack(rack) => {
                    // The rack processes the block. The dry path of the bypass
                    // takes the input frame by frame after it.
                    for part in frames.chunks_mut(crate::graph::MAX_BLOCK) {
                        let mut input = [(0.0, 0.0); crate::graph::MAX_BLOCK];
                        input[..part.len()].copy_from_slice(part);
                        rack.process_block(part);
                        for (frame, input) in part.iter_mut().zip(input) {
                            let dry = node.dry.process(input.0, input.1);
                            let active = node.active.next_value();
                            *frame = (
                                dry.0 + (frame.0 - dry.0) * active,
                                dry.1 + (frame.1 - dry.1) * active,
                            );
                            peak = peak.max(frame.0.abs()).max(frame.1.abs());
                        }
                    }
                }
            }
            node.meter.peak = peak;
            node.meter.reduction = node
                .meter
                .reduction
                .min(node.device.device().gain_reduction());
            node.meter.display = node.device.device().display_value();
            node.meter.loudness = node.device.device().loudness();
            if let Some(trace) = &mut node.trace {
                trace.add(frames.len(), node.device.device_mut());
            }
            if let Some(scope) = node.scope.as_mut().filter(|_| !is_tuner) {
                send_scope(scope, frames);
            }
            let now = Instant::now();
            node.meter.nanos += now.duration_since(last).as_nanos() as u64;
            last = now;
        }
    }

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

    /// Start the loudness values of device `id` again, also in a rack.
    pub(crate) fn reset_loudness(&mut self, id: DeviceId) {
        self.for_each_node(&mut |node| {
            if node.id == id {
                node.device.device_mut().reset_loudness();
            }
        });
    }

    /// Tell if the chain has the device, also in a rack.
    pub(crate) fn has_device(&self, id: DeviceId) -> bool {
        self.nodes.iter().any(|n| {
            n.id == id || matches!(&n.device, Processor::Rack(rack) if rack.has_device(id))
        })
    }
}

#[cfg(test)]
mod tests {
    use sounder_dsp::param::defaults;

    use super::*;
    use crate::plugins::NoPlugins;

    const RATE: u32 = 48_000;

    /// Process one frame through a chain.
    fn frame(chain: &mut DeviceChain, left: f32, right: f32) -> (f32, f32) {
        let mut frames = [(left, right)];
        chain.process_block(&mut frames);
        frames[0]
    }

    fn model(id: u32, kind: DeviceKind, changes: &[(usize, f32)]) -> DeviceModel {
        let mut params = defaults(device_params(kind));
        for (index, value) in changes {
            params[*index] = *value;
        }
        DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(id),
            kind,
            params,
            bypass: false,
            plugin: None,
            rack: None,
            impulse: None,
            patch: None,
        }
    }

    #[test]
    fn all_kinds_make_devices_with_their_parameters() {
        for kind in DeviceKind::ALL {
            let params = defaults(device_params(kind));
            let model = DeviceModel {
                old_ranges: false,
                modulation: Vec::new(),
                modulator: None,
                sidechain: None,
                id: DeviceId(1),
                kind,
                params: params.clone(),
                bypass: false,
                plugin: None,
                rack: None,
                impulse: None,
                patch: None,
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
        // The 4x of the distortion has the latency of 2x: no new graph.
        let fourfold = distortion::OVERSAMPLING;
        assert!(!param_changes_latency(DeviceKind::Distortion, fourfold));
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
            frame(&mut chain, 1.0, 1.0);
        }
        assert!((frame(&mut chain, 1.0, 1.0).0 - 0.5).abs() < 1e-3);
        assert!(chain.set_bypass(DeviceId(1), true));
        let fade: Vec<f32> = (0..1_000).map(|_| frame(&mut chain, 1.0, 1.0).0).collect();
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
        let out: Vec<f32> = (0..49).map(|_| frame(&mut chain, 0.25, 0.25).0).collect();
        assert_eq!(out[47], 0.0);
        assert_eq!(out[48], 0.25);
    }

    /// A distortion of version 33 has 51 values: it sounds as one with the
    /// defaults for the others, sample for sample.
    #[test]
    fn a_distortion_with_the_values_of_version_33_sounds_the_same() {
        let new = model(
            1,
            DeviceKind::Distortion,
            &[(3, 3.0), (20, 20.0), (31, 5.0)],
        );
        let mut old = new.clone();
        old.params.truncate(51);
        let mut chains = [new, old].map(|m| DeviceChain::new(&[m], RATE, &mut NoPlugins));
        for n in 0..4_000 {
            let x = (n as f32 * 0.05).sin();
            let [new, old] = &mut chains;
            assert_eq!(frame(new, x, 0.5 * x), frame(old, x, 0.5 * x));
        }
        // Automation of a new parameter finds the value to go back to.
        chains[1].automate_param(DeviceId(1), 55, 0.5);
        chains[1].restore_param(DeviceId(1), 55);
        assert_eq!(chains[1].nodes[0].params[55], 0.0);
    }

    /// An echo that waits in a loop keeps the chain awake: its output is silent before it.
    #[test]
    fn a_feedback_that_waits_does_not_sleep() {
        use sounder_dsp::effects::distortion::{BAND, COUNT};
        let band = BAND[0];
        let feedback = [
            (band.feedback, 0.9),
            (band.feedback_freq, 16.0),
            (COUNT, 0.0),
        ];
        let mut chain = DeviceChain::new(
            &[model(1, DeviceKind::Distortion, &feedback)],
            RATE,
            &mut NoPlugins,
        );
        assert!(chain.can_sleep());
        frame(&mut chain, 1.0, 1.0);
        for _ in 0..500 {
            frame(&mut chain, 0.0, 0.0);
        }
        assert!(!chain.can_sleep());
        for _ in 0..4 * RATE {
            frame(&mut chain, 0.0, 0.0);
        }
        assert!(chain.can_sleep() && chain.at_rest());
    }

    /// All repeats of a delay come out, also while the transport stands: the
    /// chain sleeps only after the last one.
    #[test]
    fn a_delay_sleeps_only_after_its_last_repeat() {
        use sounder_dsp::effects::echo;
        for reverse in [0.0, 1.0] {
            let changes = [
                (echo::SYNC, 0.0),
                (echo::TIME, 0.5),
                (echo::FEEDBACK, 0.5),
                (echo::REVERSE, reverse),
                (echo::MIX, 1.0),
            ];
            let mut chain = DeviceChain::new(
                &[model(1, DeviceKind::Delay, &changes)],
                RATE,
                &mut NoPlugins,
            );
            assert!(chain.can_sleep());
            frame(&mut chain, 1.0, 1.0);
            let mut repeats = 0;
            let mut seconds = 0;
            while !chain.can_sleep() {
                let peak = |peak: f32, x: f32| peak.max(x.abs());
                let frames = (0..RATE).map(|_| frame(&mut chain, 0.0, 0.0).0);
                let loud = frames.fold(0.0, peak) > 1e-5;
                repeats += usize::from(loud);
                seconds += 1;
                assert!(seconds < 200);
            }
            assert!(repeats > 5, "{repeats}");
            // Nobody can hear the rest.
            assert!((0..RATE).all(|_| frame(&mut chain, 0.0, 0.0).0.abs() < 2e-6));
        }
    }

    #[test]
    fn swap_moves_device_state_and_new_params() {
        let reverb = model(5, DeviceKind::Reverb, &[(reverb::MIX, 1.0)]);
        let mut old = DeviceChain::new(std::slice::from_ref(&reverb), RATE, &mut NoPlugins);
        frame(&mut old, 1.0, 1.0);
        for _ in 0..4_800 {
            frame(&mut old, 0.0, 0.0);
        }
        let mut new = DeviceChain::new(&[reverb], RATE, &mut NoPlugins);
        new.take_state_from(&mut old);
        // The tail continues in the new chain.
        let tail: f32 = (0..4_800).map(|_| frame(&mut new, 0.0, 0.0).0.abs()).sum();
        assert!(tail > 0.0);
    }

    #[test]
    fn set_param_reaches_device() {
        let mut chain =
            DeviceChain::new(&[model(2, DeviceKind::Utility, &[])], RATE, &mut NoPlugins);
        assert!(chain.set_param(DeviceId(2), utility::GAIN, -6.0206));
        for _ in 0..2_000 {
            frame(&mut chain, 1.0, 1.0);
        }
        assert!((frame(&mut chain, 1.0, 1.0).0 - 0.5).abs() < 1e-3);
        assert!(!chain.set_param(DeviceId(3), 0, 0.0));
        assert!(chain.has_device(DeviceId(2)));
    }

    #[test]
    fn a_noted_value_does_not_reach_the_device_until_a_restore() {
        let mut chain =
            DeviceChain::new(&[model(2, DeviceKind::Utility, &[])], RATE, &mut NoPlugins);
        let settle = |chain: &mut DeviceChain| {
            for _ in 0..2_000 {
                frame(chain, 1.0, 1.0);
            }
            frame(chain, 1.0, 1.0).0
        };
        assert!(chain.note_param(DeviceId(2), utility::GAIN, -6.0206));
        assert!((settle(&mut chain) - 1.0).abs() < 1e-3);
        chain.restore_param(DeviceId(2), utility::GAIN);
        assert!((settle(&mut chain) - 0.5).abs() < 1e-3);
        assert!(!chain.note_param(DeviceId(3), 0, 0.0));
    }

    /// RP-3: the parameters of a band or a point that is not there tell what turns it on.
    #[test]
    fn parts_that_are_not_there_have_idle_params() {
        use sounder_dsp::effects::{distortion, eq};
        let kind = DeviceKind::Distortion;
        let idle = |params: &[f32]| {
            let all = 0..device_params(kind).len();
            all.filter(|index| idle_param(kind, params, *index).is_some())
                .count()
        };
        let mut params = sounder_dsp::param::defaults(device_params(kind));
        let band = distortion::BAND[0].all().len();
        // One split less than bands.
        for (count, bands) in [(0.0, 3), (1.0, 2), (2.0, 1), (3.0, 0)] {
            params[distortion::COUNT] = count;
            assert_eq!(idle(&params), bands * (band + 1), "{count}");
        }
        assert_eq!(idle(&[]), 2 * (band + 1), "the default is 2 bands");
        let reason = |params: &[f32], index| idle_param(kind, params, index).unwrap().reason;
        assert_eq!(
            reason(&[], distortion::BAND[2].drive),
            "Band 3 does not run: `Bands` is 2. Set `Bands` to 3 or more."
        );
        assert_eq!(
            reason(&[], distortion::SPLIT + 2),
            "Split 3 does not run: `Bands` is 2. Set `Bands` to 4 or more."
        );

        // A point that is off is there. The points 5 to 8 are not in the default.
        let mut params = sounder_dsp::param::defaults(device_params(DeviceKind::Eq));
        params[eq::POINT[0].state] = eq::STATE_OFF;
        for index in 0..params.len() {
            let missing = eq::point_of(index).is_some_and(|point| point >= 4);
            let idle = idle_param(DeviceKind::Eq, &params, index);
            assert_eq!(idle.is_some(), missing, "{index}");
        }
        let idle = idle_param(DeviceKind::Eq, &params, eq::POINT[5].q).unwrap();
        assert_eq!(idle.switch, eq::POINT[5].state);
        assert_eq!(
            idle.reason,
            "The EQ has no point 6. Set `Point 6 state` to `On` to add it."
        );
        assert_eq!(idle_param(DeviceKind::Reverb, &[], 0), None);

        // The default curves of the time shaper have 4 and 3 points.
        let kind = DeviceKind::TimeShaper;
        for (curve, count) in [(time_shaper::TIME_CURVE, 4), (time_shaper::VOLUME_CURVE, 3)] {
            for point in 0..time_shaper::MAX_POINTS {
                for index in [curve.time(point), curve.value(point), curve.line(point)] {
                    let idle = idle_param(kind, &[], index);
                    assert_eq!(idle.is_some(), point >= count, "{index}");
                }
            }
        }
        let last = idle_param(kind, &[], time_shaper::VOLUME_CURVE.line(3)).unwrap();
        assert_eq!(
            last.reason,
            "The curve has no point 4. Set `Volume points` to 4 or more to add it."
        );
        assert_eq!(idle_param(kind, &[], time_shaper::MIX), None);
    }
}
