//! The audio thread side of a VST3 plugin: the process data and the process call.

use rtrb::{Consumer, Producer};
use sounder_core::midi::{BEND_CENTER, BEND_MAX, ControlKind, MPE_BEND_RANGE};
use sounder_dsp::TransportInfo;
use sounder_model::PluginParam;
use vst3::Steinberg::Vst::{
    AudioBusBuffers, AudioBusBuffers__type0, ControllerNumbers_, Event, Event_::EventTypes_,
    Event__type0, IAudioProcessor, IAudioProcessorTrait, IEventList, IParameterChanges,
    NoteExpressionTypeID, NoteExpressionTypeIDs_, NoteExpressionValueEvent, NoteOffEvent,
    NoteOnEvent, ParamID, PolyPressureEvent, ProcessContext, ProcessContext_::StatesAndFlags_,
    ProcessData, ProcessModes_, SymbolicSampleSizes_,
};
use vst3::Steinberg::kResultOk;
use vst3::{ComPtr, ComWrapper};

use super::com::{EventList, ParamChanges};
use super::link::{ControllerEdit, EditStep};
use super::{flags, signed};
use crate::processor::{BLOCK_FRAMES, EVENT_CAPACITY, EchoFilter, ParamChange, ParamEdit, Runner};

/// The number of MIDI controller numbers that a plugin can map: the 128
/// controllers, channel pressure (128) and pitch bend (129).
pub(crate) const MIDI_CONTROLLERS: usize = 130;

/// The parameter ID that means "no parameter".
pub(crate) const NO_PARAM: ParamID = u32::MAX;

/// The audio buffers of one bus.
pub(crate) struct Bus {
    /// One buffer for each channel. The main bus uses the buffers of the
    /// processor for its first two channels.
    buffers: Vec<Vec<f32>>,
    pointers: Vec<*mut f32>,
}

impl Bus {
    /// Make a bus with `channels` channels.
    pub(crate) fn new(channels: usize) -> Self {
        Self {
            buffers: vec![vec![0.0; BLOCK_FRAMES]; channels],
            pointers: vec![std::ptr::null_mut(); channels],
        }
    }

    /// The number of channels.
    pub(crate) fn channels(&self) -> usize {
        self.buffers.len()
    }
}

/// The plugin parameter of a device parameter index.
#[derive(Clone, Copy)]
struct Param {
    id: ParamID,
    min: f32,
    range: f32,
}

/// What an active instance gives to its [`Vst3Runner`].
pub(crate) struct RunnerParts {
    pub(crate) processor: ComPtr<IAudioProcessor>,
    /// The parameters of the MIDI controllers.
    pub(crate) midi_map: [ParamID; MIDI_CONTROLLERS],
    /// Tells if the plugin takes notes.
    pub(crate) has_events: bool,
    pub(crate) inputs: Vec<Bus>,
    pub(crate) outputs: Vec<Bus>,
    /// The channels of the main input and the main output.
    pub(crate) channels: (usize, usize),
    /// The input bus of the side-chain, if any.
    pub(crate) side_bus: Option<usize>,
    pub(crate) sample_rate: u32,
    /// The changes of the parameters, for the device.
    pub(crate) changes: Producer<ParamChange>,
    /// The edits of the controller, for example in the plugin window.
    pub(crate) edits: Consumer<ControllerEdit>,
    pub(crate) echo: EchoFilter,
}

/// The audio processor and the process data of a running VST3 plugin.
pub(crate) struct Vst3Runner {
    processor: ComPtr<IAudioProcessor>,
    params: Vec<Param>,
    midi_map: [ParamID; MIDI_CONTROLLERS],
    has_events: bool,
    inputs: Vec<Bus>,
    outputs: Vec<Bus>,
    in_buffers: Vec<AudioBusBuffers>,
    out_buffers: Vec<AudioBusBuffers>,
    in_changes: ComWrapper<ParamChanges>,
    out_changes: ComWrapper<ParamChanges>,
    in_events: ComWrapper<EventList>,
    out_events: ComWrapper<EventList>,
    context: ProcessContext,
    channels: (usize, usize),
    /// The input bus of the side-chain (the second input bus of an effect), if any.
    side_bus: Option<usize>,
    /// The side-chain input of the next block: left and right.
    side: [Vec<f32>; 2],
    changes: Producer<ParamChange>,
    /// The edits of the controller, for example in the plugin window.
    edits: Consumer<ControllerEdit>,
    echo: EchoFilter,
    processing: bool,
}

