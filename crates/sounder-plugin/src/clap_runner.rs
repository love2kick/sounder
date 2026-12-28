//! The CLAP side of a [`PluginProcessor`](crate::PluginProcessor): CLAP events
//! and the CLAP process call.

use std::thread::{self, ThreadId};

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
use sounder_dsp::TransportInfo;

use crate::host::SounderHost;
use crate::processor::{BLOCK_FRAMES, EVENT_CAPACITY, EchoFilter, ParamChange, ParamEdit, Runner};

/// The audio processor and the buffers of a running CLAP plugin.
pub(crate) struct ClapRunner {
    processor: PluginAudioProcessor<SounderHost>,
    /// The parameter ID for each parameter index.
    param_ids: Vec<ClapId>,
    /// The number of input channels (0, 1 or 2) and output channels (1 or 2).
    channels: (usize, usize),
    changes: Producer<ParamChange>,
    echo: EchoFilter,
    in_ports: AudioPorts,
    out_ports: AudioPorts,
    events: EventBuffer,
    event_count: usize,
    out_events: EventBuffer,
    steady_time: u64,
    /// The thread that made the plugin: its main thread.
    main_thread: ThreadId,
}

impl ClapRunner {
    /// Make the runner. Call this in the UI thread: it allocates.
    pub(crate) fn new(
        processor: PluginAudioProcessor<SounderHost>,
        param_ids: Vec<ClapId>,
        channels: (usize, usize),
        changes: Producer<ParamChange>,
        echo: EchoFilter,
    ) -> Self {
        let (inputs, outputs) = channels;
        Self {
            processor,
            param_ids,
            channels,
            changes,
            echo,
            in_ports: AudioPorts::with_capacity(inputs.max(1), 1),
            out_ports: AudioPorts::with_capacity(outputs.max(1), 1),
            events: EventBuffer::with_capacity(EVENT_CAPACITY),
            event_count: 0,
            out_events: EventBuffer::with_capacity(EVENT_CAPACITY),
            steady_time: 0,
            main_thread: thread::current().id(),
        }
    }

    fn push_event<E: AsRef<UnknownEvent>>(&mut self, event: &E) {
        if self.event_count < EVENT_CAPACITY {
            self.events.push(event);
            self.event_count += 1;
        }
    }

    /// Send the parameter changes of the plugin to the UI thread.
    fn read_output_events(&mut self) {
        for event in &self.out_events {
            let (id, edit) = match event.as_core_event() {
                Some(CoreEventSpace::ParamValue(change)) => {
                    (change.param_id(), ParamEdit::Value(change.value() as f32))
                }
                Some(CoreEventSpace::ParamGestureBegin(gesture)) => {
                    (gesture.param_id(), ParamEdit::Begin)
                }
                Some(CoreEventSpace::ParamGestureEnd(gesture)) => {
                    (gesture.param_id(), ParamEdit::End)
                }
                _ => continue,
            };
            let Some(index) = id.and_then(|id| self.param_ids.iter().position(|p| *p == id)) else {
                continue;
            };
            match edit {
                ParamEdit::Begin => self.echo.hold(index, true),
                ParamEdit::End => self.echo.hold(index, false),
                ParamEdit::Value(value) => {
                    if !self.echo.is_edit(index, value) {
                        continue;
                    }
                }
            }
            // A full queue drops the change: the UI thread reads it late.
            let _ = self.changes.push(ParamChange { index, edit });
        }
        self.out_events.clear();
        self.echo.next_block();
    }
}

impl Runner for ClapRunner {
    fn param(&mut self, frame: u32, index: usize, value: f32) {
        if self.echo.is_held(index) {
            return;
        }
        if let Some(id) = self.param_ids.get(index).copied() {
            let event = ParamValueEvent::new(frame, id, Pckn::match_all(), f64::from(value));
            self.push_event(&event);
            self.echo.sent(index, value);
        }
    }

    fn note_on(&mut self, frame: u32, pitch: u8, velocity: u8) {
        let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
        let event = NoteOnEvent::new(frame, pckn, f64::from(velocity) / 127.0);
        self.push_event(&event);
    }

    fn note_off(&mut self, frame: u32, pitch: u8, velocity: u8) {
        let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
        let event = NoteOffEvent::new(frame, pckn, f64::from(velocity) / 127.0);
        self.push_event(&event);
    }

    /// Send the value as a MIDI 1.0 message on channel 1. A plugin that
    /// does not take MIDI on its note port ignores it.
    ///
    /// The note expressions (MPE pitch bend and slide) go as CLAP note
    /// expressions (tuning and brightness) of the note. The key pressure goes
    /// as a MIDI message and as the pressure expression of the note.
    fn control(&mut self, frame: u32, kind: ControlKind, value: u16) {
        let byte = |value: u16| value.min(127) as u8;
        let expression = |pitch: u8, kind: NoteExpressionType, value: f64| {
            let pckn = Pckn::new(0u16, 0u16, u16::from(pitch), Match::All);
            NoteExpressionEvent::new(frame, pckn, kind, value)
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
        let event = MidiEvent::new(frame, 0, data);
        self.push_event(&event);
    }

    fn run(
        &mut self,
        input: &mut [Vec<f32>; 2],
        output: &mut [Vec<f32>; 2],
        transport: Option<&TransportInfo>,
    ) -> bool {
        let (inputs, outputs) = self.channels;
        let transport = transport.map(clap_transport);
        let result = {
            let input_events = InputEvents::from_buffer(&self.events);
            let mut output_events = OutputEvents::from_buffer(&mut self.out_events);
            let input_audio = self.in_ports.with_input_buffers((inputs > 0).then(|| {
                AudioPortBuffer {
                    latency: 0,
                    channels: AudioPortBufferType::f32_input_only(
                        input
                            .iter_mut()
                            .take(inputs)
                            .map(|b| InputChannel::variable(b.as_mut_slice())),
                    ),
                }
            }));
            let mut output_audio = self.out_ports.with_output_buffers([AudioPortBuffer {
                latency: 0,
                channels: AudioPortBufferType::f32_output_only(
                    output.iter_mut().take(outputs).map(|b| b.as_mut_slice()),
                ),
            }]);
            match self.processor.ensure_processing_started() {
                Ok(started) => started
                    .process(
                        &input_audio,
                        &mut output_audio,
                        &input_events,
                        &mut output_events,
                        Some(self.steady_time),
                        transport.as_ref(),
                    )
                    .is_ok(),
                Err(_) => false,
            }
        };
        self.read_output_events();
        self.events.clear();
        self.event_count = 0;
        self.steady_time += BLOCK_FRAMES as u64;
        result
    }

    fn reset(&mut self) {
        self.processor.reset();
    }

    fn stop(&mut self) {
        self.processor.ensure_processing_stopped();
    }

    fn channels(&self) -> (usize, usize) {
        self.channels
    }
}

impl Drop for ClapRunner {
    /// Stop a plugin that still processes: its graph did not come back from the audio thread,
    /// for example because the output stream ended.
    ///
    /// CLAP forbids the stop on the main thread. When no audio thread runs any more, the host can
    /// give this role to another thread: here to a short one, while the main thread waits.
    fn drop(&mut self) {
        if self.processor.is_started() && thread::current().id() == self.main_thread {
            thread::scope(|scope| {
                let stop = || {
                    self.processor.ensure_processing_stopped();
                };
                // Without a new thread, the end of the instance stops the plugin.
                let _ = thread::Builder::new().spawn_scoped(scope, stop);
            });
        } else {
            self.stop();
        }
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
