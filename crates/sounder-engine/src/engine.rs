//! The engine: makes the output samples for each block.

use std::sync::Arc;

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_core::input::InputLink;
use sounder_core::time::TempoMap;
use sounder_core::wake::Wake;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_dsp::{DEFAULT_CEILING, Limiter, SineOscillator, SmoothedValue};
use sounder_model::{DeviceId, Quantization, TrackId};

use crate::clip::TransportFrame;
use crate::graph::{MAX_BLOCK, RenderGraph};
use crate::input::InputReader;
use crate::metronome::{CountIn, Metronome};
use crate::midi::{INPUT_CAPACITY, MidiClock, MidiMessage, ScheduledMidi, TimedMidi};
use crate::midi_clock::ClockOut;
use crate::monitor::{Monitor as MonitorStage, MonitorState};
use crate::preview::Preview;
use crate::resample::Resampler;
use crate::scenes::ScenePlayer;
use crate::trace::{MAX_TRACED, TracedDevices};
use crate::transport::Transport;
use crate::workers::WorkerPool;

mod commands;
mod handle;
mod lines;
mod load;
mod messages;
mod play;
mod process;
mod reports;
mod scopes;
mod settings;
mod slots;

pub use handle::EngineHandle;
pub use messages::{BlockStatus, Command, DeviceStatus, InstrumentStatus, PadHits, Status};
pub use settings::{EngineSettings, ToneParams};

/// The load of a block (all threads, as a part of the block time) over which
/// the tracks use the worker pool.
const POOL_ON_LOAD: f32 = 0.5;

/// The load of a block under which the tracks go back to the audio thread.
const POOL_OFF_LOAD: f32 = 0.3;

/// The number of nanoseconds in one second.
const NANOS_PER_SECOND: f64 = 1.0e9;

/// The lowest tone frequency in Hz.
pub const MIN_FREQUENCY: f32 = 20.0;

/// The highest tone frequency in Hz. The engine also keeps the frequency below
/// the Nyquist frequency of the device.
pub const MAX_FREQUENCY: f32 = 20_000.0;

/// The number of old graphs that the return queue holds.
const RETURN_QUEUE_CAPACITY: usize = 64;

/// The number of messages that the MIDI input queue and the MIDI output queue hold.
const MIDI_QUEUE_CAPACITY: usize = 1024;

/// The number of MIDI clock messages that one graph block can hold: up to
/// four messages for each frame with a pulse, and fewer pulses than that.
const CLOCK_CAPACITY: usize = 64;

/// The number of commands that the command queue holds.
const COMMAND_QUEUE_CAPACITY: usize = 1024;

/// The number of status messages that the status queue holds. The meters
/// send one message for each channel in each meter interval.
const STATUS_QUEUE_CAPACITY: usize = 8192;

/// The number of frames that a scope queue holds: about 170 ms at 48 kHz.
const SCOPE_CAPACITY: usize = 8192;

/// The time between two meter reports in seconds.
const METER_INTERVAL_SECONDS: f32 = 0.03;

/// The length of a parameter ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The highest frequency as a part of the sample rate. 0.5 is the Nyquist frequency.
const MAX_FREQUENCY_RATIO: f32 = 0.45;