// SAFETY: the runner moves once from the UI thread to the audio thread and is
// then used only there. Its COM objects are not shared with other threads.
// The plugin processor may be called from the audio thread (VST3 API), and
// the reference counts of COM objects are thread safe.
unsafe impl Send for Vst3Runner {}

impl Vst3Runner {
    /// Make the runner. Call this in the UI thread: it allocates.
    pub(crate) fn new(
        params: &[PluginParam],
        RunnerParts {
            processor,
            midi_map,
            has_events,
            inputs,
            outputs,
            channels,
            side_bus,
            sample_rate,
            changes,
            edits,
            echo,
        }: RunnerParts,
    ) -> Self {
        let buffers = |buses: &Vec<Bus>| -> Vec<AudioBusBuffers> {
            buses
                .iter()
                .map(|bus| AudioBusBuffers {
                    numChannels: bus.channels() as i32,
                    silenceFlags: 0,
                    __field0: AudioBusBuffers__type0 {
                        channelBuffers32: std::ptr::null_mut(),
                    },
                })
                .collect()
        };
        // SAFETY: `ProcessContext` is a plain C struct: all zero bytes are valid.
        let mut context: ProcessContext = unsafe { std::mem::zeroed() };
        context.sampleRate = f64::from(sample_rate);
        Self {
            params: params
                .iter()
                .map(|p| Param {
                    id: p.id,
                    min: p.min,
                    range: (p.max - p.min).max(f32::EPSILON),
                })
                .collect(),
            in_changes: ComWrapper::new(ParamChanges::new(params.len() + MIDI_CONTROLLERS)),
            out_changes: ComWrapper::new(ParamChanges::new(params.len())),
            in_events: ComWrapper::new(EventList::new(EVENT_CAPACITY)),
            out_events: ComWrapper::new(EventList::new(EVENT_CAPACITY)),
            in_buffers: buffers(&inputs),
            out_buffers: buffers(&outputs),
            inputs,
            outputs,
            processor,
            midi_map,
            has_events,
            context,
            channels,
            side_bus,
            side: [vec![0.0; BLOCK_FRAMES], vec![0.0; BLOCK_FRAMES]],
            changes,
            edits,
            echo,
            processing: false,
        }
    }

    /// Queue a note expression for the note `pitch` (its note ID is the pitch).
    fn push_expression(&self, frame: u32, pitch: u8, kind: NoteExpressionTypeID, value: f64) {
        let data = Event__type0 {
            noteExpressionValue: NoteExpressionValueEvent {
                typeId: kind,
                noteId: i32::from(pitch),
                value: value.clamp(0.0, 1.0),
            },
        };
        self.push_event(frame, EventTypes_::kNoteExpressionValueEvent as u16, data);
    }

    /// Tell if the plugin has a side-chain input bus.
    pub(crate) fn has_side_input(&self) -> bool {
        self.side_bus.is_some()
    }

    fn push_event(&self, frame: u32, kind: u16, data: Event__type0) {
        if self.has_events {
            self.in_events.push(Event {
                busIndex: 0,
                sampleOffset: frame as i32,
                ppqPosition: 0.0,
                flags: 0,
                r#type: kind,
                __field0: data,
            });
        }
    }

    /// Fill the process context from the transport.
    fn set_context(&mut self, transport: Option<&TransportInfo>) {
        let context = &mut self.context;
        context.state = 0;
        if let Some(info) = transport {
            context.state = flags(
                StatesAndFlags_::kTempoValid
                    | StatesAndFlags_::kTimeSigValid
                    | StatesAndFlags_::kProjectTimeMusicValid
                    | StatesAndFlags_::kBarPositionValid,
            );
            if info.playing {
                context.state |= flags(StatesAndFlags_::kPlaying);
            }
            context.tempo = info.tempo;
            context.projectTimeMusic = info.beats;
            context.barPositionMusic = info.bar_start();
            context.timeSigNumerator = i32::from(info.numerator);
            context.timeSigDenominator = i32::from(info.denominator);
        }
    }

