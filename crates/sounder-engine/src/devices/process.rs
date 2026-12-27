//! The processing of a block in a chain.

use std::time::Instant;

use rtrb::Producer;
use sounder_dsp::silence;
use sounder_model::DeviceKind;

use super::DeviceChain;
use super::node::Processor;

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
}
