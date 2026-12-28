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
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use serde::{Deserialize, Serialize};
use sounder_core::midi::ControlKind;
use sounder_dsp::{Device, Instrument, TransportInfo};

/// The number of frames in one plugin block.
pub const BLOCK_FRAMES: usize = 64;

/// The number of input events that one block can hold. More events in one block are lost.
pub(crate) const EVENT_CAPACITY: usize = 512;

/// The number of start values that one block sends to the plugin. It stays
/// well below [`EVENT_CAPACITY`] and the event limit of a plugin process, so
/// the events of the block also fit.
const START_VALUES_PER_BLOCK: usize = 128;

/// The number of MIDI keys.
const KEYS: usize = 128;

/// One step of an edit that the plugin made itself, for example in its window.
///
/// `Begin` and `End` are the press and the release of a control. Not every
/// plugin sends them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ParamEdit {
    /// The user holds the control now.
    Begin,
    /// The new value.
    Value(f32),
    /// The user released the control.
    End,
}

/// A parameter change that the plugin made itself, for example in its window.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ParamChange {
    /// The parameter index in the device.
    pub index: usize,
    /// The step of the edit.
    pub edit: ParamEdit,
}

/// The parameter values that a running plugin has, as far as Sounder knows:
/// the last value that Sounder sent or the plugin reported. The audio thread
/// writes them and the UI thread reads them.
///
/// Automation, clip envelopes and modulators move these values, but not the
/// values of the project. The host compares both before it saves a state.
#[derive(Debug)]
pub(crate) struct KnownValues(Vec<AtomicU32>);

impl KnownValues {
    /// Make a list for `count` parameters without a known value.
    pub(crate) fn new(count: usize) -> Arc<Self> {
        // NaN: Sounder sent no value.
        let none = f32::NAN.to_bits();
        Arc::new(Self((0..count).map(|_| AtomicU32::new(none)).collect()))
    }

    /// Give the known value of the parameter `index`, or NaN if there is none.
    pub(crate) fn get(&self, index: usize) -> f32 {
        (self.0.get(index)).map_or(f32::NAN, |v| f32::from_bits(v.load(Ordering::Relaxed)))
    }

    /// Note the value of the parameter `index`, like the audio thread.
    #[cfg(test)]
    pub(crate) fn set(&self, index: usize, value: f32) {
        self.0[index].store(value.to_bits(), Ordering::Relaxed);
    }

    /// Give the values of `base` that are not the known value of the plugin:
    /// index and base value.
    pub(crate) fn moved(&self, base: &[f32]) -> Vec<(usize, f32)> {
        self.0
            .iter()
            .zip(base)
            .enumerate()
            .filter_map(|(index, (known, base))| {
                let known = f32::from_bits(known.load(Ordering::Relaxed));
                (!known.is_nan() && known != *base).then_some((index, *base))
            })
            .collect()
    }
}

/// The part of the value range in which a report of a plugin repeats a value
/// that Sounder sent. The conversions of the values need it.
const ECHO_TOLERANCE: f32 = 1e-5;

/// The blocks after the last change of a held control in which the plugin
/// keeps the control: about 2 s at 48 kHz. It frees a control whose plugin
/// never tells the release.
const HOLD_BLOCKS: u64 = 1_500;

/// The values of one parameter in the last block with a value from Sounder.
#[derive(Debug, Clone, Copy)]
struct SentSpan {
    low: f32,
    high: f32,
    block: u64,
    tolerance: f32,
}

/// Tells an edit in a plugin window from a report that only repeats a value
/// of Sounder. Some plugins report each automation value back. Such a
/// report must not change the project.
#[derive(Debug)]
pub(crate) struct EchoFilter {
    known: Arc<KnownValues>,
    spans: Vec<SentSpan>,
    /// The block up to which the user holds each parameter in the plugin window.
    held: Vec<u64>,
    block: u64,
}

