//! The engine: makes the output samples for each block.

use std::sync::Arc;
use std::time::Instant;

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_core::buffer::AudioBuffer;
use sounder_core::input::InputLink;
use sounder_core::time::{DEFAULT_TEMPO, TICKS_PER_QUARTER, TempoMap, TimeSignature};
use sounder_core::wake::Wake;
use sounder_dsp::loudness::{Loudness, LoudnessMeter};
use sounder_dsp::{DEFAULT_CEILING, Limiter, SineOscillator, SmoothedValue, TracePoint};
use sounder_model::{
    ChannelTarget, DeviceId, LaunchMode, ModulationTarget, Monitor, Quantization, RecordedEvent,
    ReturnId, TrackId,
};

use crate::clip::TransportFrame;
use crate::devices::DeviceMeter;
use crate::graph::{BlockInput, InstrumentMeter, KeysInput, MAX_BLOCK, RenderGraph};
use crate::input::{InputReader, InputStats};
use crate::metronome::{CountIn, Metronome};
use crate::midi::{
    INPUT_CAPACITY, MidiClock, MidiMessage, ScheduledMidi, TimedMidi, input_frame, output_time,
};
use crate::midi_clock::{ClockOut, ClockSettings};
use crate::midi_fx::trace::MidiPoint;
use crate::mixer::{ChannelParam, MeterLevels};
use crate::monitor::{Monitor as MonitorStage, MonitorState, MonitorStatus, Reference};
use crate::preview::Preview;
use crate::resample::{ResampleSet, Resampler};
use crate::scenes::{
    AT_START, OrderStep, SceneEvent, SceneNode, ScenePlayer, SceneStatus, next_line,
};
use crate::session::{
    FULL_VELOCITY, FinishedRecording, GRID_EPSILON, LaneStatus, RecordSpan, Source, next_step,
};
use crate::trace::{MAX_TRACED, TracedDevices};
use crate::transport::{LoopRange, Transport};
use crate::workers::WorkerPool;

/// The number of nanoseconds in one second.
/// The load of a block (all threads, as a part of the block time) over which
/// the tracks use the worker pool.
const POOL_ON_LOAD: f32 = 0.5;

/// The load of a block under which the tracks go back to the audio thread.
const POOL_OFF_LOAD: f32 = 0.3;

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

/// The peak level over which a meter, a device or an instrument wakes the
/// window while the transport stops (about -100 dB).
const WAKE_LEVEL: f32 = 1e-5;

/// The number of frames that a scope queue holds: about 170 ms at 48 kHz.
const SCOPE_CAPACITY: usize = 8192;

/// The time between two meter reports in seconds.
const METER_INTERVAL_SECONDS: f32 = 0.03;

/// The length of a parameter ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The highest frequency as a part of the sample rate. 0.5 is the Nyquist frequency.
const MAX_FREQUENCY_RATIO: f32 = 0.45;

/// The time that a scrub plays after each pointer move, in seconds.
const SCRUB_SECONDS: f64 = 0.12;

/// The default loop length in bars.
const DEFAULT_LOOP_BARS: u32 = 4;

/// A command from the UI thread to the engine.
#[derive(Debug)]
pub enum Command {
    /// Change the tone frequency in Hz. The engine clamps the value.
    SetFrequency(f32),
    /// Change the tone volume as a linear gain in `0.0..=1.0`. The engine clamps the value.
    SetVolume(f32),
    /// Play the arrangement from the song position. If the grid plays, its
    /// clips stop. If the arrangement plays, nothing changes.
    Play,
    /// Stop. After a play of the grid, the position goes back to the song
    /// position. If the transport is already stopped, go to the start of the timeline.
    Stop,
    /// Go to a position in ticks. While the grid plays, only the song position
    /// moves, and the clips play on.
    Locate(f64),
    /// Play the audio at a position in ticks for a short time (a scrub of
    /// the ruler). A stopped transport plays at the position and stops again
    /// after 0.12 s. A next scrub near the sound lets it play on,
    /// a scrub further away jumps with the fade of a locate. While the
    /// transport plays, a scrub is a locate.
    Scrub(f64),
    /// End a scrub: the transport stops at once if a scrub plays.
    ScrubEnd,
    /// Change the tempo in quarter notes per minute, of the song and of the
    /// grid. The engine clamps the value.
    SetTempo(f64),
    /// Change only the tempo that plays now: a nudge, or the tempo of a line.
    /// While the grid plays, the song keeps its tempo.
    NudgeTempo(f64),
    /// Change the time signature.
    SetTimeSignature(TimeSignature),
    /// Change the loop range.
    SetLoopRange(LoopRange),
    /// Turn the loop on or off.
    SetLoopEnabled(bool),
    /// Click for a number of bars with the transport stopped, then start to
    /// play on the sample after the last bar. 0 bars starts at once.
    CountIn(u32),
    /// Turn the metronome on or off.
    SetMetronome(bool),
    /// Use a new render graph. The old graph comes back through
    /// [`EngineHandle::pop_returned`]. Use it for structural changes: tracks,
    /// return tracks, devices and latency.
    SwapGraph(Box<RenderGraph>),
    /// Change a value of a mixer channel.
    SetChannel(ChannelTarget, ChannelParam),
    /// Move the crossfader: -1 is side A, 1 is side B.
    SetCrossfader(f32),
    /// Change a send from a track to a return track.
    SetSend {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The send level as a linear gain.
        level: f32,
        /// Tells if the send takes the signal before the channel.
        pre_fader: bool,
    },
    /// Press a clip slot (track, scene index). The launch mode of the slot
    /// gives the effect. A press with the transport stopped starts the
    /// transport and acts at once; an empty slot then does nothing. All tracks
    /// go from the arrangement to the grid ([`Source`]) at the launch tick.
    PressSlot(TrackId, usize),
    /// Queue the launch of a clip slot (track, scene index) for the next
    /// [`Command::StartGrid`]. So more than one clip starts at the same sample.
    PrepareSlot(TrackId, usize),
    /// Start the transport with the slots of [`Command::PrepareSlot`]. Without
    /// a slot, nothing starts.
    StartGrid,
    /// Release a clip slot (track, scene index). Gate and repeat slots stop.
    ReleaseSlot(TrackId, usize),
    /// Change the launch mode of a clip slot (track, scene index).
    SetSlotMode(TrackId, usize, LaunchMode),
    /// Launch all slots of a scene with a velocity from 1 to 127. Tracks with
    /// an empty slot stop. At the launch tick, the tempo and the time signature
    /// of the scene apply, and its follow action starts. With the transport
    /// stopped, a scene with no clip and no follow action does nothing.
    LaunchScene(usize, u8),
    /// Play the lines (scenes) in order like a song, from this line on, or go
    /// on in order from the line that plays (`None`). Each line plays its length
    /// times its repeats, with its own tempo and time signature or those of the
    /// song. Lines without a clip and without a length are skipped. The clips
    /// stop after the last line. The follow actions of the lines and of the
    /// clips, and legato, rest until the order ends.
    ///
    /// A [`Command::LaunchScene`] goes on in order from its line. A stop of all
    /// clips, a recording and a return to the arrangement end the order.
    PlayLines(Option<usize>),
    /// End the order of [`Command::PlayLines`]. The line that plays goes on in a loop.
    LeaveOrder,
    /// Stop the session clip of a track, or of all tracks for `None`, at the
    /// next grid step. The tracks do not go back to the arrangement.
    StopClips(Option<TrackId>),
    /// Stop all session clips now and give all tracks back to the
    /// arrangement. If the transport plays, the arrangement plays from the
    /// song position, with the tempo of the song.
    BackToArrangement,
    /// Tell that an arrangement recording runs, or that it ended. While it
    /// runs, a launch takes only its own track from the arrangement, and the
    /// transport does not stop when the grid has nothing to play.
    SetArrangementRecord(bool),
    /// Change the launch grid.
    SetLaunchQuantization(Quantization),
    /// Change a parameter of the instrument of a track (track, parameter index, value).
    SetInstrumentParam(TrackId, usize, f32),
    /// Note the value of a parameter that the plugin instrument of a track
    /// changed itself (track, parameter index, value). The plugin gets nothing.
    NoteInstrumentParam(TrackId, usize, f32),
    /// Apply one change of the Mod kit patch of the instrument of a track.
    EditInstrumentMods(TrackId, sounder_modkit::ModEdit),
    /// Arm a track for the MIDI recording, or disarm it.
    SetArmed(TrackId, bool),
    /// Change when a track plays its MIDI input.
    SetMonitor(TrackId, Monitor),
    /// Record the MIDI input of the armed tracks for the arrangement, or stop it.
    /// The events come back as [`Status::Recorded`].
    SetRecordMidi(bool),
    /// Record the MIDI input of the armed tracks into the session clips that
    /// play, or stop it. The events come back as [`Status::Recorded`] with
    /// the slot and the clip position.
    SetOverdub(bool),
    /// Change the keys track: the track that the live MIDI input plays without the arm.
    SetKeys(KeysInput),
    /// Change the MIDI clock output.
    SetClock(ClockSettings),
    /// Record into a clip slot (track, scene index) from the next grid step.
    /// A record with the transport stopped starts the transport and records at once.
    /// During a count-in ([`Command::CountIn`] before it) the recording starts
    /// with the play after the count-in.
    RecordSlot(TrackId, usize),
    /// Launch a line and record one of its empty cells for a number of bars. The
    /// recording ends by itself. Shortly before its end, a [`Command::SwapGraph`]
    /// can bring the clip of the notes until then: it plays from the end on.
    ///
    /// With the transport stopped, a count-in at the tempo of the line comes
    /// first. If the line plays already, its clips go on and the recording starts
    /// at the next pass of the line. If something else plays, the line and the
    /// recording start at the next step of the launch grid, at least one bar.
    RecordLine {
        /// The track of the cell.
        track: TrackId,
        /// The line (scene index).
        scene: usize,
        /// The length of the recording in ticks.
        length: f64,
        /// The length of the line in ticks: its clips start again together after it.
        line: f64,
        /// One bar of the line in ticks: a press ends the recording at the next bar.
        bar: f64,
        /// The bars of the count-in.
        count_in: u32,
    },
    /// Cancel the slot recording of a track that waits for the grid or runs.
    /// It makes no clip.
    CancelRecord(TrackId),
    /// Tell that the UI thread used the [`Status::RecordingFinished`] of a
    /// track. Until then the transport waits for the clip of the recording.
    RecordingTaken(TrackId),
    /// Play a slot clip (track, scene index) at once, as if it started at the tick.
    PlaySlotFrom(TrackId, usize, f64),
    /// Change a parameter of an effect device (device, parameter index, value).
    /// A parameter that changes the latency needs a new render graph instead.
    SetDeviceParam(DeviceId, usize, f32),
    /// Note the value of a parameter that a plugin device changed itself
    /// (device, parameter index, value). The plugin gets nothing: a value
    /// that comes back late would move the control in its window.
    NoteDeviceParam(DeviceId, usize, f32),
    /// Turn the bypass of an effect device on or off.
    SetDeviceBypass(DeviceId, bool),
    /// Set the amount and the polarity of a target of a modulator. A target that the
    /// render graph does not have needs a new graph.
    SetModulation(DeviceId, ModulationTarget),
    /// Clear the values of a loudness meter device or of a limiter, or of the master
    /// loudness meter (`None`).
    ResetLoudness(Option<DeviceId>),
    /// Send the output of an effect device to the spectrum queue
    /// ([`EngineHandle::read_scope`]), or stop it (`None`). The engine keeps
    /// the device after each graph swap.
    SetScope(Option<DeviceId>),
    /// Send the history of the levels of these devices as [`Status::Trace`],
    /// and of no other device. Only dynamics devices have one.
    SetTraced(TracedDevices),
    /// Send the output of the instrument of a track to the instrument scope
    /// queue ([`EngineHandle::read_instrument_scope`]), or stop it (`None`).
    /// The engine keeps the track after each graph swap.
    SetInstrumentScope(Option<TrackId>),
    /// Write the signal of these sources into the resample queue while the
    /// transport plays. An empty set stops it. See [`EngineHandle::take_resample`].
    Resample(ResampleSet),
    /// Start a note on the instrument of a track (track, pitch, velocity).
    /// Velocity 0 ends the note. The piano roll plays notes this way.
    TrackNote(TrackId, u8, u8),
    /// Play a drum pad of the window on a track (track, pitch, velocity).
    /// Velocity 0 ends the note. It plays, repeats and records like the MIDI input.
    PadNote(TrackId, u8, u8),
    /// Set the note repeat of a track: the step length in ticks, 0 for off.
    /// The held live notes play again at each step while the transport plays.
    NoteRepeat(TrackId, f64),
    /// Play an audio buffer once with a gain on top of the mix, or stop the
    /// preview (`None`). The buffer must have the engine sample rate. Keep a
    /// reference in the UI thread: the engine must not free the buffer.
    Preview(Option<(Arc<AudioBuffer>, f32)>),
    /// Turn the cue output on with a volume (a gain), or off (`None`). With
    /// the cue output on and an output device of 4 or more channels, the
    /// preview plays on channels 3 and 4, not in the master.
    SetCue(Option<f32>),
    /// Set what the person hears on the outputs 1 and 2 after the master: a gain from
    /// 0 to 1 ("Dim") and the sum of left and right on both sides ("Mono"). The meters
    /// and the recordings do not change.
    SetOutput {
        /// The gain.
        gain: f32,
        /// Tells if the mono sum is on.
        mono: bool,
    },
    /// Use another reference, or the same one from another frame. It sounds only after
    /// [`Command::HearReference`].
    SetReference(Reference),
    /// Go to a frame of the reference.
    SeekReference(usize),
    /// Play the reference with a gain of at most 1 in place of the mix, or the mix
    /// (`None`). Without a reference the mix plays.
    HearReference(Option<f32>),
}

/// A status message from the engine to the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    /// The status after one block.
    Block(BlockStatus),
    /// The meter levels of one channel over the last meter interval.
    Meter(ChannelTarget, MeterLevels),
    /// The new session state of a track. The engine sends it after each change
    /// and after each graph swap.
    Session(TrackId, LaneStatus),
    /// A MIDI event that a track recorded.
    Recorded(TrackId, RecordedEvent),
    /// A recording of a track ended.
    RecordingFinished(TrackId, FinishedRecording),
    /// The processing time of a track over the last meter interval, as a
    /// part of the audio time of the interval (1.0 = all of it).
    TrackLoad(TrackId, f32),
    /// The new scene state. The engine sends it after each change.
    Scene(SceneStatus),
    /// The tempo (BPM) and the time signature that play now changed: by a
    /// scene launch, by the tempo map at a launch, or by the way back to the
    /// arrangement. The values of the song are the same as before.
    Transport(f64, TimeSignature),
    /// The meter values of an effect device over the last meter interval.
    /// The processing time is a part of the audio time of the interval.
    Device(DeviceId, DeviceStatus),
    /// The next part of the history of a traced device ([`Command::SetTraced`]).
    /// The engine sends some of them with each meter report, the oldest first.
    Trace(DeviceId, TracePoint),
    /// The next notes and the state of a traced MIDI effect ([`Command::SetTraced`]).
    MidiTrace(DeviceId, MidiPoint),
    /// The meter values of the instrument of a MIDI track over the last meter interval.
    Instrument(TrackId, InstrumentStatus),
    /// Pads of the drum machine of a track started a hit. The engine sends it
    /// at once, only with a hit.
    PadHits(TrackId, PadHits),
    /// A resample recording wrote its first frame: the play position of
    /// that frame in ticks.
    ResampleStarted(f64),
    /// The loudness of the master output over the last meter interval. The
    /// meter runs while the transport plays and starts again at each play start.
    MasterLoudness(Loudness),
    /// What the person heard over the last meter interval, after the monitor stage.
    Monitor(MonitorStatus),
}

/// The hits of the drum machine of a track in one graph block (at most
/// [`MAX_BLOCK`] frames): the notes that sound, after the MIDI effects, the
/// chances, the mutes and the solos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadHits {
    /// The pads: bit `n` is pad `n` (from 0).
    pub pads: u16,
    /// The time of the hits on the engine clock in nanoseconds, with the
    /// latency of the graph, exact to one graph block. As for
    /// [`BlockStatus::time`], the hits are audible one output latency later.
    pub time: u64,
}

/// The meter values of an effect device for the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeviceStatus {
    /// The highest absolute output sample, as a linear gain.
    pub peak: f32,
    /// The largest gain reduction in dB: 0 or less.
    pub reduction: f32,
    /// The processing time as a part of the audio time of the interval (1.0 = all of it).
    pub load: f32,
    /// The display value of the device at the end of the interval, `NaN` for none.
    pub display: f32,
    /// The values of a loudness meter, or of a limiter whose levels the window
    /// shows, at the end of the interval. `None` for other devices.
    pub loudness: Option<Loudness>,
}