    /// Point the main buses at the processor buffers, the side-chain bus at
    /// the side-chain buffers and the other buses at their own buffers.
    fn set_buffers(&mut self, input: &mut [Vec<f32>; 2], output: &mut [Vec<f32>; 2]) {
        for (index, bus) in self.inputs.iter_mut().enumerate() {
            for (channel, pointer) in bus.pointers.iter_mut().enumerate() {
                *pointer = if index == 0 && channel < 2 {
                    input[channel].as_mut_ptr()
                } else if Some(index) == self.side_bus && channel < 2 {
                    self.side[channel].as_mut_ptr()
                } else {
                    bus.buffers[channel].fill(0.0);
                    bus.buffers[channel].as_mut_ptr()
                };
            }
            self.in_buffers[index].__field0.channelBuffers32 = bus.pointers.as_mut_ptr();
        }
        for (index, bus) in self.outputs.iter_mut().enumerate() {
            for (channel, pointer) in bus.pointers.iter_mut().enumerate() {
                *pointer = if index == 0 && channel < 2 {
                    output[channel].as_mut_ptr()
                } else {
                    bus.buffers[channel].as_mut_ptr()
                };
            }
            self.out_buffers[index].__field0.channelBuffers32 = bus.pointers.as_mut_ptr();
        }
    }

    /// Take the edits of the controller into this block.
    fn read_controller_edits(&mut self) {
        while let Ok(edit) = self.edits.pop() {
            // The plugin can also edit a parameter that Sounder does not show.
            let index = self.params.iter().position(|p| p.id == edit.id);
            match edit.step {
                EditStep::Begin | EditStep::End => {
                    if let Some(index) = index {
                        self.echo.hold(index, edit.step == EditStep::Begin);
                    }
                    continue;
                }
                // The last frame: an edit is newer than the values of Sounder.
                EditStep::Value(value) => {
                    self.in_changes.add(edit.id, BLOCK_FRAMES as i32 - 1, value);
                }
                EditStep::Known(_) => {}
            }
            if let (Some(index), EditStep::Value(value) | EditStep::Known(value)) =
                (index, edit.step)
            {
                let param = self.params[index];
                self.echo
                    .sent(index, param.min + value as f32 * param.range);
                if self.echo.is_held(index) {
                    self.echo.hold(index, true);
                }
            }
        }
    }

    /// Send the parameter changes of the plugin to the UI thread.
    fn read_output_changes(&mut self) {
        let params = &self.params;
        let changes = &mut self.changes;
        let echo = &mut self.echo;
        self.out_changes.drain(|id, value| {
            if let Some(index) = params.iter().position(|p| p.id == id) {
                let param = params[index];
                let value = param.min + value as f32 * param.range;
                if echo.is_edit(index, value) {
                    // A full queue drops the change: the UI thread reads it late.
                    let _ = changes.push(ParamChange {
                        index,
                        edit: ParamEdit::Value(value),
                    });
                }
            }
        });
        self.echo.next_block();
    }
}

impl Runner for Vst3Runner {
    fn param(&mut self, frame: u32, index: usize, value: f32) {
        if self.echo.is_held(index) {
            return;
        }
        if let Some(param) = self.params.get(index) {
            let normalized = f64::from(((value - param.min) / param.range).clamp(0.0, 1.0));
            self.in_changes.add(param.id, frame as i32, normalized);
            self.echo.sent(index, value);
        }
    }

    fn note_on(&mut self, frame: u32, pitch: u8, velocity: u8) {
        let data = Event__type0 {
            noteOn: NoteOnEvent {
                channel: 0,
                pitch: i16::from(pitch),
                tuning: 0.0,
                velocity: f32::from(velocity) / 127.0,
                length: 0,
                // The pitch is the note ID: the note expressions name the note by it.
                noteId: i32::from(pitch),
            },
        };
        self.push_event(frame, EventTypes_::kNoteOnEvent as u16, data);
    }

    fn note_off(&mut self, frame: u32, pitch: u8, velocity: u8) {
        let data = Event__type0 {
            noteOff: NoteOffEvent {
                channel: 0,
                pitch: i16::from(pitch),
                velocity: f32::from(velocity) / 127.0,
                noteId: i32::from(pitch),
                tuning: 0.0,
            },
        };
        self.push_event(frame, EventTypes_::kNoteOffEvent as u16, data);
    }