impl EchoFilter {
    /// Make a filter for parameters with the value ranges `ranges`. Call this
    /// in the UI thread: it allocates.
    pub(crate) fn new(known: Arc<KnownValues>, ranges: impl Iterator<Item = f32>) -> Self {
        let span = |range: f32| SentSpan {
            low: f32::NAN,
            high: f32::NAN,
            block: 0,
            tolerance: range.abs() * ECHO_TOLERANCE,
        };
        let spans: Vec<SentSpan> = ranges.map(span).collect();
        Self {
            known,
            held: vec![0; spans.len()],
            spans,
            block: 1,
        }
    }

    /// Note that the user holds (`true`) or released a control in the plugin window.
    pub(crate) fn hold(&mut self, index: usize, on: bool) {
        if let Some(until) = self.held.get_mut(index) {
            *until = if on { self.block + HOLD_BLOCKS } else { 0 };
        }
    }

    /// Tell if the user holds the control of a parameter in the plugin
    /// window. The plugin then gets no value of Sounder: it would move the
    /// control under the pointer back to an older value.
    pub(crate) fn is_held(&self, index: usize) -> bool {
        self.held
            .get(index)
            .is_some_and(|until| *until > self.block)
    }

    fn know(&self, index: usize, value: f32) {
        if let Some(slot) = self.known.0.get(index) {
            slot.store(value.to_bits(), Ordering::Relaxed);
        }
    }

    /// Note that Sounder sends `value` in this block.
    pub(crate) fn sent(&mut self, index: usize, value: f32) {
        let Some(span) = self.spans.get_mut(index) else {
            return;
        };
        if span.block != self.block {
            // The plugin can report the value of the block before late.
            let last = self.known.get(index);
            (span.low, span.high, span.block) = (last, last, self.block);
        }
        // `min` and `max` ignore NaN: the first value replaces it.
        span.low = span.low.min(value);
        span.high = span.high.max(value);
        self.know(index, value);
    }

    /// Tell if `value` that the plugin reports is an edit. An edit is then
    /// the known value.
    pub(crate) fn is_edit(&mut self, index: usize, value: f32) -> bool {
        let Some(span) = self.spans.get_mut(index) else {
            return false;
        };
        if value >= span.low - span.tolerance && value <= span.high + span.tolerance {
            return false;
        }
        (span.low, span.high) = (value, value);
        self.know(index, value);
        if self.is_held(index) {
            self.hold(index, true);
        }
        true
    }

    /// Start the next block.
    pub(crate) fn next_block(&mut self) {
        self.block += 1;
    }
}

/// Parameter values that go to a plugin over several blocks.
///
/// A plugin with many parameters gets more values than the event list of one
/// block holds. Each block sends [`START_VALUES_PER_BLOCK`] values.
#[derive(Debug, Default)]
pub(crate) struct PendingValues {
    values: Vec<f32>,
    /// The index of the next value to send. All are sent at `values.len()`.
    next: usize,
}

impl PendingValues {
    /// Hold all `params` to send. Call this in the UI thread: it allocates.
    pub(crate) fn new(params: &[f32]) -> Self {
        Self {
            values: params.to_vec(),
            next: 0,
        }
    }

    /// Hold room for `count` values with nothing to send. Call this in the UI
    /// thread: it allocates.
    pub(crate) fn idle(count: usize) -> Self {
        Self {
            values: vec![0.0; count],
            next: count,
        }
    }

    /// Send all `params` again. Does not allocate. Give `false` if the count
    /// is not the count of this list: then nothing changes.
    pub(crate) fn refill(&mut self, params: &[f32]) -> bool {
        if params.len() != self.values.len() {
            return false;
        }
        self.values.copy_from_slice(params);
        self.next = 0;
        true
    }

    /// Keep a newer value of a parameter that is not sent yet.
    pub(crate) fn update(&mut self, index: usize, value: f32) {
        if index >= self.next
            && let Some(pending) = self.values.get_mut(index)
        {
            *pending = value;
        }
    }