/// The meter values of an instrument for the UI thread.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstrumentStatus {
    /// The highest absolute output sample, as a linear gain.
    pub peak: f32,
    /// The number of voices that make sound. A plugin tells 0.
    pub voices: u16,
    /// Tells if a note started in the interval.
    pub notes: bool,
    /// The processing time of the instrument and the clips as a part of the audio time.
    pub load: f32,
    /// The display value of the instrument: the last latency measure of an
    /// external instrument in ms (-1 before a result, -2 for no signal), else 0.
    pub display: f32,
    /// The notes that the instrument holds: bit `n` is pitch `n`.
    pub held: u128,
    /// The notes that started in the interval: bit `n` is pitch `n`.
    pub started: u128,
}

/// The status of the engine after one block.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BlockStatus {
    /// The highest absolute output sample value in the block, as a linear gain.
    pub peak: f32,
    /// Tells if the transport plays.
    pub playing: bool,
    /// The play position in ticks at the end of the block.
    pub position: f64,
    /// What the tracks play, or played before the stop.
    pub source: Source,
    /// The song position in ticks at the end of the block: where the
    /// arrangement plays next. While the grid plays, it stands still.
    pub song_position: f64,
    /// The gain of the output limiter at the end of the block. 1.0 means no reduction.
    pub limiter_gain: f32,
    /// The play position in ticks at the start of the block.
    pub start_position: f64,
    /// The time of the block start on the engine clock ([`MidiClock`]) in nanoseconds.
    /// The first frame of the block is audible one output latency later.
    pub time: u64,
    /// The number of samples in one tick during the block.
    pub samples_per_tick: f64,
    /// The processing time of the block as a part of its audio time. At 1.0
    /// or more, the engine is too slow and the output has gaps.
    pub load: f32,
    /// The mean time that one worker thread spent on the tracks of the block,
    /// as a part of its audio time. 0 without worker threads.
    pub worker_load: f32,
    /// The beats of the count-in that are left at the end of the block,
    /// with the beat that plays: 0 when no count-in runs.
    pub count_in: u32,
    /// The counters of the audio input for the monitoring.
    pub input: InputStats,
    /// The frames that the current resample recording lost: the writer was too slow.
    pub resample_dropped: u64,
}

/// The parameters of the test tone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneParams {
    /// The frequency in Hz.
    pub frequency: f32,
    /// The volume as a linear gain in `0.0..=1.0`. 0 turns the tone off.
    pub volume: f32,
}

impl Default for ToneParams {
    fn default() -> Self {
        Self {
            frequency: 440.0,
            volume: 0.0,
        }
    }
}

/// The start state of a new engine.
///
/// The UI thread keeps a copy of these values. When the audio device changes,
/// a new engine starts with the copy and continues at the same position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EngineSettings {
    /// The test tone.
    pub tone: ToneParams,
    /// The tempo in quarter notes per minute.
    pub tempo: f64,
    /// The time signature.
    pub time_signature: TimeSignature,
    /// The loop range.
    pub loop_range: LoopRange,
    /// Tells if the loop is on.
    pub loop_enabled: bool,
    /// Tells if the metronome is on.
    pub metronome: bool,
    /// The start position in ticks.
    pub position: f64,
    /// Tells if the transport plays at the start.
    pub playing: bool,
    /// The grid for clip launches and clip stops.
    pub launch_quantization: Quantization,
}

impl Default for EngineSettings {
    fn default() -> Self {
        let time_signature = TimeSignature::default();
        let loop_end = f64::from(time_signature.ticks_per_bar() * DEFAULT_LOOP_BARS);
        Self {
            tone: ToneParams::default(),
            tempo: DEFAULT_TEMPO,
            time_signature,
            loop_range: LoopRange::new(0.0, loop_end).expect("the default loop range is valid"),
            loop_enabled: false,
            metronome: true,
            position: 0.0,
            playing: false,
            launch_quantization: Quantization::default(),
        }
    }
}

/// The UI thread side of the engine queues.
pub struct EngineHandle {
    commands: Producer<Command>,
    status: Consumer<Status>,
    scope: Consumer<[f32; 2]>,
    instrument_scope: Consumer<f32>,
    returned: Consumer<Box<RenderGraph>>,
    midi_input: Option<Producer<TimedMidi>>,
    midi_output: Option<Consumer<TimedMidi>>,
    input_link: Arc<InputLink>,
    resample: Option<Consumer<f32>>,
}

impl EngineHandle {
    /// Take the reader side of the resample queue for a writer. The second
    /// call gives `None` until [`EngineHandle::put_resample`] gives it back.
    ///
    /// The queue has one stereo pair for each source of [`Command::Resample`],
    /// frame-major, at the engine sample rate.
    pub fn take_resample(&mut self) -> Option<Consumer<f32>> {
        self.resample.take()
    }

    /// Give back the reader side of the resample queue after a recording.
    pub fn put_resample(&mut self, consumer: Consumer<f32>) {
        self.resample = Some(consumer);
    }

    /// The link for the audio input stream: the input callback writes into
    /// it, and the engine monitors the input of the tracks from it.
    pub fn input_link(&self) -> Arc<InputLink> {
        Arc::clone(&self.input_link)
    }