/// The real-time engine. The audio thread owns it.
pub struct Engine {
    max_frequency: f32,
    oscillator: SineOscillator,
    frequency: SmoothedValue,
    volume: SmoothedValue,
    transport: Transport,
    metronome: Metronome,
    /// The count-in that runs, or `None`.
    count_in: Option<CountIn>,
    /// Tells if the count-in is for a slot recording: then it ends when no
    /// slot waits any more.
    count_in_grid: bool,
    /// Tells if a [`Command::RecordLine`] asked for the launch that waits. A
    /// cancel of its recording cancels the launch too.
    record_launch: bool,
    /// The song position while the grid plays, or `None`. The stop and the way
    /// back to the arrangement go there.
    home: Option<f64>,
    /// Tells if an arrangement recording runs or waits for its count-in.
    recording: bool,
    /// Tells if [`Status::Transport`] must go to the UI thread.
    tempo_news: bool,
    preview: Preview,
    /// The gain of the cue output (channels 3 and 4), or `None` for off.
    cue: Option<f32>,
    /// What the person hears: the last stage before the outputs 1 and 2.
    monitor: MonitorStage,
    graph: Box<RenderGraph>,
    limiter: Limiter,
    limiter_enabled: bool,
    /// The loudness meter of the master output (before the metronome, the
    /// preview and the output limiter).
    master_loudness: Box<LoudnessMeter>,
    /// Tells if the transport played in the last block: a play start clears the master loudness.
    was_playing: bool,
    /// The signal that asks the window for a frame (see [`Engine::set_wake`]).
    wake: Wake,
    /// The play state of the last status block: a change wakes the window.
    status_playing: bool,
    /// The frames that a scrub plays before the transport stops, or 0 when
    /// no scrub plays.
    scrub_frames: usize,
    launch_quantization: Quantization,
    meter_interval: usize,
    frames_since_meters: usize,
    sample_rate: f64,
    clock: MidiClock,
    midi_input: Consumer<TimedMidi>,
    midi_output: Producer<TimedMidi>,
    /// The input messages of the current block, in time order.
    scheduled: [ScheduledMidi; INPUT_CAPACITY],
    clock_out: ClockOut,
    /// The MIDI clock messages of a graph block and their frames.
    block_clock: [(usize, MidiMessage); CLOCK_CAPACITY],
    /// The transport state of each frame of a graph block.
    block_transports: Box<[TransportFrame]>,
    /// The MIDI clock output time of each frame of a graph block.
    block_times: Box<[u64]>,
    /// The metronome and test tone of each frame of a graph block.
    block_mono: Box<[f32]>,
    /// The graph output of each frame of a graph block.
    block_mix: Box<[(f32, f32)]>,
    /// The worker threads for the tracks, or `None` for one thread.
    pool: Option<Arc<WorkerPool>>,
    /// Tell if the tracks use the pool now. A light project plays on the
    /// audio thread only: the workers would spin for no gain.
    pool_on: bool,
    /// The block loads that turn the pool on and off: [`POOL_ON_LOAD`] and
    /// [`POOL_OFF_LOAD`]. Tests change them.
    pool_marks: (f32, f32),
    scenes: ScenePlayer,
    commands: Consumer<Command>,
    status: Producer<Status>,
    returned: Producer<Box<RenderGraph>>,
    /// The spectrum queue while no device has it.
    scope: Option<Producer<[f32; 2]>>,
    /// The device whose output goes to the spectrum queue.
    scope_device: Option<DeviceId>,
    /// The devices whose history the engine sends.
    traced: TracedDevices,
    /// The instrument scope queue while no track has it.
    instrument_scope: Option<Producer<f32>>,
    /// The track whose instrument fills the instrument scope queue.
    scope_track: Option<TrackId>,
    /// The audio input for the input monitoring.
    input: InputReader,
    resampler: Resampler,
}

impl Engine {
    /// Make an engine with an empty render graph, and its handle.
    ///
    /// The tone volume starts at 0 and moves to `settings.tone.volume` in a
    /// short ramp. Thus the start of the output has no click.
    pub fn new(sample_rate: f32, settings: &EngineSettings) -> (Self, EngineHandle) {
        let (command_tx, command_rx) = RingBuffer::new(COMMAND_QUEUE_CAPACITY);
        let (status_tx, status_rx) = RingBuffer::new(STATUS_QUEUE_CAPACITY);
        let (returned_tx, returned_rx) = RingBuffer::new(RETURN_QUEUE_CAPACITY);
        let (midi_input_tx, midi_input_rx) = RingBuffer::new(MIDI_QUEUE_CAPACITY);
        let (midi_output_tx, midi_output_rx) = RingBuffer::new(MIDI_QUEUE_CAPACITY);
        let (scope_tx, scope_rx) = RingBuffer::new(SCOPE_CAPACITY);
        let (instrument_scope_tx, instrument_scope_rx) = RingBuffer::new(SCOPE_CAPACITY);
        let (input_link, input_rx) = InputLink::new();
        let (resample_tx, resample_rx) = crate::resample::queue();
        let ramp = SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate);
        let max_frequency = MAX_FREQUENCY.min(sample_rate * MAX_FREQUENCY_RATIO);
        let tone = settings.tone;

        let mut transport = Transport::new(
            TempoMap::new(f64::from(sample_rate), settings.tempo),
            settings.time_signature,
            settings.loop_range,
            settings.loop_enabled,
        );
        transport.locate(settings.position);
        if settings.playing {
            transport.play();
        }

