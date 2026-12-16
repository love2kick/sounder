//! The audio thread side of a plugin: a [`Device`] and an [`Instrument`].
//!
//! The engine processes one frame at a time, but a plugin processes blocks.
//! Thus the processor collects [`BLOCK_FRAMES`] input frames, then calls the
//! plugin for one block, and gives the block result frame by frame during the
//! next block. This adds [`BLOCK_FRAMES`] frames of latency, which the latency
//! compensation of the engine removes. Note events and parameter changes keep
//! their frame position inside the block. Each block gives the plugin the
//! transport (tempo, song position, time signature) at its first frame.
//!
//! A [`Runner`] gives the plugin format side: [`crate::clap_runner`] for CLAP
//! and [`crate::vst3`] for VST3. All buffers are made before the processor
//! goes to the audio thread. The process path does not allocate.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sounder_core::midi::ControlKind;
use sounder_dsp::{Device, Instrument, TransportInfo};

/// The number of frames in one plugin block.
pub const BLOCK_FRAMES: usize = 64;

/// The number of input events that one block can hold. More events in one block are lost.
pub(crate) const EVENT_CAPACITY: usize = 512;

/// The number of MIDI keys.
const KEYS: usize = 128;

/// A parameter change that the plugin made itself, for example in its window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParamChange {
    /// The parameter index in the device.
    pub index: usize,
    /// The new value.
    pub value: f32,
}

/// The use of a plugin in the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// An effect in a device chain: it changes its input.
    Effect,
    /// An instrument of a MIDI track: notes play it.
    Instrument,
}

/// The plugin format side of a running processor: it gets the events of a
/// block and runs the plugin for the block. All calls happen in the audio
/// thread and must not allocate.
pub(crate) trait Runner: Send {
    /// Queue a change of the parameter `index` to `value` at `frame` of the block.
    fn param(&mut self, frame: u32, index: usize, value: f32);
    /// Queue a note on at `frame`.
    fn note_on(&mut self, frame: u32, pitch: u8, velocity: u8);
    /// Queue a note off at `frame`.
    fn note_off(&mut self, frame: u32, pitch: u8);
    /// Queue a controller value at `frame`.
    fn control(&mut self, frame: u32, kind: ControlKind, value: u16);
    /// Run one block of [`BLOCK_FRAMES`] frames. `transport` is the transport
    /// at the first frame. Give `false` if the plugin failed.
    fn run(
        &mut self,
        input: &mut [Vec<f32>; 2],
        output: &mut [Vec<f32>; 2],
        transport: Option<&TransportInfo>,
    ) -> bool;
    /// Stop all sound and clear the plugin buffers.
    fn reset(&mut self);
    /// The number of input channels (0, 1 or 2) and output channels (1 or 2).
    fn channels(&self) -> (usize, usize);
    /// The left and right buffers of the side-chain input of the next block,
    /// or `None` if the plugin has no side-chain input. The default is `None`.
    fn side(&mut self) -> Option<&mut [Vec<f32>; 2]> {
        None
    }
}

/// The plugin state of a running processor.
struct Active {
    runner: Box<dyn Runner>,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    held: [bool; KEYS],
    /// The transport at the first frame of the block, or `None` before the engine tells it.
    transport: Option<TransportInfo>,
    /// Tells if the plugin failed. Then the output is silent.
    failed: bool,
}

/// The audio thread side of one plugin instance.
///
/// A processor without a plugin is a stand-in: an effect passes the signal
/// through, an instrument is silent. A graph swap moves the real processor to
/// the new graph (see [`Device::instance_key`]).
pub struct PluginProcessor {
    key: u64,
    role: Role,
    latency: u32,
    position: usize,
    active: Option<Box<Active>>,
    /// The last transport from the engine and the number of frames since then.
    transport: Option<(TransportInfo, u32)>,
    /// Set to `false` when the processor is dropped. The host then frees the instance.
    alive: Option<Arc<AtomicBool>>,
}

impl PluginProcessor {
    /// Make a processor for a running plugin. Call this in the UI thread: it allocates.
    ///
    /// `plugin_latency` is the latency that the plugin reports.
    pub(crate) fn new(
        key: u64,
        role: Role,
        runner: Box<dyn Runner>,
        plugin_latency: u32,
        alive: Arc<AtomicBool>,
    ) -> Self {
        let active = Active {
            runner,
            input: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            output: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            held: [false; KEYS],
            transport: None,
            failed: false,
        };
        Self {
            key,
            role,
            latency: BLOCK_FRAMES as u32 + plugin_latency,
            position: 0,
            active: Some(Box::new(active)),
            transport: None,
            alive: Some(alive),
        }
    }

    /// Make a stand-in. A graph swap gives it the real processor with the same `key`.
    pub fn stand_in(key: u64, role: Role, latency: u32) -> Self {
        Self {
            key,
            role,
            latency,
            position: 0,
            active: None,
            transport: None,
            alive: None,
        }
    }

    /// Tell if the processor has a plugin.
    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    /// Set the frame inside the block for the events that follow. The plugin
    /// process uses this: it gets whole blocks with events at their frames.
    pub(crate) fn set_event_frame(&mut self, frame: usize) {
        self.position = frame.min(BLOCK_FRAMES - 1);
    }