    /// Send a command to the engine.
    ///
    /// # Errors
    ///
    /// Gives the command back if the command queue is full.
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| c)
    }

    /// The number of commands that the command queue can take now.
    pub fn free_commands(&self) -> usize {
        self.commands.slots()
    }

    /// Give the next status message, or `None` if the status queue is empty.
    pub fn pop_status(&mut self) -> Option<Status> {
        self.status.pop().ok()
    }

    /// Move all frames of the spectrum queue to the end of `out`.
    ///
    /// The frames are the left and the right output of the device of [`Command::SetScope`]. A
    /// tuner gives its input.
    pub fn read_scope(&mut self, out: &mut Vec<[f32; 2]>) {
        let count = self.scope.slots();
        if let Ok(chunk) = self.scope.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            out.extend_from_slice(first);
            out.extend_from_slice(second);
            chunk.commit_all();
        }
    }

    /// Move all samples of the instrument scope queue to the end of `out`.
    ///
    /// The samples are the mono output of the instrument of [`Command::SetInstrumentScope`].
    pub fn read_instrument_scope(&mut self, out: &mut Vec<f32>) {
        let count = self.instrument_scope.slots();
        if let Ok(chunk) = self.instrument_scope.read_chunk(count) {
            let (first, second) = chunk.as_slices();
            out.extend_from_slice(first);
            out.extend_from_slice(second);
            chunk.commit_all();
        }
    }

    /// Give the next old render graph that the engine replaced.
    ///
    /// Drop the returned graphs in the UI thread: thus the audio thread never frees memory.
    pub fn pop_returned(&mut self) -> Option<Box<RenderGraph>> {
        self.returned.pop().ok()
    }

    /// Take the producer of the MIDI input queue. The second call gives `None`.
    ///
    /// The timestamps must come from the clock of the engine (see [`Engine::set_midi_clock`]).
    pub fn take_midi_input(&mut self) -> Option<Producer<TimedMidi>> {
        self.midi_input.take()
    }

    /// Take the consumer of the MIDI output queue. The second call gives `None`.
    ///
    /// Each message has the time to send it, in nanoseconds of the MIDI clock.
    pub fn take_midi_output(&mut self) -> Option<Consumer<TimedMidi>> {
        self.midi_output.take()
    }
}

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

    /// Turn the worker pool on or off from the load of the last block (the
    /// time of the audio thread and the workers as a part of the block). The
    /// pool turns on over [`POOL_ON_LOAD`] and off under [`POOL_OFF_LOAD`].
    fn choose_pool(&mut self, load: f32) {
        let (on, off) = self.pool_marks;
        if self.pool_on && load < off {
            self.pool_on = false;
        } else if !self.pool_on && load > on {
            self.pool_on = true;
        }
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

    /// Fill one block of interleaved output samples.
    ///
    /// The engine first applies all commands in the queue. Then it processes
    /// the render graph, adds the metronome and the test tone, and sends the
    /// result through the output limiter and the monitor stage. Channel 1 gets the left side,
    /// channel 2 gets the right side and other channels are silent. A mono
    /// device gets the mean of both sides. The length of `output` must be a
    /// multiple of `channels`.
    pub fn process(&mut self, output: &mut [f32], channels: usize) {
        let now = self.clock.now();
        self.process_at(output, channels, now);
    }

    /// Fill one block like [`Engine::process`], with the time `now` of the MIDI
    /// clock in nanoseconds. Tests use this to place MIDI input exactly.
    pub fn process_at(&mut self, output: &mut [f32], channels: usize, now: u64) {
        let started = Instant::now();
        // The audio callback, the offline render and the tests all come here:
        // flush-to-zero is on for each thread that runs the graph.
        sounder_core::denormal::flush_denormals();
        if let Some(pool) = self.pool.as_deref().filter(|_| self.pool_on) {
            // The workers wake while this thread reads the commands and the
            // MIDI input: the first job of the block then finds them awake.
            pool.wake();
        }
        self.apply_commands();

        let channels = channels.max(1);
        let block_frames = output.len() / channels;
        let scheduled = self.schedule_midi_input(now, block_frames);

        let start_position = self.transport.position();
        let samples_per_tick = self.transport.samples_per_tick();
        let mut peak = 0.0_f32;
        let mut done = 0;
        // Tells if the window must show something new (see [`Engine::set_wake`]).
        let mut news = false;
        while done < block_frames {
            // A change of the source and a scene event end the graph block
            // before their frame: the next block starts with the event, so all
            // tracks get the source, the new tempo, the grid and the launches at the
            // right frame.
            self.end_silent_grid();
            if let Some(tick) = self.takeover(&mut TakeoverWatch::default()) {
                self.take_grid(tick);
            }
            if self.scene_due() {
                self.fire_scene();
            }
            self.queue_order();
            let next_tempo = self.next_tempo();
            let mut watch = TakeoverWatch::default();
            let grid = self.grid();
            let limit = (block_frames - done).min(MAX_BLOCK);
            let count_in = self.count_in.as_ref().map(CountIn::ticks_left);
            let mut count = 0;
            let mut clock_count = 0;
            // A scrub plays the tracks but it is not a play: no loudness, no
            // resample recording and no MIDI clock start.
            let scrubbing = self.scrub_frames > 0;
            while count < limit {
                if count > 0 && (self.scene_due() || self.takeover(&mut watch).is_some()) {
                    break;
                }
                let frame = count;
                count += 1;
                self.step_scrub();
                self.block_transports[frame] = TransportFrame {
                    playing: self.transport.is_playing(),
                    position: self.transport.position(),
                    generation: self.transport.generation(),
                    samples_per_tick: self.transport.samples_per_tick(),
                    loop_start: self.transport.active_loop_start(),
                    read_ahead: 0.0,
                    tempo_generation: self.transport.tempo_generation(),
                };
                self.block_times[frame] =
                    output_time(now, done + frame, block_frames, self.sample_rate);
                let clock = &mut self.block_clock;
                let mut clock_frame = self.block_transports[frame];
                clock_frame.playing &= self.scrub_frames == 0;
                self.clock_out.frame(&clock_frame, |message| {
                    // A full array drops the message: this needs a very short pulse.
                    if clock_count < CLOCK_CAPACITY {
                        clock[clock_count] = (frame, message);
                        clock_count += 1;
                    }
                });
                if let Some(count_in) = &mut self.count_in {
                    let (beat, done) = count_in.step();
                    if let Some(beat) = beat {
                        self.metronome.click(beat);
                    }
                    if done {
                        self.count_in = None;
                        if std::mem::take(&mut self.count_in_grid) {
                            self.home = Some(self.transport.position());
                        }
                        self.transport.play();
                    }
                }
                if let Some(beat) = self.transport.step()
                    && self.scrub_frames == 0
                {
                    self.metronome.on_beat(beat);
                }
                let frequency = self.frequency.next_value();
                let volume = self.volume.next_value();
                // A silent test tone does not run its oscillator.
                let tone = if volume == 0.0 && !self.volume.is_smoothing() {
                    0.0
                } else {
                    self.oscillator.next_sample(frequency) * volume
                };
                self.block_mono[frame] = tone + self.metronome.next_sample();
            }
            let (audio_in, audio_channels) = self.input.read(count);
            let input = BlockInput {
                audio_in,
                audio_channels,
                transports: &self.block_transports[..count],
                times: &self.block_times[..count],
                grid,
                bar_origin: self.transport.bar_origin(),
                signature: self.transport.signature(),
                midi_in: &self.scheduled[..scheduled],
                clock: &self.block_clock[..clock_count],
                clock_ports: self.clock_out.ports(),
                frame_offset: done,
                count_in,
                next_tempo,
            };
            self.graph.process_block(
                &input,
                &mut self.block_mix[..count],
                &mut self.midi_output,
                self.pool.as_deref().filter(|_| self.pool_on),
            );
            let ahead = done + self.graph.latency() as usize;
            let time = now + (ahead as f64 * NANOS_PER_SECOND / self.sample_rate) as u64;
            let status = &mut self.status;
            self.graph.take_pad_hits(|track, pads| {
                news = true;
                let _ = status.push(Status::PadHits(track, PadHits { pads, time }));
            });
            let playing = self.block_transports[0].playing && !scrubbing;
            if playing {
                if !self.was_playing {
                    self.master_loudness.reset();
                }
                self.master_loudness.process_block(&self.block_mix[..count]);
            }
            self.was_playing = playing;
            if self
                .resampler
                .write(&self.graph, &self.block_mix[..count], playing)
            {
                let position = self.block_transports[0].position;
                let _ = self.status.push(Status::ResampleStarted(position));
                self.wake.wake();
            }
            let status = &mut self.status;
            let mut recorded = false;
            self.graph.take_recorded(|track, event| {
                recorded = true;
                let _ = status.push(Status::Recorded(track, event));
            });
            if recorded {
                self.wake.wake();
            }

            let frames =
                output[done * channels..(done + count) * channels].chunks_exact_mut(channels);
            // With 4 or more channels the cue output takes the preview.
            let cue = self.cue.filter(|_| channels >= 4);
            for ((frame, &(mix_left, mix_right)), &mono) in frames
                .zip(&self.block_mix[..count])
                .zip(&self.block_mono[..count])
            {
                let (preview_left, preview_right) = self.preview.next_frame();
                let (to_master, to_cue) = match cue {
                    Some(gain) => ((0.0, 0.0), (preview_left * gain, preview_right * gain)),
                    None => ((preview_left, preview_right), (0.0, 0.0)),
                };
                let mix_left = mix_left + mono + to_master.0;
                let mix_right = mix_right + mono + to_master.1;
                let (left, right) = if self.limiter_enabled {
                    self.limiter.process(mix_left, mix_right)
                } else {
                    (mix_left, mix_right)
                };
                // The meters show the master, not what the person hears.
                peak = peak.max(left.abs()).max(right.abs());
                let (left, right) = self.monitor.next_frame((left, right), to_master);
                write_frame(frame, left, right);
                if let [_, _, cue_left, cue_right, ..] = frame {
                    *cue_left = to_cue.0.clamp(-1.0, 1.0);
                    *cue_right = to_cue.1.clamp(-1.0, 1.0);
                }
                for &sample in frame.iter().take(4) {
                    self.monitor.note_peak(sample);
                }
            }
            done += count;
        }
        let frames = block_frames;
        let block_nanos = block_frames as f64 * NANOS_PER_SECOND / self.sample_rate;
        let load = if block_nanos > 0.0 {
            (started.elapsed().as_nanos() as f64 / block_nanos) as f32
        } else {
            0.0
        };
        let pool = self.pool.as_deref().filter(|_| self.pool_on);
        if let Some(pool) = pool {
            // No job comes before the next block: the idle workers park now
            // instead of spinning, so they cost no CPU between the blocks.
            pool.rest();
        }
        let worker_load = match pool {
            Some(pool) if pool.workers() > 0 && block_nanos > 0.0 => {
                (pool.take_busy_nanos() as f64 / (block_nanos * pool.workers() as f64)) as f32
            }
            _ => 0.0,
        };
        if self.pool.is_some() && block_nanos > 0.0 {
            // The work of all threads as a part of the block decides the next
            // block. The wait of this thread for the workers is not work.
            let waited = pool.map_or(0, WorkerPool::take_wait_nanos) as f64 / block_nanos;
            let workers = pool.map_or(0, WorkerPool::workers) as f32;
            self.choose_pool(load - waited as f32 + worker_load * workers);
        }

        let block_playing = self.transport.is_playing() && self.scrub_frames == 0;
        // While the transport stops, the window draws no frame of its own: a
        // status that the window must show wakes it.
        let changed = block_playing != self.status_playing;
        self.status_playing = block_playing;
        // A full queue means the UI thread is slow. Drop the message. The next block sends a new one.
        let _ = self.status.push(Status::Block(BlockStatus {
            peak,
            playing: block_playing,
            position: self.transport.position(),
            source: self.graph.source(),
            song_position: self.home.unwrap_or(self.transport.position()),
            limiter_gain: self.limiter.gain(),
            start_position,
            time: now,
            samples_per_tick,
            load,
            worker_load,
            count_in: self.count_in.as_ref().map_or(0, CountIn::beats_left),
            input: self.input.stats(),
            resample_dropped: self.resampler.dropped(),
        }));

        if self.tempo_news {
            let (tempo, signature) = (self.transport.tempo(), self.transport.signature());
            let sent = self.status.push(Status::Transport(tempo, signature));
            self.tempo_news = sent.is_err();
            news = true;
        }
        let status = &mut self.status;
        self.graph.report_session(|track, lane| {
            news = true;
            status.push(Status::Session(track, lane)).is_ok()
        });
        self.scenes.report_change(self.graph.scenes(), |scene| {
            news = true;
            status.push(Status::Scene(scene)).is_ok()
        });
        self.graph.take_recordings(|track, finished| {
            news = true;
            status
                .push(Status::RecordingFinished(track, finished))
                .is_ok()
        });

        self.frames_since_meters += frames;
        if self.frames_since_meters >= self.meter_interval {
            let interval_nanos =
                self.frames_since_meters as f64 * NANOS_PER_SECOND / self.sample_rate;
            self.frames_since_meters = 0;
            let is_tracing = self.is_tracing();
            let status = &mut self.status;
            self.graph.take_meters(|target, levels| {
                news |= levels.peak[0].max(levels.peak[1]) > WAKE_LEVEL;
                let _ = status.push(Status::Meter(target, levels));
            });
            let _ = status.push(Status::Monitor(self.monitor.take_status()));
            if self.was_playing {
                let _ = status.push(Status::MasterLoudness(self.master_loudness.loudness()));
            }
            let load = |nanos: u64| (nanos as f64 / interval_nanos) as f32;
            self.graph.take_loads(|track, nanos| {
                let _ = status.push(Status::TrackLoad(track, load(nanos)));
            });
            self.graph.take_device_meters(|device, meter: DeviceMeter| {
                news |= meter.peak > WAKE_LEVEL || meter.reduction < -0.1;
                let _ = status.push(Status::Device(
                    device,
                    DeviceStatus {
                        peak: meter.peak,
                        reduction: meter.reduction,
                        load: load(meter.nanos),
                        display: meter.display,
                        loudness: meter.loudness,
                    },
                ));
            });
            if is_tracing {
                self.graph.take_traces(|device, point| {
                    let _ = status.push(Status::Trace(device, point));
                });
                self.graph.take_midi_traces(|device, point| {
                    let _ = status.push(Status::MidiTrace(device, point));
                });
            }
            self.graph
                .take_instrument_meters(|track, meter: InstrumentMeter| {
                    news |= meter.notes || meter.voices > 0 || meter.peak > WAKE_LEVEL;
                    let _ = status.push(Status::Instrument(
                        track,
                        InstrumentStatus {
                            peak: meter.peak,
                            voices: meter.voices,
                            notes: meter.notes,
                            load: load(meter.nanos),
                            display: meter.display,
                            held: meter.held,
                            started: meter.started,
                        },
                    ));
                });
        }
        // While the transport plays, the window draws at its play frame rate
        // and needs no wake. A full queue needs no wake either: it drops
        // only block and meter messages, and the next block sends new ones.
        // The session, scene and recording messages wait in the engine.
        if changed || (news && !block_playing) {
            self.wake.wake();
        }
    }

    /// Set the signal that asks the window for a frame. The engine wakes the
    /// window when the transport starts or stops, and, while the transport
    /// stops, for each status that the window must show: a meter over the
    /// silence, a sounding instrument, a session, scene or recording change.
    pub fn set_wake(&mut self, wake: Wake) {
        self.wake = wake;
    }

    /// Give the spectrum queue to the device of the spectrum display, or keep it.
    fn place_scope(&mut self, scope: Producer<[f32; 2]>) {
        self.scope = match self.scope_device {
            Some(device) => self.graph.set_scope(device, scope).err(),
            None => Some(scope),
        };
    }

    /// Tell if the engine sends the history of a device.
    fn is_tracing(&self) -> bool {
        self.traced.iter().any(Option::is_some)
    }

    /// Give the instrument scope queue to the instrument of the scope track, or keep it.
    fn place_instrument_scope(&mut self, scope: Producer<f32>) {
        self.instrument_scope = match self.scope_track {
            Some(track) => self.graph.set_instrument_scope(track, scope).err(),
            None => Some(scope),
        };
    }

    /// Play the audio at `ticks` for a short time. See [`Command::Scrub`].
    fn scrub(&mut self, ticks: f64) {
        if self.count_in.is_some() {
            return;
        }
        let ticks = ticks.max(0.0);
        if self.transport.is_playing() && self.scrub_frames == 0 {
            self.locate(ticks);
            return;
        }
        if self.graph.source() == Source::Grid {
            // The ruler plays the arrangement.
            self.back_to_arrangement();
        }
        let window = (SCRUB_SECONDS * self.sample_rate) as usize;
        // A pointer near the sound lets it play on without a jump: a jump
        // only when the pointer is further away than one scrub window.
        let near = window as f64 / self.transport.samples_per_tick();
        if !self.transport.is_playing() || (ticks - self.transport.position()).abs() > near {
            self.transport.locate(ticks);
        }
        self.scrub_frames = window.max(1);
        self.transport.play();
    }

    /// Stop the transport if a scrub plays.
    fn end_scrub(&mut self) {
        if self.scrub_frames > 0 {
            self.scrub_frames = 0;
            self.transport.stop();
        }
    }

    /// Count one frame of a scrub. The last frame stops the transport.
    fn step_scrub(&mut self) {
        if self.scrub_frames > 0 {
            self.scrub_frames -= 1;
            if self.scrub_frames == 0 {
                self.transport.stop();
            }
        }
    }

    /// Apply all commands that are in the queue now.
    fn apply_commands(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::SetFrequency(hz) => {
                    self.frequency
                        .set_target(hz.clamp(MIN_FREQUENCY, self.max_frequency));
                }
                Command::SetVolume(gain) => self.volume.set_target(gain.clamp(0.0, 1.0)),
                Command::Play => {
                    self.scrub_frames = 0;
                    let records = self.recording && self.transport.is_playing();
                    if self.graph.is_off_arrangement() && !records {
                        self.back_to_arrangement();
                    }
                    self.transport.play();
                }
                Command::Stop => {
                    if self.count_in.take().is_some() {
                        // The launches and recordings that wait for the play do not start.
                        self.count_in_grid = false;
                        self.graph.cancel_waiting(None);
                    }
                    if self.scrub_frames > 0 {
                        self.end_scrub();
                    } else if self.transport.is_playing() {
                        self.halt();
                    } else {
                        self.transport.stop();
                    }
                    self.scenes.clear();
                }
                Command::CountIn(bars) => {
                    self.end_scrub();
                    if bars == 0 {
                        self.transport.play();
                    } else if !self.transport.is_playing() {
                        let signature = self.transport.signature();
                        let samples_per_tick = self.transport.samples_per_tick();
                        self.count_in = Some(CountIn::new(bars, signature, samples_per_tick));
                    }
                }
                Command::Locate(ticks) => self.locate(ticks),
                Command::Scrub(ticks) => self.scrub(ticks),
                Command::ScrubEnd => self.end_scrub(),
                Command::SetTempo(tempo) => self.transport.set_tempo(tempo),
                Command::NudgeTempo(tempo) => self.transport.nudge(tempo),
                Command::SetTimeSignature(signature) => self.transport.set_signature(signature),
                Command::SetLoopRange(range) => self.transport.set_loop_range(range),
                Command::SetLoopEnabled(enabled) => self.transport.set_loop_enabled(enabled),
                Command::SetMetronome(enabled) => self.metronome.set_enabled(enabled),
                Command::Preview(sound) => self.preview.play(sound),
                Command::SetOutput { gain, mono } => self.monitor.set_output(gain, mono),
                Command::SetReference(reference) => self.monitor.set_reference(reference),
                Command::SeekReference(frame) => self.monitor.seek(frame),
                Command::HearReference(gain) => self.monitor.hear_reference(gain),
                Command::SetCue(gain) => self.cue = gain.map(|g| g.clamp(0.0, 4.0)),
                Command::SwapGraph(mut graph) => {
                    graph.take_state_from(&mut self.graph);
                    let mut old = std::mem::replace(&mut self.graph, graph);
                    // The old graph goes to the UI thread: the spectrum queue stays here.
                    if let Some(scope) = old.take_scope().or_else(|| self.graph.take_scope()) {
                        self.place_scope(scope);
                    }
                    if let Some(scope) = old
                        .take_instrument_scope()
                        .or_else(|| self.graph.take_instrument_scope())
                    {
                        self.place_instrument_scope(scope);
                    }
                    if self.is_tracing() {
                        // A device that started new does not know it.
                        self.graph.set_traced(&self.traced, self.sample_rate as f32);
                    }
                    self.return_graph(old);
                    self.transport.set_changes(self.graph.tempo_changes());
                    match self.graph.scene_map() {
                        Some(map) => self.scenes.remap(map),
                        None => self.scenes.limit(self.graph.scenes().len()),
                    }
                }
                Command::SetChannel(target, param) => {
                    self.graph.set_channel(target, param);
                }
                Command::SetCrossfader(position) => self.graph.set_crossfader(position),
                Command::SetScope(device) => {
                    self.scope_device = device;
                    if let Some(scope) = self.scope.take().or_else(|| self.graph.take_scope()) {
                        self.place_scope(scope);
                    }
                }
                Command::SetTraced(devices) => {
                    self.traced = devices;
                    self.graph.set_traced(&devices, self.sample_rate as f32);
                }
                Command::Resample(set) => self.resampler.set(set),
                Command::SetInstrumentScope(track) => {
                    self.scope_track = track;
                    if let Some(scope) = self
                        .instrument_scope
                        .take()
                        .or_else(|| self.graph.take_instrument_scope())
                    {
                        self.place_instrument_scope(scope);
                    }
                }
                Command::SetSend {
                    track,
                    target,
                    level,
                    pre_fader,
                } => {
                    self.graph.set_send(track, target, level, pre_fader);
                }
                Command::PressSlot(track, slot) => {
                    let counting = self.count_in.is_some();
                    let waited = self.graph.waits_record();
                    if self.transport.is_playing() || self.graph.has_clip(track, slot) {
                        let now = counting || self.start_transport();
                        self.graph.press_slot(track, slot, now);
                    } else if counting {
                        self.graph.cancel_waiting(Some(track));
                    }
                    self.drop_line_request(waited);
                }
                Command::PrepareSlot(track, slot) => self.graph.prepare_slot(track, slot),
                Command::StartGrid => {
                    if self.count_in.is_none() && self.graph.session_waits() {
                        self.start_transport();
                    }
                }
                Command::ReleaseSlot(track, slot) => {
                    let stopped = !self.transport.is_playing();
                    self.graph.release_slot(track, slot, stopped);
                }
                Command::SetSlotMode(track, slot, mode) => {
                    self.graph.set_slot_mode(track, slot, mode);
                }
                Command::LaunchScene(scene, velocity) => {
                    self.record_launch = false;
                    self.request_scene(scene, velocity, false);
                }
                Command::PlayLines(line) => self.play_lines(line),
                Command::LeaveOrder => self.scenes.leave_order(),
                Command::StopClips(track) => {
                    if self.transport.is_playing() {
                        self.graph.stop_clips(track);
                    } else {
                        self.graph.cancel_waiting(track);
                    }
                    if track.is_none() {
                        self.scenes.clear();
                    }
                }
                Command::BackToArrangement => self.back_to_arrangement(),
                Command::SetArrangementRecord(on) => self.set_recording(on),
                Command::SetLaunchQuantization(quantization) => {
                    self.launch_quantization = quantization;
                }
                Command::SetInstrumentParam(track, index, value) => {
                    self.graph.set_instrument_param(track, index, value);
                }
                Command::NoteInstrumentParam(track, index, value) => {
                    self.graph.note_instrument_param(track, index, value);
                }
                Command::EditInstrumentMods(track, edit) => {
                    self.graph.edit_instrument_mods(track, &edit);
                }
                Command::SetArmed(track, armed) => self.graph.set_armed(track, armed),
                Command::SetMonitor(track, monitor) => self.graph.set_monitor(track, monitor),
                Command::SetRecordMidi(on) => self.graph.set_record_midi(on),
                Command::SetOverdub(on) => self.graph.set_overdub(on),
                Command::SetKeys(keys) => self.graph.set_keys(keys),
                Command::SetClock(settings) => self.clock_out.set(settings),
                Command::RecordSlot(track, slot) => {
                    // During a count-in the recording starts with the play.
                    let counting = self.count_in.is_some();
                    self.scenes.drop_order();
                    self.count_in_grid |= counting && !self.recording;
                    let now = counting || self.start_transport();
                    self.graph.record_slot(track, slot, now);
                }
                Command::RecordLine {
                    track,
                    scene,
                    length,
                    line,
                    bar,
                    count_in,
                } => self.record_line(track, scene, RecordSpan { length, bar }, line, count_in),
                Command::CancelRecord(track) => {
                    let waited = self.graph.waits_record();
                    self.graph.cancel_record(track);
                    self.drop_line_request(waited);
                }
                Command::RecordingTaken(track) => self.graph.recording_taken(track),
                Command::PlaySlotFrom(track, slot, tick) => {
                    // The user can stop the transport before the clip is ready.
                    if self.transport.is_playing() {
                        self.graph.play_slot_from(track, slot, tick);
                    }
                }
                Command::ResetLoudness(Some(device)) => {
                    self.graph.reset_loudness(device);
                }
                Command::ResetLoudness(None) => self.master_loudness.reset(),
                Command::SetDeviceParam(device, index, value) => {
                    self.graph.set_device_param(device, index, value);
                }
                Command::NoteDeviceParam(device, index, value) => {
                    self.graph.note_device_param(device, index, value);
                }
                Command::SetDeviceBypass(device, bypass) => {
                    self.graph.set_device_bypass(device, bypass);
                }
                Command::SetModulation(device, route) => {
                    self.graph.set_modulation(device, &route);
                }
                Command::TrackNote(track, pitch, velocity) => {
                    self.graph.track_note(track, pitch, velocity);
                }
                Command::PadNote(track, pitch, velocity) => {
                    self.graph.pad_note(track, pitch, velocity);
                }
                Command::NoteRepeat(track, rate) => self.graph.set_note_repeat(track, rate),
            }
        }
        if self.count_in_grid && !self.graph.session_waits() {
            // The user cancelled all that the count-in counts for.
            self.count_in = None;
            self.count_in_grid = false;
        }
    }

    /// Go to a position. While the grid plays, only the song position moves:
    /// the clips are not at a place of the timeline. An arrangement recording
    /// of the grid writes at the play position, so nothing moves.
    fn locate(&mut self, ticks: f64) {
        let grid = self.graph.source() == Source::Grid && self.transport.is_playing();
        if !grid {
            self.transport.locate(ticks);
        } else if let Some(home) = &mut self.home {
            *home = ticks.max(0.0);
        }
    }

    /// Give the tick where a waiting launch, slot recording or stop of all
    /// clips gives the tracks to the grid, if it is due at the current frame.
    ///
    /// The lanes read ahead by the latency and each waits for its own launch
    /// grid. This check uses their numbers (the frame of the read-ahead at
    /// the start of the graph block), so it finds the frame where the first lane fires.
    fn takeover(&self, watch: &mut TakeoverWatch) -> Option<f64> {
        if self.graph.source() == Source::Grid
            || self.recording
            || self.scrub_frames > 0
            || !self.transport.is_playing()
        {
            return None;
        }
        let read_ahead = *watch.read_ahead.get_or_insert_with(|| self.latency_ticks());
        let position = self.transport.position() + read_ahead;
        let generation = self.transport.generation();
        if watch.generation != Some(generation) {
            watch.generation = Some(generation);
            let frame = TransportFrame {
                playing: true,
                position,
                generation,
                samples_per_tick: self.transport.samples_per_tick(),
                loop_start: None,
                read_ahead,
                tempo_generation: self.transport.tempo_generation(),
            };
            let grid = (self.grid(), self.transport.bar_origin());
            let signature = self.transport.signature();
            watch.tick = self.graph.takeover_tick(&frame, grid, signature);
        }
        watch.tick.filter(|tick| position + GRID_EPSILON >= *tick)
    }

    /// The read-ahead of the clip players in ticks: the latency of the graph.
    fn latency_ticks(&self) -> f64 {
        f64::from(self.graph.latency()) / self.transport.samples_per_tick()
    }

    /// Give all tracks to the grid before the current frame. `tick` is the
    /// launch tick: the song waits there.
    fn take_grid(&mut self, tick: f64) {
        self.home.get_or_insert(tick);
        self.graph.set_source(Source::Grid);
        self.tempo_news |= self.transport.has_changes();
        self.transport.leave_song();
    }

    /// Stop the grid and give all tracks back to the arrangement, at the song position.
    fn back_to_arrangement(&mut self) {
        let grid = self.graph.source() == Source::Grid;
        self.graph.set_source(Source::Arrangement);
        let home = self.home.take();
        if grid {
            self.transport.follow_song(home);
            self.tempo_news = true;
        }
        self.scenes.clear();
    }

    /// Stop the transport that plays: end the slot recordings and the session
    /// clips. A play of the grid goes back to the song position.
    fn halt(&mut self) {
        let position = self.transport.position() + self.latency_ticks();
        self.graph.halt_session(position);
        self.transport.stop();
        if let Some(home) = self.home.take() {
            self.transport.locate(home);
        }
        self.scenes.clear();
    }

    /// Stop the transport when the grid has nothing to play: no clip plays or
    /// fades out, and no launch, recording or follow action waits. The tails of
    /// the instruments and the effects go on. The next launch starts at once.
    fn end_silent_grid(&mut self) {
        if self.graph.source() == Source::Grid
            && self.transport.is_playing()
            && !self.recording
            && self.count_in.is_none()
            && self.scenes.is_idle()
            && !self.graph.grid_works()
        {
            self.halt();
        }
    }

    /// Note that an arrangement recording starts or ends. A recording from
    /// stop plays the arrangement. A recording of a grid that plays writes at
    /// the play position: this is the song position from now on.
    fn set_recording(&mut self, on: bool) {
        self.recording = on;
        if !on {
            // The song waits at the end of the recording while the grid plays on.
            if self.transport.is_playing() && self.graph.source() == Source::Grid {
                self.home = Some(self.transport.position());
            }
        } else if self.transport.is_playing() {
            self.home = None;
        } else if self.graph.source() == Source::Grid {
            self.back_to_arrangement();
        }
    }

    /// Move the MIDI input messages up to `now` from the queue into the block
    /// schedule. Give the number of scheduled messages. A message that does not
    /// fit waits for the next block.
    fn schedule_midi_input(&mut self, now: u64, frames: usize) -> usize {
        let mut count = 0;
        while count < INPUT_CAPACITY {
            let Ok(input) = self.midi_input.peek().copied() else {
                break;
            };
            if input.time > now {
                break;
            }
            let _ = self.midi_input.pop();
            let frame = input_frame(input.time, now, frames, self.sample_rate);
            // Keep the time order also for messages out of order.
            let frame = if count > 0 {
                frame.max(self.scheduled[count - 1].frame)
            } else {
                frame
            };
            self.scheduled[count] = ScheduledMidi {
                frame,
                message: input.message,
                port: input.port,
            };
            count += 1;
        }
        count
    }

    /// The global launch grid step in ticks, or `None`.
    fn grid(&self) -> Option<f64> {
        self.launch_quantization.ticks(self.transport.signature())
    }

    /// Queue a scene launch at the next grid step, or at once if the transport
    /// was stopped. The tracks show the queued slots until the launch. `pause`
    /// lets a scene without a clip start the transport.
    fn request_scene(&mut self, scene: usize, velocity: u8, pause: bool) {
        let playing = self.transport.is_playing();
        if scene >= self.graph.scenes().len()
            || !(playing || pause || self.graph.scene_starts(scene))
        {
            return;
        }
        if self.count_in.is_some() {
            // The scene starts with the play after the count-in.
            self.graph.launch_scene(scene, None, 0, velocity);
            self.scenes.request(scene, AT_START, 0, velocity);
            return;
        }
        self.start_transport();
        let position = self.transport.position();
        let tick = if playing {
            next_step(position, self.grid(), self.transport.bar_origin())
        } else {
            position
        };
        let generation = self.transport.generation();
        self.graph
            .launch_scene(scene, Some(tick), generation, velocity);
        self.scenes.request(scene, tick, generation, velocity);
    }

    /// Play the lines in order from `line` on, or from the line that plays
    /// (`None`). See [`Command::PlayLines`].
    fn play_lines(&mut self, line: Option<usize>) {
        if let Some(line) = line {
            let Some(first) = next_line(self.graph.scenes(), line) else {
                return;
            };
            self.record_launch = false;
            self.request_scene(first, FULL_VELOCITY, true);
        }
        let position = self.transport.position();
        self.scenes.start_order(self.graph.scenes(), position);
    }

    /// Give the tracks the next step of the order mode shortly before its tick.
    /// They read ahead by the latency, so they must know it before that time.
    fn queue_order(&mut self) {
        self.graph.set_in_order(self.scenes.in_order());
        if !(self.scenes.in_order() && self.transport.is_playing()) {
            return;
        }
        let ahead = self.transport.position() + self.latency_ticks();
        let lead = (MAX_BLOCK + 1) as f64 / self.transport.samples_per_tick();
        let nodes = self.graph.scenes();
        let Some((tick, step)) = self.scenes.order_step(nodes, ahead, ahead + lead) else {
            return;
        };
        let generation = self.transport.generation();
        match step {
            OrderStep::Repeat(scene) => self.graph.repeat_scene(scene, tick, generation),
            OrderStep::Line(scene) => {
                self.graph
                    .launch_scene(scene, Some(tick), generation, FULL_VELOCITY);
                self.scenes.queue_line(scene, tick, generation);
            }
            OrderStep::End => self.graph.stop_clips_at(tick, generation),
        }
    }

    /// The tempo and the time signature that a scene sets. In the order mode, a
    /// scene without its own values has those of the song start.
    fn line_time(&self, node: &SceneNode) -> (Option<f64>, Option<TimeSignature>) {
        if !self.scenes.in_order() {
            return (node.tempo, node.signature);
        }
        let (tempo, signature) = self.transport.song_start();
        (
            node.tempo.or(Some(tempo)),
            node.signature.or(Some(signature)),
        )
    }

    /// Give the tick of the next tempo change that this moment knows, and the
    /// samples of one tick after it: a line that waits, or the tempo map.
    fn next_tempo(&self) -> Option<(f64, f64)> {
        let (tick, tempo) = match self.scenes.waiting_launch() {
            Some((scene, tick, generation)) if self.graph.source() == Source::Grid => {
                let node = self.graph.scenes().get(scene)?;
                let valid = generation == self.transport.generation() && tick != AT_START;
                (tick, self.line_time(node).0.filter(|_| valid)?)
            }
            _ => self.transport.next_tempo()?,
        };
        let samples_per_tick = 60.0 / tempo * self.sample_rate / f64::from(TICKS_PER_QUARTER);
        Some((tick, samples_per_tick))
    }

    /// Launch the line `scene` and record its cell of `track` (see
    /// [`Command::RecordLine`]).
    fn record_line(
        &mut self,
        track: TrackId,
        scene: usize,
        span: RecordSpan,
        line: f64,
        count_in: u32,
    ) {
        let Some(node) = self.graph.scenes().get(scene).copied() else {
            return;
        };
        self.scenes.drop_order();
        let playing = self.transport.is_playing() && self.scrub_frames == 0;
        if playing && let Some(start) = self.graph.line_start(scene, track, line) {
            (self.graph).record_span(track, scene, span, Some((line, start)));
            return;
        }
        self.graph.record_span(track, scene, span, None);
        self.record_launch = true;
        if playing {
            let bar = Quantization::Bar.ticks(self.transport.signature());
            let step = self.grid().into_iter().chain(bar).reduce(f64::max);
            let tick = next_step(self.transport.position(), step, self.transport.bar_origin());
            let generation = self.transport.generation();
            self.graph
                .launch_scene(scene, Some(tick), generation, FULL_VELOCITY);
            self.scenes.request(scene, tick, generation, FULL_VELOCITY);
            return;
        }
        self.end_scrub();
        self.graph.launch_scene(scene, None, 0, FULL_VELOCITY);
        self.scenes.request(scene, AT_START, 0, FULL_VELOCITY);
        if self.count_in.is_none() && count_in > 0 {
            // The count-in has the tempo of the line, which plays after it.
            let signature = node.signature.unwrap_or(self.transport.signature());
            let tempo = node.tempo.unwrap_or(self.transport.tempo());
            let samples_per_tick = 60.0 / tempo * self.sample_rate / f64::from(TICKS_PER_QUARTER);
            self.count_in = Some(CountIn::new(count_in, signature, samples_per_tick));
        }
        if self.count_in.is_some() {
            self.count_in_grid |= !self.recording;
        } else {
            self.start_transport();
        }
    }

    /// Cancel the launch of a line that only [`Command::RecordLine`] asked for,
    /// after the user cancelled its recording. `waited` tells if a recording
    /// waited before the command.
    fn drop_line_request(&mut self, waited: bool) {
        if waited && self.record_launch && !self.graph.waits_record() {
            self.record_launch = false;
            if self.scenes.cancel_launch() {
                self.graph.cancel_waiting(None);
            }
        }
    }

    /// Tell if a scene event is due at the current transport position.
    fn scene_due(&mut self) -> bool {
        self.transport.is_playing()
            && !self.scenes.is_idle()
            && self.scenes.is_due(
                self.transport.position(),
                self.transport.generation(),
                (self.grid(), self.transport.bar_origin()),
            )
    }

    /// Act on the scene event that is due: set the tempo and the time
    /// signature of the scene, launch its slots and start its follow time.
    fn fire_scene(&mut self) {
        let Some(event) = self.scenes.take_event(self.graph.scenes()) else {
            return;
        };
        if self.graph.source() == Source::Arrangement && !self.recording {
            self.take_grid(self.transport.position());
        }
        match event {
            SceneEvent::Launch {
                scene,
                tick,
                velocity,
                queued,
            } => {
                let Some(node) = self.graph.scenes().get(scene).copied() else {
                    return;
                };
                let tick = if tick == AT_START {
                    self.transport.position()
                } else {
                    tick
                };
                // During an arrangement recording the other tracks play the
                // song, and the recording writes no tempo: it stays.
                let (tempo, signature) = self.line_time(&node);
                if self.graph.source() == Source::Grid
                    && self.transport.set_line(tempo, signature, tick)
                {
                    self.tempo_news = true;
                }
                let generation = self.transport.generation();
                if queued {
                    self.graph.confirm_scene(scene, tick, generation, velocity);
                } else {
                    self.graph
                        .launch_scene(scene, Some(tick), generation, velocity);
                }
                let follow_time = node.follow.map(|follow| {
                    if follow.linked {
                        self.graph
                            .scene_length(scene, self.transport.samples_per_tick())
                    } else {
                        follow.time
                    }
                });
                self.scenes.started(scene, tick, follow_time);
            }
            SceneEvent::Stop { tick } => {
                self.graph.stop_clips_at(tick, self.transport.generation());
                self.scenes.clear();
            }
        }
    }

    /// Start the transport if it is stopped. Give `true` if it was stopped:
    /// then a launch acts at once, not at the next grid step.
    fn start_transport(&mut self) -> bool {
        let stopped = !self.transport.is_playing();
        if stopped {
            if !self.recording {
                self.home = Some(self.transport.position());
            }
            self.transport.play();
        }
        stopped
    }

    /// Send an old graph back to the UI thread, which frees it.
    fn return_graph(&mut self, graph: Box<RenderGraph>) {
        if let Err(rtrb::PushError::Full(graph)) = self.returned.push(graph) {
            // Never free memory in the audio thread. A leak is the smaller problem.
            std::mem::forget(graph);
        }
    }
}

