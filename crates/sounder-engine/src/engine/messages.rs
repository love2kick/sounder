//! The messages between the UI thread and the engine: commands and statuses.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TimeSignature;
use sounder_dsp::TracePoint;
use sounder_dsp::loudness::Loudness;
use sounder_model::{
    ChannelTarget, DeviceId, LaunchMode, ModulationTarget, Monitor, Quantization, RecordedEvent,
    ReturnId, TrackId,
};

use crate::graph::{KeysInput, RenderGraph};
use crate::input::InputStats;
use crate::midi_clock::ClockSettings;
use crate::midi_fx::trace::MidiPoint;
use crate::mixer::{ChannelParam, MeterLevels};
use crate::monitor::{MonitorStatus, Reference};
use crate::resample::ResampleSet;
use crate::scenes::SceneStatus;
use crate::session::{FinishedRecording, LaneStatus, Source};
use crate::trace::TracedDevices;
use crate::transport::LoopRange;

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
    /// [`EngineHandle::pop_returned`](super::EngineHandle::pop_returned). Use it for structural changes: tracks,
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
    /// ([`EngineHandle::read_scope`](super::EngineHandle::read_scope)), or stop it (`None`). The engine keeps
    /// the device after each graph swap.
    SetScope(Option<DeviceId>),
    /// Send the history of the levels of these devices as [`Status::Trace`],
    /// and of no other device. Only dynamics devices have one.
    SetTraced(TracedDevices),
    /// Send the output of the instrument of a track to the instrument scope
    /// queue ([`EngineHandle::read_instrument_scope`](super::EngineHandle::read_instrument_scope)), or stop it (`None`).
    /// The engine keeps the track after each graph swap.
    SetInstrumentScope(Option<TrackId>),
    /// Write the signal of these sources into the resample queue while the
    /// transport plays. An empty set stops it. See [`EngineHandle::take_resample`](super::EngineHandle::take_resample).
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
/// [`MAX_BLOCK`](crate::graph::MAX_BLOCK) frames): the notes that sound, after the MIDI effects, the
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
    /// The time of the block start on the engine clock ([`MidiClock`](crate::midi::MidiClock)) in nanoseconds.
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