    /// Give the next part of the values to send, with their indexes.
    pub(crate) fn next_part(&mut self) -> impl Iterator<Item = (usize, f32)> + '_ {
        let start = self.next;
        let end = (start + START_VALUES_PER_BLOCK).min(self.values.len());
        self.next = end;
        (start..end).map(move |index| (index, self.values[index]))
    }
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
    /// Queue a note off at `frame` with a release velocity from 0 to 127.
    fn note_off(&mut self, frame: u32, pitch: u8, velocity: u8);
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
    /// End the processing on the audio thread (see [`Device::stop_processing`]). The default
    /// does nothing.
    fn stop(&mut self) {}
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
    /// Tells if the processor takes the audio input of the track. A stand-in
    /// keeps the value of the running processor, so the graph routes the same.
    takes_input: bool,
    /// The parameter values that the next blocks send to the plugin: the
    /// start values, or all values after a graph swap.
    pending: PendingValues,
    /// Tells if a worker thread can run the processor: a built-in Sounder
    /// synth in this process. Other plugins run on the audio thread.
    any_thread: bool,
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
        let takes_input = active.runner.channels().0 > 0;
        Self {
            key,
            role,
            latency: BLOCK_FRAMES as u32 + plugin_latency,
            position: 0,
            active: Some(Box::new(active)),
            transport: None,
            alive: Some(alive),
            takes_input,
            pending: PendingValues::default(),
            any_thread: false,
        }
    }

    /// Give the plugin the parameter values `params` for the start. Call this
    /// in the UI thread: it allocates.
    ///
    /// The next blocks send the values in parts of [`START_VALUES_PER_BLOCK`].
    /// A plugin with many parameters thus gets all of them.
    pub(crate) fn set_start_params(&mut self, params: &[f32]) {
        self.pending = PendingValues::new(params);
    }

    /// Send the next part of the pending values at the first frame of a
    /// block. The plugin process calls it before the events of each block.
    pub(crate) fn send_start_values(&mut self) {
        let Some(active) = &mut self.active else {
            return;
        };
        for (index, value) in self.pending.next_part() {
            active.runner.param(0, index, value);
        }
    }

    /// Make a stand-in. A graph swap gives it the real processor with the same `key`.
    ///
    /// `takes_input` is the value of the running processor (see
    /// [`AudioProcessor::takes_audio_input`]).
    pub fn stand_in(key: u64, role: Role, latency: u32, takes_input: bool) -> Self {
        Self {
            key,
            role,
            latency,
            position: 0,
            active: None,
            transport: None,
            alive: None,
            takes_input,
            pending: PendingValues::default(),
            any_thread: false,
        }
    }

    /// Let worker threads run the processor (`true`): only for a built-in
    /// Sounder synth in this process. A stand-in gets the value of the
    /// running processor.
    pub(crate) fn set_any_thread(&mut self, on: bool) {
        self.any_thread = on;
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
        if self.position == 0 {
            self.send_start_values();
        }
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
        // A pending value that is not sent yet must not undo this change.
        self.pending.update(index, value);
        if let Some((runner, frame)) = self.runner() {
            runner.param(frame, index, value);
        }
    }

    fn set_params(&mut self, params: &[f32]) {
        if !self.pending.refill(params) {
            for (index, value) in params.iter().enumerate() {
                self.set_param(index, *value);
            }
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

    fn stop_processing(&mut self) {
        if let Some(active) = &mut self.active {
            active.runner.stop();
        }
    }

    fn is_plugin(&self) -> bool {
        true
    }

    fn needs_audio_thread(&self) -> bool {
        !self.any_thread
    }

    fn instance_key(&self) -> u64 {
        self.key
    }

    fn is_stand_in(&self) -> bool {
        self.active.is_none()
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
        self.note_off_velocity(pitch, 0);
    }

    fn note_off_velocity(&mut self, pitch: u8, velocity: u8) {
        if let Some(active) = &mut self.active {
            active.held[usize::from(pitch.min(127))] = false;
        }
        if let Some((runner, frame)) = self.runner() {
            runner.note_off(frame, pitch, velocity);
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

    /// Copy the frames from the output block, with a new block at each block
    /// end: the same samples as one `step` for each frame,
    /// with one copy for each part of a block.
    fn next_frames(&mut self, out: &mut [(f32, f32)]) {
        let mut done = 0;
        while done < out.len() {
            if self.position == 0 {
                self.send_start_values();
            }
            let Some(active) = &mut self.active else {
                out[done..].fill((0.0, 0.0));
                return;
            };
            let position = self.position;
            let frames = (BLOCK_FRAMES - position).min(out.len() - done);
            if let Some((info, since)) = &mut self.transport {
                if position == 0 {
                    active.transport = Some(info.advanced(*since));
                }
                *since += frames as u32;
            }
            let part = position..position + frames;
            active.input[0][part.clone()].fill(0.0);
            active.input[1][part.clone()].fill(0.0);
            let outputs = active.output[0][part.clone()]
                .iter()
                .zip(&active.output[1][part]);
            for (frame, (left, right)) in out[done..done + frames].iter_mut().zip(outputs) {
                *frame = (*left, *right);
            }
            self.position += frames;
            done += frames;
            if self.position == BLOCK_FRAMES {
                self.position = 0;
                active.run_block();
            }
        }
    }

    /// Give the number of held notes. CLAP has no report of the playing
    /// voices, so the release tails do not count.
    fn active_voices(&self) -> usize {
        self.active
            .as_ref()
            .map_or(0, |a| a.held.iter().filter(|held| **held).count())
    }

    fn takes_audio_input(&self) -> bool {
        self.takes_input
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// A runner that keeps the last value of each parameter and drops the
    /// events after [`EVENT_CAPACITY`] in one block, as the real runners do.
    struct Values {
        values: Arc<Mutex<Vec<f32>>>,
        events: usize,
    }

    impl Runner for Values {
        fn param(&mut self, _frame: u32, index: usize, value: f32) {
            if self.events < EVENT_CAPACITY {
                self.events += 1;
                self.values.lock().unwrap()[index] = value;
            }
        }
        fn note_on(&mut self, _frame: u32, _pitch: u8, _velocity: u8) {}
        fn note_off(&mut self, _frame: u32, _pitch: u8, _velocity: u8) {}
        fn control(&mut self, _frame: u32, _kind: ControlKind, _value: u16) {}
        fn run(
            &mut self,
            _input: &mut [Vec<f32>; 2],
            _output: &mut [Vec<f32>; 2],
            _transport: Option<&TransportInfo>,
        ) -> bool {
            self.events = 0;
            true
        }
        fn reset(&mut self) {}
        fn channels(&self) -> (usize, usize) {
            (2, 2)
        }
    }

    #[test]
    fn a_report_of_a_sent_value_is_not_an_edit() {
        let known = KnownValues::new(2);
        let mut filter = EchoFilter::new(Arc::clone(&known), [1.0, 100.0].into_iter());
        assert!(filter.is_edit(0, 0.7), "Sounder sent no value");
        filter.sent(1, 28.0);
        assert!(!filter.is_edit(1, 28.0));
        assert_eq!(known.moved(&[0.7, 28.0]), []);

        // Automation moves the value: each report in the span is an echo.
        filter.next_block();
        filter.sent(1, 40.0);
        filter.sent(1, 45.0);
        for echo in [28.0, 41.0, 45.0, 45.000_01] {
            assert!(!filter.is_edit(1, echo), "{echo}");
        }
        assert_eq!(known.moved(&[0.7, 28.0]), [(1, 28.0)]);

        // An edit, and then an edit back to the value of the automation.
        assert!(filter.is_edit(1, 60.0));
        assert!(filter.is_edit(1, 45.0));
        assert_eq!(known.moved(&[0.7, 45.0]), []);
        assert!(!filter.is_edit(9, 1.0), "an unknown parameter");
    }

    #[test]
    fn a_held_control_stays_with_the_plugin_until_its_release() {
        let mut filter = EchoFilter::new(KnownValues::new(2), [1.0, 1.0].into_iter());
        assert!(!filter.is_held(0));
        filter.hold(0, true);
        assert!(filter.is_held(0) && !filter.is_held(1));
        filter.hold(0, false);
        assert!(!filter.is_held(0));
        assert!(!filter.is_held(9), "an unknown parameter");

        // Without a release, each change holds the control for some time more.
        filter.hold(0, true);
        for step in 0..3 {
            for _ in 0..HOLD_BLOCKS - 1 {
                filter.next_block();
            }
            assert!(filter.is_held(0));
            assert!(filter.is_edit(0, 0.1 * (step + 1) as f32));
        }
        for _ in 0..HOLD_BLOCKS {
            filter.next_block();
        }
        assert!(!filter.is_held(0));
    }

    #[test]
    fn all_start_values_of_600_parameters_reach_the_plugin() {
        let values = Arc::new(Mutex::new(vec![0.0; 600]));
        let runner = Values {
            values: Arc::clone(&values),
            events: 0,
        };
        let alive = Arc::new(AtomicBool::new(true));
        let mut processor = PluginProcessor::new(1, Role::Effect, Box::new(runner), 0, alive);
        let params: Vec<f32> = (0..600).map(|i| i as f32 / 600.0 + 0.001).collect();
        processor.set_start_params(&params);
        // A change before its start value is sent wins over the start value.
        processor.set_param(599, 0.25);
        for _ in 0..BLOCK_FRAMES * 6 {
            processor.process(0.0, 0.0);
        }
        assert_eq!(values.lock().unwrap()[550], params[550]);
        assert_eq!(values.lock().unwrap()[599], 0.25);

        // A graph swap sets all values again: also these come over several blocks.
        let mut swapped = params.clone();
        swapped[550] = 0.75;
        processor.set_params(&swapped);
        for _ in 0..BLOCK_FRAMES * 6 {
            processor.process(0.0, 0.0);
        }
        assert_eq!(values.lock().unwrap()[550], 0.75);
    }
    /// A runner that writes the block number and the frame to its output
    /// and keeps the transport beats of each block.
    struct Counter {
        blocks: f32,
        beats: Arc<Mutex<Vec<f64>>>,
    }

    impl Runner for Counter {
        fn param(&mut self, _frame: u32, _index: usize, _value: f32) {}
        fn note_on(&mut self, _frame: u32, _pitch: u8, _velocity: u8) {}
        fn note_off(&mut self, _frame: u32, _pitch: u8, _velocity: u8) {}
        fn control(&mut self, _frame: u32, _kind: ControlKind, _value: u16) {}
        fn run(
            &mut self,
            _input: &mut [Vec<f32>; 2],
            output: &mut [Vec<f32>; 2],
            transport: Option<&TransportInfo>,
        ) -> bool {
            self.blocks += 1.0;
            let [left, right] = output;
            left.fill(self.blocks);
            for (frame, right) in right.iter_mut().enumerate() {
                *right = frame as f32;
            }
            if let Some(transport) = transport {
                self.beats.lock().unwrap().push(transport.beats);
            }
            true
        }
        fn reset(&mut self) {}
        fn channels(&self) -> (usize, usize) {
            (2, 2)
        }
    }

    /// Render 5 blocks and a part of a block from a new instrument, in
    /// slices of `slice` frames (0 is frame by frame). Give the frames and
    /// the transport beats of each block.
    fn render_counter(slice: usize) -> (Vec<(f32, f32)>, Vec<f64>) {
        let beats = Arc::new(Mutex::new(Vec::new()));
        let runner = Counter {
            blocks: 0.0,
            beats: Arc::clone(&beats),
        };
        let alive = Arc::new(AtomicBool::new(true));
        let mut processor = PluginProcessor::new(1, Role::Instrument, Box::new(runner), 0, alive);
        processor.set_transport(&TransportInfo {
            playing: true,
            beats_per_frame: 0.001,
            ..TransportInfo::default()
        });
        let mut out = vec![(0.0, 0.0); BLOCK_FRAMES * 5 + 100];
        if slice == 0 {
            out.iter_mut().for_each(|f| *f = processor.next_frame());
        } else {
            out.chunks_mut(slice).for_each(|s| processor.next_frames(s));
        }
        let beats = beats.lock().unwrap().clone();
        (out, beats)
    }

    #[test]
    fn slices_give_the_frames_of_the_frame_steps() {
        let frames = render_counter(0);
        assert!(frames.1.len() >= 5);
        assert_eq!(frames.0[BLOCK_FRAMES * 2 + 3].1, 3.0);
        for slice in [1, 7, BLOCK_FRAMES, 1_000] {
            assert_eq!(render_counter(slice), frames, "slices of {slice}");
        }
    }
}