/// The search for the frame where the grid takes the tracks, in one graph block.
#[derive(Debug, Default)]
struct TakeoverWatch {
    /// The read-ahead of the lanes in this graph block, in ticks.
    read_ahead: Option<f64>,
    /// The transport generation of `tick`.
    generation: Option<u64>,
    /// The first tick where a lane takes the grid, or `None`.
    tick: Option<f64>,
}

/// Write the stereo signal into one frame of the device.
fn write_frame(frame: &mut [f32], left: f32, right: f32) {
    match frame {
        [mono] => *mono = 0.5 * (left + right),
        [first, second, rest @ ..] => {
            *first = left;
            *second = right;
            rest.fill(0.0);
        }
        [] => {}
    }
}

#[cfg(test)]
mod tests {
    use sounder_core::midi::MidiEvent;
    use sounder_model::{ClipParams, MidiOutputRoute, Monitor};

    use super::*;

    const SAMPLE_RATE: f32 = 48_000.0;
    const BLOCK_FRAMES: usize = 256;

    /// Give settings with the tone on and the metronome off.
    fn tone(frequency: f32, volume: f32) -> EngineSettings {
        EngineSettings {
            tone: ToneParams { frequency, volume },
            metronome: false,
            ..EngineSettings::default()
        }
    }

    /// Give settings with the tone off and the metronome on.
    fn metronome_only() -> EngineSettings {
        EngineSettings::default()
    }

    /// Run the engine for `blocks` blocks and give the samples of the first channel.
    fn render(engine: &mut Engine, channels: usize, blocks: usize) -> Vec<f32> {
        let mut block = vec![0.0; BLOCK_FRAMES * channels];
        let mut out = Vec::with_capacity(BLOCK_FRAMES * blocks);
        for _ in 0..blocks {
            engine.process(&mut block, channels);
            out.extend(block.iter().step_by(channels));
        }
        out
    }

