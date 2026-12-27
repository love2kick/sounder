//! The processing of a block in a chain.

use std::time::Instant;

use rtrb::Producer;
use sounder_dsp::{DelayLine, Device, SmoothedValue, silence};
use sounder_model::DeviceKind;

use super::DeviceChain;
use super::node::{DeviceNode, Processor};
use crate::rack::Rack;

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

impl DeviceChain {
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
            node.process(frames, offset);
            let now = Instant::now();
            node.meter.nanos += now.duration_since(last).as_nanos() as u64;
            last = now;
        }
    }
}

impl DeviceNode {
    /// Process a part of the block. `offset` is its first frame in the side-chain signal.
    fn process(&mut self, frames: &mut [(f32, f32)], offset: usize) {
        let mut peak = self.meter.peak;
        // A tuner can be silent while a person tunes: its display gets the input.
        let is_tuner = self.kind == DeviceKind::Tuner;
        if let Some(scope) = self.scope.as_mut().filter(|_| is_tuner) {
            send_scope(scope, frames);
        }
        // Silence in and no tail: the result and the state are the same as
        // with the calls (see `Device::skip_silence`).
        let quiet = silence::skips()
            && self.side.is_none()
            && !self.active.is_smoothing()
            && silence::is_silence(frames)
            && self.dry.is_clear();
        let is_idle = self.is_idle_modulator();
        let skipped = match &mut self.device {
            _ if is_idle => {
                peak = level_of(frames, peak);
                true
            }
            Processor::Device(device) => quiet && device.skip_silence(frames.len()),
            Processor::Rack(_) => false,
        };
        match &mut self.device {
            _ if skipped => {}
            Processor::Device(device) if self.side.is_none() && !self.active.is_smoothing() => {
                process_settled(
                    device.as_mut(),
                    &mut self.dry,
                    self.active.current(),
                    frames,
                );
                peak = level_of(frames, peak);
            }
            Processor::Device(device) => {
                let side = self
                    .side
                    .as_ref()
                    .map(|side| side.buffer.get(offset..).unwrap_or_default());
                let bypass = (&mut self.dry, &mut self.active);
                peak = process_moving(device.as_mut(), side, bypass, frames, peak);
            }
            Processor::Rack(rack) => {
                let bypass = (&mut self.dry, &mut self.active);
                peak = process_rack(rack, bypass, frames, peak);
            }
        }
        self.meter.peak = peak;
        self.meter.reduction = self
            .meter
            .reduction
            .min(self.device.device().gain_reduction());
        self.meter.display = self.device.device().display_value();
        self.meter.loudness = self.device.device().loudness();
        if let Some(trace) = &mut self.trace {
            trace.add(frames.len(), self.device.device_mut());
        }
        if let Some(scope) = self.scope.as_mut().filter(|_| !is_tuner) {
            send_scope(scope, frames);
        }
    }
}

/// Process a part with a device whose bypass does not move: `active` is 0 or 1.
fn process_settled(
    device: &mut dyn Device,
    dry: &mut DelayLine,
    active: f32,
    frames: &mut [(f32, f32)],
) {
    // The bypass does not move: the device takes the whole part.
    if active >= 1.0 {
        if dry.frames() > 0 {
            // Keep the dry path filled for a later bypass fade.
            for frame in frames.iter() {
                dry.process(frame.0, frame.1);
            }
        }
        device.process_frames(frames);
    } else {
        for part in frames.chunks_mut(crate::graph::MAX_BLOCK) {
            let mut wet = [(0.0, 0.0); crate::graph::MAX_BLOCK];
            let wet = &mut wet[..part.len()];
            wet.copy_from_slice(part);
            device.process_frames(wet);
            for (frame, wet) in part.iter_mut().zip(wet.iter()) {
                let dry = dry.process(frame.0, frame.1);
                *frame = (
                    dry.0 + (wet.0 - dry.0) * active,
                    dry.1 + (wet.1 - dry.1) * active,
                );
            }
        }
    }
}

/// Process a part frame by frame: the bypass fades or the device has a side-chain. Give the peak
/// from `peak` on.
fn process_moving(
    device: &mut dyn Device,
    side: Option<&[(f32, f32)]>,
    (dry_path, active): (&mut DelayLine, &mut SmoothedValue),
    frames: &mut [(f32, f32)],
    mut peak: f32,
) -> f32 {
    for (index, frame) in frames.iter_mut().enumerate() {
        if let Some(side) = side {
            let (left, right) = side.get(index).copied().unwrap_or_default();
            device.set_sidechain(left, right);
        }
        let wet = device.process(frame.0, frame.1);
        let dry = dry_path.process(frame.0, frame.1);
        let active = active.next_value();
        *frame = (
            dry.0 + (wet.0 - dry.0) * active,
            dry.1 + (wet.1 - dry.1) * active,
        );
        peak = peak.max(frame.0.abs()).max(frame.1.abs());
    }
    peak
}

/// Process a part with a rack. The dry path of the bypass takes the input frame by frame after
/// it. Give the peak from `peak` on.
fn process_rack(
    rack: &mut Rack,
    (dry_path, active): (&mut DelayLine, &mut SmoothedValue),
    frames: &mut [(f32, f32)],
    mut peak: f32,
) -> f32 {
    // The rack processes the block. The dry path of the bypass
    // takes the input frame by frame after it.
    for part in frames.chunks_mut(crate::graph::MAX_BLOCK) {
        let mut input = [(0.0, 0.0); crate::graph::MAX_BLOCK];
        input[..part.len()].copy_from_slice(part);
        rack.process_block(part);
        for (frame, input) in part.iter_mut().zip(input) {
            let dry = dry_path.process(input.0, input.1);
            let active = active.next_value();
            *frame = (
                dry.0 + (frame.0 - dry.0) * active,
                dry.1 + (frame.1 - dry.1) * active,
            );
            peak = peak.max(frame.0.abs()).max(frame.1.abs());
        }
    }
    peak
}