    /// Run one whole block at once, in the plugin process.
    ///
    /// `input` and `output` have [`BLOCK_FRAMES`] frames for each side.
    /// `transport` is the transport at the first frame. The events since the
    /// last block go to the plugin with this block. A stand-in gives silence.
    pub(crate) fn run_whole_block(
        &mut self,
        input: [&[f32]; 2],
        output: [&mut [f32]; 2],
        transport: Option<&TransportInfo>,
    ) {
        self.position = 0;
        let [out_left, out_right] = output;
        let Some(active) = &mut self.active else {
            out_left.fill(0.0);
            out_right.fill(0.0);
            return;
        };
        active.transport = transport.copied();
        active.input[0].copy_from_slice(input[0]);
        active.input[1].copy_from_slice(input[1]);
        active.run_block();
        out_left.copy_from_slice(&active.output[0]);
        out_right.copy_from_slice(&active.output[1]);
    }

    /// Process one frame: give the output of the frame one block ago.
    fn step(&mut self, left: f32, right: f32) -> (f32, f32) {
        let Some(active) = &mut self.active else {
            return match self.role {
                Role::Effect => (left, right),
                Role::Instrument => (0.0, 0.0),
            };
        };
        let position = self.position;
        if let Some((info, since)) = &mut self.transport {
            if position == 0 {
                active.transport = Some(info.advanced(*since));
            }
            *since += 1;
        }
        active.input[0][position] = left;
        active.input[1][position] = right;
        let out = (active.output[0][position], active.output[1][position]);
        self.position += 1;
        if self.position == BLOCK_FRAMES {
            self.position = 0;
            active.run_block();
        }
        out
    }

    /// Give the runner and the frame for a new event, or `None` for a stand-in.
    fn runner(&mut self) -> Option<(&mut (dyn Runner + 'static), u32)> {
        let frame = self.position as u32;
        self.active
            .as_mut()
            .map(|active| (active.runner.as_mut(), frame))
    }
}

impl Active {
    /// Run the plugin for one block: input buffers in, output buffers out.
    fn run_block(&mut self) {
        let (inputs, outputs) = self.runner.channels();
        if inputs == 1 {
            let [left, right] = &mut self.input;
            for (left, right) in left.iter_mut().zip(right.iter()) {
                *left = 0.5 * (*left + *right);
            }
        }
        if !self
            .runner
            .run(&mut self.input, &mut self.output, self.transport.as_ref())
        {
            self.failed = true;
        }
        if self.failed {
            for channel in &mut self.output {
                channel.fill(0.0);
            }
        } else if outputs == 1 {
            let (left, right) = self.output.split_at_mut(1);
            right[0].copy_from_slice(&left[0]);
        }
    }
}

impl Device for PluginProcessor {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some((runner, frame)) = self.runner() {
            runner.param(frame, index, value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        match self.role {
            Role::Effect => self.step(left, right),
            Role::Instrument => {
                let (l, r) = self.step(0.0, 0.0);
                (left + l, right + r)
            }
        }
    }

    fn latency(&self) -> u32 {
        self.latency
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = Some((*transport, 0));
    }

    fn reset(&mut self) {
        if let Some(active) = &mut self.active {
            active.runner.reset();
        }
    }

    fn instance_key(&self) -> u64 {
        self.key
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        let position = self.position;
        if let Some(side) = self.active.as_mut().and_then(|a| a.runner.side()) {
            side[0][position] = left;
            side[1][position] = right;
        }
    }
}

impl Instrument for PluginProcessor {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        if let Some(active) = &mut self.active {
            active.held[usize::from(pitch.min(127))] = true;
        }
        if let Some((runner, frame)) = self.runner() {
            runner.note_on(frame, pitch, velocity);
        }
    }

    fn note_off(&mut self, pitch: u8) {
        if let Some(active) = &mut self.active {
            active.held[usize::from(pitch.min(127))] = false;
        }
        if let Some((runner, frame)) = self.runner() {
            runner.note_off(frame, pitch);
        }
    }

    fn release_all(&mut self) {
        for key in 0..KEYS as u8 {
            if self
                .active
                .as_ref()
                .is_some_and(|a| a.held[usize::from(key)])
            {
                self.note_off(key);
            }
        }
    }

    fn next_frame(&mut self) -> (f32, f32) {
        self.step(0.0, 0.0)
    }

    /// Give the number of held notes. CLAP has no report of the playing
    /// voices, so the release tails do not count.
    fn active_voices(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, |a| a.held.iter().filter(|held| **held).count())
    }

    fn takes_audio_input(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.runner.channels().0 > 0)
    }

    fn next_frame_input(&mut self, input: (f32, f32)) -> (f32, f32) {
        self.step(input.0, input.1)
    }

    fn control(&mut self, kind: ControlKind, value: u16) {
        if let Some((runner, frame)) = self.runner() {
            runner.control(frame, kind, value);
        }
    }
}

impl Drop for PluginProcessor {
    fn drop(&mut self) {
        // Free the plugin processor first: then the host can deactivate the instance.
        drop(self.active.take());
        if let Some(alive) = &self.alive {
            alive.store(false, Ordering::Release);
        }
    }
}
