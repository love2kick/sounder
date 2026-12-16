//! The audio thread side of a plugin: a [`Device`] and an [`Instrument`].
//!
//! The engine processes one frame at a time, but a CLAP plugin processes
//! blocks. Thus the processor collects [`BLOCK_FRAMES`] input frames, then
//! calls the plugin for one block, and gives the block result frame by frame
//! during the next block. This adds [`BLOCK_FRAMES`] frames of latency, which
//! the latency compensation of the engine removes. Note events and parameter
//! changes keep their frame position inside the block. Each block gives the
//! plugin the transport (tempo, song position, time signature) at its first frame.
//!
//! All buffers are made before the processor goes to the audio thread. The
//! process path does not allocate.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use clack_host::events::event_types::{
    MidiEvent, NoteExpressionEvent, NoteExpressionType, NoteOffEvent, NoteOnEvent, ParamValueEvent,
    TransportEvent, TransportFlags,
};
use clack_host::events::spaces::CoreEventSpace;
use clack_host::events::{EventFlags, EventHeader, Match, Pckn};
use clack_host::prelude::*;
use clack_host::utils::BeatTime;
use rtrb::Producer;
use sounder_core::midi::{BEND_CENTER, BEND_MAX, ControlKind, MPE_BEND_RANGE};
use sounder_dsp::{Device, Instrument, TransportInfo};

use crate::host::SounderHost;

/// The number of frames in one plugin block.
pub const BLOCK_FRAMES: usize = 64;

/// The number of input events that one block can hold. More events in one block are lost.
const EVENT_CAPACITY: usize = 512;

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

/// The audio buffers and the plugin of a running processor.
pub(crate) struct Running {
    pub(crate) processor: PluginAudioProcessor<SounderHost>,
    /// The parameter ID for each parameter index.
    pub(crate) param_ids: Vec<ClapId>,
    /// The number of input channels (0, 1 or 2) and output channels (1 or 2).
    pub(crate) channels: (usize, usize),
    pub(crate) changes: Producer<ParamChange>,
}

/// The plugin state of a running processor.
struct Active {
    running: Running,
    input: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    in_ports: AudioPorts,
    out_ports: AudioPorts,
    events: EventBuffer,
    event_count: usize,
    out_events: EventBuffer,
    held: [bool; KEYS],
    steady_time: u64,
    /// The transport at the first frame of the block, or `None` before the engine tells it.
    transport: Option<TransportEvent>,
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
        running: Running,
        plugin_latency: u32,
        alive: Arc<AtomicBool>,
    ) -> Self {
        let (inputs, outputs) = running.channels;
        let active = Active {
            input: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            output: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            in_ports: AudioPorts::with_capacity(inputs.max(1), 1),
            out_ports: AudioPorts::with_capacity(outputs.max(1), 1),
            events: EventBuffer::with_capacity(EVENT_CAPACITY),
            event_count: 0,
            out_events: EventBuffer::with_capacity(EVENT_CAPACITY),
            held: [false; KEYS],
            steady_time: 0,
            transport: None,
            failed: false,
            running,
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
        active.transport = transport.map(clap_transport);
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
                active.transport = Some(clap_transport(&info.advanced(*since)));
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

    fn push_event<E: AsRef<UnknownEvent>>(&mut self, event: &E) {
        if let Some(active) = &mut self.active
            && active.event_count < EVENT_CAPACITY
        {
            active.events.push(event);
            active.event_count += 1;
        }
    }

    fn time(&self) -> u32 {
        self.position as u32
    }
}

impl Active {
    /// Run the plugin for one block: input buffers in, output buffers out.
    fn run_block(&mut self) {
        let (inputs, outputs) = self.running.channels;
        if inputs == 1 {
            let [left, right] = &mut self.input;
            for (left, right) in left.iter_mut().zip(right.iter()) {
                *left = 0.5 * (*left + *right);
            }
        }
        let result = {
            let input_events = InputEvents::from_buffer(&self.events);
            let mut output_events = OutputEvents::from_buffer(&mut self.out_events);
            let input_audio = self.in_ports.with_input_buffers((inputs > 0).then(|| {
                AudioPortBuffer {
                    latency: 0,
                    channels: AudioPortBufferType::f32_input_only(
                        self.input
                            .iter_mut()
                            .take(inputs)
                            .map(|b| InputChannel::variable(b.as_mut_slice())),
                    ),
                }
            }));
            let mut output_audio = self.out_ports.with_output_buffers([AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_output_only(
                    self.output
                        .iter_mut()
                        .take(outputs)
                        .map(|b| b.as_mut_slice()),
                ),
            }]);
            match self.running.processor.ensure_processing_started() {
                Ok(started) => started
                    .process(
                        &input_audio,
                        &mut output_audio,
                        &input_events,
                        &mut output_events,
                        Some(self.steady_time),
                        self.transport.as_ref(),
                    )
                    .is_ok(),
                Err(_) => false,
            }
        };
        if !result {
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
        self.read_output_events();
        self.events.clear();
        self.event_count = 0;
        self.steady_time += BLOCK_FRAMES as u64;
    }

    /// Send the parameter changes of the plugin to the UI thread.
    fn read_output_events(&mut self) {
        for event in &self.out_events {
            let Some(CoreEventSpace::ParamValue(change)) = event.as_core_event() else {
                continue;
            };
            let Some(id) = change.param_id() else {
                continue;
            };
            if let Some(index) = self.running.param_ids.iter().position(|p| *p == id) {
                // A full queue drops the change: the UI thread reads it late.
                let _ = self.running.changes.push(ParamChange {
                    index,
                    value: change.value() as f32,
                });
            }
        }
        self.out_events.clear();
    }
}

/// Give the CLAP transport event for the transport `info`.
fn clap_transport(info: &TransportInfo) -> TransportEvent {
    let mut flags = TransportFlags::HAS_TEMPO
        | TransportFlags::HAS_BEATS_TIMELINE
        | TransportFlags::HAS_TIME_SIGNATURE;
    if info.playing {
        flags |= TransportFlags::IS_PLAYING;
    }
    TransportEvent {
        header: EventHeader::new_core(0, EventFlags::empty()),
        flags,
        song_pos_beats: BeatTime::from_float(info.beats),
        song_pos_seconds: BeatTime::from_int(0),
        tempo: info.tempo,
        tempo_inc: 0.0,
        loop_start_beats: BeatTime::from_int(0),
        loop_end_beats: BeatTime::from_int(0),
        loop_start_seconds: BeatTime::from_int(0),
        loop_end_seconds: BeatTime::from_int(0),
        bar_start: BeatTime::from_float(info.bar_start()),
        bar_number: info.bar_number(),
        time_signature_numerator: info.numerator,
        time_signature_denominator: info.denominator,
    }
}

impl Device for PluginProcessor {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(id) = self
            .active
            .as_ref()
            .and_then(|a| a.running.param_ids.get(index).copied())
        else {
            return;
        };
        let event = ParamValueEvent::new(self.time(), id, Pckn::match_all(), f64::from(value));
        self.push_event(&event);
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
            active.running.processor.reset();
        }
    }

    fn instance_key(&self) -> u64 {
        self.key
    }
}

