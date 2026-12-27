//! A device in a chain: the processor, the bypass, the delay and the meters.

use rtrb::Producer;
use sounder_dsp::loudness::Loudness;
use sounder_dsp::{Convolution, DelayLine, Device, SmoothedValue};
use sounder_model::{DeviceId, DeviceKind, Sidechain, Tap};
use sounder_patch::PatchEffect;

use crate::rack::Rack;
use crate::trace::Trace;

/// The patch of a device: a Sounder Patch effect.
fn patch_effect(device: &mut dyn Device) -> Option<&mut PatchEffect> {
    device.device_any_mut()?.downcast_mut::<PatchEffect>()
}

/// The convolution reverb of a device.
fn convolution_reverb(device: &mut dyn Device) -> Option<&mut Convolution> {
    device.device_any_mut()?.downcast_mut::<Convolution>()
}

/// The processing instance of a device: a device or an audio effect rack.
pub(super) enum Processor {
    Device(Box<dyn Device>),
    Rack(Box<Rack>),
}

impl Processor {
    pub(super) fn device(&self) -> &dyn Device {
        match self {
            Self::Device(device) => device.as_ref(),
            Self::Rack(rack) => rack.as_ref(),
        }
    }

    pub(super) fn device_mut(&mut self) -> &mut dyn Device {
        match self {
            Self::Device(device) => device.as_mut(),
            Self::Rack(rack) => rack.as_mut(),
        }
    }

    pub(super) fn rack_mut(&mut self) -> Option<&mut Rack> {
        match self {
            Self::Rack(rack) => Some(rack),
            Self::Device(_) => None,
        }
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
pub(super) struct DeviceNode {
    pub(super) id: DeviceId,
    pub(super) kind: DeviceKind,
    pub(super) params: Vec<f32>,
    pub(super) device: Processor,
    /// The part of the device output in the result: 1 is on, 0 is bypassed.
    pub(super) active: SmoothedValue,
    /// The dry path, with the latency of the device.
    pub(super) dry: DelayLine,
    pub(super) meter: DeviceMeter,
    /// The queue of the spectrum display, if the display shows this device.
    pub(super) scope: Option<Producer<[f32; 2]>>,
    /// The points for the history on the panel, while the engine traces this device.
    pub(super) trace: Option<Trace>,
    /// The side-chain source of the model: the track and the tap.
    pub(super) sidechain: Option<Sidechain>,
    /// The side-chain input, after [`DeviceChain::connect_sidechain`](super::DeviceChain::connect_sidechain).
    pub(super) side: Option<SideInput>,
    /// The frames that the transport is ahead of the input of the device.
    pub(super) lead: i64,
}

impl DeviceNode {
    /// Take the processor and its state from `previous`, and give it the
    /// parameter values of this node. `previous` gets the processor of this node.
    pub(super) fn continue_from(&mut self, previous: &mut DeviceNode) {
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
    pub(super) fn is_idle_modulator(&self) -> bool {
        self.kind.is_modulator() && self.active.current() <= 0.0 && !self.active.is_moving()
    }

    /// Start or end the trace of the device. Does not allocate.
    pub(super) fn set_traced(&mut self, on: bool, rate: f32) {
        if on != self.trace.is_some() {
            self.trace = on.then(|| Trace::new(rate));
            self.device.device_mut().set_traced(on);
        }
    }
}