        let mut engine = Self {
            max_frequency,
            oscillator: SineOscillator::new(sample_rate),
            frequency: SmoothedValue::new(tone.frequency.clamp(MIN_FREQUENCY, max_frequency), ramp),
            volume: SmoothedValue::new(0.0, ramp),
            transport,
            metronome: Metronome::new(sample_rate, settings.metronome),
            count_in: None,
            count_in_grid: false,
            record_launch: false,
            home: None,
            recording: false,
            tempo_news: false,
            preview: Preview::new(f64::from(sample_rate)),
            cue: None,
            monitor: MonitorStage::new(sample_rate),
            graph: RenderGraph::empty(sample_rate as u32),
            limiter: Limiter::new(sample_rate, DEFAULT_CEILING),
            limiter_enabled: true,
            master_loudness: Box::new(LoudnessMeter::new(sample_rate)),
            was_playing: false,
            wake: Wake::default(),
            status_playing: false,
            scrub_frames: 0,
            launch_quantization: settings.launch_quantization,
            meter_interval: (METER_INTERVAL_SECONDS * sample_rate) as usize,
            frames_since_meters: 0,
            sample_rate: f64::from(sample_rate),
            clock: MidiClock::new(),
            midi_input: midi_input_rx,
            midi_output: midi_output_tx,
            scheduled: [ScheduledMidi {
                frame: 0,
                message: MidiMessage::Clock,
                port: 0,
            }; INPUT_CAPACITY],
            clock_out: ClockOut::default(),
            block_clock: [(0, MidiMessage::Clock); CLOCK_CAPACITY],
            block_transports: vec![
                TransportFrame {
                    playing: false,
                    position: 0.0,
                    generation: 0,
                    samples_per_tick: 1.0,
                    loop_start: None,
                    read_ahead: 0.0,
                    tempo_generation: 0,
                };
                MAX_BLOCK
            ]
            .into_boxed_slice(),
            block_times: vec![0; MAX_BLOCK].into_boxed_slice(),
            block_mono: vec![0.0; MAX_BLOCK].into_boxed_slice(),
            block_mix: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
            pool: None,
            pool_on: false,
            pool_marks: (POOL_ON_LOAD, POOL_OFF_LOAD),
            scenes: ScenePlayer::default(),
            commands: command_rx,
            status: status_tx,
            returned: returned_tx,
            scope: Some(scope_tx),
            scope_device: None,
            traced: [None; MAX_TRACED],
            instrument_scope: Some(instrument_scope_tx),
            scope_track: None,
            input: InputReader::new(Arc::clone(&input_link), input_rx),
            resampler: Resampler::new(resample_tx),
        };
        engine.volume.set_target(tone.volume.clamp(0.0, 1.0));

        let handle = EngineHandle {
            commands: command_tx,
            status: status_rx,
            scope: scope_rx,
            instrument_scope: instrument_scope_rx,
            returned: returned_rx,
            midi_input: Some(midi_input_tx),
            midi_output: Some(midi_output_rx),
            input_link,
            resample: Some(resample_rx),
        };
        (engine, handle)
    }

    /// Set the render graph before the engine goes to the audio thread.
    ///
    /// This drops the old graph: do not call it in the audio thread. Use
    /// [`Command::SwapGraph`] there.
    pub fn set_graph(&mut self, graph: Box<RenderGraph>) {
        self.graph = graph;
        self.transport.set_changes(self.graph.tempo_changes());
    }

    /// Process the tracks on the threads of `pool` and on the audio thread,
    /// or only on the audio thread (`None`). Call this before the engine goes
    /// to the audio thread. The output is the same in both cases.
    pub fn set_worker_pool(&mut self, pool: Option<Arc<WorkerPool>>) {
        self.pool = pool;
    }

    /// Keep the worker pool on for each block, whatever the load. The
    /// offline render uses it: there the block load is no measure of the work.
    pub(crate) fn keep_pool_on(&mut self) {
        self.pool_on = true;
        self.pool_marks = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    }

    /// Turn the output limiter on or off. It is on by default.
    ///
    /// The offline render of stems turns it off: then the sum of the stems
    /// is the mix. Do not turn it off for the audio device.
    pub fn set_limiter_enabled(&mut self, enabled: bool) {
        self.limiter_enabled = enabled;
    }

    /// Start with this state of the monitor stage, without a ramp: the first sample
    /// already has it. Call this before the engine goes to the audio thread. The
    /// offline render never calls it.
    pub fn set_monitor(&mut self, state: MonitorState) {
        self.monitor.start_with(state);
    }

    /// The current render graph.
    pub fn graph(&self) -> &RenderGraph {
        &self.graph
    }

    /// Use `clock` for the MIDI timestamps. Call this before the engine goes to
    /// the audio thread. All producers of MIDI input must use the same clock.
    pub fn set_midi_clock(&mut self, clock: MidiClock) {
        self.clock = clock;
    }

    /// Set the signal that asks the window for a frame. The engine wakes the
    /// window when the transport starts or stops, and, while the transport
    /// stops, for each status that the window must show: a meter over the
    /// silence, a sounding instrument, a session, scene or recording change.
    pub fn set_wake(&mut self, wake: Wake) {
        self.wake = wake;
    }

    /// The global launch grid step in ticks, or `None`.
    fn grid(&self) -> Option<f64> {
        self.launch_quantization.ticks(self.transport.signature())
    }

    /// Send an old graph back to the UI thread, which frees it.
    fn return_graph(&mut self, graph: Box<RenderGraph>) {
        if let Err(rtrb::PushError::Full(graph)) = self.returned.push(graph) {
            // Never free memory in the audio thread. A leak is the smaller problem.
            std::mem::forget(graph);
        }
    }
}

#[cfg(test)]
mod tests;