    fn statuses(handle: &mut EngineHandle) -> Vec<BlockStatus> {
        std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Block(block) => Some(block),
                _ => None,
            })
            .collect()
    }

    fn rising_zero_crossings(samples: &[f32]) -> usize {
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    }

    fn max_step(samples: &[f32]) -> f32 {
        samples
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    /// Give the start samples of the sound bursts: the first non-zero sample after silence.
    fn burst_starts(samples: &[f32]) -> Vec<usize> {
        let mut starts = Vec::new();
        let mut silent_for = usize::MAX;
        for (n, &s) in samples.iter().enumerate() {
            if s == 0.0 {
                silent_for = silent_for.saturating_add(1);
            } else {
                // A sine crosses 0 in a click, so require a long silence before a new burst.
                if silent_for > 100 {
                    starts.push(n);
                }
                silent_for = 0;
            }
        }
        starts
    }

    /// Give the peak of channels `channels` of an interleaved block.
    fn channel_peak(block: &[f32], channels: usize, channel: usize) -> f32 {
        block
            .iter()
            .skip(channel)
            .step_by(channels)
            .fold(0.0_f32, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn the_cue_output_takes_the_preview_on_channels_3_and_4() {
        let quiet = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let preview = Arc::new(AudioBuffer::new(
            SAMPLE_RATE as u32,
            vec![vec![0.5; BLOCK_FRAMES * 8]; 2],
        ));
        // Cue on with a 4-channel device: the preview is on 3 and 4 only.
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
        handle.send(Command::SetCue(Some(0.5))).unwrap();
        handle
            .send(Command::Preview(Some((Arc::clone(&preview), 0.7))))
            .unwrap();
        let mut block = vec![0.0; BLOCK_FRAMES * 4];
        engine.process(&mut block, 4);
        engine.process(&mut block, 4);
        assert_eq!(channel_peak(&block, 4, 0), 0.0);
        assert_eq!(channel_peak(&block, 4, 1), 0.0);
        // The preview gain is 0.7, the cue gain 0.5.
        assert!((channel_peak(&block, 4, 2) - 0.175).abs() < 1e-3);
        assert!((channel_peak(&block, 4, 3) - 0.175).abs() < 1e-3);

        // Cue on with a stereo device: the preview stays in the master.
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
        handle.send(Command::SetCue(Some(0.5))).unwrap();
        handle
            .send(Command::Preview(Some((Arc::clone(&preview), 0.7))))
            .unwrap();
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        engine.process(&mut block, 2);
        engine.process(&mut block, 2);
        assert!(channel_peak(&block, 2, 0) > 0.3);

        // Cue off with a 4-channel device: the preview is in the master, 3 and 4 are silent.
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
        handle.send(Command::Preview(Some((preview, 0.7)))).unwrap();
        let mut block = vec![0.0; BLOCK_FRAMES * 4];
        engine.process(&mut block, 4);
        engine.process(&mut block, 4);
        assert!(channel_peak(&block, 4, 0) > 0.3);
        assert_eq!(channel_peak(&block, 4, 2), 0.0);
    }

    #[test]
    fn writes_same_signal_to_all_channels() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        engine.process(&mut block, 2);
        for [left, right] in block.as_chunks::<2>().0 {
            assert_eq!(left, right);
        }
    }

    #[test]
    fn tone_is_off_by_default() {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &settings);
        assert!(render(&mut engine, 1, 4).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn starts_with_fade_in() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        let samples = render(&mut engine, 1, 1);
        assert_eq!(samples[0], 0.0);
        assert!(max_step(&samples) < 0.02);
    }

    #[test]
    fn sends_status_for_each_block() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.5));
        render(&mut engine, 1, 10);

        let statuses = statuses(&mut handle);
        assert_eq!(statuses.len(), 10);
        let last = statuses[statuses.len() - 1];
        assert!((last.peak - 0.5).abs() < 0.01, "last peak: {}", last.peak);
        assert!(!last.playing);
        assert_eq!(last.position, 0.0);
    }

    #[test]
    fn frequency_command_changes_pitch() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(1_000.0)).unwrap();
        render(&mut engine, 1, 10); // let the ramp end
        let one_second = render(&mut engine, 1, SAMPLE_RATE as usize / BLOCK_FRAMES);
        let cycles = rising_zero_crossings(&one_second);
        // The rendered length is a bit shorter than one second.
        assert!((990..=1_001).contains(&cycles), "cycles: {cycles}");
    }

    #[test]
    fn volume_change_has_no_click() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 1.0));
        render(&mut engine, 1, 10);
        handle.send(Command::SetVolume(0.0)).unwrap();
        let samples = render(&mut engine, 1, 10);
        // A full-scale 440 Hz sine moves at most 2 * pi * 440 / 48000 = 0.058 for each sample.
        assert!(max_step(&samples) < 0.06);
        assert_eq!(samples[samples.len() - 1], 0.0);
    }

    #[test]
    fn clamps_command_values() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(1.0e9)).unwrap();
        handle.send(Command::SetVolume(7.0)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert_eq!(engine.frequency.target(), MAX_FREQUENCY);
        assert_eq!(engine.volume.target(), 1.0);
    }

    #[test]
    fn frequency_stays_below_nyquist() {
        let (mut engine, mut handle) = Engine::new(22_050.0, &tone(440.0, 0.25));
        handle.send(Command::SetFrequency(MAX_FREQUENCY)).unwrap();
        engine.process(&mut [0.0; 4], 1);
        assert!(engine.frequency.target() < 22_050.0 / 2.0);
    }

    #[test]
    fn full_command_queue_gives_command_back() {
        let (_engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
        for _ in 0..COMMAND_QUEUE_CAPACITY {
            handle.send(Command::SetVolume(0.1)).unwrap();
        }
        assert!(matches!(
            handle.send(Command::SetVolume(0.2)),
            Err(Command::SetVolume(v)) if v == 0.2
        ));
    }

    #[test]
    fn stopped_transport_is_silent() {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn slot_record_after_count_in_starts_with_the_play() {
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        handle.send(Command::CountIn(1)).unwrap();
        handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
        // One bar of 4/4 at 120 BPM is 96000 samples: 375 blocks of 256 frames.
        render(&mut engine, 1, 380);
        let mut beats = Vec::new();
        let mut recording = None;
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Block(block) if block.count_in > 0 => {
                    assert!(!block.playing, "no play during the count-in");
                    if beats.last() != Some(&block.count_in) {
                        beats.push(block.count_in);
                    }
                }
                Status::Session(TrackId(1), lane) if lane.recording.is_some() => {
                    recording.get_or_insert(lane.changed_at);
                }
                _ => {}
            }
        }
        assert_eq!(beats, [4, 3, 2, 1]);
        assert!(
            recording.is_some(),
            "the recording starts after the count-in"
        );
    }

    #[test]
    fn cancelled_slot_record_makes_no_clip() {
        let settings = EngineSettings {
            launch_quantization: Quantization::Bar,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        handle.send(Command::Play).unwrap();
        render(&mut engine, 1, 4);
        // The record waits for the next bar. The cancel comes before it.
        handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
        render(&mut engine, 1, 4);
        handle.send(Command::CancelRecord(TrackId(1))).unwrap();
        // Two bars at 120 BPM: 192000 samples, 750 blocks.
        render(&mut engine, 1, 760);
        let mut queued = false;
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Session(TrackId(1), lane) => {
                    queued |= lane.queued == Some(crate::Queued::Record(0));
                    assert_eq!(lane.recording, None, "the recording never starts");
                }
                Status::RecordingFinished(..) => panic!("no recording ends"),
                _ => {}
            }
        }
        assert!(queued, "the record waited for the grid first");
    }

    #[test]
    fn metronome_clicks_on_each_beat() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::Play).unwrap();
        // 120 BPM: one beat each 24000 samples. 400 blocks are 102400 samples: 5 beats.
        // A click starts with sin(0) = 0, so the first non-zero sample is one after the beat.
        let samples = render(&mut engine, 1, 400);
        assert_eq!(burst_starts(&samples), [1, 24_001, 48_001, 72_001, 96_001]);
    }

    #[test]
    fn count_in_clicks_then_starts_play_on_the_bar() {
        let mut settings = metronome_only();
        settings.metronome = false;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        handle.send(Command::CountIn(1)).unwrap();
        // One bar of 4/4 at 120 BPM is 96000 samples: 4 clicks, then play.
        let samples = render(&mut engine, 1, 400);
        assert_eq!(burst_starts(&samples), [1, 24_001, 48_001, 72_001]);
        let mut playing_at = None;
        while let Some(status) = handle.pop_status() {
            if let Status::Block(block) = status
                && block.playing
                && playing_at.is_none()
            {
                playing_at = Some(block.position);
            }
        }
        assert!(
            playing_at.is_some(),
            "the transport plays after the count-in"
        );
    }

    #[test]
    fn first_beat_of_bar_is_louder() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::Play).unwrap();
        let samples = render(&mut engine, 1, 200);
        let peak = |range: &[f32]| range.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(peak(&samples[..2_000]) > peak(&samples[24_000..26_000]) * 1.3);
    }

    #[test]
    fn metronome_off_is_silent() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::SetMetronome(false)).unwrap();
        handle.send(Command::Play).unwrap();
        assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn status_reports_play_position() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
        handle.send(Command::SetTempo(60.0)).unwrap();
        handle.send(Command::Play).unwrap();
        render(&mut engine, 1, 375); // 96000 samples: two seconds, two quarter notes at 60 BPM
        let last = statuses(&mut handle).pop().unwrap();
        assert!(last.playing);
        assert!(
            (last.position - 1_920.0).abs() < 1e-6,
            "position: {}",
            last.position
        );
    }

    #[test]
    fn new_engine_continues_from_settings() {
        let settings = EngineSettings {
            position: 960.0 * 3.0,
            playing: true,
            ..metronome_only()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        render(&mut engine, 1, 1);
        let last = statuses(&mut handle).pop().unwrap();
        assert!(last.playing);
        assert!(last.position > 960.0 * 3.0);
    }

    fn constant_project(values: &[f32]) -> sounder_model::Project {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;
        use sounder_model::{ClipModel, ClipSource};

        let mut project = sounder_model::Project::new();
        for &value in values {
            let buffer = AudioBuffer::new(48_000, vec![vec![value; 48_000], vec![-value; 48_000]]);
            let params = ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(48_000, 0.0, SAMPLE_RATE)
            };
            let clip = ClipModel {
                source: ClipSource::Memory(Arc::new(buffer)),
                sample_rate: 48_000,
                params,
            };
            project.add_audio_track("t", None, clip);
        }
        project
    }

    fn silent_settings() -> EngineSettings {
        EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        }
    }

    /// Run the engine on a stereo output. Give the left and right samples of the last frame.
    fn last_stereo_frame(engine: &mut Engine, blocks: usize) -> (f32, f32) {
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        for _ in 0..blocks {
            engine.process(&mut block, 2);
        }
        (block[block.len() - 2], block[block.len() - 1])
    }

    #[test]
    fn graph_tracks_mix_in_stereo() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let graph = crate::graph::compile(&constant_project(&[0.25, 0.125]), 48_000);
        handle.send(Command::SwapGraph(graph)).unwrap();
        handle.send(Command::Play).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 10), (0.375, -0.375));
    }

    #[test]
    fn resample_writes_track_and_master_while_playing() {
        use crate::resample::{ResampleSet, ResampleSource};

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_limiter_enabled(false);
        engine.set_graph(crate::graph::compile(
            &constant_project(&[0.25, 0.125]),
            48_000,
        ));
        let mut queue = handle.take_resample().unwrap();
        assert!(handle.take_resample().is_none());
        let set = ResampleSet::new(&[
            ResampleSource::Track(TrackId(2), sounder_model::Tap::PostMixer),
            ResampleSource::Master,
        ])
        .unwrap();
        handle.send(Command::Resample(set)).unwrap();
        last_stereo_frame(&mut engine, 2);
        assert_eq!(queue.slots(), 0, "nothing while the transport stops");
        handle.send(Command::Play).unwrap();
        assert_no_alloc::assert_no_alloc(|| last_stereo_frame(&mut engine, 10));
        assert_eq!(queue.slots(), 10 * BLOCK_FRAMES * 4);
        let started = std::iter::from_fn(|| handle.pop_status())
            .filter(|s| matches!(s, Status::ResampleStarted(_)))
            .count();
        assert_eq!(started, 1);
        // Skip the start of the play: the clips start with a short ramp.
        let frame: Vec<f32> = (0..4 * BLOCK_FRAMES * 4)
            .map(|_| queue.pop().unwrap())
            .collect();
        assert_eq!(&frame[frame.len() - 4..], &[0.125, -0.125, 0.375, -0.375]);
        handle
            .send(Command::Resample(ResampleSet::default()))
            .unwrap();
        last_stereo_frame(&mut engine, 2);
        assert_eq!(
            queue.slots(),
            6 * BLOCK_FRAMES * 4,
            "no new frames after the stop"
        );
        handle.put_resample(queue);
    }

    #[test]
    fn mono_device_gets_mean_of_both_sides() {
        let mut frame = [0.0];
        write_frame(&mut frame, 0.5, 0.25);
        assert_eq!(frame, [0.375]);
        let mut frame = [9.0; 4];
        write_frame(&mut frame, 0.5, 0.25);
        assert_eq!(frame, [0.5, 0.25, 0.0, 0.0]);
    }

    #[test]
    fn channel_command_changes_level() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        handle.send(Command::Play).unwrap();
        let target = ChannelTarget::Track(TrackId(1));
        handle
            .send(Command::SetChannel(target, ChannelParam::Volume(0.5)))
            .unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 20), (0.25, -0.25));
    }

    #[test]
    fn old_graph_comes_back_to_ui_thread() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let graph = crate::graph::compile(&constant_project(&[0.5, 0.5]), 48_000);
        handle.send(Command::SwapGraph(graph)).unwrap();
        engine.process(&mut [0.0; 4], 2);
        assert_eq!(engine.graph().track_count(), 2);
        assert_eq!(handle.pop_returned().map(|g| g.track_count()), Some(0));
    }

    #[test]
    fn limiter_protects_output() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(
            &constant_project(&[0.9, 0.9, 0.9]),
            48_000,
        ));
        handle.send(Command::Play).unwrap();
        let (left, right) = last_stereo_frame(&mut engine, 20);
        assert!(left <= DEFAULT_CEILING && right >= -DEFAULT_CEILING);
        let limited = statuses(&mut handle).pop().unwrap();
        assert!(limited.limiter_gain < 0.5);
    }

    #[test]
    fn meters_arrive_in_status_queue() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        handle.send(Command::Play).unwrap();
        last_stereo_frame(&mut engine, 20); // more than 30 ms
        let meters: Vec<(ChannelTarget, MeterLevels)> = std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Meter(target, levels) => Some((target, levels)),
                _ => None,
            })
            .collect();
        assert!(
            meters
                .iter()
                .any(|(t, l)| *t == ChannelTarget::Track(TrackId(1)) && l.peak[0] > 0.49)
        );
        assert!(meters.iter().any(|(t, _)| *t == ChannelTarget::Master));
    }

    /// Give the last master loudness and the last loudness of a device in the status queue.
    fn loudness_reports(
        handle: &mut EngineHandle,
        device: DeviceId,
    ) -> (Option<Loudness>, Option<Loudness>) {
        let mut master = None;
        let mut meter = None;
        while let Some(status) = handle.pop_status() {
            match status {
                Status::MasterLoudness(values) => master = Some(values),
                Status::Device(id, status) if id == device => meter = status.loudness,
                _ => {}
            }
        }
        (master, meter)
    }

    #[test]
    fn master_and_device_loudness_arrive_and_start_again_at_play() {
        use sounder_model::DeviceKind;

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        // A step from silence to 0.5 has a true peak over 0.5: a fade in of
        // 10 ms keeps the true peak at the level.
        let clip = project.tracks()[0].clips[0].id;
        project.change_clip(clip, |clip| {
            if let sounder_model::TimelineContent::Audio(audio) = &mut clip.content {
                audio.clip.params.fade_in = 480;
            }
        });
        let params = sounder_dsp::param::defaults(&sounder_dsp::effects::tools::LOUDNESS_PARAMS);
        let meter = project
            .add_device(
                ChannelTarget::Track(TrackId(1)),
                DeviceKind::Loudness,
                params,
            )
            .unwrap();
        engine.set_graph(crate::graph::compile(&project, 48_000));
        // No master loudness while the transport stops.
        last_stereo_frame(&mut engine, 20);
        assert_eq!(loudness_reports(&mut handle, meter).0, None);
        handle.send(Command::Play).unwrap();
        last_stereo_frame(&mut engine, 20);
        let (master, device) = loudness_reports(&mut handle, meter);
        // 0.5 is -6 dB: the true peak of a constant level is the level.
        let master = master.unwrap();
        assert!((master.true_peak + 6.02).abs() < 0.1, "{master:?}");
        assert!((device.unwrap().true_peak + 6.02).abs() < 0.1, "{device:?}");
        // A reset in the silence after the stop clears the device.
        handle.send(Command::Stop).unwrap();
        last_stereo_frame(&mut engine, 20);
        handle.send(Command::ResetLoudness(Some(meter))).unwrap();
        last_stereo_frame(&mut engine, 20);
        let (master, device) = loudness_reports(&mut handle, meter);
        assert_eq!(master, None);
        assert_eq!(device, Some(Loudness::default()));
        // A new play start clears the master.
        engine.set_graph(crate::graph::compile(&constant_project(&[0.1]), 48_000));
        handle.send(Command::Play).unwrap();
        last_stereo_frame(&mut engine, 20);
        let master = loudness_reports(&mut handle, meter).0.unwrap();
        assert!((master.true_peak + 20.0).abs() < 0.1, "{master:?}");
    }

    #[test]
    fn device_and_instrument_meters_arrive_in_status_queue() {
        use sounder_dsp::effects::compressor;
        use sounder_model::{DeviceKind, InstrumentKind, InstrumentModel};

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        let mut params = sounder_dsp::param::defaults(&compressor::PARAMS);
        params[compressor::THRESHOLD] = -30.0;
        let comp = project
            .add_device(
                ChannelTarget::Track(TrackId(1)),
                DeviceKind::Compressor,
                params,
            )
            .unwrap();
        let synth = project.add_midi_track(
            "synth",
            Some(InstrumentModel {
                kind: InstrumentKind::Synth,
                params: sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS),
                samples: Vec::new(),
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        handle.send(Command::TrackNote(synth, 60, 100)).unwrap();
        handle.send(Command::TrackNote(synth, 64, 100)).unwrap();
        last_stereo_frame(&mut engine, 20); // more than 30 ms
        let all: Vec<Status> = std::iter::from_fn(|| handle.pop_status()).collect();
        let device = all
            .iter()
            .find_map(|s| match s {
                Status::Device(id, status) if *id == comp => Some(*status),
                _ => None,
            })
            .unwrap();
        // 0.5 is -6 dB: 24 dB over the threshold at ratio 4 gives 18 dB of reduction.
        assert!(device.reduction < -12.0, "{device:?}");
        assert!(device.peak > 0.0 && device.peak < 0.5);
        assert!(device.load > 0.0);
        let instrument = all
            .iter()
            .find_map(|s| match s {
                Status::Instrument(id, status) if *id == synth => Some(*status),
                _ => None,
            })
            .unwrap();
        assert_eq!(instrument.voices, 2);
        assert!(instrument.notes && instrument.peak > 0.0 && instrument.load > 0.0);
    }

    #[test]
    fn scope_sends_device_output_and_follows_swaps() {
        use sounder_model::DeviceKind;

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        let params = sounder_dsp::param::defaults(&sounder_dsp::effects::utility::PARAMS);
        let utility = project
            .add_device(
                ChannelTarget::Track(TrackId(1)),
                DeviceKind::Utility,
                params,
            )
            .unwrap();
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::SetScope(Some(utility))).unwrap();
        handle.send(Command::Play).unwrap();
        last_stereo_frame(&mut engine, 4);
        let mut samples = Vec::new();
        handle.read_scope(&mut samples);
        assert_eq!(samples.len(), 4 * BLOCK_FRAMES);
        // The clip has +0.5 left and -0.5 right.
        assert!(samples.iter().all(|s| *s == [0.5, -0.5]));

        handle
            .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
            .unwrap();
        last_stereo_frame(&mut engine, 2);
        samples.clear();
        handle.read_scope(&mut samples);
        assert_eq!(samples.len(), 2 * BLOCK_FRAMES);

        handle.send(Command::SetScope(None)).unwrap();
        last_stereo_frame(&mut engine, 2);
        samples.clear();
        handle.read_scope(&mut samples);
        assert!(samples.is_empty());
    }

    #[test]
    fn instrument_scope_sends_instrument_output_and_follows_swaps() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let project = synth_project();
        let track = project.tracks()[0].id;
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle
            .send(Command::SetInstrumentScope(Some(track)))
            .unwrap();
        handle.send(Command::TrackNote(track, 60, 100)).unwrap();
        last_stereo_frame(&mut engine, 4);
        let mut samples = Vec::new();
        handle.read_instrument_scope(&mut samples);
        assert_eq!(samples.len(), 4 * BLOCK_FRAMES);
        assert!(samples.iter().any(|s| s.abs() > 1e-3));

        handle
            .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
            .unwrap();
        last_stereo_frame(&mut engine, 2);
        samples.clear();
        handle.read_instrument_scope(&mut samples);
        assert_eq!(samples.len(), 2 * BLOCK_FRAMES);

        handle.send(Command::SetInstrumentScope(None)).unwrap();
        last_stereo_frame(&mut engine, 2);
        samples.clear();
        handle.read_instrument_scope(&mut samples);
        assert!(samples.is_empty());
    }

    #[test]
    fn graph_swap_moves_clip() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let id = project.tracks()[0].clips[0].id;
        project.change_clip(id, |clip| clip.set_start(3_840.0)); // bar 2
        handle
            .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
            .unwrap();
        handle.send(Command::Play).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 10), (0.0, 0.0));
    }

    #[test]
    fn slot_press_with_transport_stopped_starts_transport_and_clip_at_once() {
        use sounder_model::{LaunchMode, SlotModel};

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut project = constant_project(&[0.5]);
        project.add_scene("one");
        let clip = match &project.tracks()[0].clips[0].content {
            sounder_model::TimelineContent::Audio(audio) => audio.clip.clone(),
            sounder_model::TimelineContent::Midi(_) => unreachable!("an audio track"),
        };
        project
            .set_slot(
                TrackId(1),
                0,
                Some(SlotModel {
                    color: None,
                    name: "loop".into(),
                    file: None,
                    clip: sounder_model::SlotClip::Audio(
                        sounder_model::ClipModel {
                            params: ClipParams {
                                looped: true,
                                ..clip.params
                            },
                            ..clip
                        }
                        .into(),
                    ),
                    mode: LaunchMode::Trigger,
                    envelopes: Vec::new(),
                    launch: sounder_model::ClipLaunch::default(),
                    line: None,
                }),
            )
            .unwrap();
        // Move the arrangement clip far away: only the session clip can sound.
        let id = project.tracks()[0].clips[0].id;
        project.change_clip(id, |clip| clip.set_start(1.0e6));
        engine.set_graph(crate::graph::compile(&project, 48_000));

        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        assert_eq!(last_stereo_frame(&mut engine, 2), (0.5, -0.5));
        let sessions: Vec<_> = std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Session(track, lane) => Some((track, lane)),
                _ => None,
            })
            .collect();
        let (track, lane) = sessions.last().copied().unwrap();
        assert_eq!(track, TrackId(1));
        assert_eq!(lane.playing, Some(0));
        assert!(!lane.arrangement);
    }

    /// A project with one armed MIDI track with the synth (track 1) and one scene.
    fn synth_project() -> sounder_model::Project {
        use sounder_model::{InstrumentKind, InstrumentModel};

        let mut project = sounder_model::Project::new();
        let track = project.add_midi_track(
            "synth",
            Some(InstrumentModel {
                kind: InstrumentKind::Synth,
                params: sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS),
                samples: Vec::new(),
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            }),
        );
        project.track_mut(track).unwrap().armed = true;
        project.add_scene("one");
        project
    }

    fn note_on(time: u64, pitch: u8) -> TimedMidi {
        TimedMidi {
            time,
            message: crate::midi::MidiMessage::NoteOn {
                channel: 0,
                pitch,
                velocity: 100,
            },
            port: 0,
        }
    }

    fn note_off(time: u64, pitch: u8) -> TimedMidi {
        TimedMidi {
            time,
            message: crate::midi::MidiMessage::NoteOff {
                channel: 0,
                pitch,
                velocity: 64,
            },
            port: 0,
        }
    }

    /// Process one block of 480 frames (10 ms at 48 kHz) that ends at `now`. Give the left side.
    fn block_at(engine: &mut Engine, now: u64) -> Vec<f32> {
        let mut block = vec![0.0; 480 * 2];
        engine.process_at(&mut block, 2, now);
        block.iter().step_by(2).copied().collect()
    }

    const MS: u64 = 1_000_000;

    #[test]
    fn midi_input_plays_armed_instrument_at_exact_frame() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        let mut input = handle.take_midi_input().unwrap();
        assert!(handle.take_midi_input().is_none());

        // The block ends at 1000 ms and plays the period from 990 ms: 995 ms is frame 240.
        input.push(note_on(995 * MS, 57)).unwrap();
        let out = block_at(&mut engine, 1_000 * MS);
        let first = out.iter().position(|&s| s != 0.0).unwrap();
        assert!((240..=241).contains(&first), "first sound at {first}");
    }

    #[test]
    fn disarmed_track_ignores_midi_input() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = false;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        input.push(note_on(995 * MS, 57)).unwrap();
        assert!(block_at(&mut engine, 1_000 * MS).iter().all(|&s| s == 0.0));

        handle.send(Command::SetArmed(TrackId(1), true)).unwrap();
        input.push(note_on(1_005 * MS, 57)).unwrap();
        assert!(block_at(&mut engine, 1_010 * MS).iter().any(|&s| s != 0.0));
    }

    /// Two MIDI tracks with a synth (1 and 2) and two scenes. No track is armed.
    fn two_synths() -> sounder_model::Project {
        let mut project = synth_project();
        project.add_scene("two");
        project.track_mut(TrackId(1)).unwrap().armed = false;
        let instrument = project.track(TrackId(1)).unwrap().instrument.clone();
        let second = project.add_midi_track("second", instrument);
        assert_eq!(second, TrackId(2));
        project
    }

    /// The keys track `track` with no recording.
    fn keys(track: u32) -> KeysInput {
        KeysInput {
            track: Some(TrackId(track)),
            ..KeysInput::default()
        }
    }

    /// Read the statuses: the recorded events with their tracks, and the
    /// last count of held notes of each track.
    fn recorded(
        handle: &mut EngineHandle,
        held: &mut std::collections::HashMap<TrackId, u32>,
    ) -> Vec<(TrackId, RecordedEvent)> {
        let mut events = Vec::new();
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Recorded(track, event) => events.push((track, event)),
                Status::Instrument(track, status) => {
                    held.insert(track, status.held.count_ones());
                }
                _ => {}
            }
        }
        events
    }

    #[test]
    fn the_keys_track_plays_without_the_arm_and_ends_its_notes_when_the_keys_move() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut held = std::collections::HashMap::new();
        handle.send(Command::SetKeys(keys(1))).unwrap();
        input.push(note_on(5 * MS, 57)).unwrap();
        assert!(block_at(&mut engine, 10 * MS).iter().any(|&s| s != 0.0));
        for n in 2..12 {
            block_at(&mut engine, n * 10 * MS);
        }
        let events = recorded(&mut handle, &mut held);
        assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (1, 0));
        assert!(events.iter().all(|(t, e)| *t == TrackId(1) && e.step));

        // The key is down while the keys move: the note of track 1 ends. A
        // graph swap in the same block keeps the held notes.
        handle.send(Command::SetKeys(keys(2))).unwrap();
        handle
            .send(Command::SwapGraph(crate::graph::compile(
                &two_synths(),
                48_000,
            )))
            .unwrap();
        for n in 12..24 {
            block_at(&mut engine, n * 10 * MS);
        }
        recorded(&mut handle, &mut held);
        assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (0, 0));

        // The new track plays, also after the late end of the old key.
        input.push(note_off(241 * MS, 57)).unwrap();
        input.push(note_on(245 * MS, 60)).unwrap();
        for n in 25..36 {
            block_at(&mut engine, n * 10 * MS);
        }
        recorded(&mut handle, &mut held);
        assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (0, 1));
    }

    #[test]
    fn a_slot_recording_takes_the_keys_until_it_ends() {
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        // The ends of a recording: a second press, a cancel and a transport stop.
        for end in [
            Command::PressSlot(TrackId(2), 0),
            Command::CancelRecord(TrackId(2)),
            Command::Stop,
        ] {
            let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
            engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
            let mut input = handle.take_midi_input().unwrap();
            let mut held = std::collections::HashMap::new();
            handle.send(Command::SetKeys(keys(1))).unwrap();
            handle.send(Command::RecordSlot(TrackId(2), 0)).unwrap();
            block_at(&mut engine, 10 * MS);
            input.push(note_on(15 * MS, 60)).unwrap();
            block_at(&mut engine, 20 * MS);
            let events = recorded(&mut handle, &mut held);
            assert_eq!(events.len(), 1, "only the track that records");
            assert_eq!(events[0].0, TrackId(2));
            assert!(!events[0].1.captured && !events[0].1.step);

            handle.send(end).unwrap();
            block_at(&mut engine, 30 * MS);
            block_at(&mut engine, 40 * MS);
            recorded(&mut handle, &mut held);
            input.push(note_on(45 * MS, 62)).unwrap();
            for n in 5..16 {
                block_at(&mut engine, n * 10 * MS);
            }
            let events = recorded(&mut handle, &mut held);
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].0, TrackId(1), "the keys are back");
            assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (1, 0));
        }
    }

    #[test]
    fn a_stop_in_the_count_in_gives_the_keys_back() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
        let mut input = handle.take_midi_input().unwrap();
        handle.send(Command::SetKeys(keys(1))).unwrap();
        handle.send(Command::CountIn(1)).unwrap();
        handle.send(Command::RecordSlot(TrackId(2), 0)).unwrap();
        block_at(&mut engine, 10 * MS);
        handle.send(Command::Stop).unwrap();
        input.push(note_on(15 * MS, 60)).unwrap();
        block_at(&mut engine, 20 * MS);
        let mut waits = None;
        let mut tracks = Vec::new();
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Session(TrackId(2), lane) => waits = lane.queued,
                Status::Recorded(track, _) => tracks.push(track),
                _ => {}
            }
        }
        assert_eq!(waits, None, "the recording does not wait any more");
        assert_eq!(tracks, [TrackId(1)]);
    }

    #[test]
    fn a_take_has_the_armed_tracks_and_the_keys_track_only_on_request() {
        let mut project = two_synths();
        project.track_mut(TrackId(2)).unwrap().armed = true;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut held = std::collections::HashMap::new();
        handle.send(Command::SetKeys(keys(1))).unwrap();
        handle.send(Command::SetRecordMidi(true)).unwrap();
        handle.send(Command::Play).unwrap();
        block_at(&mut engine, 10 * MS);
        input.push(note_on(15 * MS, 60)).unwrap();
        block_at(&mut engine, 20 * MS);
        let captured: Vec<_> = recorded(&mut handle, &mut held)
            .iter()
            .map(|(t, e)| (*t, e.captured))
            .collect();
        assert_eq!(captured, [(TrackId(1), true), (TrackId(2), false)]);

        handle
            .send(Command::SetKeys(KeysInput {
                records: true,
                ..keys(1)
            }))
            .unwrap();
        input.push(note_on(25 * MS, 62)).unwrap();
        block_at(&mut engine, 30 * MS);
        let events = recorded(&mut handle, &mut held);
        assert!(events.iter().all(|(_, e)| !e.captured));
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn a_clip_overdub_records_only_into_its_clip() {
        let mut project = two_synths();
        for track in [TrackId(1), TrackId(2)] {
            for scene in [0, 1] {
                let clip = sounder_model::MidiClip::new(Vec::new(), 960.0, true);
                let clip = sounder_model::SlotClip::Midi(Arc::new(clip));
                let slot = sounder_model::SlotModel::new("clip", None, clip);
                project.set_slot(track, scene, Some(slot));
            }
        }
        project.track_mut(TrackId(2)).unwrap().armed = true;
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut held = std::collections::HashMap::new();
        let own = KeysInput {
            overdub_slot: Some(0),
            ..keys(1)
        };
        handle.send(Command::SetKeys(own)).unwrap();
        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        handle.send(Command::PressSlot(TrackId(2), 0)).unwrap();
        block_at(&mut engine, 10 * MS);
        input.push(note_on(15 * MS, 60)).unwrap();
        block_at(&mut engine, 20 * MS);
        let events = recorded(&mut handle, &mut held);
        let slots: Vec<_> = events
            .iter()
            .map(|(t, e)| (*t, e.overdub.map(|(slot, _)| slot), e.captured))
            .collect();
        assert_eq!(
            slots,
            [(TrackId(1), Some(0), false), (TrackId(2), None, true)]
        );
        // Another clip of the track plays: its notes stay out of the clip.
        handle.send(Command::PressSlot(TrackId(1), 1)).unwrap();
        block_at(&mut engine, 30 * MS);
        input.push(note_on(35 * MS, 62)).unwrap();
        block_at(&mut engine, 40 * MS);
        let events = recorded(&mut handle, &mut held);
        assert!(events.iter().all(|(_, e)| e.overdub.is_none()));
    }

    #[test]
    fn recording_reports_notes_and_end() {
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        let mut input = handle.take_midi_input().unwrap();

        handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
        block_at(&mut engine, 10 * MS);
        input.push(note_on(15 * MS, 60)).unwrap();
        block_at(&mut engine, 20 * MS);
        input.push(note_off(25 * MS, 60)).unwrap();
        block_at(&mut engine, 30 * MS);
        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        block_at(&mut engine, 40 * MS);

        let mut recorded = Vec::new();
        let mut finished = None;
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Recorded(TrackId(1), event) => recorded.push(event),
                Status::RecordingFinished(TrackId(1), f) => finished = Some(f),
                _ => {}
            }
        }
        // 120 BPM at 48 kHz: one tick is 25 frames. The note starts at frame 720 (28.8 ticks).
        assert_eq!(recorded.len(), 2);
        assert!((recorded[0].tick - 28.8).abs() < 0.1, "{:?}", recorded[0]);
        assert_eq!(
            recorded[0].event,
            MidiEvent::NoteOn {
                pitch: 60,
                velocity: 100
            }
        );
        assert_eq!(recorded[1].event, MidiEvent::note_off(60));
        let finished = finished.unwrap();
        assert_eq!(finished.slot, 0);
        assert_eq!(finished.start, 0.0);
        assert!((finished.end - 57.6).abs() < 0.1, "{finished:?}");
    }

    #[test]
    fn midi_out_track_sends_timed_notes() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut output = handle.take_midi_output().unwrap();

        input.push(note_on(995 * MS, 64)).unwrap();
        block_at(&mut engine, 1_000 * MS);
        let sent = output.pop().unwrap();
        assert_eq!(
            sent.message,
            crate::midi::MidiMessage::NoteOn {
                channel: 0,
                pitch: 64,
                velocity: 100
            }
        );
        // Frame 240 of a block that plays one block (10 ms) after 1000 ms.
        assert_eq!(sent.time, 1_015 * MS);
    }

    #[test]
    fn midi_track_without_instrument_is_silent_and_sends_notes() {
        let mut project = synth_project();
        project.set_instrument(TrackId(1), None).unwrap();
        project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut output = handle.take_midi_output().unwrap();

        input.push(note_on(995 * MS, 64)).unwrap();
        assert!(block_at(&mut engine, 1_000 * MS).iter().all(|&s| s == 0.0));
        let sent = output.pop().unwrap();
        assert_eq!(sent.time, 1_015 * MS);
        assert!(matches!(
            sent.message,
            crate::midi::MidiMessage::NoteOn { pitch: 64, .. }
        ));
    }

    /// Give all messages in the MIDI output queue.
    fn drain(output: &mut rtrb::Consumer<TimedMidi>) -> Vec<TimedMidi> {
        std::iter::from_fn(|| output.pop().ok()).collect()
    }

    fn message_on(channel: u8, pitch: u8) -> TimedMidi {
        TimedMidi {
            time: 995 * MS,
            message: crate::midi::MidiMessage::NoteOn {
                channel,
                pitch,
                velocity: 100,
            },
            port: 0,
        }
    }

    #[test]
    fn input_route_selects_port_and_channel() {
        let mut project = synth_project();
        let track = project.track_mut(TrackId(1)).unwrap();
        track.midi_input = sounder_model::MidiInputRoute {
            port: Some("keys".into()),
            channel: Some(2),
            mpe: false,
            track: None,
        };
        track.midi_output = Some(MidiOutputRoute {
            port: Some("synth".into()),
            channel: 9,
            mpe: false,
        });
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut graph = crate::graph::compile(&project, 48_000);
        graph.set_midi_ports(&["other".into(), "keys".into()], &["synth".into()]);
        engine.set_graph(graph);
        let mut input = handle.take_midi_input().unwrap();
        let mut output = handle.take_midi_output().unwrap();

        // The wrong channel, then the wrong port, then the right port and channel.
        input.push(message_on(0, 60)).unwrap();
        input
            .push(TimedMidi {
                port: 0,
                ..message_on(2, 61)
            })
            .unwrap();
        input
            .push(TimedMidi {
                port: 1,
                ..message_on(2, 62)
            })
            .unwrap();
        block_at(&mut engine, 1_000 * MS);
        let sent = drain(&mut output);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].port, 0);
        assert_eq!(
            sent[0].message,
            crate::midi::MidiMessage::NoteOn {
                channel: 9,
                pitch: 62,
                velocity: 100
            }
        );
    }

    #[test]
    fn a_track_plays_the_midi_of_another_track_after_its_midi_effects() {
        let mut project = synth_project();
        // Track 1 takes the keys and adds a fifth with its chord effect.
        let chord = sounder_model::DeviceModel {
            old_ranges: false,
            id: sounder_model::DeviceId(50),
            kind: sounder_model::DeviceKind::Chord,
            params: vec![7.0, 0.0, 0.0],
            bypass: false,
            plugin: None,
            rack: None,
            sidechain: None,
            modulation: Vec::new(),
            modulator: None,
            impulse: None,
            patch: None,
        };
        project.track_mut(TrackId(1)).unwrap().devices.push(chord);
        let layer = project.add_midi_track(
            "layer",
            project.track(TrackId(1)).unwrap().instrument.clone(),
        );
        project
            .set_midi_input_track(layer, Some(TrackId(1)))
            .unwrap();
        project.track_mut(layer).unwrap().midi_output = Some(MidiOutputRoute {
            port: Some("synth".into()),
            channel: 0,
            mpe: false,
        });
        // A cycle back to track 1 is refused.
        assert!(
            project
                .set_midi_input_track(TrackId(1), Some(layer))
                .is_err()
        );
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        let mut graph = crate::graph::compile(&project, 48_000);
        graph.set_midi_ports(&["keys".into()], &["synth".into()]);
        engine.set_graph(graph);
        let mut input = handle.take_midi_input().unwrap();
        let mut output = handle.take_midi_output().unwrap();
        input.push(note_on(995 * MS, 60)).unwrap();
        block_at(&mut engine, 1_000 * MS);
        let pitches: Vec<u8> = drain(&mut output)
            .into_iter()
            .filter_map(|m| match m.message {
                crate::midi::MidiMessage::NoteOn { pitch, .. } => Some(pitch),
                _ => None,
            })
            .collect();
        assert_eq!(
            pitches,
            [60, 67],
            "the layer track plays the notes of the chord"
        );
        // The instrument of the layer track plays too.
        for n in 1..40 {
            block_at(&mut engine, (1_000 + n * 2) * MS);
        }
        let voices = std::iter::from_fn(|| handle.pop_status())
            .filter_map(|status| match status {
                Status::Instrument(id, status) if id == layer => Some(status.voices),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        assert!(voices >= 2, "voices {voices}");
    }

    #[test]
    fn monitor_setting_controls_play_and_record() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = false;
        project.track_mut(TrackId(1)).unwrap().monitor = Monitor::In;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        input.push(note_on(995 * MS, 57)).unwrap();
        assert!(
            block_at(&mut engine, 1_000 * MS).iter().any(|&s| s != 0.0),
            "monitor In plays without the arm"
        );

        // Monitor Off: the armed track records the input but does not play it.
        handle
            .send(Command::SetMonitor(TrackId(1), Monitor::Off))
            .unwrap();
        handle.send(Command::SetArmed(TrackId(1), true)).unwrap();
        handle.send(Command::SetRecordMidi(true)).unwrap();
        for n in 101..120 {
            block_at(&mut engine, n * 10 * MS);
        }
        input.push(note_on(1_205 * MS, 60)).unwrap();
        let out = block_at(&mut engine, 1_210 * MS);
        assert!(out.iter().all(|s| s.abs() < 1e-3), "no new note");
        let recorded = std::iter::from_fn(|| handle.pop_status())
            .filter(|s| matches!(s, Status::Recorded(..)))
            .count();
        assert_eq!(recorded, 1);
    }

    #[test]
    fn audio_track_monitors_the_input_device() {
        let mut project = sounder_model::Project::new();
        let track = project.add_track("vocal");
        project.track_mut(track).unwrap().routing.external = sounder_model::ExternalInput {
            first: 1,
            stereo: false,
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_limiter_enabled(false);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let link = handle.input_link();
        link.set_format(2, 48_000);
        // Channel 1 has 0.25, channel 2 has 0.5.
        let push = |frames: usize| assert!(link.push(frames * 2, |i| [0.25, 0.5][i % 2]));
        let mut block = vec![0.0; 480 * 2];
        // The reader drops the samples of a new stream format and then waits
        // for its reserve: run some blocks for each state.
        let mut run = |engine: &mut Engine| {
            for _ in 0..4 {
                push(480);
                engine.process(&mut block, 2);
            }
            (block[958], block[959])
        };
        assert_eq!(run(&mut engine), (0.0, 0.0), "Auto: not armed, no input");
        handle.send(Command::SetArmed(track, true)).unwrap();
        let (left, right) = run(&mut engine);
        assert!(
            (left - 0.5).abs() < 0.01 && (right - 0.5).abs() < 0.01,
            "{left} {right}"
        );
        handle
            .send(Command::SetMonitor(track, Monitor::Off))
            .unwrap();
        assert_eq!(run(&mut engine), (0.0, 0.0), "Off: armed, no input");
        assert!(assert_no_alloc::assert_no_alloc(|| run(&mut engine)) == (0.0, 0.0));
    }

    #[test]
    fn midi_effects_change_the_output_events() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
        let chord = sounder_model::DeviceKind::Chord;
        project.add_device(
            ChannelTarget::Track(TrackId(1)),
            chord,
            vec![12.0, 0.0, 0.0],
        );
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut output = handle.take_midi_output().unwrap();
        input.push(note_on(995 * MS, 60)).unwrap();
        block_at(&mut engine, 1_000 * MS);
        let pitches: Vec<_> = drain(&mut output)
            .iter()
            .map(|m| m.message.event())
            .collect();
        assert_eq!(
            pitches,
            [
                Some(MidiEvent::NoteOn {
                    pitch: 60,
                    velocity: 100
                }),
                Some(MidiEvent::NoteOn {
                    pitch: 72,
                    velocity: 100
                })
            ]
        );
    }

    #[test]
    fn clip_controls_go_to_the_output() {
        use sounder_core::midi::{ControlKind, ControlPoint};

        let mut project = synth_project();
        let clip = sounder_model::MidiClip::new(Vec::new(), 960.0, true).with_controls(vec![
            ControlPoint {
                tick: 0.0,
                kind: ControlKind::PitchBend,
                value: 10_000,
            },
        ]);
        let content = sounder_model::TimelineContent::Midi(sounder_model::MidiArrangementClip {
            clip: Arc::new(clip),
            start: 0.0,
            length: 960.0,
            offset: 0.0,
        });
        project.add_clip(TrackId(1), "bend", None, content);
        project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut output = handle.take_midi_output().unwrap();
        handle.send(Command::Play).unwrap();
        block_at(&mut engine, 10 * MS);
        let sent = drain(&mut output);
        assert_eq!(
            sent[0].message,
            crate::midi::MidiMessage::PitchBend {
                channel: 0,
                value: 10_000
            }
        );
    }

    #[test]
    fn clock_output_sends_start_and_pulses() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        let mut output = handle.take_midi_output().unwrap();
        handle
            .send(Command::SetClock(ClockSettings { ports: 0b10 }))
            .unwrap();
        handle.send(Command::Play).unwrap();
        // 120 BPM: 48 pulses each second, 10 blocks of 10 ms are 0.1 s: 5 pulses.
        for n in 1..=10 {
            block_at(&mut engine, n * 10 * MS);
        }
        let sent = drain(&mut output);
        assert!(sent.iter().all(|m| m.port == 1));
        assert_eq!(sent[0].message, crate::midi::MidiMessage::Start);
        let pulses = sent
            .iter()
            .filter(|m| m.message == crate::midi::MidiMessage::Clock)
            .count();
        assert_eq!(pulses, 5);
        assert!(
            sent.windows(2).all(|w| w[0].time <= w[1].time),
            "time order"
        );
    }

    #[test]
    fn a_pad_click_plays_on_a_track_that_is_not_armed() {
        // D71: a new MIDI track has the monitor "Auto" and is not armed.
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = false;
        let track = project.track(TrackId(1)).unwrap();
        assert_eq!(track.monitor, sounder_model::Monitor::Auto);
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
        let mut peak = 0.0f32;
        for n in 1..=10 {
            let block = block_at(&mut engine, n * 10 * MS);
            peak = block.iter().fold(peak, |p, s| p.max(s.abs()));
        }
        assert!(peak > 0.001, "the pad gave silence: {peak}");
        // Nothing is recorded on a track that is not armed.
        assert!(
            !std::iter::from_fn(|| handle.pop_status()).any(|s| matches!(s, Status::Recorded(..)))
        );
    }

    #[test]
    fn a_stopped_engine_wakes_the_window_only_for_news() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = false;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let wake = Wake::new();
        engine.set_wake(wake.clone());
        fn run(engine: &mut Engine, handle: &mut EngineHandle, from: u64, blocks: u64) {
            for n in from..from + blocks {
                block_at(engine, n * 10 * MS);
                while handle.pop_status().is_some() {}
            }
        }
        // The first blocks report the session state of the new graph: news.
        run(&mut engine, &mut handle, 1, 5);
        let start = wake.count();
        // Two seconds of silence while the transport stops: no wake.
        run(&mut engine, &mut handle, 6, 200);
        assert_eq!(
            wake.count(),
            start,
            "a silent stopped engine woke the window"
        );
        // A pad note makes sound: the meters and the instrument wake the window.
        handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
        run(&mut engine, &mut handle, 206, 20);
        let after_note = wake.count();
        assert!(after_note > start, "a note did not wake the window");
        // A play start wakes it once. While the transport plays, the window
        // draws at its own rate: no more wakes for the meters.
        handle.send(Command::PadNote(TrackId(1), 60, 0)).unwrap();
        handle.send(Command::Play).unwrap();
        run(&mut engine, &mut handle, 226, 5);
        let after_play = wake.count();
        assert!(
            after_play > after_note,
            "the play start did not wake the window"
        );
        run(&mut engine, &mut handle, 231, 100);
        assert_eq!(wake.count(), after_play, "the meters woke a playing window");
    }

    #[test]
    fn pad_notes_and_their_repeats_are_recorded() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = true;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        // A sixteenth note is 240 ticks of 25 frames: 6000 frames, 125 ms at 48 kHz.
        handle.send(Command::NoteRepeat(TrackId(1), 240.0)).unwrap();
        handle.send(Command::PadNote(TrackId(1), 36, 100)).unwrap();
        for n in 1..=30 {
            block_at(&mut engine, n * 10 * MS);
        }
        let starts = std::iter::from_fn(|| handle.pop_status())
            .filter(|s| {
                matches!(
                    s,
                    Status::Recorded(_, event)
                        if event.step && matches!(event.event, MidiEvent::NoteOn { pitch: 36, .. })
                )
            })
            .count();
        // The press and two repeats in 300 ms while the transport is stopped.
        assert_eq!(starts, 3);
    }

    #[test]
    fn overdub_reports_clip_position() {
        let mut project = synth_project();
        let clip = sounder_model::MidiClip::new(Vec::new(), 960.0, true);
        let slot = sounder_model::SlotModel::new(
            "loop",
            None,
            sounder_model::SlotClip::Midi(Arc::new(clip)),
        );
        project.set_slot(TrackId(1), 0, Some(slot)).unwrap();
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
        handle.send(Command::SetOverdub(true)).unwrap();
        // 960 ticks at 25 frames each: 0.5 s. Play 0.6 s, then a note.
        for n in 1..=60 {
            block_at(&mut engine, n * 10 * MS);
        }
        input.push(note_on(605 * MS, 60)).unwrap();
        block_at(&mut engine, 610 * MS);
        let event = std::iter::from_fn(|| handle.pop_status())
            .find_map(|s| match s {
                Status::Recorded(_, event) => Some(event),
                _ => None,
            })
            .unwrap();
        let (slot, phase) = event.overdub.unwrap();
        assert_eq!(slot, 0);
        // 60 blocks are 1152 ticks, frame 240 of the next block adds 9.6
        // ticks: transport tick 1161.6 is clip tick 201.6.
        assert!((phase - (event.tick - 960.0)).abs() < 1e-6, "{event:?}");
        assert!((phase - 201.6).abs() < 0.1, "{phase}");
    }

    #[test]
    fn edited_slot_clip_continues_after_swap() {
        let note = |pitch: u8| sounder_model::Note {
            start: 0.0,
            length: 100.0,
            pitch,
            velocity: 100,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        };
        let with_notes = |notes: Vec<sounder_model::Note>| {
            let mut project = synth_project();
            let clip = sounder_model::MidiClip::new(notes, 960.0, true);
            let slot = sounder_model::SlotModel::new(
                "loop",
                None,
                sounder_model::SlotClip::Midi(Arc::new(clip)),
            );
            project.set_slot(TrackId(1), 0, Some(slot)).unwrap();
            project
        };
        let settings = EngineSettings {
            launch_quantization: Quantization::None,
            ..silent_settings()
        };
        let playing = |handle: &mut EngineHandle| {
            std::iter::from_fn(|| handle.pop_status())
                .filter_map(|s| match s {
                    Status::Session(_, lane) => Some(lane.playing),
                    _ => None,
                })
                .last()
                .flatten()
        };
        for edited in [false, true] {
            let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
            engine.set_graph(crate::graph::compile(&with_notes(vec![note(60)]), 48_000));
            handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
            block_at(&mut engine, 10 * MS);
            assert_eq!(playing(&mut handle), Some(0));
            let mut graph = crate::graph::compile(&with_notes(vec![note(64)]), 48_000);
            if edited {
                graph.set_edited_slot(TrackId(1), 0);
            }
            handle.send(Command::SwapGraph(graph)).unwrap();
            block_at(&mut engine, 20 * MS);
            let expected = if edited { Some(0) } else { None };
            assert_eq!(playing(&mut handle), expected, "edited: {edited}");
        }
    }

    #[test]
    fn instrument_param_command_changes_level() {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
        let mut input = handle.take_midi_input().unwrap();
        input.push(note_on(0, 57)).unwrap();
        let loud: f32 = (1..30)
            .flat_map(|n| block_at(&mut engine, n * 10 * MS))
            .skip(9_600)
            .fold(0.0, |m, s| m.max(s.abs()));
        handle
            .send(Command::SetInstrumentParam(
                TrackId(1),
                sounder_dsp::synth::VOLUME,
                -46.0,
            ))
            .unwrap();
        let quiet: f32 = (30..60)
            .flat_map(|n| block_at(&mut engine, n * 10 * MS))
            .skip(4_800)
            .fold(0.0, |m, s| m.max(s.abs()));
        assert!(quiet < loud * 0.02, "loud {loud}, quiet {quiet}");
    }

    #[test]
    fn graph_swap_keeps_instrument_voices() {
        let project = synth_project();
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        let mut input = handle.take_midi_input().unwrap();
        input.push(note_on(0, 57)).unwrap();
        for n in 1..10 {
            block_at(&mut engine, n * 10 * MS);
        }
        handle
            .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
            .unwrap();
        let out = block_at(&mut engine, 100 * MS);
        let max_step = out
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        assert!(out.iter().any(|&s| s.abs() > 0.01), "the note continues");
        assert!(max_step < 0.1, "no click: {max_step}");
        // The old graph comes back with the unused new instrument.
        let mut block = vec![0.0; 2];
        engine.process_at(&mut block, 2, 101 * MS);
        assert!(handle.pop_returned().is_some());
    }
    /// A project with one audio track and a looped slot clip of 0.5 in each scene.
    fn scene_project(scenes: Vec<sounder_model::SceneModel>) -> sounder_model::Project {
        let mut project = constant_project(&[0.5]);
        let clip = match &project.tracks()[0].clips[0].content {
            sounder_model::TimelineContent::Audio(audio) => audio.clip.clone(),
            sounder_model::TimelineContent::Midi(_) => unreachable!("an audio track"),
        };
        let id = project.tracks()[0].clips[0].id;
        project.change_clip(id, |clip| clip.set_start(1.0e9));
        for (index, scene) in scenes.into_iter().enumerate() {
            project.add_scene(scene.name.clone());
            *project.scene_mut(index).unwrap() = scene;
            let mut model = clip.clone();
            model.params.looped = true;
            let slot = sounder_model::SlotModel::new(
                "loop",
                None,
                sounder_model::SlotClip::Audio(model.into()),
            );
            project.set_slot(TrackId(1), index, Some(slot)).unwrap();
        }
        project
    }

    /// Play scene 1 of a project with one warped slot loop at `tempo` BPM: a
    /// pulse of 50 ms on each beat of one bar at 120 BPM, with its render for
    /// 120 BPM. Give the frames of the pulse starts in the first 4 s after the
    /// launch. The fade in of the launch hides the first pulse.
    fn warped_scene_pulses(tempo: f64) -> Vec<usize> {
        let mut samples = vec![0.0; 96_000];
        for beat in 0..4 {
            samples[beat * 24_000..beat * 24_000 + 2_400].fill(1.0);
        }
        let left = play_warped_slot(samples, tempo);
        let peak = left.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        let mut pulses: Vec<usize> = Vec::new();
        for (frame, sample) in left.iter().enumerate() {
            if sample.abs() > peak * 0.5 && pulses.last().is_none_or(|last| frame - last > 6_000) {
                pulses.push(frame);
            }
        }
        pulses
    }

    /// Launch scene 1 with one warped slot loop of one bar at 120 BPM of
    /// `samples`, with its render for 120 BPM, and play it at `tempo` BPM.
    /// Give the left channel of the first 4 s.
    fn play_warped_slot(samples: Vec<f32>, tempo: f64) -> Vec<f32> {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;
        use sounder_model::{ClipModel, ClipSource, ClipTempo, SlotClip, SlotModel, Stretched};

        let buffer = AudioBuffer::new(48_000, vec![samples.clone(), samples]);
        let model = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: ClipParams {
                looped: true,
                fade_in: 0,
                fade_out: 0,
                seam_fade: 0,
                ..ClipParams::full(96_000, 0.0, SAMPLE_RATE)
            },
        };
        let mut audio = sounder_model::AudioTimelineClip::new(model);
        audio.warp = Some(120.0);
        let render_tempo = ClipTempo::constant(120.0);
        audio.stretched = Some(Stretched {
            key: audio.render_key_for(&render_tempo),
            tempo: render_tempo,
            source: audio.clip.source.clone(),
        });
        let mut project = sounder_model::Project::new();
        let track = project.add_track("loop");
        project.add_scene("one");
        let slot = SlotModel::new("loop", None, SlotClip::Audio(audio));
        project.set_slot(track, 0, Some(slot)).unwrap();
        let settings = EngineSettings {
            tempo,
            ..silent_settings()
        };
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::LaunchScene(0, 127)).unwrap();
        handle.send(Command::Play).unwrap();
        let mut left: Vec<f32> = Vec::new();
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        for _ in 0..(192_000 / BLOCK_FRAMES) {
            engine.process(&mut block, 2);
            left.extend(block.iter().step_by(2));
        }
        left
    }

    #[test]
    fn a_warped_slot_loop_keeps_its_pitch_before_the_render() {
        let sine: Vec<f32> = (0..96_000)
            .map(|n| (std::f32::consts::TAU * 440.0 * n as f32 / SAMPLE_RATE).sin() * 0.5)
            .collect();
        for tempo in [120.0, 140.0, 100.0] {
            let left = play_warped_slot(sine.clone(), tempo);
            let part = &left[48_000..];
            let rising: Vec<usize> = (1..part.len())
                .filter(|&i| part[i - 1] < 0.0 && part[i] >= 0.0)
                .collect();
            let hz = (rising.len() - 1) as f64 * f64::from(SAMPLE_RATE)
                / (rising[rising.len() - 1] - rising[0]) as f64;
            assert!((hz - 440.0).abs() < 4.4, "{tempo} BPM: {hz} Hz");
        }
    }

    #[test]
    fn a_scene_of_warped_slot_loops_plays_on_the_grid_at_each_tempo() {
        // 120 BPM: a beat is 24000 frames. 140 BPM: 6/7 of it, before the new
        // render. The real-time stretch moves a grain at most 571 frames from
        // the grid at this tempo ratio, and the error does not add up.
        for (tempo, beat, error) in [(120.0, 24_000.0, 2.0), (140.0, 24_000.0 * 6.0 / 7.0, 600.0)] {
            // The launch starts inside the first pulse: count from the second pulse.
            let pulses = &warped_scene_pulses(tempo)[1..];
            assert!(pulses.len() >= 4, "{tempo} BPM: {pulses:?}");
            for (n, pulse) in pulses.iter().enumerate() {
                let grid = pulses[0] as f64 + n as f64 * beat;
                assert!(
                    (*pulse as f64 - grid).abs() <= error,
                    "{tempo} BPM: {pulses:?}"
                );
            }
        }
    }

    /// Run `blocks` blocks. Give the status messages.
    fn run_statuses(engine: &mut Engine, handle: &mut EngineHandle, blocks: usize) -> Vec<Status> {
        let mut block = vec![0.0; BLOCK_FRAMES * 2];
        let mut statuses = Vec::new();
        for _ in 0..blocks {
            engine.process(&mut block, 2);
            statuses.extend(std::iter::from_fn(|| handle.pop_status()));
        }
        statuses
    }

    #[test]
    fn scene_launch_sets_tempo_and_signature_at_launch_tick() {
        let mut fast = sounder_model::SceneModel::new("fast");
        fast.tempo = Some(60.0);
        fast.signature = Some((3, 4));
        let project = scene_project(vec![sounder_model::SceneModel::new("one"), fast]);
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        run_statuses(&mut engine, &mut handle, 1);
        handle.send(Command::LaunchScene(1, 127)).unwrap();
        // One bar at 120 BPM is 96000 samples: 375 blocks of 256 frames.
        let before = run_statuses(&mut engine, &mut handle, 374);
        assert!(!before.iter().any(|s| matches!(s, Status::Transport(..))));
        let at = run_statuses(&mut engine, &mut handle, 1);
        let signature = TimeSignature::new(3, 4).unwrap();
        assert!(at.contains(&Status::Transport(60.0, signature)));
        assert_eq!(engine.transport.tempo(), 60.0);
        assert_eq!(engine.transport.signature(), signature);
        assert!(at.iter().any(|s| matches!(
            s,
            Status::Scene(SceneStatus {
                playing: Some(1),
                queued: None,
                order: None
            })
        )));
        // The tempo changed at the bar line (tick 3840) exactly: the block
        // after it moves 256 frames at 60 BPM, 0.02 ticks for each frame.
        let block = at
            .iter()
            .find_map(|s| match s {
                Status::Block(block) => Some(*block),
                _ => None,
            })
            .unwrap();
        assert_eq!(block.start_position, 3_840.0);
        assert!(
            (block.position - 3_845.12).abs() < 1e-6,
            "{}",
            block.position
        );
    }

    #[test]
    fn armed_track_without_input_is_silent() {
        // The engine has no input stream: the input reader gives no channels.
        let mut project = constant_project(&[0.0]);
        project.track_mut(TrackId(1)).unwrap().armed = true;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        let mut block = vec![1.0; BLOCK_FRAMES * 2];
        for _ in 0..4 {
            engine.process(&mut block, 2);
        }
        assert!(block.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn scenes_keep_the_pending_tick_over_a_tempo_change() {
        let project = scene_project(vec![
            sounder_model::SceneModel::new("one"),
            sounder_model::SceneModel::new("two"),
        ]);
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        run_statuses(&mut engine, &mut handle, 1);
        handle.send(Command::LaunchScene(1, 127)).unwrap();
        run_statuses(&mut engine, &mut handle, 100);
        // A tempo drag while the launch waits for the bar line.
        for tempo in [130.0, 140.0, 150.0] {
            handle.send(Command::SetTempo(tempo)).unwrap();
            run_statuses(&mut engine, &mut handle, 10);
        }
        let statuses = run_statuses(&mut engine, &mut handle, 400);
        let since = statuses.iter().find_map(|s| match s {
            Status::Session(_, lane) if lane.playing == Some(1) => Some(lane.since),
            _ => None,
        });
        // The launch stays on the bar line.
        assert_eq!(since, Some(3_840.0));
    }

    #[test]
    fn scene_follow_action_launches_next_scene() {
        use sounder_model::{FollowAction, FollowKind};

        let mut first = sounder_model::SceneModel::new("one");
        first.follow = Some(FollowAction {
            a: FollowKind::Next,
            time: 960.0,
            ..FollowAction::default()
        });
        let project = scene_project(vec![first, sounder_model::SceneModel::new("two")]);
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::LaunchScene(0, 127)).unwrap();
        // A quarter note at 120 BPM is 24000 samples: 93.75 blocks of 256 frames.
        let statuses = run_statuses(&mut engine, &mut handle, 100);
        let scenes: Vec<_> = statuses
            .iter()
            .filter_map(|s| match s {
                Status::Scene(scene) => scene.playing,
                _ => None,
            })
            .collect();
        assert_eq!(scenes, [0, 1]);
        let lanes: Vec<_> = statuses
            .iter()
            .filter_map(|s| match s {
                Status::Session(_, lane) => lane.playing.map(|p| (p, lane.since)),
                _ => None,
            })
            .collect();
        assert_eq!(lanes.last(), Some(&(1, 960.0)));
    }

    #[test]
    fn transport_stop_clears_scene_follow_action() {
        use sounder_model::{FollowAction, FollowKind};

        let mut first = sounder_model::SceneModel::new("one");
        first.follow = Some(FollowAction {
            a: FollowKind::Next,
            time: 960.0,
            ..FollowAction::default()
        });
        let project = scene_project(vec![first, sounder_model::SceneModel::new("two")]);
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::LaunchScene(0, 127)).unwrap();
        run_statuses(&mut engine, &mut handle, 2);
        handle.send(Command::Stop).unwrap();
        handle.send(Command::Play).unwrap();
        let statuses = run_statuses(&mut engine, &mut handle, 120);
        assert!(!statuses.iter().any(|s| matches!(
            s,
            Status::Scene(SceneStatus {
                playing: Some(1),
                ..
            })
        )));
    }

    /// Run `blocks` blocks of 480 frames from the time `from` (ms). Give the peak of the left side.
    fn peak_of_blocks(engine: &mut Engine, from: u64, blocks: u64) -> f32 {
        (0..blocks).fold(0.0f32, |peak, n| {
            let block = block_at(engine, (from + n * 10) * MS);
            block.iter().fold(peak, |p, s| p.max(s.abs()))
        })
    }

    #[test]
    fn a_reverb_tail_rings_out_after_the_stop() {
        use std::sync::Arc;

        use sounder_core::buffer::AudioBuffer;
        use sounder_model::{ClipModel, ClipSource};

        let sine: Vec<f32> = (0..48_000)
            .map(|n| 0.5 * (n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin())
            .collect();
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(AudioBuffer::new(
                48_000,
                vec![sine.clone(), sine],
            ))),
            sample_rate: 48_000,
            params: ClipParams::full(48_000, 0.0, SAMPLE_RATE),
        };
        let mut project = sounder_model::Project::new();
        project.add_audio_track("t", None, clip);
        let params = sounder_dsp::param::defaults(&sounder_dsp::effects::reverb::PARAMS);
        project
            .add_device(
                ChannelTarget::Track(TrackId(1)),
                sounder_model::DeviceKind::Reverb,
                params,
            )
            .unwrap();
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_limiter_enabled(false);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        peak_of_blocks(&mut engine, 0, 50);
        handle.send(Command::Stop).unwrap();
        // The clip stops, the reverb of the track goes on.
        assert!(peak_of_blocks(&mut engine, 500, 10) > 1e-3);
        assert!(peak_of_blocks(&mut engine, 600, 30) > 1e-5);
    }

    /// A return with a delay of one bar and a short click: after the stop all
    /// repeats play, with 2 s of silence between them. Then the return sleeps.
    #[test]
    fn the_repeats_of_a_delay_play_to_their_end_after_the_stop() {
        use sounder_dsp::effects::echo;
        use sounder_model::SendModel;

        let mut project = synth_project();
        let ret = project.add_return("Delay");
        let track = project.track_mut(TrackId(1)).unwrap();
        track.sends = vec![SendModel {
            target: ret,
            level: 1.0,
            pre_fader: false,
        }];
        let mut params = sounder_dsp::param::defaults(&echo::PARAMS);
        params[echo::SYNC] = 7.0;
        params[echo::FEEDBACK] = 0.5;
        params[echo::MIX] = 1.0;
        project
            .add_device(
                ChannelTarget::Return(ret),
                sounder_model::DeviceKind::Delay,
                params,
            )
            .unwrap();
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_limiter_enabled(false);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle.send(Command::Play).unwrap();
        let note = |velocity| Command::TrackNote(TrackId(1), 60, velocity);
        handle.send(note(120)).unwrap();
        let dry = peak_of_blocks(&mut engine, 0, 5);
        handle.send(note(0)).unwrap();
        handle.send(Command::Stop).unwrap();
        // One block has 10 ms. The bar has 2 s at 120 BPM.
        let mut last = dry;
        peak_of_blocks(&mut engine, 50, 145);
        for repeat in 1..6 {
            let peak = peak_of_blocks(&mut engine, repeat * 2_000 - 500, 200);
            assert!(peak > 0.2 * last, "repeat {repeat}: {peak} after {last}");
            last = peak;
        }
    }

    #[test]
    fn a_light_project_plays_on_the_audio_thread_only() {
        // D86: the workers spin while the audio thread works. A project that
        // needs a small part of the block gets no gain from them, only cost.
        // Tracks without an instrument cost little also in a debug build.
        let mut project = sounder_model::Project::new();
        for name in ["one", "two", "three"] {
            project.add_midi_track(name, None);
        }
        let pool = Arc::new(crate::WorkerPool::new(2).unwrap());
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        engine.set_worker_pool(Some(Arc::clone(&pool)));
        // The marks of a light project: the block time of a debug build on a
        // busy test machine is not a stable load, so the test sets the marks.
        engine.pool_marks = (f32::INFINITY, f32::INFINITY);
        handle.send(Command::Play).unwrap();
        peak_of_blocks(&mut engine, 0, 100);
        assert_eq!(pool.take_jobs(), 0);
        // Over the high mark the tracks use the workers.
        engine.pool_marks = (-1.0, -2.0);
        peak_of_blocks(&mut engine, 1_000, 10);
        assert!(pool.take_jobs() > 0);
    }

    #[test]
    fn a_heavy_project_uses_the_workers() {
        let mut engine = Engine::new(SAMPLE_RATE, &silent_settings()).0;
        // The load of a block over the high mark turns the pool on, and a
        // load under the low mark turns it off again.
        assert!(!engine.pool_on);
        engine.choose_pool(0.6);
        assert!(engine.pool_on);
        engine.choose_pool(0.4);
        assert!(engine.pool_on);
        engine.choose_pool(0.2);
        assert!(!engine.pool_on);
    }

    #[test]
    fn a_track_with_a_drive_sleeps_after_its_tail() {
        // D86: the filters of a drive decay to a tiny constant (about -230 dB),
        // not to an exact zero, so the track never slept after a stop.
        let mut project = synth_project();
        let params = sounder_dsp::param::defaults(&sounder_dsp::effects::overdrive::PARAMS);
        project
            .add_device(
                ChannelTarget::Track(TrackId(1)),
                sounder_model::DeviceKind::Overdrive,
                params,
            )
            .unwrap();
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_limiter_enabled(false);
        engine.set_graph(crate::graph::compile(&project, 48_000));
        handle
            .send(Command::TrackNote(TrackId(1), 48, 120))
            .unwrap();
        assert!(peak_of_blocks(&mut engine, 0, 50) > 1e-3);
        handle.send(Command::TrackNote(TrackId(1), 48, 0)).unwrap();
        peak_of_blocks(&mut engine, 500, 1_000);
        // Ten seconds later the track sleeps: its output is an exact zero.
        assert_eq!(peak_of_blocks(&mut engine, 10_500, 50), 0.0);
    }

    #[test]
    fn a_pad_click_plays_after_the_tracks_slept() {
        let mut project = synth_project();
        project.track_mut(TrackId(1)).unwrap().armed = false;
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        engine.set_graph(crate::graph::compile(&project, 48_000));
        // Four seconds of a stopped transport: the silent tracks sleep.
        assert_eq!(peak_of_blocks(&mut engine, 0, 400), 0.0);
        handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
        assert!(peak_of_blocks(&mut engine, 4_000, 10) > 0.001);
        // The same for a note of the piano roll.
        handle.send(Command::TrackNote(TrackId(1), 60, 0)).unwrap();
        peak_of_blocks(&mut engine, 4_100, 400);
        handle
            .send(Command::TrackNote(TrackId(1), 64, 100))
            .unwrap();
        assert!(peak_of_blocks(&mut engine, 8_100, 10) > 0.001);
    }

    #[test]
    fn the_preview_and_the_count_in_play_after_a_long_stop() {
        use std::sync::Arc;

        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
        engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
        assert_eq!(peak_of_blocks(&mut engine, 0, 400), 0.0);
        let preview = Arc::new(sounder_core::buffer::AudioBuffer::new(
            SAMPLE_RATE as u32,
            vec![vec![0.5; 4_800]; 2],
        ));
        handle.send(Command::Preview(Some((preview, 0.7)))).unwrap();
        assert!(peak_of_blocks(&mut engine, 4_000, 5) > 0.1);
        handle.send(Command::Preview(None)).unwrap();
        peak_of_blocks(&mut engine, 4_050, 400);
        // The count-in clicks while the transport still stops.
        handle.send(Command::CountIn(1)).unwrap();
        assert!(peak_of_blocks(&mut engine, 8_050, 5) > 0.01);
    }

    #[test]
    fn the_engine_flushes_denormals_on_its_thread() {
        let flushed = std::thread::spawn(|| {
            let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &silent_settings());
            last_stereo_frame(&mut engine, 1);
            sounder_core::denormal::denormals_flushed()
        })
        .join()
        .unwrap();
        if cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
            assert!(flushed);
        }
    }
}