impl Instrument for PluginProcessor {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        let key = usize::from(pitch.min(127));
        if let Some(active) = &mut self.active {
            active.held[key] = true;
        }
        let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
        let event = NoteOnEvent::new(self.time(), pckn, f64::from(velocity) / 127.0);
        self.push_event(&event);
    }

    fn note_off(&mut self, pitch: u8) {
        let key = usize::from(pitch.min(127));
        if let Some(active) = &mut self.active {
            active.held[key] = false;
        }
        let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
        let event = NoteOffEvent::new(self.time(), pckn, 0.0);
        self.push_event(&event);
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

    /// Send the value as a MIDI 1.0 message on channel 1. A plugin that
    /// does not take MIDI on its note port ignores it.
    ///
    /// The note expressions (MPE pitch bend and slide) go as CLAP note
    /// expressions (tuning and brightness) of the note. The key pressure goes
    /// as a MIDI message and as the pressure expression of the note.
    fn control(&mut self, kind: ControlKind, value: u16) {
        let byte = |value: u16| value.min(127) as u8;
        let time = self.time();
        let expression = |pitch: u8, kind: NoteExpressionType, value: f64| {
            let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
            NoteExpressionEvent::new(time, pckn, kind, value)
        };
        let data = match kind {
            ControlKind::NoteBend(pitch) => {
                let semitones = (f64::from(value.min(BEND_MAX)) - f64::from(BEND_CENTER))
                    / f64::from(BEND_CENTER)
                    * f64::from(MPE_BEND_RANGE);
                let event = expression(pitch, NoteExpressionType::Tuning, semitones);
                self.push_event(&event);
                return;
            }
            ControlKind::NoteSlide(pitch) => {
                let event = expression(
                    pitch,
                    NoteExpressionType::Brightness,
                    f64::from(byte(value)) / 127.0,
                );
                self.push_event(&event);
                return;
            }
            ControlKind::PolyPressure(pitch) => {
                let event = expression(
                    pitch,
                    NoteExpressionType::Pressure,
                    f64::from(byte(value)) / 127.0,
                );
                self.push_event(&event);
                [0xa0, pitch & 0x7f, byte(value)]
            }
            ControlKind::PitchBend => [0xe0, (value & 0x7f) as u8, (value >> 7 & 0x7f) as u8],
            ControlKind::Cc(controller) => [0xb0, controller & 0x7f, byte(value)],
            ControlKind::ChannelPressure => [0xd0, byte(value), 0],
        };
        let event = MidiEvent::new(self.time(), 0, data);
        self.push_event(&event);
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