    /// Send a controller as a change of the parameter that the plugin maps
    /// to it (`IMidiMapping`). The key pressure goes as a poly pressure event.
    fn control(&mut self, frame: u32, kind: ControlKind, value: u16) {
        let (number, normalized) = match kind {
            ControlKind::Cc(number) => (
                usize::from(number & 0x7f),
                f64::from(value.min(127)) / 127.0,
            ),
            ControlKind::ChannelPressure => (
                ControllerNumbers_::kAfterTouch as usize,
                f64::from(value.min(127)) / 127.0,
            ),
            ControlKind::PitchBend => (
                ControllerNumbers_::kPitchBend as usize,
                f64::from(value.min(16_383)) / 16_383.0,
            ),
            ControlKind::PolyPressure(pitch) => {
                let data = Event__type0 {
                    polyPressure: PolyPressureEvent {
                        channel: 0,
                        pitch: i16::from(pitch),
                        pressure: f32::from(value.min(127)) / 127.0,
                        noteId: i32::from(pitch),
                    },
                };
                self.push_event(frame, EventTypes_::kPolyPressureEvent as u16, data);
                return;
            }
            // The tuning range of a VST3 note expression is -120 to 120 semitones.
            ControlKind::NoteBend(pitch) => {
                let semitones = (f64::from(value.min(BEND_MAX)) - f64::from(BEND_CENTER))
                    / f64::from(BEND_CENTER)
                    * f64::from(MPE_BEND_RANGE);
                let normalized = 0.5 + semitones / 240.0;
                self.push_expression(
                    frame,
                    pitch,
                    NoteExpressionTypeIDs_::kTuningTypeID,
                    normalized,
                );
                return;
            }
            // The MPE slide (CC 74) is the brightness, like in the CLAP runner.
            ControlKind::NoteSlide(pitch) => {
                let normalized = f64::from(value.min(127)) / 127.0;
                let kind = NoteExpressionTypeIDs_::kBrightnessTypeID;
                self.push_expression(frame, pitch, kind, normalized);
                return;
            }
        };
        let id = self.midi_map[number];
        if id != NO_PARAM {
            self.in_changes.add(id, frame as i32, normalized);
        }
    }

    fn run(
        &mut self,
        input: &mut [Vec<f32>; 2],
        output: &mut [Vec<f32>; 2],
        transport: Option<&TransportInfo>,
    ) -> bool {
        if !self.processing {
            // SAFETY: valid processor. The VST3 API allows this call in the audio thread.
            unsafe { self.processor.setProcessing(1) };
            self.processing = true;
        }
        self.read_controller_edits();
        self.set_context(transport);
        self.set_buffers(input, output);
        let ok = {
            let changes = |c: &ComWrapper<ParamChanges>| {
                c.as_com_ref::<IParameterChanges>()
                    .map_or(std::ptr::null_mut(), |r| r.as_ptr())
            };
            let events = |e: &ComWrapper<EventList>| {
                e.as_com_ref::<IEventList>()
                    .map_or(std::ptr::null_mut(), |r| r.as_ptr())
            };
            let mut data = ProcessData {
                processMode: signed(ProcessModes_::kRealtime),
                symbolicSampleSize: signed(SymbolicSampleSizes_::kSample32),
                numSamples: BLOCK_FRAMES as i32,
                numInputs: self.in_buffers.len() as i32,
                numOutputs: self.out_buffers.len() as i32,
                inputs: self.in_buffers.as_mut_ptr(),
                outputs: self.out_buffers.as_mut_ptr(),
                inputParameterChanges: changes(&self.in_changes),
                outputParameterChanges: changes(&self.out_changes),
                inputEvents: events(&self.in_events),
                outputEvents: events(&self.out_events),
                processContext: &mut self.context,
            };
            // SAFETY: all pointers in `data` point at buffers and objects of
            // the runner that live during the call. The buffers have
            // `BLOCK_FRAMES` frames, the maximum of the process setup.
            unsafe { self.processor.process(&mut data) == kResultOk }
        };
        self.in_changes.clear();
        self.in_events.clear();
        self.out_events.clear();
        self.read_output_changes();
        self.context.projectTimeSamples += BLOCK_FRAMES as i64;
        self.context.continousTimeSamples += BLOCK_FRAMES as i64;
        ok
    }

    fn reset(&mut self) {
        // A stop and start of the processing clears the plugin buffers (VST3 API).
        if self.processing {
            // SAFETY: valid processor.
            unsafe {
                self.processor.setProcessing(0);
                self.processor.setProcessing(1);
            }
        }
    }

    fn channels(&self) -> (usize, usize) {
        self.channels
    }

    fn side(&mut self) -> Option<&mut [Vec<f32>; 2]> {
        self.side_bus.map(|_| &mut self.side)
    }
}

impl Drop for Vst3Runner {
    fn drop(&mut self) {
        if self.processing {
            // SAFETY: valid processor. The host deactivates the component after this.
            unsafe { self.processor.setProcessing(0) };
        }
    }
}
