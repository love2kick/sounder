//! The render graph and the compiler from the project model.
//!
//! The UI thread compiles the project model into a [`RenderGraph`] and sends it
//! to the engine. The graph is a flat structure: the audio thread processes it
//! without allocation. The signal flow for each frame:
//!
//! 1. Each track: (arrangement clips + session clips) → device chain → latency
//!    compensation → channel. A session clip that plays mutes the arrangement
//!    clips of its track (see [`crate::session`]). On a MIDI track, the MIDI
//!    clips and the MIDI input (see [`sounder_model::Monitor`]) give MIDI
//!    events to the MIDI effects ([`crate::midi_fx`]), then to the
//!    instrument and to the MIDI output. The instrument output joins the
//!    track signal before the device chain.
//! 2. Each track send adds the signal before the channel (pre-fader) or after
//!    it (post-fader) to the input of a return track.
//! 3. Each return track: input → device chain → latency compensation → channel.
//! 4. The master gets the sum of all tracks and return tracks: device chain →
//!    channel.
//!
//! Latency compensation on three levels:
//!
//! - Each track gets a delay, so that all tracks have the latency of the
//!   slowest track chain.
//! - Each return track gets a delay, so that all return tracks have the
//!   latency of the slowest return chain. The direct path of each track to
//!   the master gets the same delay.
//! - The master chain delays all signals by the same time.
//!
//! The clip players read the sum of the three latencies ahead of the
//! transport, so the output stays in time with the transport and the metronome.
//!
//! Blocks: the engine gives the graph blocks of at most [`MAX_BLOCK`] frames.
//! First each track processes the whole block into its own buffers: the
//! direct output and the send outputs. The tracks do not depend on each
//! other in this step, so a [`WorkerPool`] can process them at the same
//! time. Then the graph sums the sends in the track order, and the return tracks
//! process the block, in an export also with the pool ([`returns`]). The sums into the master
//! are in the order of the tracks and the return tracks. Thus the result does not
//! depend on the number of threads. A track or a return track with a plugin always runs on the
//! audio thread, because the host does not tell plugins about worker threads.
//!
//! Automation: each track has its arrangement lanes and the clip envelopes of
//! its slots. The graph reads them every [`AUTOMATION_STEP`] frames at the
//! position of the clip players (see [`crate::automation`]). The arrangement
//! lanes run while the track plays its arrangement. The clip envelopes of a
//! slot run while its clip plays.

use std::sync::Arc;
use std::time::Instant;

use rtrb::Producer;
use sounder_core::midi::{BEND_CENTER, ControlKind, MidiEvent, NoteOffsets};
use sounder_core::time::{TICKS_PER_QUARTER, TempoChange, TempoTimeline, TimeSignature};
use sounder_dsp::silence::{self, is_silence};
use sounder_dsp::{
    DelayLine, DrumMachine, ExternalInstrument, Instrument, Sampler, SamplerZone, SmoothedValue,
    Synth, Synth2, TracePoint, TransportInfo,
};
use sounder_model::{
    ChannelTarget, ClipId, Crossfade, DeviceId, ExternalInput, InstrumentKind, InstrumentModel,
    LaunchMode, MidiInputRoute, MidiOutputRoute, Monitor, Project, RackModel, RecordedEvent,
    ReturnId, SampleZone, SamplerSample, Tap, TimelineContent, TrackId,
};
use sounder_patch::PatchSynth;

use crate::automation::{
    AUTOMATION_STEP, Automated, LaneNode, LaneTarget, automate, compile_channel_lanes,
    compile_lanes, resolve_channel_mod, resolve_track_mod,
};
use crate::chain_patch::patch_synth;
use crate::clip::{ClipPlayer, TransportFrame};
use crate::devices::{DeviceChain, DeviceMeter};
use crate::level::Level;
use crate::midi::{ALL_PORTS, MidiMessage, NO_PORT, NoteBuffer, NoteTag, ScheduledMidi, TimedMidi};
use crate::midi_fx::MidiChain;
use crate::midi_fx::trace::MidiPoint;
use crate::midi_player::MidiPlayer;
use crate::mixer::{ChannelParam, ChannelStrip, MeterLevels, continued};
use crate::modulation::{ModNode, compile_mods};
use crate::note_repeat::NoteRepeat;
use crate::plugins::{NoPlugins, PluginProvider};
use crate::rack::Rack;
use crate::routing::{Routing, tap_slot};
use crate::scenes::{LineTime, SceneNode};
use crate::session::{FinishedRecording, LaneStatus, RecordSpan, SessionLane, Source};
use crate::trace::TracedDevices;
use crate::workers::WorkerPool;

mod modulated;
mod returns;

/// The largest number of frames in one graph block.
pub(crate) const MAX_BLOCK: usize = 256;

/// The number of MIDI output events of one track that one block can hold.
const TRACK_MIDI_OUT_CAPACITY: usize = 256;

/// The number of recorded MIDI events of one track that one block can hold.
const TRACK_RECORD_CAPACITY: usize = 256;

/// The length of a send level ramp in seconds.
const SEND_RAMP_SECONDS: f32 = 0.02;

/// One send of a track. The index in [`TrackNode::sends`] is the index of the return track.
#[derive(Debug, Clone, Copy)]
struct SendNode {
    level: SmoothedValue,
    pre_fader: bool,
    /// The automated level, while automation controls the send.
    auto: Option<Automated>,
    /// The length of a level ramp in frames.
    ramp: u32,
}

impl SendNode {
    fn next_level(&mut self) -> f32 {
        let level = self.level.next_value();
        match &mut self.auto {
            Some(auto) => auto.next_value(),
            None => level,
        }
    }

    fn automate(&mut self, value: Option<f32>) {
        match value {
            Some(level) => automate(
                &mut self.auto,
                self.level.current(),
                level.max(0.0),
                self.ramp,
            ),
            None => {
                if let Some(auto) = self.auto.take() {
                    self.level = auto.release(self.level.target());
                }
            }
        }
    }
}

/// The meter values of the instrument of a MIDI track over one meter interval.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct InstrumentMeter {
    /// The highest absolute output sample of the instrument, as a linear gain.
    pub peak: f32,
    /// The number of voices that make sound at the end of the interval.
    pub voices: u16,
    /// Tells if a note started in the interval. A track without an instrument also tells it.
    pub notes: bool,
    /// The processing time of the instrument and the clips of the track in nanoseconds.
    pub nanos: u64,
    /// The display value of the instrument (see `Device::display_value`).
    pub display: f32,
    /// The notes that are held at the end of the interval: bit `n` is pitch `n`.
    pub held: u128,
    /// The notes that started in the interval: bit `n` is pitch `n`.
    pub started: u128,
}

/// Give the bit of a pitch in a note set: bit `n` is pitch `n` (0 to 127).
fn note_bit(pitch: u8) -> u128 {
    1 << (pitch & 0x7f)
}

/// The instrument of a MIDI track in the render graph.
struct InstrumentNode {
    kind: InstrumentKind,
    /// The addresses of the samples (0 for none), to compare two nodes.
    samples: Vec<usize>,
    /// The parameter values from the model.
    params: Vec<f32>,
    /// The zones of a sampler from the model.
    zones: Vec<SampleZone>,
    instrument: Box<dyn Instrument>,
}

/// The input of one graph block. All slices have one element for each frame.
pub(crate) struct BlockInput<'a> {
    /// The frames of the audio input device, interleaved, one frame for each
    /// frame of the block. Empty if no input stream runs.
    pub audio_in: &'a [f32],
    /// The number of channels of `audio_in`.
    pub audio_channels: usize,
    /// The transport state at each frame.
    pub transports: &'a [TransportFrame],
    /// The output time of each frame in nanoseconds of the MIDI clock.
    pub times: &'a [u64],
    /// The launch grid step in ticks, or `None` for launches at once.
    pub grid: Option<f64>,
    /// The bar line that the grid steps count from: the start of the bars of
    /// the time signature that plays.
    pub bar_origin: f64,
    /// The time signature: it gives the grid of clips with their own launch grid.
    pub signature: TimeSignature,
    /// The MIDI input messages of the engine block, in time order. Their
    /// frames count from the start of the engine block.
    pub midi_in: &'a [ScheduledMidi],
    /// The MIDI clock messages of this block and their frames, in time order.
    pub clock: &'a [(usize, MidiMessage)],
    /// The output ports of the clock messages, one bit for each port index.
    pub clock_ports: u32,
    /// The index of the first frame of this graph block in the engine block.
    pub frame_offset: usize,
    /// The ticks from the first frame to the end of the count-in and the ticks
    /// of one frame, or `None` without a count-in.
    pub count_in: Option<(f64, f64)>,
    /// The tick of the next tempo change and the samples of one tick after it, or
    /// `None`. The players that read ahead over it use the new tempo from there.
    pub next_tempo: Option<(f64, f64)>,
}

impl BlockInput<'_> {
    /// Give the transport of frame `frame` for the live events. During the
    /// count-in, the position counts up to the start of the play.
    fn live_transport(&self, frame: usize) -> TransportFrame {
        let transport = self.transports[frame];
        let left = self
            .count_in
            .filter(|_| !transport.playing)
            .map_or(0.0, |(ticks, step)| (ticks - step * frame as f64).max(0.0));
        TransportFrame {
            position: transport.position - left,
            ..transport
        }
    }

    /// Give the input device signal of `input` at frame `frame` of the block.
    /// A channel that the device does not have falls back to channel 0, like
    /// the recorder. A mono input plays on both sides. Without an input
    /// stream (no channels) the signal is silence.
    fn device_frame(&self, frame: usize, input: ExternalInput) -> (f32, f32) {
        let channels = self.audio_channels;
        let Some(samples) = self
            .audio_in
            .get(frame * channels..(frame + 1) * channels)
            .filter(|samples| !samples.is_empty())
        else {
            return (0.0, 0.0);
        };
        let first = usize::from(input.first);
        let left = if first < channels { first } else { 0 };
        let right = if input.stereo && first + 1 < channels {
            first + 1
        } else {
            left
        };
        (samples[left], samples[right])
    }
}

/// The data of a block that all tracks read.
struct TrackContext<'a> {
    input: &'a BlockInput<'a>,
    /// The read-ahead of the clip players in ticks: the graph latency.
    read_ahead: f64,
    /// The first frame of the block with an automation read.
    automation_start: usize,
    /// Tells if any track is soloed.
    track_solo: bool,
    /// The number of return tracks: the stride of the send outputs.
    returns: usize,
    /// Tells if the armed MIDI tracks record for the arrangement.
    record_midi: bool,
    /// Tells if the armed MIDI tracks record into the session clips that play.
    overdub: bool,
    /// The track that the live MIDI input plays without the arm.
    keys: KeysInput,
    /// Tells if a track records into a slot or waits for it: these tracks
    /// take the live input in place of the keys track.
    slot_records: bool,
    /// The sample rate in Hz.
    sample_rate: f64,
}

/// The track that the live MIDI input plays without the arm: the keys track.
///
/// The computer keyboard and the MIDI input devices play this track and the
/// armed tracks. While a track records into a slot, the live input goes to that
/// track in place of the keys track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeysInput {
    /// The keys track, or `None`.
    pub track: Option<TrackId>,
    /// Tells if the keys track records the arrangement take and the overdub
    /// like an armed track. Else its notes go only to "Capture MIDI".
    pub records: bool,
    /// The slot (scene index) of the keys track whose clip gets the notes
    /// while it plays, or `None`.
    pub overdub_slot: Option<usize>,
}

/// The live MIDI input of one track.
#[derive(Debug, Clone, Copy, Default)]
struct LiveInput {
    /// Tells if the track takes the live input: it is armed, the keys track,
    /// or it records into a slot.
    takes: bool,
    /// Tells if the track plays the live input.
    plays: bool,
    /// The live notes that did not end yet: bit `n` is pitch `n`.
    held: u128,
    /// Tells if the sustain pedal of the live input is down.
    pedal: bool,
    /// Tells if the pitch bend of the live input is not in the center.
    bend: bool,
}

/// The controller of the sustain pedal.
const SUSTAIN_PEDAL: ControlKind = ControlKind::Cc(64);

impl LiveInput {
    /// Keep what `event` leaves behind: a held note, the pedal or the pitch bend.
    fn follow(&mut self, event: MidiEvent) {
        match event {
            MidiEvent::NoteOn { pitch, velocity } if velocity > 0 => self.held |= note_bit(pitch),
            MidiEvent::NoteOn { pitch, .. } | MidiEvent::NoteOff { pitch, .. } => {
                self.held &= !note_bit(pitch);
            }
            MidiEvent::Control { kind, value } if kind == SUSTAIN_PEDAL => {
                self.pedal = value >= 64;
            }
            MidiEvent::Control {
                kind: ControlKind::PitchBend,
                value,
            } => self.bend = value != BEND_CENTER,
            MidiEvent::Control { .. } => {}
        }
    }
}

impl TrackContext<'_> {
    /// Tell if frame `frame` of the block reads the automation.
    fn reads_automation(&self, frame: usize) -> bool {
        frame >= self.automation_start
            && (frame - self.automation_start).is_multiple_of(AUTOMATION_STEP as usize)
    }

    /// Give the frame that the players read for the frame `transport`: it is
    /// later by the graph latency.
    ///
    /// The samples of the latency that come after the next tempo change have the
    /// new tempo. So a clip of the new tempo is at its place from its first sample.
    fn ahead(&self, transport: &TransportFrame) -> TransportFrame {
        let mut ahead = TransportFrame {
            position: transport.position + self.read_ahead,
            read_ahead: self.read_ahead,
            ..*transport
        };
        if let Some((tick, samples_per_tick)) = self.input.next_tempo
            && self.read_ahead > 0.0
            && ahead.position > tick
            && transport.position < tick
        {
            let after = (ahead.position - tick) * transport.samples_per_tick / samples_per_tick;
            ahead.position = tick + after;
            ahead.read_ahead = ahead.position - transport.position;
            ahead.samples_per_tick = samples_per_tick;
        }
        ahead
    }
}

/// A track in the render graph.
struct TrackNode {
    id: TrackId,
    /// The audio clips on the timeline.
    players: Vec<(ClipId, ClipPlayer)>,
    /// The instrument of a MIDI track. A MIDI track can have none.
    instrument: Option<InstrumentNode>,
    /// The MIDI clips on the timeline.
    midi_players: Vec<(ClipId, MidiPlayer)>,
    /// Tells if the track is a MIDI track.
    midi: bool,
    /// Tells if the track records the MIDI input.
    armed: bool,
    /// The live MIDI input of the track in this block.
    live: LiveInput,
    /// When the track plays the MIDI input.
    monitor: Monitor,
    /// The MIDI input route of the model. [`RenderGraph::set_midi_ports`] finds its port.
    input_route: MidiInputRoute,
    /// The notes of the channels of an MPE input.
    mpe: crate::midi::MpeInput,
    /// The index of the input port, [`NO_PORT`], or `None` for all ports.
    input_port: Option<u8>,
    /// The MIDI output route of the model, or `None`.
    output_route: Option<MidiOutputRoute>,
    /// The output port index ([`ALL_PORTS`], [`NO_PORT`]) and the channel, or `None`.
    output: Option<(u8, u8)>,
    /// The channel of each note of an MPE output, or `None` for a plain output.
    mpe_out: Option<crate::midi::MpeOutput>,
    /// The MIDI effects before the instrument.
    midi_fx: MidiChain,
    /// The MIDI events of the current frame.
    notes: NoteBuffer,
    /// The note repeat of the live input.
    repeat: NoteRepeat,
    /// The notes of the note repeat for one frame, kept between frames.
    repeated: NoteBuffer,
    /// The drum pad notes of the window for the next frame (see [`RenderGraph::pad_note`]).
    pad_events: [MidiEvent; 16],
    pad_len: usize,
    session: SessionLane,
    /// The arrangement automation lanes.
    automation: Vec<LaneNode>,
    /// The clip envelopes of each slot (scene index), in the order of the session slots.
    slot_automation: Vec<Vec<LaneNode>>,
    /// The clip envelopes of the timeline clips with envelopes.
    clip_automation: Vec<ClipLanes>,
    /// The parameters that the modulators of the chain move.
    mods: Box<[ModNode]>,
    devices: DeviceChain,
    /// The delay that brings this track to the latency of the slowest track.
    compensation: DelayLine,
    strip: ChannelStrip,
    sends: Vec<SendNode>,
    /// The delay of the direct path to the master: the latency of the slowest return chain.
    direct: DelayLine,
    /// The input of the device chain for each frame of the block, then its output.
    chain: Box<[(f32, f32)]>,
    /// The chain before the instrument of a part adds its block, for the
    /// meter and the scope of an instrument that renders in blocks.
    before_block: Box<[(f32, f32)]>,
    /// The instrument output of each frame of a part that renders the
    /// instrument in slices (see [`TrackNode::slices_instrument`]).
    instrument_out: Box<[(f32, f32)]>,
    /// Tells if the instrument of the current part renders in slices between
    /// its events: then `chain` keeps the clips of a frame until the slice
    /// of the frame renders.
    slicing: bool,
    /// The first frame of the part that the instrument did not render yet.
    instrument_from: usize,
    /// The first frame of the part of the block that the track makes now.
    part_start: usize,
    /// The direct output (to the master) of each frame of the block.
    direct_out: Box<[(f32, f32)]>,
    /// The send outputs of the block: frame-major, one value for each return track.
    send_out: Box<[(f32, f32)]>,
    /// The separate outputs of the instrument for each frame of the block:
    /// frame-major, one value for each return track. Empty if the instrument
    /// has no separate outputs.
    aux: Box<[(f32, f32)]>,
    /// The delays that bring the separate outputs to the latency of the track.
    aux_delays: Box<[DelayLine]>,
    /// The MIDI output of the block: the frame, the port and the message.
    midi_events: Vec<(usize, u8, MidiMessage)>,
    /// The next MIDI output event to send.
    midi_cursor: usize,
    /// The MIDI events that the track recorded in the block.
    recorded: Vec<RecordedEvent>,
    /// The processing time since the last load report, in nanoseconds.
    busy_nanos: u64,
    /// The instrument meter of the current meter interval.
    instrument_meter: InstrumentMeter,
    /// The notes that the instrument holds now: bit `n` is pitch `n`.
    held_notes: u128,
    /// The notes that play and that nothing else ends after a change of the graph.
    lost_notes: u128,
    /// The queue of the instrument scope, if this track has it.
    instrument_scope: Option<Producer<f32>>,
    /// The transport generation of the last transport report to the devices.
    transport_generation: u64,
    /// Tells if the track must run on the audio thread: it has a plugin
    /// that is not a built-in Sounder synth.
    audio_thread_only: bool,
    /// The graph index of the track that gets the output, or `None` for the master.
    output_track: Option<usize>,
    /// The graph indices of the tracks that send their output into this track, in track order.
    members: Box<[usize]>,
    /// The audio input: the graph index of the source track and the tap.
    audio_input: Option<(usize, Tap)>,
    /// Tells if the instrument takes the audio input of the track ([`Instrument::takes_audio_input`]).
    instrument_input: bool,
    /// The channels of the input device that the track monitors, or `None`
    /// for MIDI tracks, group tracks and tracks with an audio input.
    device_input: Option<ExternalInput>,
    /// The channels of the audio input device that an external instrument plays, or `None`.
    instrument_device: Option<ExternalInput>,
    /// The track whose MIDI this track plays (index in the graph), or `None`.
    midi_source: Option<usize>,
    /// Tells if another track plays the MIDI of this track.
    routes_midi: bool,
    /// The MIDI events of this block after the MIDI effects (frame, event), for other tracks.
    routed: Vec<(usize, MidiEvent, NoteOffsets)>,
    /// The MIDI events of the source track for this block (frame, event).
    track_midi: Vec<(usize, MidiEvent, NoteOffsets)>,
    /// The next event of `track_midi`.
    track_midi_cursor: usize,
    /// The signal of the members and of the audio input for each frame of the block.
    /// Empty if the track gets no signal from other tracks.
    ext_in: Box<[(f32, f32)]>,
    /// The delay of the own clips and instrument, so that they meet the members in time.
    source_delay: DelayLine,
    /// The signal at each [`Tap`] (in the order of [`Tap::ALL`]) for each
    /// frame of the block. Empty if no other track reads the tap.
    taps: [Box<[(f32, f32)]>; 3],
    /// The delays that bring the pre-fader and the post-fader sends to the time of the master.
    send_delays: (DelayLine, DelayLine),
    /// The crossfader assignment.
    crossfade: Crossfade,
    /// The gain of the crossfader for this track.
    crossfade_gain: SmoothedValue,
    /// Tells if the track plays while other tracks are soloed: it is soloed,
    /// or a group around it or a track in it is soloed.
    solo_keep: bool,
    /// The frames since the track last made a sound or got a signal (see [`TrackNode::sleeps`]).
    quiet_frames: usize,
    /// The peak of the device chain input in the current block.
    source_peak: f32,
}

/// A return track in the render graph.
struct ReturnNode {
    id: ReturnId,
    devices: DeviceChain,
    /// The delay that brings this return track to the latency of the slowest return chain.
    compensation: DelayLine,
    strip: ChannelStrip,
    /// The sum of the sends for each frame of the block, then the output of the device chain.
    block: Box<[(f32, f32)]>,
    /// The arrangement automation of the return track.
    automation: Vec<LaneNode>,
    /// The parameters that the modulators of the chain move.
    mods: Box<[ModNode]>,
    /// The frames since the device chain last gave a sound (see [`run_or_sleep`]).
    quiet_frames: usize,
}

/// The compiled mix. The engine processes it one frame at a time.
pub struct RenderGraph {
    sample_rate: u32,
    tracks: Vec<TrackNode>,
    returns: Vec<ReturnNode>,
    master_devices: DeviceChain,
    /// The frames since the master chain last gave a sound (see [`run_or_sleep`]).
    master_quiet: usize,
    master: ChannelStrip,
    /// The arrangement automation of the master.
    master_automation: Vec<LaneNode>,
    /// The parameters that the modulators of the master chain move.
    master_mods: Box<[ModNode]>,
    /// The changes of the tempo map. The transport takes them on a graph swap.
    tempo_changes: Box<[TempoChange]>,
    /// The sum into the master for each frame of the block, then the output of the master chain.
    master_block: Box<[(f32, f32)]>,
    /// The total latency in frames: slowest track chain + slowest return chain + master chain.
    latency: u32,
    /// The samples per tick that the devices know, to tell them a tempo change.
    tempo: f64,
    /// The frames until the next automation read.
    automation_countdown: u32,
    /// The play levels of the tracks, in play order.
    levels: Box<[Level]>,
    /// The return tracks. Each needs only the tracks.
    return_level: Level,
    /// The crossfader position: -1 is side A, 1 is side B.
    crossfader: f32,
    /// The crossfader position of the model, without automation.
    model_crossfader: f32,
    /// What all tracks play. It has effect on the clips, on the automation of
    /// the timeline, and, in the engine, on the tempo map and the loop.
    source: Source,
    /// The scene settings, in the order of the scenes.
    scenes: Box<[SceneNode]>,
    /// The new scene index of each scene of the graph before, or `None` if
    /// the change of the scenes is not known (then the slots match by data).
    scene_map: Option<Box<[Option<usize>]>>,
    /// The slots with an edited MIDI clip: they continue to play after a swap.
    edited_slots: Vec<(TrackId, usize)>,
    /// Tells if the armed MIDI tracks record for the arrangement.
    record_midi: bool,
    /// Tells if the armed MIDI tracks record into the session clips that play.
    overdub: bool,
    /// The track that the live MIDI input plays without the arm.
    keys: KeysInput,
}

impl std::fmt::Debug for RenderGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RenderGraph")
            .field("tracks", &self.tracks.len())
            .field("returns", &self.returns.len())
            .field("latency", &self.latency)
            .finish_non_exhaustive()
    }
}

/// The clip envelopes of a timeline clip in the render graph. The point
/// positions are ticks from the clip start.
struct ClipLanes {
    /// The clip start in ticks.
    start: f64,
    /// The clip end in ticks at the tempo of the compile.
    end: f64,
    lanes: Vec<LaneNode>,
}

impl ClipLanes {
    /// Tell if the clip plays at `position` (ticks).
    fn plays_at(&self, position: f64) -> bool {
        (self.start..self.end).contains(&position)
    }
}

/// Make the clip envelopes of the timeline clips of a track. The end of a
/// clip without warp depends on the tempo: the compile uses the tempo of
/// the project transport.
fn compile_clip_lanes(track: &sounder_model::TrackModel, project: &Project) -> Vec<ClipLanes> {
    let tempo = if project.transport.tempo > 0.0 {
        project.transport.tempo
    } else {
        120.0
    };
    track
        .clips
        .iter()
        .filter(|clip| !clip.envelopes.is_empty())
        .map(|clip| ClipLanes {
            start: clip.start(),
            end: clip.end(tempo),
            lanes: compile_lanes(&clip.envelopes, track, project.returns()),
        })
        .filter(|clip| !clip.lanes.is_empty())
        .collect()
}

/// Compile the project into a render graph for a sample rate in Hz.
///
/// Call this in the UI thread: it allocates. A clip with a different sample
/// rate does not play: its track is silent until the import for this rate is
/// ready.
pub fn compile(project: &Project, sample_rate: u32) -> Box<RenderGraph> {
    compile_with(project, sample_rate, &mut NoPlugins)
}

/// Make the render graph of a project with plugins from `plugins`.
///
/// See [`compile`]. A plugin instrument adds its latency to the latency of
/// its track, so the track stays in time with the other tracks.
pub fn compile_with(
    project: &Project,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> Box<RenderGraph> {
    let rate = sample_rate as f32;
    let send_ramp = SmoothedValue::ramp_samples_for(SEND_RAMP_SECONDS, rate);
    let track_chains: Vec<DeviceChain> = project
        .tracks()
        .iter()
        .map(|t| DeviceChain::new(&t.devices, sample_rate, plugins))
        .collect();
    let instruments: Vec<Option<InstrumentNode>> = project
        .tracks()
        .iter()
        .map(|t| {
            t.instrument
                .as_ref()
                .map(|model| instrument_node(t.id, model, sample_rate, plugins))
        })
        .collect();
    let return_chains: Vec<DeviceChain> = project
        .returns()
        .iter()
        .map(|r| DeviceChain::new(&r.devices, sample_rate, plugins))
        .collect();
    let master_devices = DeviceChain::new(
        project.devices(ChannelTarget::Master).unwrap_or_default(),
        sample_rate,
        plugins,
    );
    // The latency of the instrument and of the device chain of each track.
    let instrument_latencies: Vec<u32> = instruments
        .iter()
        .map(|i| i.as_ref().map_or(0, |i| i.instrument.latency()))
        .collect();
    let track_latencies: Vec<u32> = track_chains
        .iter()
        .zip(&instrument_latencies)
        .map(|(chain, instrument)| chain.latency() + instrument)
        .collect();
    let return_latency = return_chains
        .iter()
        .map(DeviceChain::latency)
        .max()
        .unwrap_or(0);
    let routing = Routing::new(project, &track_latencies, sample_rate);
    let master_latency = routing.master;
    // The MIDI source track of each track. A routing with a cycle has none.
    let midi_sources: Vec<Option<usize>> = project
        .tracks()
        .iter()
        .map(|track| {
            track
                .midi_input
                .track
                .filter(|_| track.is_midi() && project.routing_levels().is_ok())
                .and_then(|id| project.track_index(id))
        })
        .collect();

    let tracks = project
        .tracks()
        .iter()
        .zip(track_chains)
        .zip(instruments)
        .enumerate()
        .map(|(index, ((track, devices), instrument))| {
            let mut players = Vec::new();
            let mut midi_players = Vec::new();
            for clip in &track.clips {
                match &clip.content {
                    TimelineContent::Audio(audio) => {
                        let model = audio.playback();
                        if model.sample_rate == sample_rate {
                            let mut player = ClipPlayer::new(model.source, model.params, rate);
                            player.set_render_tempo(
                                audio.playback_tempo(),
                                audio.warp_mode == sounder_core::warp::WarpMode::RePitch,
                            );
                            players.push((clip.id, player));
                        }
                    }
                    TimelineContent::Midi(midi) => {
                        let player = MidiPlayer::new(midi.clip.played(), midi.start, midi.length)
                            .with_offset(midi.offset);
                        midi_players.push((clip.id, player));
                    }
                }
            }
            let aux_count = match &instrument {
                Some(node) if node.kind == InstrumentKind::Drums => {
                    project.returns().len().min(sounder_dsp::drums::MAX_RETURNS)
                }
                _ => 0,
            };
            let audio_thread_only = devices.needs_audio_thread()
                || instrument
                    .as_ref()
                    .is_some_and(|node| node.instrument.needs_audio_thread());
            let sends: Vec<SendNode> = project
                .returns()
                .iter()
                .map(|ret| {
                    let send = track.sends.iter().find(|s| s.target == ret.id);
                    SendNode {
                        level: SmoothedValue::new(
                            send.map_or(0.0, |s| s.level.max(0.0)),
                            send_ramp,
                        ),
                        pre_fader: send.is_some_and(|s| s.pre_fader),
                        auto: None,
                        ramp: send_ramp,
                    }
                })
                .collect();
            let route = &routing.tracks[index];
            let block = |used: bool| {
                if used {
                    vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice()
                } else {
                    Box::default()
                }
            };
            let receives = !route.members.is_empty() || route.audio_input.is_some();
            let instrument_input = instrument
                .as_ref()
                .is_some_and(|node| node.instrument.takes_audio_input());
            let crossfade = track.routing.crossfade;
            TrackNode {
                id: track.id,
                players,
                instrument,
                midi_players,
                midi: track.is_midi(),
                armed: track.armed,
                live: LiveInput::default(),
                monitor: track.monitor,
                input_port: track.midi_input.port.as_ref().map(|_| NO_PORT),
                input_route: track.midi_input.clone(),
                mpe: crate::midi::MpeInput::default(),
                output: track.midi_output.as_ref().map(|route| {
                    let port = if route.port.is_some() {
                        NO_PORT
                    } else {
                        ALL_PORTS
                    };
                    (port, route.channel)
                }),
                mpe_out: track
                    .midi_output
                    .as_ref()
                    .filter(|route| route.mpe)
                    .map(|_| crate::midi::MpeOutput::default()),
                output_route: track.midi_output.clone(),
                midi_fx: MidiChain::new(&track.devices, f64::from(sample_rate)),
                notes: NoteBuffer::default(),
                repeated: NoteBuffer::default(),
                repeat: NoteRepeat::default(),
                pad_events: [MidiEvent::default(); 16],
                pad_len: 0,
                session: SessionLane::new(track, sample_rate),
                automation: compile_lanes(&track.automation, track, project.returns()),
                slot_automation: track
                    .slots
                    .iter()
                    .map(|slot| {
                        slot.as_ref().map_or_else(Vec::new, |slot| {
                            compile_lanes(&slot.envelopes, track, project.returns())
                        })
                    })
                    .collect(),
                clip_automation: compile_clip_lanes(track, project),
                mods: compile_mods(&track.devices, |target| {
                    resolve_track_mod(target, track, project.returns())
                })
                .into_boxed_slice(),
                compensation: DelayLine::new(route.compensation as usize),
                devices,
                strip: ChannelStrip::new(&track.channel, rate),
                direct: DelayLine::new(if route.output.is_none() {
                    return_latency as usize
                } else {
                    0
                }),
                chain: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
                before_block: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
                instrument_out: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
                slicing: false,
                instrument_from: 0,
                part_start: 0,
                direct_out: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
                send_out: vec![(0.0, 0.0); MAX_BLOCK * sends.len()].into_boxed_slice(),
                sends,
                aux: vec![(0.0, 0.0); MAX_BLOCK * aux_count].into_boxed_slice(),
                aux_delays: (0..aux_count)
                    .map(|_| DelayLine::new(master_latency as usize))
                    .collect(),
                midi_events: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
                midi_source: midi_sources[index],
                routes_midi: midi_sources.contains(&Some(index)),
                routed: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
                track_midi: Vec::with_capacity(TRACK_MIDI_OUT_CAPACITY),
                track_midi_cursor: 0,
                midi_cursor: 0,
                recorded: Vec::with_capacity(TRACK_RECORD_CAPACITY),
                busy_nanos: 0,
                instrument_meter: InstrumentMeter::default(),
                held_notes: 0,
                lost_notes: 0,
                instrument_scope: None,
                transport_generation: u64::MAX,
                audio_thread_only,
                output_track: route.output,
                members: route.members.clone().into_boxed_slice(),
                audio_input: route.audio_input,
                instrument_input,
                instrument_device: track
                    .instrument
                    .as_ref()
                    .filter(|i| i.kind == InstrumentKind::External)
                    .map(|i| external_channels(&i.params)),
                device_input: (!track.is_midi()
                    && !track.routing.group
                    && !track.routing.resample
                    && route.audio_input.is_none())
                .then_some(track.routing.external),
                ext_in: block(receives),
                source_delay: DelayLine::new(route.source_delay as usize),
                taps: Tap::ALL.map(|tap| block(routing.tap_used(index, tap))),
                send_delays: (
                    DelayLine::new(route.send_delay as usize),
                    DelayLine::new(route.send_delay as usize),
                ),
                crossfade,
                crossfade_gain: SmoothedValue::new(crossfade.gain(project.crossfader()), send_ramp),
                solo_keep: false,
                quiet_frames: 0,
                source_peak: 0.0,
            }
        })
        .collect::<Vec<_>>();
    let level_count = routing
        .tracks
        .iter()
        .map(|r| r.level + 1)
        .max()
        .unwrap_or(1);
    let levels = (0..level_count)
        .map(|level| {
            let of_level = (0..tracks.len()).filter(|&index| routing.tracks[index].level == level);
            Level::new(of_level, |index| tracks[index].audio_thread_only)
        })
        .collect();

    let returns: Vec<ReturnNode> = project
        .returns()
        .iter()
        .zip(return_chains)
        .map(|(ret, devices)| ReturnNode {
            id: ret.id,
            compensation: DelayLine::new((return_latency - devices.latency()) as usize),
            devices,
            strip: ChannelStrip::new(&ret.channel, rate),
            block: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
            automation: compile_channel_lanes(&ret.automation, &ret.devices, false),
            mods: compile_mods(&ret.devices, |target| {
                resolve_channel_mod(target, &ret.devices)
            })
            .into_boxed_slice(),
            quiet_frames: 0,
        })
        .collect();
    let return_level = Level::new(0..returns.len(), |index| {
        returns[index].devices.needs_audio_thread()
    });

    let latency = master_latency + return_latency + master_devices.latency();
    let master_models = project
        .devices(sounder_model::ChannelTarget::Master)
        .unwrap_or_default();
    let mut graph = Box::new(RenderGraph {
        sample_rate,
        tracks,
        returns,
        master_devices,
        master_quiet: 0,
        master: ChannelStrip::new(project.master(), rate),
        master_automation: compile_channel_lanes(
            &project.song().master_automation,
            master_models,
            true,
        ),
        master_mods: compile_mods(master_models, |target| {
            resolve_channel_mod(target, master_models)
        })
        .into_boxed_slice(),
        master_block: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
        tempo_changes: Box::new([]),
        latency,
        tempo: 0.0,
        automation_countdown: 0,
        levels,
        return_level,
        crossfader: project.crossfader(),
        model_crossfader: project.crossfader(),
        source: Source::Arrangement,
        scenes: project.scenes().iter().map(SceneNode::new).collect(),
        scene_map: None,
        edited_slots: Vec::new(),
        record_midi: false,
        keys: KeysInput::default(),
        overdub: false,
    });
    graph.connect_sidechains(project, &routing, &instrument_latencies, return_latency);
    graph.set_transport_leads(&routing, &instrument_latencies, return_latency);
    graph.update_solo();
    graph
}

/// Give the new value of a modulated parameter of a return track or the master:
/// the lane value (or the model value) plus the modulation of the chain `devices`.
/// `None` if there is nothing to set (see [`ModNode::update`]).
fn channel_mod_value(
    node: &mut ModNode,
    lanes: &[LaneNode],
    strip: &ChannelStrip,
    devices: &DeviceChain,
) -> Option<f32> {
    let lane = lanes.iter().find(|lane| lane.target == node.target);
    let base = match lane {
        Some(lane) => lane.last,
        None => match node.target {
            LaneTarget::Volume => strip.model_volume(),
            LaneTarget::Pan => strip.model_pan(),
            LaneTarget::Device(id, index) => devices.param(id, index).unwrap_or(0.0),
            _ => 0.0,
        },
    };
    node.update(base, lane.is_some(), |id| devices.modulation(id))
}

/// The automation lanes that [`RenderGraph::read_channel_automation`] reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lanes {
    Returns,
    Master,
}

/// Give the parameters of the lanes of a return track or the master back to
/// the values of the model.
fn restore_channel(strip: &mut ChannelStrip, devices: &mut DeviceChain, lanes: &[LaneNode]) {
    for lane in lanes {
        match lane.target {
            LaneTarget::Volume => strip.automate_volume(None),
            LaneTarget::Pan => strip.automate_pan(None),
            LaneTarget::Mute => {
                strip.automate_mute(None);
            }
            LaneTarget::Device(id, index) => devices.restore_param(id, index),
            LaneTarget::Crossfader | LaneTarget::Send(_) | LaneTarget::Instrument(_) => {}
        }
    }
}

/// Set a parameter of a return track or the master from automation.
fn apply_channel_target(
    strip: &mut ChannelStrip,
    devices: &mut DeviceChain,
    crossfader: Option<&mut f32>,
    target: LaneTarget,
    value: f32,
) {
    match target {
        LaneTarget::Volume => strip.automate_volume(Some(value)),
        LaneTarget::Pan => strip.automate_pan(Some(value)),
        LaneTarget::Mute => {
            strip.automate_mute(Some(value >= 0.5));
        }
        LaneTarget::Device(id, index) => devices.automate_param(id, index, value),
        LaneTarget::Crossfader => {
            if let Some(position) = crossfader {
                *position = value.clamp(-1.0, 1.0);
            }
        }
        LaneTarget::Send(_) | LaneTarget::Instrument(_) => {}
    }
}

/// Make the instrument of a MIDI track. A sample with a different sample
/// rate is not used: the sampler or the pad is silent until the import for
/// this rate is ready.
fn instrument_node(
    track: TrackId,
    model: &InstrumentModel,
    sample_rate: u32,
    plugins: &mut dyn PluginProvider,
) -> InstrumentNode {
    let rate = sample_rate as f32;
    let sample = |index: usize| {
        model
            .sample(index)
            .map(SamplerSample::playback)
            .filter(|buffer| buffer.sample_rate() == sample_rate)
            .cloned()
    };
    let instrument: Box<dyn Instrument> = match model.kind {
        InstrumentKind::Synth => Box::new(Synth::new(rate, &model.params)),
        InstrumentKind::Synth2 => Box::new(Synth2::with_route(
            rate,
            &model.params,
            &model.mods,
            &model.waves,
            &model.route,
        )),
        InstrumentKind::Sampler if model.zones.is_empty() => {
            Box::new(Sampler::new(rate, &model.params, sample(0)))
        }
        InstrumentKind::Sampler => {
            let zones = model
                .zones
                .iter()
                .filter_map(|zone| {
                    Some(SamplerZone {
                        sample: sample(zone.sample)?,
                        keys: zone.keys,
                        root: zone.root,
                        velocities: zone.velocities,
                        group: zone.group,
                    })
                })
                .collect();
            Box::new(Sampler::with_zones(rate, &model.params, zones))
        }
        InstrumentKind::External => Box::new(ExternalInstrument::new(rate, &model.params)),
        InstrumentKind::Patch => {
            let extras = sounder_patch::runtime::Extras {
                samples: std::array::from_fn(sample),
                probes: Some(sounder_patch::probe::probes(
                    sounder_patch::probe::ProbeKey::Track(track.0),
                )),
            };
            Box::new(match model.patch.as_deref() {
                Some(patch) => PatchSynth::with_extras(patch, rate, &model.params, &extras),
                None => PatchSynth::with_extras(
                    &sounder_patch::factory::init_instrument(),
                    rate,
                    &model.params,
                    &extras,
                ),
            })
        }
        InstrumentKind::Drums => Box::new(Rack::drums(
            DrumMachine::new(rate, &model.params, std::array::from_fn(sample)),
            &model.pad_chains,
            sample_rate,
            plugins,
        )),
        InstrumentKind::Rack => {
            let samples: Vec<_> = (0..model.samples.len()).map(sample).collect();
            Box::new(Rack::instruments(
                model.rack.as_deref().unwrap_or(&RackModel::default()),
                &model.params,
                &samples,
                sample_rate,
                plugins,
            ))
        }
        InstrumentKind::Plugin => plugins.instrument(track, model, sample_rate),
    };
    let count = model.samples.len();
    InstrumentNode {
        kind: model.kind,
        samples: (0..count)
            .map(|index| sample(index).map_or(0, |buffer| Arc::as_ptr(&buffer) as usize))
            .collect(),
        params: model.params.clone(),
        zones: model.zones.clone(),
        instrument,
    }
}

/// Give the input device channels of an external instrument from its parameter values.
fn external_channels(params: &[f32]) -> ExternalInput {
    use sounder_dsp::external::{INPUT, PARAMS, STEREO};
    let value = |index: usize| {
        PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
    };
    ExternalInput {
        first: value(INPUT).round() as u16,
        stereo: value(STEREO) >= 0.5,
    }
}

/// The rack of an instrument node: an instrument rack or a drum machine.
fn rack_of(node: &mut InstrumentNode) -> Option<&mut Rack> {
    node.instrument.as_any_mut()?.downcast_mut::<Rack>()
}

/// The sampler of an instrument node, or `None` for another kind.
fn sampler_of(node: &mut InstrumentNode) -> Option<&mut Sampler> {
    node.instrument.as_any_mut()?.downcast_mut::<Sampler>()
}

/// Tell if an instrument of `kind` gives its sound in [`Instrument::render_block`]
/// (its frames give silence): a rack, a drum machine or a Sounder Patch.
fn renders_blocks(kind: InstrumentKind) -> bool {
    matches!(
        kind,
        InstrumentKind::Rack | InstrumentKind::Drums | InstrumentKind::Patch
    )
}

impl RenderGraph {
    /// Make a graph without tracks and return tracks.
    pub fn empty(sample_rate: u32) -> Box<Self> {
        compile(&Project::new(), sample_rate)
    }

    /// Tell the devices of all channels how far the transport is ahead of their
    /// input (see [`sounder_dsp::Device::set_transport_lead`]). The tracks get
    /// the position with the read-ahead, the return tracks and the master the
    /// position of the output.
    fn set_transport_leads(&mut self, routing: &Routing, instruments: &[u32], returns: u32) {
        for (index, track) in self.tracks.iter_mut().enumerate() {
            let entry = i64::from(routing.tracks[index].entry);
            track
                .devices
                .set_transport_lead(-entry - i64::from(instruments[index]));
            if let Some(rack) = track.instrument.as_mut().and_then(rack_of) {
                for devices in rack.chain_devices_mut() {
                    devices.set_transport_lead(-entry);
                }
            }
        }
        let master = i64::from(self.master_devices.latency());
        for ret in &mut self.returns {
            ret.devices.set_transport_lead(i64::from(returns) + master);
        }
        self.master_devices.set_transport_lead(master);
    }

    /// Connect the side-chain inputs of the devices of all channels to their
    /// source tracks. Call this in the UI thread: it allocates.
    ///
    /// A device on a track gets the signal at the time of its input: the
    /// entry of the track, the instrument and the devices before it. A device
    /// of a return track gets its input at the master latency of the tracks,
    /// a device of the master after the return tracks too.
    fn connect_sidechains(
        &mut self,
        project: &Project,
        routing: &Routing,
        instruments: &[u32],
        return_latency: u32,
    ) {
        let index_of = |id| project.track_index(id);
        let chains: Vec<u32> = self.tracks.iter().map(|t| t.devices.latency()).collect();
        let tap_latency = |source: usize, tap: Tap| {
            routing.tap_latency(source, tap, instruments[source], chains[source])
        };
        for (index, track) in self.tracks.iter_mut().enumerate() {
            let route = &routing.tracks[index];
            for (device, sidechain, before) in track.devices.sidechains() {
                let Some(source) = index_of(sidechain.track) else {
                    continue;
                };
                // Only a source of a lower level has its signal ready.
                if routing.tracks[source].level >= route.level {
                    continue;
                }
                let at = route.entry + instruments[index] + before;
                let delay = at.saturating_sub(tap_latency(source, sidechain.tap));
                track
                    .devices
                    .connect_sidechain(&device, source, sidechain.tap, delay);
            }
            // The devices in the chains of an instrument rack or in the pad
            // chains of a drum machine run inside the instrument: their input
            // is at the entry of the track and the devices before them.
            let Some(rack) = track.instrument.as_mut().and_then(rack_of) else {
                continue;
            };
            for devices in rack.chain_devices_mut() {
                for (device, sidechain, before) in devices.sidechains() {
                    let Some(source) = index_of(sidechain.track) else {
                        continue;
                    };
                    if routing.tracks[source].level >= route.level {
                        continue;
                    }
                    let at = route.entry + before;
                    let delay = at.saturating_sub(tap_latency(source, sidechain.tap));
                    devices.connect_sidechain(&device, source, sidechain.tap, delay);
                }
            }
        }
        let returns_at = routing.master;
        let master_at = routing.master + return_latency;
        for (chain, at) in self
            .returns
            .iter_mut()
            .map(|r| (&mut r.devices, returns_at))
            .chain(std::iter::once((&mut self.master_devices, master_at)))
        {
            for (device, sidechain, before) in chain.sidechains() {
                let Some(source) = index_of(sidechain.track) else {
                    continue;
                };
                let delay = (at + before).saturating_sub(tap_latency(source, sidechain.tap));
                chain.connect_sidechain(&device, source, sidechain.tap, delay);
            }
        }
    }

    /// Use a tempo map. Make it with [`sounder_model::SongModel::timeline`],
    /// the start tempo and time signature of the transport and the sample
    /// rate of the graph.
    ///
    /// The timeline clips find their frame position after a jump with the
    /// map: a warped clip renders for the map, a clip without warp plays at
    /// its own speed. Call this on the UI thread: it allocates.
    pub fn set_tempo_timeline(&mut self, timeline: &TempoTimeline) {
        self.tempo_changes = timeline.changes().into();
        let shared = (!timeline.is_constant()).then(|| Arc::new(timeline.clone()));
        for track in &mut self.tracks {
            for (_, player) in &mut track.players {
                player.set_tempo_timeline(shared.clone());
            }
        }
    }

    /// Use the lengths and the repeats of the scenes of `project` for the order
    /// mode ([`crate::Command::PlayLines`]). `tempo` and `signature` are the values
    /// at the song start. Call this on the UI thread after [`compile`].
    pub fn set_line_times(&mut self, project: &Project, tempo: f64, signature: TimeSignature) {
        let places: Vec<_> = (0..self.scenes.len())
            .map(|scene| project.line_place(scene, 0.0, tempo, signature))
            .collect();
        for (scene, (node, place)) in self.scenes.iter_mut().zip(&places).enumerate() {
            node.time = LineTime {
                length: place.length,
                repeats: place.repeats,
                plays: project.line_plays(scene),
            };
        }
        for track in &mut self.tracks {
            let Some(model) = project.track(track.id) else {
                continue;
            };
            let lines = (model.slots.iter().zip(&places)).map(|(slot, place)| {
                let slot = slot.as_ref();
                let restarts = slot.is_some_and(|slot| !slot.goes_into(&place.grid, place.tempo));
                (restarts, place.grid)
            });
            track.session.set_lines(lines);
        }
    }

    /// The changes of the tempo map.
    pub fn tempo_changes(&self) -> &[TempoChange] {
        &self.tempo_changes
    }

    /// Set the crossfader position: -1 is side A, 1 is side B.
    pub(crate) fn set_crossfader(&mut self, position: f32) {
        self.model_crossfader = position.clamp(-1.0, 1.0);
        self.crossfader = self.model_crossfader;
    }

    /// What the tracks play.
    pub fn source(&self) -> Source {
        self.source
    }

    /// Tell if at least one track does not play the arrangement.
    pub(crate) fn is_off_arrangement(&self) -> bool {
        self.tracks.iter().any(|t| !t.session.is_arrangement())
    }

    /// Give all tracks to `source` before the next frame. Does not allocate.
    ///
    /// The clips and the notes of the arrangement end or start at this frame.
    /// The grid does not read the automation of the timeline: the parameters
    /// go back to the values of the model.
    pub(crate) fn set_source(&mut self, source: Source) {
        self.source = source;
        for track in &mut self.tracks {
            match source {
                Source::Arrangement => track.session.back_to_arrangement(),
                Source::Grid => track.session.set_source(source),
            }
        }
        if source == Source::Grid {
            for ret in &mut self.returns {
                restore_channel(&mut ret.strip, &mut ret.devices, &ret.automation);
            }
            restore_channel(
                &mut self.master,
                &mut self.master_devices,
                &self.master_automation,
            );
            self.crossfader = self.model_crossfader;
        }
        // The tracks read their lanes at the next frame.
        self.automation_countdown = 0;
    }

    /// Give the first tick where a waiting action gives all tracks to the
    /// grid, or `None`. `transport` is the next frame of the lanes.
    pub(crate) fn takeover_tick(
        &self,
        transport: &TransportFrame,
        grid: (Option<f64>, f64),
        signature: TimeSignature,
    ) -> Option<f64> {
        self.tracks
            .iter()
            .filter_map(|track| track.session.takeover_tick(transport, grid, signature))
            .reduce(f64::min)
    }

    /// Tell if a launch, a stop or a recording of a slot waits.
    pub(crate) fn session_waits(&self) -> bool {
        self.tracks.iter().any(|track| track.session.waits())
    }

    /// Tell if the grid still needs the transport (see [`SessionLane::works`]).
    pub(crate) fn grid_works(&self) -> bool {
        self.tracks.iter().any(|track| track.session.works())
    }

    /// Tell if the slot has a clip.
    pub(crate) fn has_clip(&self, track: TrackId, slot: usize) -> bool {
        (self.tracks.iter()).any(|t| t.id == track && t.session.has_clip(slot))
    }

    /// Tell if a launch of the scene does something from a stop: it has a clip
    /// or a follow action.
    pub(crate) fn scene_starts(&self, scene: usize) -> bool {
        self.tracks.iter().any(|t| t.session.has_clip(scene))
            || (self.scenes.get(scene)).is_some_and(|node| node.follow.is_some())
    }

    /// The transport stops at `position` (ticks): end the slot recordings and
    /// the session clips.
    pub(crate) fn halt_session(&mut self, position: f64) {
        for track in &mut self.tracks {
            track.session.halt(position);
        }
    }

    /// Forget the launches, stops and recordings that wait: on one track, or on all (`None`).
    pub(crate) fn cancel_waiting(&mut self, track: Option<TrackId>) {
        for node in &mut self.tracks {
            if track.is_none_or(|id| id == node.id) {
                node.session.cancel_waiting();
            }
        }
    }

    /// Queue the launch of a slot for the next start of the transport.
    pub(crate) fn prepare_slot(&mut self, track: TrackId, slot: usize) {
        if let Some(lane) = self.session_mut(track) {
            lane.prepare(slot);
        }
    }

    /// The UI thread used the last slot recording of a track.
    pub(crate) fn recording_taken(&mut self, track: TrackId) {
        if let Some(lane) = self.session_mut(track) {
            lane.recording_taken();
        }
    }

    /// The sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// The number of tracks.
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// The number of return tracks.
    pub fn return_count(&self) -> usize {
        self.returns.len()
    }

    /// The total latency of the device chains in frames.
    pub fn latency(&self) -> u32 {
        self.latency
    }

    /// Continue the play state of `old`: clip voices, instrument voices, ramps,
    /// delay lines and meters.
    ///
    /// The audio thread calls this on a graph swap. It does not allocate. An
    /// instrument of the same kind moves from `old` to
    /// this graph with its voices, and gets the new parameter values. The voices of
    /// another sample fade out: one drum pad does not stop the others. The
    /// instrument of this graph goes to `old`, which the UI thread frees.
    pub(crate) fn take_state_from(&mut self, old: &mut RenderGraph) {
        self.source = old.source;
        for track in &mut self.tracks {
            // A new or restored track plays what the others play.
            track.session.set_source(old.source);
            let Some(previous) = old.tracks.iter_mut().find(|t| t.id == track.id) else {
                continue;
            };
            for (id, player) in &mut track.players {
                if let Some((_, old_player)) = previous.players.iter().find(|(old, _)| old == id) {
                    player.take_state_from(old_player);
                }
            }
            let mut moved = false;
            // A rack compares the sample of each chain sampler or pad itself.
            if let (Some(node), Some(old_node)) = (&mut track.instrument, &mut previous.instrument)
                && node.kind == old_node.kind
                && let (Some(rack), Some(old_rack)) = (rack_of(node), rack_of(old_node))
            {
                rack.take_state_from(old_rack);
                moved = true;
            } else if let (Some(node), Some(old_node)) =
                (&mut track.instrument, &mut previous.instrument)
                && node.kind == old_node.kind
                && !matches!(node.kind, InstrumentKind::Drums | InstrumentKind::Rack)
                && node.samples == old_node.samples
                && node.zones == old_node.zones
                && node.instrument.instance_key() == old_node.instrument.instance_key()
                && node.instrument.latency() == old_node.instrument.latency()
            {
                std::mem::swap(&mut node.instrument, &mut old_node.instrument);
                // The running synth takes the voice route of the new one.
                if let (Some(running), Some(fresh)) = (
                    node.instrument.voice_route(),
                    old_node.instrument.voice_route(),
                ) {
                    running.take_from(fresh);
                }
                // A running patch takes the program of the new one.
                if let (Some(running), Some(fresh)) = (
                    patch_synth(node.instrument.as_mut()),
                    patch_synth(old_node.instrument.as_mut()),
                ) {
                    running.take_from(fresh);
                }
                node.instrument.set_params(&node.params);
                moved = true;
            } else if let (Some(node), Some(old_node)) =
                (&mut track.instrument, &mut previous.instrument)
                && let (Some(sampler), Some(old_sampler)) = (sampler_of(node), sampler_of(old_node))
            {
                // Other samples: the notes that sound fade out without a click.
                moved = sampler.take_state_from(old_sampler);
            }
            let mut kept_notes = true;
            for (old_id, old_player) in &previous.midi_players {
                kept_notes &= match track.midi_players.iter_mut().find(|(id, _)| id == old_id) {
                    Some((_, player)) if player.same_place(old_player) => {
                        player.take_edited_state_from(old_player);
                        true
                    }
                    Some((_, player)) => player.take_state_from(old_player),
                    None => old_player.is_quiet(),
                };
            }
            let id = track.id;
            let edited = self
                .edited_slots
                .iter()
                .filter(|(track, _)| *track == id)
                .map(|(_, slot)| *slot);
            kept_notes &=
                track
                    .session
                    .take_state_from(&previous.session, self.scene_map.as_deref(), edited);
            kept_notes &= track.midi_fx.take_state_from(&previous.midi_fx);
            // The MIDI output and the tracks that get the notes need the ends too.
            track.lost_notes = previous.lost_notes;
            if !kept_notes {
                track.lost_notes |= previous.held_notes;
            }
            if kept_notes {
                // The running instrument, the MIDI output and the tracks that get the notes hold
                // the notes of the old graph.
                track.held_notes = previous.held_notes;
            } else if moved && let Some(node) = &mut track.instrument {
                // A clip that played notes is gone: end the notes, so none hangs.
                node.instrument.release_all();
            }
            track.live = previous.live;
            track.devices.take_state_from(&mut previous.devices);
            track.compensation.copy_state_from(&previous.compensation);
            // The notes of an MPE output keep their channels, so their ends go to the same channel.
            if let (Some(new), Some(old)) = (&mut track.mpe_out, previous.mpe_out) {
                *new = old;
            }
            track.direct.copy_state_from(&previous.direct);
            track.source_delay.copy_state_from(&previous.source_delay);
            track.send_delays.0.copy_state_from(&previous.send_delays.0);
            track.send_delays.1.copy_state_from(&previous.send_delays.1);
            track.crossfade_gain =
                continued(previous.crossfade_gain, track.crossfade_gain.target());
            track.strip.take_state_from(&previous.strip);
            for (send, ret) in track.sends.iter_mut().zip(&self.returns) {
                let old_index = old.returns.iter().position(|r| r.id == ret.id);
                if let Some(old_send) = old_index.and_then(|i| previous.sends.get(i)) {
                    send.level = continued(old_send.level, send.level.target());
                    send.auto = old_send.auto;
                }
            }
            track.continue_automation();
        }
        for ret in &mut self.returns {
            if let Some(previous) = old.returns.iter_mut().find(|r| r.id == ret.id) {
                ret.devices.take_state_from(&mut previous.devices);
                ret.compensation.copy_state_from(&previous.compensation);
                ret.strip.take_state_from(&previous.strip);
            }
        }
        self.master_devices.take_state_from(&mut old.master_devices);
        self.master.take_state_from(&old.master);
        // A plugin that moved to another place (into a rack, out of a rack,
        // to another chain) keeps its running instance.
        for chain in self.device_chains_mut() {
            for old_chain in old.device_chains_mut() {
                chain.take_plugins_from(old_chain);
            }
        }
        self.record_midi = old.record_midi;
        self.overdub = old.overdub;
        self.keys = old.keys;
        // Tell the devices the tempo at the next frame.
        self.tempo = 0.0;
        // Read the automation at the next frame.
        self.automation_countdown = 0;
        self.update_solo();
    }

    /// Give the device chains of the tracks, the returns and the master.
    fn device_chains_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.tracks
            .iter_mut()
            .map(|track| &mut track.devices)
            .chain(self.returns.iter_mut().map(|ret| &mut ret.devices))
            .chain(std::iter::once(&mut self.master_devices))
    }

    /// Start or end a drum pad note of the window on a track (velocity 0 ends
    /// it). It plays and records like the MIDI input, at the next frame.
    pub(crate) fn pad_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        if let Some(node) = self.track_mut(track).filter(|t| t.midi)
            && node.pad_len < node.pad_events.len()
        {
            node.pad_events[node.pad_len] = MidiEvent::NoteOn { pitch, velocity };
            node.pad_len += 1;
        }
    }

    /// Start or end a note on the instrument of a track (velocity 0 ends it).
    /// The user hears a note of the piano roll this way.
    pub(crate) fn track_note(&mut self, track: TrackId, pitch: u8, velocity: u8) {
        if let Some(node) = self.track_mut(track).filter(|t| t.midi) {
            node.repeat
                .live(MidiEvent::NoteOn { pitch, velocity }, &mut node.notes);
        }
    }

    /// Set the note repeat of a track: the step length in ticks, 0 for off.
    pub fn set_note_repeat(&mut self, track: TrackId, rate: f64) {
        if let Some(node) = self.track_mut(track) {
            node.repeat.set_rate(rate);
        }
    }

    /// Change a value of a mixer channel. Give `false` if the channel does not exist.
    pub(crate) fn set_channel(&mut self, target: ChannelTarget, param: ChannelParam) -> bool {
        let strip = match target {
            ChannelTarget::Track(id) => self
                .tracks
                .iter_mut()
                .find(|t| t.id == id)
                .map(|t| &mut t.strip),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.strip),
            ChannelTarget::Master => Some(&mut self.master),
        };
        let Some(strip) = strip else {
            return false;
        };
        strip.set(param);
        if matches!(param, ChannelParam::Mute(_) | ChannelParam::Solo(_)) {
            self.update_solo();
        }
        true
    }

    /// Change a send. Give `false` if the track or the return track is not in the graph.
    pub(crate) fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> bool {
        let Some(index) = self.returns.iter().position(|r| r.id == target) else {
            return false;
        };
        let Some(send) = self
            .tracks
            .iter_mut()
            .find(|t| t.id == track)
            .and_then(|t| t.sends.get_mut(index))
        else {
            return false;
        };
        send.level.set_target(level.max(0.0));
        send.pre_fader = pre_fader;
        true
    }

    /// All device chains of the graph.
    fn chains_mut(&mut self) -> impl Iterator<Item = &mut DeviceChain> {
        self.tracks
            .iter_mut()
            .map(|t| &mut t.devices)
            .chain(self.returns.iter_mut().map(|r| &mut r.devices))
            .chain(std::iter::once(&mut self.master_devices))
    }

    /// Change a device parameter. Give `false` if the device is not in the graph.
    pub(crate) fn set_device_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.tracks
            .iter_mut()
            .any(|t| t.midi_fx.set_param(device, index, value))
            || self
                .chains_mut()
                .any(|chain| chain.set_param(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.set_device_param(device, index, value))
    }

    /// Give a device a value that the project does not have, for example the
    /// solo of a band of a distortion. Call this before the graph goes to the
    /// engine: the device then has it from the first frame. Give `false` if the
    /// device is not in the graph.
    pub fn add_device_value(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.chains_mut()
            .any(|chain| chain.add_value(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.add_device_value(device, index, value))
    }

    /// Store the value of a parameter that a plugin device changed itself: the
    /// base for modulators and for the end of an automation. Give `false` if
    /// the device is not in the graph.
    pub(crate) fn note_device_param(&mut self, device: DeviceId, index: usize, value: f32) -> bool {
        self.chains_mut()
            .any(|chain| chain.note_param(device, index, value))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.note_device_param(device, index, value))
    }

    /// The racks of the track instruments: instrument racks and drum machines.
    fn instrument_racks_mut(&mut self) -> impl Iterator<Item = &mut Rack> {
        self.tracks
            .iter_mut()
            .filter_map(|t| t.instrument.as_mut().and_then(rack_of))
    }

    /// Start the loudness values of a device again, also in a rack.
    pub(crate) fn reset_loudness(&mut self, device: DeviceId) {
        for chain in self.chains_mut() {
            chain.reset_loudness(device);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.reset_loudness(device);
            }
        }
    }

    /// Turn the bypass of a device on or off. Give `false` if the device is not in the graph.
    pub(crate) fn set_device_bypass(&mut self, device: DeviceId, bypass: bool) -> bool {
        self.tracks
            .iter_mut()
            .any(|t| t.midi_fx.set_bypass(device, bypass))
            || self
                .chains_mut()
                .any(|chain| chain.set_bypass(device, bypass))
            || self
                .instrument_racks_mut()
                .any(|rack| rack.set_device_bypass(device, bypass))
    }

    /// Tell if the graph has the device.
    pub fn has_device(&self, device: DeviceId) -> bool {
        self.tracks
            .iter()
            .any(|t| t.devices.has_device(device) || t.midi_fx.has_device(device))
            || self.returns.iter().any(|r| r.devices.has_device(device))
            || self.master_devices.has_device(device)
    }

    /// The signal of a track at a tap in the last block, or `None` if the
    /// graph does not keep it. The post-mixer signal falls back to the direct
    /// output of the track.
    pub(crate) fn track_signal(&self, track: TrackId, tap: Tap) -> Option<&[(f32, f32)]> {
        let node = self.tracks.iter().find(|t| t.id == track)?;
        let signal = &node.taps[tap_slot(tap)];
        if !signal.is_empty() {
            Some(signal)
        } else if tap == Tap::PostMixer {
            Some(&node.direct_out)
        } else {
            None
        }
    }

    fn track_mut(&mut self, track: TrackId) -> Option<&mut TrackNode> {
        self.tracks.iter_mut().find(|t| t.id == track)
    }

    /// Change a parameter of the instrument of a track.
    pub(crate) fn set_instrument_param(&mut self, track: TrackId, index: usize, value: f32) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut()) {
            if let Some(stored) = node.params.get_mut(index) {
                *stored = value;
            }
            node.instrument.set_param(index, value);
        }
    }

    /// Store the value of a parameter that a plugin instrument changed itself
    /// (see [`RenderGraph::note_device_param`]).
    pub(crate) fn note_instrument_param(&mut self, track: TrackId, index: usize, value: f32) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut())
            && let Some(stored) = node.params.get_mut(index)
        {
            *stored = value;
        }
    }

    /// Apply one change of the Mod kit patch of the instrument of a track.
    pub(crate) fn edit_instrument_mods(&mut self, track: TrackId, edit: &sounder_modkit::ModEdit) {
        if let Some(node) = self.track_mut(track).and_then(|t| t.instrument.as_mut()) {
            node.instrument.edit_mods(edit);
        }
    }

    /// Arm a track for the MIDI recording, or disarm it. A track that stops
    /// to play its input ends the live notes in the next block.
    pub(crate) fn set_armed(&mut self, track: TrackId, armed: bool) {
        if let Some(node) = self.track_mut(track) {
            node.armed = armed;
        }
    }

    /// Change when a track plays its MIDI input.
    pub(crate) fn set_monitor(&mut self, track: TrackId, monitor: Monitor) {
        if let Some(node) = self.track_mut(track) {
            node.monitor = monitor;
        }
    }

    /// Change the track that the live MIDI input plays without the arm.
    pub(crate) fn set_keys(&mut self, keys: KeysInput) {
        self.keys = keys;
    }

    /// Record the MIDI input of the armed tracks for the arrangement, or stop it.
    pub(crate) fn set_record_midi(&mut self, on: bool) {
        self.record_midi = on;
    }

    /// Record the MIDI input of the armed tracks into the session clips that play, or stop it.
    pub(crate) fn set_overdub(&mut self, on: bool) {
        self.overdub = on;
    }

    /// Find the port indices of the MIDI routes of the tracks. `inputs` and
    /// `outputs` are the names of the open ports in index order. A route to a
    /// port that is not open gets no messages. Call this before the graph goes
    /// to the engine.
    pub fn set_midi_ports(&mut self, inputs: &[String], outputs: &[String]) {
        let index = |ports: &[String], name: &str| {
            ports
                .iter()
                .position(|p| p == name)
                .and_then(|i| u8::try_from(i).ok())
                .filter(|i| *i < NO_PORT)
                .unwrap_or(NO_PORT)
        };
        for track in &mut self.tracks {
            track.input_port = track.input_route.port.as_deref().map(|p| index(inputs, p));
            track.output = track.output_route.as_ref().map(|route| {
                let port = route
                    .port
                    .as_deref()
                    .map_or(ALL_PORTS, |p| index(outputs, p));
                (port, route.channel)
            });
        }
    }

    /// Tell the graph that the MIDI clip of a slot changed (an edit or an
    /// overdub): the clip continues to play after the swap.
    pub fn set_edited_slot(&mut self, track: TrackId, slot: usize) {
        self.edited_slots.push((track, slot));
    }

    /// Start to record into a slot of a track at the next grid step.
    pub(crate) fn record_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.record(slot, now);
        }
    }

    /// Record into a slot of a track for a length (see [`SessionLane::record_span`]).
    pub(crate) fn record_span(
        &mut self,
        track: TrackId,
        slot: usize,
        span: RecordSpan,
        pass: Option<(f64, f64)>,
    ) {
        if let Some(lane) = self.session_mut(track) {
            lane.record_span(slot, span, pass);
        }
    }

    /// Tell if a slot recording waits for its start.
    pub(crate) fn waits_record(&self) -> bool {
        self.tracks.iter().any(|t| t.session.waits_record())
    }

    /// Give the start tick of the line `scene` if it plays, and only it, on the
    /// tracks other than `track`. All its clips must be in phase: their starts
    /// are whole passes of `length` ticks apart. A clip that plays one time can be over.
    pub(crate) fn line_start(&self, scene: usize, track: TrackId, length: f64) -> Option<f64> {
        let mut first = None;
        for lane in self
            .tracks
            .iter()
            .filter(|t| t.id != track)
            .map(|t| &t.session)
        {
            if lane.leaves_line(scene) {
                return None;
            }
            match lane.line_start(scene) {
                Some(start) => {
                    let first = *first.get_or_insert(start);
                    let passes = (start - first) / length;
                    if (passes - passes.round()).abs() * length > 1.0 {
                        return None;
                    }
                }
                None if lane.has_clip(scene) && lane.loops(scene) => return None,
                None => {}
            }
        }
        first
    }

    /// Cancel the slot recording of a track that waits or runs. No clip comes of it.
    pub(crate) fn cancel_record(&mut self, track: TrackId) {
        if let Some(lane) = self.session_mut(track) {
            lane.cancel_record();
        }
    }

    /// Play a slot clip at once, as if it started at `tick`.
    pub(crate) fn play_slot_from(&mut self, track: TrackId, slot: usize, tick: f64) {
        if let Some(lane) = self.session_mut(track) {
            lane.play_from(slot, tick);
        }
    }

    /// Give the note events that the tracks recorded in the last block to `report`.
    pub(crate) fn take_recorded(&mut self, mut report: impl FnMut(TrackId, RecordedEvent)) {
        for track in &mut self.tracks {
            for event in track.recorded.drain(..) {
                report(track.id, event);
            }
        }
    }

    /// Give the processing time of each track since the last call (in
    /// nanoseconds) to `report`, and start a new interval.
    pub(crate) fn take_loads(&mut self, mut report: impl FnMut(TrackId, u64)) {
        for track in &mut self.tracks {
            report(track.id, std::mem::take(&mut track.busy_nanos));
        }
    }

    /// Give the meter values of each effect device to `report` and start a new meter interval.
    pub(crate) fn take_device_meters(&mut self, mut report: impl FnMut(DeviceId, DeviceMeter)) {
        for chain in self.chains_mut() {
            chain.take_meters(&mut report);
        }
        for rack in self.instrument_racks_mut() {
            rack.take_meters(&mut report);
        }
    }

    /// Trace the devices of `traced` and no other one (see [`crate::Command::SetTraced`]).
    /// `rate` is the sample rate in Hz.
    pub(crate) fn set_traced(&mut self, traced: &TracedDevices, rate: f32) {
        for chain in self.chains_mut() {
            chain.set_traced(traced, rate);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.set_traced(traced, rate);
            }
        }
        for track in &mut self.tracks {
            track.midi_fx.set_traced(traced);
        }
    }

    /// Give the new notes and the state of the traced MIDI effects to `report`.
    pub(crate) fn take_midi_traces(&mut self, mut report: impl FnMut(DeviceId, MidiPoint)) {
        for track in &mut self.tracks {
            track.midi_fx.take_traces(&mut report);
        }
    }

    /// Give the new points of the traced devices to `report`, the oldest first.
    pub(crate) fn take_traces(&mut self, mut report: impl FnMut(DeviceId, TracePoint)) {
        for chain in self.chains_mut() {
            chain.take_traces(&mut report);
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                chain.take_traces(&mut report);
            }
        }
    }

    /// Give the instrument meter of each MIDI track to `report` and start a new meter interval.
    pub(crate) fn take_instrument_meters(
        &mut self,
        mut report: impl FnMut(TrackId, InstrumentMeter),
    ) {
        for track in self.tracks.iter_mut().filter(|t| t.midi) {
            let mut meter = std::mem::take(&mut track.instrument_meter);
            meter.held = track.held_notes;
            if let Some(node) = &track.instrument {
                meter.voices = node.instrument.active_voices().min(usize::from(u16::MAX)) as u16;
                meter.display = node.instrument.display_value();
            }
            report(track.id, meter);
        }
    }

    /// Give the drum pads that started a hit since the last call to `report`,
    /// for each track with a hit: bit `n` is pad `n` (from 0).
    pub(crate) fn take_pad_hits(&mut self, mut report: impl FnMut(TrackId, u16)) {
        for track in &mut self.tracks {
            if let Some(node) = &mut track.instrument
                && node.kind == InstrumentKind::Drums
            {
                let hits = node.instrument.take_pad_hits();
                if hits != 0 {
                    report(track.id, hits);
                }
            }
        }
    }

    /// Send the output of device `id`, also in a rack, to the spectrum queue `scope`.
    ///
    /// # Errors
    ///
    /// Gives the queue back if the graph has no such device.
    pub(crate) fn set_scope(
        &mut self,
        id: DeviceId,
        mut scope: Producer<[f32; 2]>,
    ) -> Result<(), Producer<[f32; 2]>> {
        for chain in self.chains_mut() {
            match chain.set_scope(id, scope) {
                Ok(()) => return Ok(()),
                Err(back) => scope = back,
            }
        }
        for rack in self.instrument_racks_mut() {
            for chain in rack.device_chains_mut() {
                match chain.set_scope(id, scope) {
                    Ok(()) => return Ok(()),
                    Err(back) => scope = back,
                }
            }
        }
        Err(scope)
    }

    /// Take the spectrum queue back from the device that has it.
    pub(crate) fn take_scope(&mut self) -> Option<Producer<[f32; 2]>> {
        let found = self.chains_mut().find_map(DeviceChain::take_scope);
        found.or_else(|| {
            let mut racks = self.instrument_racks_mut();
            racks.find_map(|rack| rack.device_chains_mut().find_map(DeviceChain::take_scope))
        })
    }

    /// Send the output of the instrument of `track` to the instrument scope queue `scope`.
    ///
    /// # Errors
    ///
    /// Gives the queue back if the graph has no such track.
    pub(crate) fn set_instrument_scope(
        &mut self,
        track: TrackId,
        scope: Producer<f32>,
    ) -> Result<(), Producer<f32>> {
        match self.track_mut(track) {
            Some(node) => {
                node.instrument_scope = Some(scope);
                Ok(())
            }
            None => Err(scope),
        }
    }

    /// Take the instrument scope queue back from the track that has it.
    pub(crate) fn take_instrument_scope(&mut self) -> Option<Producer<f32>> {
        self.tracks
            .iter_mut()
            .find_map(|t| t.instrument_scope.take())
    }

    /// Give the recordings that ended. `report` gives `false` if it cannot take more now.
    pub(crate) fn take_recordings(
        &mut self,
        mut report: impl FnMut(TrackId, FinishedRecording) -> bool,
    ) {
        for track in &mut self.tracks {
            if let Some(finished) = track.session.take_finished()
                && !report(track.id, finished)
            {
                // Keep it for the next block: give it back to the lane.
                track.session.keep_finished(finished);
            }
        }
    }

    fn session_mut(&mut self, track: TrackId) -> Option<&mut SessionLane> {
        self.tracks
            .iter_mut()
            .find(|t| t.id == track)
            .map(|t| &mut t.session)
    }

    /// Handle a press on a clip slot. `now` fires the action at the next frame.
    pub(crate) fn press_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.press(slot, now);
        }
    }

    /// Handle the release of a clip slot.
    pub(crate) fn release_slot(&mut self, track: TrackId, slot: usize, now: bool) {
        if let Some(lane) = self.session_mut(track) {
            lane.release(slot, now);
        }
    }

    /// Change the launch mode of a clip slot.
    pub(crate) fn set_slot_mode(&mut self, track: TrackId, slot: usize, mode: LaunchMode) {
        if let Some(lane) = self.session_mut(track) {
            lane.set_mode(slot, mode);
        }
    }

    /// The scene settings, in the order of the scenes.
    pub(crate) fn scenes(&self) -> &[SceneNode] {
        &self.scenes
    }

    /// Tell the graph how the scenes moved since the graph before it: entry
    /// `i` is the new index of old scene `i`, or `None` for a removed scene.
    /// A swap then keeps the clips that play in their scene rows. Without a
    /// map, the slots match by their clip data.
    pub fn set_scene_map(&mut self, map: Vec<Option<usize>>) {
        self.scene_map = Some(map.into_boxed_slice());
    }

    /// The scene map of [`RenderGraph::set_scene_map`], or `None`.
    pub(crate) fn scene_map(&self) -> Option<&[Option<usize>]> {
        self.scene_map.as_deref()
    }

    /// Launch all slots of a scene at `tick` of the transport generation
    /// `generation`, or when the transport starts (`None`). Tracks with an empty slot stop.
    pub(crate) fn launch_scene(
        &mut self,
        scene: usize,
        tick: Option<f64>,
        generation: u64,
        velocity: u8,
    ) {
        for track in &mut self.tracks {
            track.session.launch_at(scene, tick, generation, velocity);
        }
    }

    /// Tell the tracks if the lines play in order: see [`SessionLane::set_in_order`].
    pub(crate) fn set_in_order(&mut self, on: bool) {
        for track in &mut self.tracks {
            track.session.set_in_order(on);
        }
    }

    /// Start the next pass of a scene at `tick`: see [`SessionLane::repeat_at`].
    pub(crate) fn repeat_scene(&mut self, scene: usize, tick: f64, generation: u64) {
        for track in &mut self.tracks {
            track.session.repeat_at(scene, tick, generation);
        }
    }

    /// The queued launch of a scene fires at `tick`: see [`SessionLane::confirm_launch`].
    pub(crate) fn confirm_scene(&mut self, scene: usize, tick: f64, generation: u64, velocity: u8) {
        for track in &mut self.tracks {
            (track.session).confirm_launch(scene, tick, generation, velocity);
        }
    }

    /// Stop the session clips of all tracks at `tick` of the transport generation `generation`.
    pub(crate) fn stop_clips_at(&mut self, tick: f64, generation: u64) {
        for track in &mut self.tracks {
            track.session.stop_at(tick, generation);
        }
    }

    /// Give the length in ticks of the longest clip of a scene at `samples_per_tick`.
    pub(crate) fn scene_length(&self, scene: usize, samples_per_tick: f64) -> f64 {
        self.tracks
            .iter()
            .filter_map(|track| track.session.slot_length(scene, samples_per_tick))
            .fold(0.0, f64::max)
    }

    /// Stop the session clip of a track, or of all tracks for `None`, at the next grid step.
    pub(crate) fn stop_clips(&mut self, track: Option<TrackId>) {
        for node in &mut self.tracks {
            if track.is_none_or(|id| id == node.id) {
                node.session.stop(track.is_none());
            }
        }
    }

    /// Give the session state of each track that changed. `report` gives `false`
    /// if it cannot take more now.
    pub(crate) fn report_session(&mut self, mut report: impl FnMut(TrackId, LaneStatus) -> bool) {
        for track in &mut self.tracks {
            let id = track.id;
            track.session.report_change(|status| report(id, status));
        }
    }

    /// Calculate the solo state of the tracks and of the return tracks again.
    ///
    /// A soloed track silences the tracks without solo. A soloed return track
    /// silences the return tracks without solo. The two groups are separate.
    fn update_solo(&mut self) {
        let track_solo = self.tracks.iter().any(|t| t.strip.is_solo());
        let return_solo = self.returns.iter().any(|r| r.strip.is_solo());
        for index in 0..self.tracks.len() {
            let keep = solo_kept(&self.tracks, index);
            let track = &mut self.tracks[index];
            track.solo_keep = keep;
            track.strip.update_activity_kept(track_solo, keep);
        }
        for ret in &mut self.returns {
            ret.strip.update_activity(return_solo);
        }
        self.master.update_activity(false);
    }

    /// Give the meter levels of all channels to `report` and start new meter intervals.
    pub(crate) fn take_meters(&mut self, mut report: impl FnMut(ChannelTarget, MeterLevels)) {
        for track in &mut self.tracks {
            report(ChannelTarget::Track(track.id), track.strip.meter.take());
        }
        for ret in &mut self.returns {
            report(ChannelTarget::Return(ret.id), ret.strip.meter.take());
        }
        report(ChannelTarget::Master, self.master.meter.take());
    }

    /// Process one block. Write the output of the master channel into `mix`.
    ///
    /// `mix` must have one element for each frame of `input`. Note events of
    /// tracks with MIDI output go to `midi_out`. With `pool`, worker threads
    /// process the tracks; the result is the same as without it.
    pub(crate) fn process_block(
        &mut self,
        input: &BlockInput<'_>,
        mix: &mut [(f32, f32)],
        midi_out: &mut Producer<TimedMidi>,
        pool: Option<&WorkerPool>,
    ) {
        let frames = input.transports.len().min(MAX_BLOCK);
        let Some(first) = input.transports.first() else {
            return;
        };
        if first.samples_per_tick != self.tempo {
            self.tempo = first.samples_per_tick;
            let rate = f64::from(self.sample_rate);
            for chain in self.chains_mut() {
                chain.set_tempo(first.samples_per_tick, rate);
            }
        }
        let context = TrackContext {
            input,
            // The players read ahead by the graph latency. The delays bring them back in time.
            read_ahead: f64::from(self.latency) / first.samples_per_tick,
            automation_start: self.automation_countdown as usize,
            track_solo: self.tracks.iter().any(|t| t.strip.is_solo()),
            returns: self.returns.len(),
            record_midi: self.record_midi,
            overdub: self.overdub,
            keys: self.keys,
            slot_records: self.tracks.iter().any(|t| t.session.takes_record()),
            sample_rate: f64::from(self.sample_rate),
        };
        let info = transport_info(first, input, f64::from(self.sample_rate));
        for chain in self
            .returns
            .iter_mut()
            .map(|r| &mut r.devices)
            .chain(std::iter::once(&mut self.master_devices))
        {
            chain.set_transport(&info);
        }
        for _ in 0..frames {
            if self.automation_countdown == 0 {
                self.automation_countdown = AUTOMATION_STEP;
            }
            self.automation_countdown -= 1;
        }

        if self.tracks.iter().any(|t| t.crossfade != Crossfade::None) {
            let position = self.crossfader;
            for track in &mut self.tracks {
                let gain = track.crossfade.gain(position);
                // A new target restarts the ramp: set it only on a change.
                if track.crossfade_gain.target() != gain {
                    track.crossfade_gain.set_target(gain);
                }
            }
        }
        for level in 0..self.levels.len() {
            let Self { levels, tracks, .. } = &mut *self;
            let plan = &levels[level];
            if level > 0 {
                for index in plan.indices() {
                    gather_inputs(tracks, index, frames);
                }
            }
            plan.process(pool, tracks, &context, TrackNode::process_block);
        }
        let tracks = &self.tracks;
        for chain in self
            .returns
            .iter_mut()
            .map(|r| &mut r.devices)
            .chain(std::iter::once(&mut self.master_devices))
            .filter(|chain| chain.has_side_inputs())
        {
            chain.fill_side_inputs(frames, &|source, tap| &tracks[source].taps[tap_slot(tap)]);
        }

        self.read_channel_automation(input.transports[0].position, true, Lanes::Returns);
        self.read_channel_automation(input.transports[0].position, true, Lanes::Master);
        self.mix_block(input.transports, frames, mix, pool);
        self.send_midi_output(input, frames, midi_out);
    }

    /// Read the automation of the return tracks and the master at `position` (ticks).
    ///
    /// `all` sets all targets, else only the volume and the pan: the device
    /// parameters and the crossfader change once for each block. Does not allocate.
    fn read_channel_automation(&mut self, position: f64, all: bool, lanes: Lanes) {
        let strip_only =
            |target: LaneTarget| matches!(target, LaneTarget::Volume | LaneTarget::Pan);
        // The grid does not read the lanes: `set_source` gave the values back.
        let reads = self.source == Source::Arrangement;
        if lanes == Lanes::Returns {
            for ret in &mut self.returns {
                for lane in ret
                    .automation
                    .iter_mut()
                    .filter(|l| reads && (all || strip_only(l.target)))
                {
                    let value = lane.value_at(position);
                    apply_channel_target(
                        &mut ret.strip,
                        &mut ret.devices,
                        None,
                        lane.target,
                        value,
                    );
                }
                for node in ret.mods.iter_mut() {
                    if !all && !strip_only(node.target) {
                        continue;
                    }
                    let lanes = if reads { &ret.automation[..] } else { &[] };
                    let value = channel_mod_value(node, lanes, &ret.strip, &ret.devices);
                    let Some(value) = value else {
                        continue;
                    };
                    apply_channel_target(
                        &mut ret.strip,
                        &mut ret.devices,
                        None,
                        node.target,
                        value,
                    );
                }
            }
            return;
        }
        for lane in self
            .master_automation
            .iter_mut()
            .filter(|l| reads && (all || strip_only(l.target)))
        {
            let value = lane.value_at(position);
            apply_channel_target(
                &mut self.master,
                &mut self.master_devices,
                Some(&mut self.crossfader),
                lane.target,
                value,
            );
        }
        for node in self
            .master_mods
            .iter_mut()
            .filter(|m| all || strip_only(m.target))
        {
            let value = channel_mod_value(
                node,
                if reads { &self.master_automation } else { &[] },
                &self.master,
                &self.master_devices,
            );
            let Some(value) = value else {
                continue;
            };
            apply_channel_target(
                &mut self.master,
                &mut self.master_devices,
                Some(&mut self.crossfader),
                node.target,
                value,
            );
        }
    }

    /// Mix the track outputs of the block through the return tracks and the master into `mix`.
    ///
    /// The sums add the tracks in their order and then the return tracks in
    /// their order, as frame by frame. The chains of the return tracks and the
    /// master process the whole block at once, the return tracks in an
    /// export also on the threads of `pool`. Their volume and pan
    /// automation is read every [`AUTOMATION_STEP`] frames.
    fn mix_block(
        &mut self,
        transports: &[TransportFrame],
        frames: usize,
        mix: &mut [(f32, f32)],
        pool: Option<&WorkerPool>,
    ) {
        let automated = self
            .returns
            .iter()
            .any(|r| !r.automation.is_empty() || r.is_modulated())
            || !self.master_automation.is_empty()
            || self.master_is_modulated();
        let returns = self.returns.len();
        // The sums go track by track over the block: the same order of the
        // additions as frame by frame, with reads in memory order.
        for (index, ret) in self.returns.iter_mut().enumerate() {
            let block = &mut ret.block[..frames];
            block.fill((0.0, 0.0));
            for track in &self.tracks {
                let sends = track.send_out[index..].iter().step_by(returns.max(1));
                for (sum, send) in block.iter_mut().zip(sends) {
                    sum.0 += send.0;
                    sum.1 += send.1;
                }
            }
        }
        let master = &mut self.master_block[..frames];
        master.fill((0.0, 0.0));
        for track in self.tracks.iter().filter(|t| t.output_track.is_none()) {
            for (sum, direct) in master.iter_mut().zip(&track.direct_out[..frames]) {
                sum.0 += direct.0;
                sum.1 += direct.1;
            }
        }
        let stopped = transports[..frames].iter().all(|t| !t.playing);
        self.process_returns(pool, frames, stopped, !automated);
        if automated {
            for (frame, transport) in transports.iter().enumerate().take(frames) {
                if frame > 0 && frame % AUTOMATION_STEP as usize == 0 {
                    self.read_channel_automation(transport.position, false, Lanes::Returns);
                }
                let mut sum = self.master_block[frame];
                for ret in &mut self.returns {
                    let input = ret.block[frame];
                    let (left, right) = ret.compensation.process(input.0, input.1);
                    let (_, post) = ret.strip.process(left, right);
                    sum.0 += post.0;
                    sum.1 += post.1;
                }
                self.master_block[frame] = sum;
            }
        } else {
            // No automation reads inside the block: each return channel ran
            // over the whole block. The sums add the returns in their
            // order for each frame, as above.
            for (frame, sum) in self.master_block[..frames].iter_mut().enumerate() {
                for ret in &self.returns {
                    let post = ret.block[frame];
                    sum.0 += post.0;
                    sum.1 += post.1;
                }
            }
        }
        let may_sleep = stopped && !self.master_is_modulated();
        self.master_quiet = run_or_sleep(
            &mut self.master_devices,
            &mut self.master_block[..frames],
            may_sleep,
            self.master_quiet,
        );
        for (frame, out) in mix.iter_mut().enumerate().take(frames) {
            if automated && frame > 0 && frame % AUTOMATION_STEP as usize == 0 {
                self.read_channel_automation(transports[frame].position, false, Lanes::Master);
            }
            let input = self.master_block[frame];
            *out = self.master.process(input.0, input.1).1;
        }
    }

    /// Send the MIDI output events of all tracks in frame order, then clear them.
    fn send_midi_output(
        &mut self,
        input: &BlockInput<'_>,
        frames: usize,
        midi_out: &mut Producer<TimedMidi>,
    ) {
        if input.clock.is_empty() && self.tracks.iter().all(|t| t.midi_events.is_empty()) {
            return;
        }
        let mut clock = input.clock.iter().peekable();
        for frame in 0..frames {
            let time = input.times[frame];
            while let Some(&(_, message)) = clock.next_if(|(at, _)| *at == frame) {
                for port in (0..32u8).filter(|p| input.clock_ports & (1 << p) != 0) {
                    // A full queue drops the message: the output thread is slow.
                    let _ = midi_out.push(TimedMidi {
                        time,
                        message,
                        port,
                    });
                }
            }
            for track in &mut self.tracks {
                while let Some(&(event_frame, port, message)) =
                    track.midi_events.get(track.midi_cursor)
                    && event_frame == frame
                {
                    let _ = midi_out.push(TimedMidi {
                        time,
                        message,
                        port,
                    });
                    track.midi_cursor += 1;
                }
            }
        }
        for track in &mut self.tracks {
            track.midi_events.clear();
            track.midi_cursor = 0;
        }
    }
}

/// Tell if track `index` plays while tracks are soloed: it is soloed, a
/// group around it is soloed, or a track inside it is soloed.
fn solo_kept(tracks: &[TrackNode], index: usize) -> bool {
    // Walk from `start` to the master through the outputs. The routing has
    // no cycles, but the walk stops after all tracks anyway.
    let reaches = |start: usize, found: &dyn Fn(usize) -> bool| {
        let mut current = Some(start);
        for _ in 0..=tracks.len() {
            match current {
                Some(i) if found(i) => return true,
                Some(i) => current = tracks[i].output_track,
                None => return false,
            }
        }
        false
    };
    reaches(index, &|i| tracks[i].strip.is_solo())
        || tracks
            .iter()
            .enumerate()
            .any(|(j, t)| t.strip.is_solo() && reaches(j, &|i| i == index))
}

/// Fill the inputs of track `index` from the tracks of lower levels: the
/// outputs of its members, its audio input and the side-chains of its devices.
///
/// Runs on the audio thread between two levels. Does not allocate: the
/// buffers move out of the track and back.
fn gather_inputs(tracks: &mut [TrackNode], index: usize, frames: usize) {
    if let Some(source) = tracks[index].midi_source {
        let mut events = std::mem::take(&mut tracks[index].track_midi);
        events.clear();
        // The capacity of both lists is the same: the copy does not allocate.
        events.extend_from_slice(&tracks[source].routed);
        tracks[index].track_midi = events;
    }
    let mut external = std::mem::take(&mut tracks[index].ext_in);
    if let Some(block) = external.get_mut(..frames) {
        block.fill((0.0, 0.0));
        let track = &tracks[index];
        for &member in track.members.iter() {
            for (sum, out) in block.iter_mut().zip(&tracks[member].direct_out[..frames]) {
                sum.0 += out.0;
                sum.1 += out.1;
            }
        }
        if let Some((source, tap)) = track.audio_input
            && track.monitor.plays(track.armed)
        {
            for (sum, out) in block
                .iter_mut()
                .zip(tracks[source].taps[tap_slot(tap)].iter())
            {
                sum.0 += out.0;
                sum.1 += out.1;
            }
        }
    }
    tracks[index].ext_in = external;
    if tracks[index].devices.has_side_inputs() {
        let mut devices = std::mem::take(&mut tracks[index].devices);
        devices.fill_side_inputs(frames, &|source, tap| &tracks[source].taps[tap_slot(tap)]);
        tracks[index].devices = devices;
    }
    // The instrument moves out of the track, so its rack chains can read the
    // other tracks. A move does not allocate.
    let mut instrument = tracks[index].instrument.take();
    if let Some(rack) = instrument.as_mut().and_then(rack_of) {
        for devices in rack.chain_devices_mut() {
            if devices.has_side_inputs() {
                devices
                    .fill_side_inputs(frames, &|source, tap| &tracks[source].taps[tap_slot(tap)]);
            }
        }
    }
    tracks[index].instrument = instrument;
}

/// The level under which a frame counts as silence for the sleep of a track or
/// a chain: -140 dBFS. The filters of a drive or a compressor decay to a tiny
/// constant, not to an exact zero, so an exact test kept the tracks awake.
const QUIET_LEVEL: f32 = 1e-7;

/// Tell if both sides of a frame are under [`QUIET_LEVEL`].
fn is_quiet(frame: (f32, f32)) -> bool {
    frame.0.abs() <= QUIET_LEVEL && frame.1.abs() <= QUIET_LEVEL
}

/// Process `block` through the device chain of a return track or the master,
/// or skip it while the chain sleeps. Give the new count of quiet frames.
///
/// The chain sleeps if `may_sleep` (the transport stops and no modulator
/// runs), the input is silence and the chain gave only silence for longer than its latency and one block. The
/// output of a sleeping chain is the silence of the input.
fn run_or_sleep(
    devices: &mut DeviceChain,
    block: &mut [(f32, f32)],
    may_sleep: bool,
    quiet_frames: usize,
) -> usize {
    let silent = |block: &[(f32, f32)]| block.iter().all(|&f| is_quiet(f));
    let input_silent = silent(block);
    if may_sleep
        && input_silent
        && quiet_frames > devices.latency() as usize + MAX_BLOCK
        && devices.can_sleep()
    {
        return quiet_frames;
    }
    devices.process_block(block);
    if input_silent && silent(block) {
        quiet_frames.saturating_add(block.len())
    } else {
        0
    }
}

/// Give the transport of `frame` for the devices.
fn transport_info(
    frame: &TransportFrame,
    input: &BlockInput<'_>,
    sample_rate: f64,
) -> TransportInfo {
    let signature = input.signature;
    let ticks_per_quarter = f64::from(TICKS_PER_QUARTER);
    let beats_per_frame = 1.0 / (frame.samples_per_tick * ticks_per_quarter);
    TransportInfo {
        playing: frame.playing,
        tempo: sample_rate * 60.0 * beats_per_frame,
        beats: frame.position / ticks_per_quarter,
        beats_per_frame,
        numerator: u16::from(signature.numerator()),
        denominator: u16::from(signature.denominator()),
        bar_origin: input.bar_origin / ticks_per_quarter,
    }
}

impl TrackNode {
    /// Process one block into the direct output and the send outputs of the track.
    ///
    /// The track reads only its own data and the context, so tracks can run on
    /// different threads at the same time. Does not allocate.
    ///
    /// The block goes in parts that end before each transport jump and, if
    /// the track has automation lanes, before each automation read. In each part, the clips and the instrument make the input
    /// of the device chain frame by frame, the chain processes the part, and the
    /// channel processes the result frame by frame. No parameter changes inside
    /// a part, so the result is the same as frame by frame.
    fn process_block(&mut self, context: &TrackContext<'_>) {
        let started = Instant::now();
        let input = context.input;
        let frames = input.transports.len().min(MAX_BLOCK);
        self.routed.clear();
        self.track_midi_cursor = 0;
        self.follow_live_input(context);
        if self.sleeps(context, frames) {
            self.direct_out[..frames].fill((0.0, 0.0));
            self.send_out[..frames * context.returns].fill((0.0, 0.0));
            for tap in &mut self.taps {
                if let Some(tap) = tap.get_mut(..frames) {
                    tap.fill((0.0, 0.0));
                }
            }
            self.busy_nanos += started.elapsed().as_nanos() as u64;
            return;
        }
        self.source_peak = 0.0;
        let mut next_input = input
            .midi_in
            .partition_point(|m| m.frame < input.frame_offset);
        // Without lanes an automation read changes nothing: the parts can be longer.
        let automated = !self.automation.is_empty()
            || self.is_modulated()
            || self.slot_automation.iter().any(|l| !l.is_empty())
            || !self.clip_automation.is_empty();
        let mut start = 0;
        while start < frames {
            // The clock read is only for the meter of the instrument.
            let sources = self.instrument.is_some().then(Instant::now);
            self.slicing = self.slices_instrument();
            self.instrument_from = start;
            self.part_start = start;
            self.source_frame(start, &mut next_input, context);
            let mut end = start + 1;
            if self.plays_clips_only(context) {
                while end < frames && !self.part_ends_at(end, automated, context) {
                    end += 1;
                }
                self.clip_frames(start + 1..end, context);
            } else if self.part_is_empty(start, automated, context) {
                while end < frames && !self.part_ends_at(end, automated, context) {
                    end += 1;
                }
                self.empty_frames(start + 1..end, context);
            } else {
                while end < frames && !self.part_ends_at(end, automated, context) {
                    self.source_frame(end, &mut next_input, context);
                    end += 1;
                }
            }
            self.render_instrument(end, context);
            if let Some(node) = &mut self.instrument {
                // A rack or a patch processes its chains over the part.
                let part = &mut self.chain[start..end];
                let blocks = renders_blocks(node.kind);
                if blocks {
                    self.before_block[..part.len()].copy_from_slice(part);
                }
                node.instrument.render_block(part);
                if blocks {
                    // Its frames gave silence: the meter and the scope take the block.
                    let meter = &mut self.instrument_meter;
                    for (after, before) in part.iter().zip(self.before_block.iter()) {
                        let (left, right) = (after.0 - before.0, after.1 - before.1);
                        meter.peak = meter.peak.max(left.abs()).max(right.abs());
                        if let Some(scope) = &mut self.instrument_scope {
                            // A full queue drops the sample: the scope shows the newest samples.
                            let _ = scope.push(0.5 * (left + right));
                        }
                    }
                }
                // The time of the clips and the instrument: the instrument uses most of it.
                if let Some(sources) = sources {
                    self.instrument_meter.nanos += sources.elapsed().as_nanos() as u64;
                }
            }
            if let Some(tap) = self.taps[0].get_mut(start..end) {
                tap.copy_from_slice(&self.chain[start..end]);
            }
            self.devices.process_block(&mut self.chain[start..end]);
            if let Some(tap) = self.taps[1].get_mut(start..end) {
                tap.copy_from_slice(&self.chain[start..end]);
            }
            if self.channel_is_silent(start..end) {
                self.silent_part(start..end, context);
            } else if self.channel_settled() {
                self.channel_part(start..end, context);
            } else {
                for frame in start..end {
                    self.channel_frame(frame, context);
                }
            }
            start = end;
        }
        let silent = |frames: &[(f32, f32)]| frames.iter().all(|&f| is_quiet(f));
        if self.source_peak <= QUIET_LEVEL
            && silent(&self.chain[..frames])
            && silent(&self.direct_out[..frames])
            && silent(&self.send_out[..frames * context.returns])
        {
            self.quiet_frames = self.quiet_frames.saturating_add(frames);
        } else {
            self.quiet_frames = 0;
        }
        self.busy_nanos += started.elapsed().as_nanos() as u64;
    }

    /// Tell if the track can skip the block: the transport stops (or the play
    /// reaches no clip of the track, see [`TrackNode::plays_nothing`]),
    /// nothing comes in, nothing moves, and the track made no sound for longer
    /// than its delay lines are long.
    ///
    /// The output of a sleeping track is silence, the same as when it runs.
    /// The devices keep their state: a reverb tail that ended stays ended.
    fn sleeps(&self, context: &TrackContext<'_>, frames: usize) -> bool {
        let input = context.input;
        let delays = self.compensation.frames()
            + self.direct.frames()
            + self.source_delay.frames()
            + self.send_delays.0.frames().max(self.send_delays.1.frames())
            + self
                .aux_delays
                .iter()
                .map(DelayLine::frames)
                .max()
                .unwrap_or(0)
            + self.devices.latency() as usize;
        self.quiet_frames > delays + MAX_BLOCK
            && (input.transports[..frames].iter().all(|t| !t.playing)
                || self.plays_nothing(context, frames))
            && self.pad_len == 0
            && self.notes.events().is_empty()
            && !self.midi_fx.is_busy()
            && self.lost_notes == 0
            && self.instrument_device.is_none()
            && input.midi_in.is_empty()
            && self.track_midi.is_empty()
            && self.repeat.is_idle()
            && !self.is_modulated()
            && self.devices.can_sleep()
            && self.aux.is_empty()
            && !self.instrument_input
            && !(self.device_input.is_some() && self.monitor.plays(self.armed))
            && self.ext_in[..frames.min(self.ext_in.len())]
                .iter()
                .all(|f| f.0 == 0.0 && f.1 == 0.0)
            && !self.strip.is_moving()
            && !self.crossfade_gain.is_moving()
            && !self
                .sends
                .iter()
                .any(|s| s.level.is_moving() || s.auto.as_ref().is_some_and(Automated::is_moving))
    }

    /// Tell if the playing transport reaches no clip of the track in this
    /// block. Then a silent track can sleep while the song plays: no note
    /// can start, and nothing reads automation or records.
    fn plays_nothing(&self, context: &TrackContext<'_>, frames: usize) -> bool {
        let transports = &context.input.transports[..frames];
        let (Some(first), Some(last)) = (transports.first(), transports.last()) else {
            return true;
        };
        // One frame of ticks after the last frame: the next block starts there.
        // A track of the grid reads no arrangement clip and no lane of the timeline.
        let grid = !self.session.is_arrangement();
        let from = context.ahead(first).position;
        let end = context.ahead(last);
        let to = end.position + 1.0 / end.samples_per_tick;
        first.generation == last.generation
            && last.position >= first.position
            && (self.players.is_empty()
                || grid && self.players.iter().all(|(_, player)| player.is_silent()))
            && self.session.is_idle()
            && (self.automation.is_empty() || grid && !self.automation.iter().any(|l| l.applied))
            && self.slot_automation.iter().all(Vec::is_empty)
            && (self.clip_automation.is_empty()
                || grid
                    && !(self.clip_automation.iter()).any(|c| c.lanes.iter().any(|l| l.applied)))
            && !(self.armed && self.device_input.is_some())
            && self.devices.at_rest()
            && self.instrument.as_ref().is_none_or(|node| {
                matches!(
                    node.kind,
                    InstrumentKind::Synth | InstrumentKind::Synth2 | InstrumentKind::Sampler
                ) && node.instrument.can_sleep()
            })
            && self
                .midi_players
                .iter()
                .all(|(_, player)| player.is_quiet() && (grid || !player.reaches(from, to)))
    }

    /// Tell if a part of the block ends before frame `frame`: the frame reads
    /// the automation of an `automated` track, or the transport jumps at the frame.
    fn part_ends_at(&self, frame: usize, automated: bool, context: &TrackContext<'_>) -> bool {
        (automated && context.reads_automation(frame))
            || context.input.transports[frame].generation != self.transport_generation
    }

    /// Tell if the rest of a part needs only the arrangement clips: no
    /// instrument, no MIDI, no input, no session clip and no source delay.
    /// Then [`TrackNode::clip_frames`] makes the input of the device chain.
    fn plays_clips_only(&self, context: &TrackContext<'_>) -> bool {
        self.instrument.is_none()
            && self.midi_players.is_empty()
            && self.midi_fx.is_empty()
            && self.lost_notes == 0
            && !self.routes_midi
            && self.repeat.is_idle()
            && self.pad_len == 0
            && self.notes.events().is_empty()
            && self.track_midi.is_empty()
            && context.input.midi_in.is_empty()
            && self.ext_in.is_empty()
            && self.source_delay.frames() == 0
            && !(self.device_input.is_some() && self.monitor.plays(self.armed))
            && self.session.is_idle()
    }

    /// Make the input of the device chain for `frames` of a part that has
    /// only arrangement clips (see [`TrackNode::plays_clips_only`]).
    ///
    /// The result is the same as [`TrackNode::source_frame`] for each frame:
    /// the first frame of the part already read the automation and gave the
    /// transport to the devices. The idle session lane takes the last frame
    /// only.
    fn clip_frames(&mut self, frames: std::ops::Range<usize>, context: &TrackContext<'_>) {
        if frames.is_empty() {
            return;
        }
        let input = context.input;
        let first = self.arrangement_frame(&context.ahead(&input.transports[frames.start]));
        let steady = frames.clone().all(|frame| {
            let ahead = context.ahead(&input.transports[frame]);
            self.arrangement_frame(&ahead).is_steady_with(&first)
        });
        self.chain[frames.clone()].fill((0.0, 0.0));
        // The players one after the other: a sum of each frame has the same order as in
        // `source_frame`. A clip that is silent in the full part costs one check.
        let arrangement = self.session.is_arrangement();
        for (_, player) in &mut self.players {
            if steady && player.skip_silent_frames(&first, frames.len()) {
                continue;
            }
            for frame in frames.clone() {
                let mut clips = context.ahead(&input.transports[frame]);
                clips.playing &= arrangement;
                let (left, right) = player.next_frame(&clips);
                self.chain[frame].0 += left;
                self.chain[frame].1 += right;
            }
        }
        for (left, right) in &self.chain[frames.clone()] {
            self.source_peak = self.source_peak.max(left.abs()).max(right.abs());
        }
        let last = context.ahead(&input.transports[frames.end - 1]);
        self.session
            .advance(&last, (input.grid, input.bar_origin), input.signature);
    }

    /// Tell if no clip, note or input reaches the frames after frame `start`
    /// up to the end of its part: only the instrument can still sound there.
    ///
    /// Frame `start` itself went through [`TrackNode::source_frame`], so the
    /// clips that ended before it gave their note ends.
    fn part_is_empty(&self, start: usize, automated: bool, context: &TrackContext<'_>) -> bool {
        let transports = &context.input.transports[start..];
        let first = &transports[0];
        if !(silence::skips()
            && self.players.is_empty()
            && self.midi_fx.is_empty()
            && self.lost_notes == 0
            && self.repeat.is_idle()
            && self.pad_len == 0
            && self.notes.events().is_empty()
            && self.track_midi.is_empty()
            && context.input.midi_in.is_empty()
            && self.ext_in.is_empty()
            && self.source_delay.frames() == 0
            && self.device_input.is_none()
            && !self.instrument_input
            && self.session.is_idle())
        {
            return false;
        }
        let from = context.ahead(first).position;
        // The quick test for a track that plays: it does not look at each frame.
        if !(self.midi_players.iter())
            .all(|(_, p)| p.is_quiet() && (!first.playing || !p.reaches(from, from)))
        {
            return false;
        }
        let len = (1..transports.len().min(MAX_BLOCK - start))
            .find(|n| self.part_ends_at(start + n, automated, context))
            .unwrap_or(transports.len().min(MAX_BLOCK - start));
        let rest = &transports[..len];
        if rest.iter().any(|t| t.playing != first.playing) {
            return false;
        }
        let last = context.ahead(&rest[len - 1]);
        // One frame of ticks after the last frame, for the rounding.
        let to = last.position + 1.0 / last.samples_per_tick;
        !first.playing
            || to >= from && !(self.midi_players.iter()).any(|(_, player)| player.reaches(from, to))
    }

    /// Make the input of the device chain for `frames` of a part without
    /// clips, notes and inputs (see [`TrackNode::part_is_empty`]), with the same
    /// result as [`TrackNode::source_frame`] for each frame.
    fn empty_frames(&mut self, frames: std::ops::Range<usize>, context: &TrackContext<'_>) {
        if frames.is_empty() {
            return;
        }
        let input = context.input;
        // The idle session lane takes the last frame only, like `clip_frames`.
        let ahead = context.ahead(&input.transports[frames.end - 1]);
        self.session
            .advance(&ahead, (input.grid, input.bar_origin), input.signature);
        self.chain[frames.clone()].fill((0.0, 0.0));
        let count = self.aux_delays.len();
        if !self.aux.is_empty() {
            self.aux[frames.start * count..frames.end * count].fill((0.0, 0.0));
        }
        // `render_instrument` adds an instrument that renders in slices.
        let skipped = self.slicing
            || self.instrument.as_mut().is_none_or(|node| {
                renders_blocks(node.kind) && node.instrument.skip_silence_frames(frames.len())
            });
        if skipped {
            return;
        }
        for frame in frames {
            let Some(node) = &mut self.instrument else {
                return;
            };
            let output = if self.aux.is_empty() {
                node.instrument.next_frame()
            } else {
                let aux = &mut self.aux[frame * count..(frame + 1) * count];
                node.instrument.next_frame_aux(aux)
            };
            self.mix_source(frame, (0.0, 0.0), output, context);
        }
    }

    /// End the notes that nothing else ends, before the events of this frame.
    fn end_lost_notes(&mut self) {
        self.repeated.clear();
        // A note that starts again in this frame ends first: a later end would cut the new note.
        for event in self.notes.events() {
            if let MidiEvent::NoteOn { pitch, .. } = event
                && self.lost_notes & note_bit(*pitch) != 0
            {
                self.lost_notes &= !note_bit(*pitch);
                self.repeated.note_off(*pitch);
            }
        }
        // The rest of the buffer is for the events of the frame. More notes end in the next one.
        for pitch in 0..128 {
            if self.repeated.events().len() < 32 && self.lost_notes & note_bit(pitch) != 0 {
                self.lost_notes &= !note_bit(pitch);
                self.repeated.note_off(pitch);
            }
        }
        for (event, tag) in self.notes.with_tags() {
            self.repeated.set_tag(tag);
            self.repeated.push(event);
        }
        std::mem::swap(&mut self.notes, &mut self.repeated);
    }

    /// Give the transport of the arrangement clips for the frame `ahead`:
    /// while the track is not in the arrangement, they stop with their short
    /// fade, and they start again at the position of the return.
    fn arrangement_frame(&self, ahead: &TransportFrame) -> TransportFrame {
        TransportFrame {
            playing: ahead.playing && self.session.is_arrangement(),
            ..*ahead
        }
    }

    /// Make the input of the device chain for frame `frame`: the MIDI input,
    /// the automation, the clips and the instrument.
    fn source_frame(&mut self, frame: usize, next_input: &mut usize, context: &TrackContext<'_>) {
        let input = context.input;
        let transport = input.transports[frame];
        let index = input.frame_offset + frame;
        let live = input.live_transport(frame);
        while let Some(message) = input.midi_in.get(*next_input).filter(|m| m.frame <= index) {
            self.midi_input(message, &live, context);
            *next_input += 1;
        }
        for n in 0..self.pad_len {
            let event = self.pad_events[n];
            self.pad_event(event, &live, context);
        }
        self.pad_len = 0;
        if !self.repeat.is_idle() {
            self.repeated.clear();
            self.repeat.process(&transport, &mut self.repeated);
            for index in 0..self.repeated.events().len() {
                let Some((event, tag)) = self.repeated.with_tags().nth(index) else {
                    break;
                };
                self.notes.set_tag(tag);
                self.notes.push(event);
                // A repeat of a held note is recorded like a key press. Only the starts
                // and ends that the repeat makes, not the held press itself.
                self.record_event(event, &transport, context);
            }
            self.notes.set_tag(NoteTag::default());
        }
        let ahead = context.ahead(&transport);
        if frame == 0 || ahead.generation != self.transport_generation {
            self.render_instrument(frame, context);
            self.transport_generation = ahead.generation;
            let info = transport_info(&ahead, input, context.sample_rate);
            self.devices.set_transport(&info);
            if let Some(node) = &mut self.instrument {
                node.instrument.set_transport(&info);
            }
        }
        // First the launches: the envelopes of a clip act from its first frame.
        self.session
            .advance(&ahead, (input.grid, input.bar_origin), input.signature);
        if context.reads_automation(frame) {
            self.render_instrument(frame, context);
            let mute_changed = self.read_automation(ahead.position, ahead.samples_per_tick);
            self.modulate();
            if mute_changed {
                self.strip
                    .update_activity_kept(context.track_solo, self.solo_keep);
            }
        }

        let clips = self.arrangement_frame(&ahead);
        let (mut arr_left, mut arr_right) = (0.0, 0.0);
        for (_, player) in &mut self.players {
            let (left, right) = player.next_frame(&clips);
            arr_left += left;
            arr_right += right;
        }
        let arrangement = self.session.is_arrangement();
        for (_, player) in &mut self.midi_players {
            player.set_enabled(arrangement);
            player.next_frame(&ahead, &mut self.notes);
        }
        let (session_left, session_right) = self.session.mix(&ahead, &mut self.notes);
        while let Some(&(at, event, offsets)) = self.track_midi.get(self.track_midi_cursor) {
            if at > frame {
                break;
            }
            self.notes.set_tag(offsets.into());
            self.notes.push(event);
            self.track_midi_cursor += 1;
        }
        self.notes.set_tag(NoteTag::default());
        if !self.midi_fx.is_empty() {
            self.midi_fx.process(&mut self.notes, &ahead);
        }
        if self.lost_notes != 0 {
            self.end_lost_notes();
        }
        if !self.notes.events().is_empty() {
            // The frames before the events render first.
            self.render_instrument(frame, context);
        }
        for (event, tag) in self.notes.with_tags() {
            if self.routes_midi && self.routed.len() < TRACK_MIDI_OUT_CAPACITY {
                self.routed.push((frame, event, tag.offsets));
            }
            match event {
                MidiEvent::NoteOn { pitch, .. } => {
                    self.instrument_meter.notes = true;
                    self.instrument_meter.started |= note_bit(pitch);
                    self.held_notes |= note_bit(pitch);
                    self.devices.note_start(frame - self.part_start);
                }
                MidiEvent::NoteOff { pitch, .. } => self.held_notes &= !note_bit(pitch),
                MidiEvent::Control { .. } => {}
            }
            if let Some(node) = &mut self.instrument {
                match event {
                    MidiEvent::NoteOn { pitch, velocity } if tag.test => {
                        node.instrument.test_note_on(pitch, velocity, tag.offsets);
                    }
                    MidiEvent::NoteOn { pitch, velocity } => {
                        node.instrument
                            .note_on_offsets(pitch, velocity, tag.offsets);
                    }
                    MidiEvent::NoteOff { pitch, velocity } => {
                        node.instrument.note_off_velocity(pitch, velocity);
                    }
                    MidiEvent::Control { kind, value } => node.instrument.control(kind, value),
                }
            }
            if let Some((port, channel)) = self.output
                && port != NO_PORT
                && self.midi_events.len() < TRACK_MIDI_OUT_CAPACITY
            {
                match &mut self.mpe_out {
                    Some(mpe) => {
                        for message in mpe.messages(event).into_iter().flatten() {
                            if self.midi_events.len() < TRACK_MIDI_OUT_CAPACITY {
                                self.midi_events.push((frame, port, message));
                            }
                        }
                    }
                    None => {
                        let message = MidiMessage::from_event(channel, event);
                        self.midi_events.push((frame, port, message));
                    }
                }
            }
        }
        let sources = (arr_left + session_left, arr_right + session_right);
        let instrument = match &mut self.instrument {
            Some(node) if !self.aux.is_empty() => {
                let count = self.aux_delays.len();
                let aux = &mut self.aux[frame * count..(frame + 1) * count];
                aux.fill((0.0, 0.0));
                node.instrument.next_frame_aux(aux)
            }
            Some(node) if self.instrument_input => {
                // The instrument takes the audio input: the input is not mixed in.
                let external = match self.instrument_device {
                    Some(device) => input.device_frame(frame, device),
                    None => self.ext_in.get(frame).copied().unwrap_or((0.0, 0.0)),
                };
                node.instrument.next_frame_input(external)
            }
            Some(_) if self.slicing => {
                // `render_instrument` mixes the frame when its slice renders.
                self.notes.clear();
                self.chain[frame] = sources;
                return;
            }
            Some(node) => node.instrument.next_frame(),
            None => (0.0, 0.0),
        };
        self.notes.clear();
        self.mix_source(frame, sources, instrument, context);
    }

    /// Tell if the instrument renders each slice between two of its events
    /// in one [`Instrument::next_frames`] call: a plain instrument, not one
    /// with separate outputs, an audio input or block rendering.
    fn slices_instrument(&self) -> bool {
        self.aux.is_empty()
            && !self.instrument_input
            && self
                .instrument
                .as_ref()
                .is_some_and(|node| !renders_blocks(node.kind))
    }

    /// Render the instrument frames from `instrument_from` to `to` in one
    /// call and mix each frame with the clips that `chain` keeps. Does
    /// nothing if the part does not slice the instrument.
    fn render_instrument(&mut self, to: usize, context: &TrackContext<'_>) {
        let from = self.instrument_from;
        if !self.slicing || from >= to {
            return;
        }
        self.instrument_from = to;
        if let Some(node) = &mut self.instrument {
            node.instrument
                .next_frames(&mut self.instrument_out[from..to]);
        }
        // Silence without a clip, an input or a scope: `chain` stays silence.
        if self.instrument_scope.is_none()
            && self.source_delay.frames() == 0
            && self.ext_in.is_empty()
            && self.device_input.is_none()
            && is_silence(&self.instrument_out[from..to])
            && is_silence(&self.chain[from..to])
        {
            return;
        }
        for frame in from..to {
            self.mix_source(
                frame,
                self.chain[frame],
                self.instrument_out[frame],
                context,
            );
        }
    }

    /// Mix the input of the device chain for frame `frame`: `sources` (the
    /// clips) and the `instrument` output, then the source delay, the audio
    /// input and the monitor. Update the meter and the scope of the instrument.
    fn mix_source(
        &mut self,
        frame: usize,
        sources: (f32, f32),
        instrument: (f32, f32),
        context: &TrackContext<'_>,
    ) {
        let input = context.input;
        let (inst_left, inst_right) = instrument;
        let meter = &mut self.instrument_meter;
        meter.peak = meter.peak.max(inst_left.abs()).max(inst_right.abs());
        let blocks = self
            .instrument
            .as_ref()
            .is_some_and(|n| renders_blocks(n.kind));
        if let Some(scope) = self.instrument_scope.as_mut().filter(|_| !blocks) {
            // A full queue drops the sample: the scope shows the newest samples.
            let _ = scope.push(0.5 * (inst_left + inst_right));
        }
        let mut left = sources.0 + inst_left;
        let mut right = sources.1 + inst_right;
        if self.source_delay.frames() > 0 {
            (left, right) = self.source_delay.process(left, right);
        }
        if let Some(external) = self.ext_in.get(frame).filter(|_| !self.instrument_input) {
            left += external.0;
            right += external.1;
        }
        if let Some(device) = self.device_input
            && self.monitor.plays(self.armed)
        {
            let (in_left, in_right) = input.device_frame(frame, device);
            left += in_left;
            right += in_right;
        }
        self.source_peak = self.source_peak.max(left.abs()).max(right.abs());
        self.chain[frame] = (left, right);
    }

    /// Tell if `frames` of the device chain output and of the separate outputs
    /// are exact silence, and the delays of the channel hold only silence.
    fn channel_is_silent(&self, frames: std::ops::Range<usize>) -> bool {
        let count = self.aux_delays.len();
        silence::skips()
            && is_silence(&self.chain[frames.clone()])
            && (self.aux.is_empty()
                || is_silence(&self.aux[frames.start * count..frames.end * count]))
            && !self.channel_moves()
            && self.compensation.is_clear()
            && self.direct.is_clear()
            && self.send_delays.0.is_clear()
            && self.send_delays.1.is_clear()
            && self.aux_delays.iter().all(DelayLine::is_clear)
    }

    /// Give the silence of `frames` to the outputs of the channel (see
    /// [`TrackNode::channel_is_silent`]).
    fn silent_part(&mut self, frames: std::ops::Range<usize>, context: &TrackContext<'_>) {
        let returns = context.returns;
        self.strip.skip_silence(frames.len());
        self.direct_out[frames.clone()].fill((0.0, 0.0));
        self.send_out[frames.start * returns..frames.end * returns].fill((0.0, 0.0));
        if let Some(tap) = self.taps[2].get_mut(frames) {
            tap.fill((0.0, 0.0));
        }
    }

    /// Tell if a gain of the channel or of a send moves.
    fn channel_moves(&self) -> bool {
        self.strip.is_moving()
            || (self.crossfade != Crossfade::None && self.crossfade_gain.is_moving())
            || self
                .sends
                .iter()
                .any(|s| s.level.is_moving() || s.auto.as_ref().is_some_and(Automated::is_moving))
    }

    /// Tell if the channel of the track gives the same gains in each frame
    /// and has no delay: then [`TrackNode::channel_part`] processes a part.
    fn channel_settled(&self) -> bool {
        !self.channel_moves()
            && self.compensation.frames() == 0
            && self.direct.frames() == 0
            && self.send_delays.0.frames() == 0
            && self.send_delays.1.frames() == 0
            && self.aux.is_empty()
    }

    /// Process `frames` of the device chain output through a settled channel
    /// (see [`TrackNode::channel_settled`]) with the same result as
    /// [`TrackNode::channel_frame`] for each frame.
    fn channel_part(&mut self, frames: std::ops::Range<usize>, context: &TrackContext<'_>) {
        let returns = context.returns;
        let pre = &self.chain[frames.clone()];
        let post = &mut self.direct_out[frames.clone()];
        post.copy_from_slice(pre);
        self.strip.process_settled(post);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.current();
            for frame in post.iter_mut() {
                *frame = (frame.0 * gain, frame.1 * gain);
            }
        }
        if let Some(tap) = self.taps[2].get_mut(frames.clone()) {
            tap.copy_from_slice(post);
        }
        for (index, send) in self.sends.iter().enumerate() {
            let level = send.auto.map_or(send.level.current(), |a| a.current());
            let source = if send.pre_fader { pre } else { &*post };
            for (frame, source) in frames.clone().zip(source) {
                self.send_out[frame * returns + index] = (source.0 * level, source.1 * level);
            }
        }
    }

    /// Process frame `frame` of the device chain output through the channel
    /// and the sends into the outputs of the block.
    fn channel_frame(&mut self, frame: usize, context: &TrackContext<'_>) {
        let (left, right) = self.chain[frame];
        let (left, right) = self.compensation.process(left, right);
        let (pre, mut post) = self.strip.process(left, right);
        if self.crossfade != Crossfade::None {
            let gain = self.crossfade_gain.next_value();
            post = (post.0 * gain, post.1 * gain);
        }
        if let Some(tap) = self.taps[2].get_mut(frame) {
            *tap = post;
        }
        let direct = post;
        let (pre, post) = if self.send_delays.0.frames() > 0 {
            (
                self.send_delays.0.process(pre.0, pre.1),
                self.send_delays.1.process(post.0, post.1),
            )
        } else {
            (pre, post)
        };
        let sends = &mut self.send_out[frame * context.returns..(frame + 1) * context.returns];
        for (send, out) in self.sends.iter_mut().zip(sends.iter_mut()) {
            let level = send.next_level();
            let source = if send.pre_fader { pre } else { post };
            *out = (source.0 * level, source.1 * level);
        }
        // The separate outputs skip the device chain and the channel of the track.
        let count = self.aux_delays.len();
        let aux = &self.aux[frame * count..(frame + 1) * count];
        for ((out, aux), delay) in sends.iter_mut().zip(aux).zip(&mut self.aux_delays) {
            let (left, right) = delay.process(aux.0, aux.1);
            out.0 += left;
            out.1 += right;
        }
        self.direct_out[frame] = self.direct.process(direct.0, direct.1);
    }

    /// Give a MIDI input message to the track if its input route accepts it.
    ///
    /// The track plays the event if it takes the live input (see
    /// [`TrackNode::follow_live_input`]) and its monitor setting allows it. It
    /// records the event while it records a slot or the arrangement, and
    /// during an overdub of the session clip that plays.
    fn midi_input(
        &mut self,
        input: &ScheduledMidi,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if !self.midi {
            return;
        }
        let Some(channel) = input.message.channel() else {
            return;
        };
        if self.input_port.is_some_and(|port| port != input.port)
            || (!self.input_route.mpe && self.input_route.channel.is_some_and(|c| c != channel))
        {
            return;
        }
        let event = if self.input_route.mpe {
            self.mpe.event(input.message)
        } else {
            input.message.event()
        };
        let Some(event) = event else {
            return;
        };
        self.live_event(event, transport, context);
    }

    /// Play a live event of the MIDI input and record it like the MIDI input.
    fn live_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if self.live.plays {
            self.live.follow(event);
            self.repeat.live(event, &mut self.notes);
        }
        self.record_event(event, transport, context);
    }

    /// Play a drum pad press of the window and record it like the MIDI input.
    ///
    /// A click on a pad always plays, also on a track that is not armed and on
    /// a pad with a mute: the person asks for the sound, so the monitor
    /// setting, the mutes and the solos of the pads do not apply.
    fn pad_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        self.notes.set_tag(NoteTag {
            test: true,
            ..NoteTag::default()
        });
        self.repeat.live(event, &mut self.notes);
        self.notes.set_tag(NoteTag::default());
        self.record_event(event, transport, context);
    }

    /// Keep an event of the live input for the recording, the overdub, "Capture
    /// MIDI" or the step input, if the track takes the live input.
    fn record_event(
        &mut self,
        event: MidiEvent,
        transport: &TransportFrame,
        context: &TrackContext<'_>,
    ) {
        if !self.live.takes || self.recorded.len() >= TRACK_RECORD_CAPACITY {
            return;
        }
        let mut captured = false;
        let mut step = false;
        let keys = context.keys.track == Some(self.id);
        // The keys track is not armed: it records only if the user asked for it.
        let records = self.armed || (keys && context.keys.records);
        let phase = self
            .session
            .playing_phase(transport.position, transport.samples_per_tick);
        let own_clip = phase.filter(|&(slot, _)| keys && context.keys.overdub_slot == Some(slot));
        let records_slot = self.session.records_at(transport.position);
        let slot = records_slot || self.session.waits_record();
        let overdub = if records_slot || (slot && !transport.playing) {
            None
        } else if own_clip.is_some() {
            own_clip
        } else if context.record_midi && records {
            None
        } else if context.overdub && records && phase.is_some() {
            phase
        } else if transport.playing {
            // No recording: keep the event for "Capture MIDI".
            captured = true;
            None
        } else {
            // The transport stopped: the event is for the step input.
            step = true;
            None
        };
        self.recorded.push(RecordedEvent {
            tick: transport.position,
            event,
            overdub,
            captured,
            step,
            slot,
        });
    }

    /// Find if the track takes and plays the live MIDI input in this block.
    ///
    /// An armed track takes it, and the keys track. While a track records into
    /// a slot, or waits for it, that track takes the input in place of the keys
    /// track. A track that stops to play the input ends its live notes: the
    /// note ends go through the note repeat, the MIDI devices and the MIDI
    /// output. The notes of the clips go on.
    fn follow_live_input(&mut self, context: &TrackContext<'_>) {
        let keys = if context.slot_records {
            self.session.takes_record()
        } else {
            context.keys.track == Some(self.id)
        };
        self.live.takes = self.midi && (self.armed || keys);
        let plays = self.midi && self.monitor.plays(self.live.takes);
        if self.live.plays && !plays {
            for pitch in 0..128 {
                if self.live.held & note_bit(pitch) != 0 {
                    self.repeat
                        .live(MidiEvent::note_off(pitch), &mut self.notes);
                }
            }
            for (moved, kind, rest) in [
                (self.live.pedal, SUSTAIN_PEDAL, 0),
                (self.live.bend, ControlKind::PitchBend, BEND_CENTER),
            ] {
                if moved {
                    self.notes.push(MidiEvent::Control { kind, value: rest });
                }
            }
            self.live = LiveInput {
                takes: self.live.takes,
                ..LiveInput::default()
            };
        }
        self.live.plays = plays;
    }

    /// Read the automation at `position` (ticks) and set the parameters.
    ///
    /// First the lanes that stopped give their parameters back to the values
    /// of the model. Then the active lanes set their values. Give `true` if
    /// the mute changed. Does not allocate.
    fn read_automation(&mut self, position: f64, samples_per_tick: f64) -> bool {
        let arrangement = self.session.is_arrangement();
        let playing = self.session.playing_phase(position, samples_per_tick);
        let playing_slot = playing.map(|(slot, _)| slot);
        let mut mute_changed = false;

        for index in 0..self.automation.len() {
            let lane = &mut self.automation[index];
            if lane.applied && !arrangement {
                lane.applied = false;
                let target = lane.target;
                mute_changed |= self.set_target(target, None);
            }
        }
        for slot in 0..self.slot_automation.len() {
            for index in 0..self.slot_automation[slot].len() {
                let lane = &mut self.slot_automation[slot][index];
                if lane.applied && playing_slot != Some(slot) {
                    lane.applied = false;
                    let target = lane.target;
                    mute_changed |= self.set_target(target, None);
                }
            }
        }

        for clip in 0..self.clip_automation.len() {
            let active = arrangement && self.clip_automation[clip].plays_at(position);
            for index in 0..self.clip_automation[clip].lanes.len() {
                let lane = &mut self.clip_automation[clip].lanes[index];
                if lane.applied && !active {
                    lane.applied = false;
                    let target = lane.target;
                    mute_changed |= self.set_target(target, None);
                }
            }
        }

        if arrangement {
            for index in 0..self.automation.len() {
                let lane = &mut self.automation[index];
                let (target, value) = (lane.target, lane.value_at(position));
                lane.applied = true;
                mute_changed |= self.set_target(target, Some(value));
            }
            // The envelopes of the clip at the play position come after the
            // lanes of the track: they replace the lanes of the same parameters.
            for clip in 0..self.clip_automation.len() {
                if !self.clip_automation[clip].plays_at(position) {
                    continue;
                }
                let phase = position - self.clip_automation[clip].start;
                for index in 0..self.clip_automation[clip].lanes.len() {
                    let lane = &mut self.clip_automation[clip].lanes[index];
                    let (target, value) = (lane.target, lane.value_at(phase));
                    lane.applied = true;
                    mute_changed |= self.set_target(target, Some(value));
                }
            }
        }
        if let Some((slot, phase)) = playing {
            for index in 0..self.slot_automation.get(slot).map_or(0, Vec::len) {
                let lane = &mut self.slot_automation[slot][index];
                let (target, value) = (lane.target, lane.value_at(phase));
                lane.applied = true;
                mute_changed |= self.set_target(target, Some(value));
            }
        }
        mute_changed
    }

    /// Set a parameter from automation, or give it back to the model value (`None`).
    /// Give `true` if the mute changed.
    fn set_target(&mut self, target: LaneTarget, value: Option<f32>) -> bool {
        match target {
            LaneTarget::Volume => self.strip.automate_volume(value),
            LaneTarget::Pan => self.strip.automate_pan(value),
            LaneTarget::Mute => return self.strip.automate_mute(value.map(|v| v >= 0.5)),
            LaneTarget::Send(index) => {
                if let Some(send) = self.sends.get_mut(index) {
                    send.automate(value);
                }
            }
            LaneTarget::Device(id, index) => {
                if self.devices.has_device(id) {
                    match value {
                        Some(value) => self.devices.automate_param(id, index, value),
                        None => self.devices.restore_param(id, index),
                    }
                } else if let Some(rack) = self.instrument.as_mut().and_then(rack_of) {
                    rack.automate_device_param(id, index, value);
                }
            }
            LaneTarget::Instrument(index) => {
                if let Some(node) = &mut self.instrument {
                    let model = node.params.get(index).copied();
                    if let Some(value) = value.or(model) {
                        node.instrument.set_param(index, value);
                    }
                }
            }
            // Tracks have no crossfader lane: the master has it.
            LaneTarget::Crossfader => {}
        }
        false
    }

    /// Tell if a lane of the track (arrangement or clip envelope) or a modulator has the target.
    fn has_lane(&self, target: LaneTarget) -> bool {
        self.automation
            .iter()
            .chain(self.slot_automation.iter().flatten())
            .chain(self.clip_automation.iter().flat_map(|c| &c.lanes))
            .any(|lane| lane.target == target)
            || self.mods.iter().any(|node| node.target == target)
    }

    /// Set the parameters that the modulators move: the value of the
    /// applied lane, or the model value, plus the modulation. Call it after
    /// [`Self::read_automation`]. Does not allocate.
    fn modulate(&mut self) {
        for index in 0..self.mods.len() {
            let target = self.mods[index].target;
            let (base, by_lane) = self.mod_base(target);
            let devices = &self.devices;
            let value = self.mods[index].update(base, by_lane, |id| devices.modulation(id));
            if value.is_some() {
                self.set_target(target, value);
            }
        }
    }

    /// Give the value of a modulated parameter without the modulation: the
    /// value of the lane that set it at the last read, or the model value. Tell
    /// if it is the value of a lane.
    fn mod_base(&mut self, target: LaneTarget) -> (f32, bool) {
        let lane = self
            .automation
            .iter()
            .chain(self.slot_automation.iter().flatten())
            .chain(self.clip_automation.iter().flat_map(|c| &c.lanes))
            .find(|lane| lane.applied && lane.target == target);
        if let Some(lane) = lane {
            return (lane.last, true);
        }
        let value = match target {
            LaneTarget::Volume => self.strip.model_volume(),
            LaneTarget::Pan => self.strip.model_pan(),
            LaneTarget::Send(index) => self.sends.get(index).map_or(0.0, |s| s.level.target()),
            LaneTarget::Device(id, index) => match self.devices.param(id, index) {
                Some(value) => value,
                None => self
                    .instrument
                    .as_mut()
                    .and_then(rack_of)
                    .and_then(|rack| rack.device_param(id, index))
                    .unwrap_or(0.0),
            },
            LaneTarget::Instrument(index) => self
                .instrument
                .as_ref()
                .and_then(|node| node.params.get(index).copied())
                .unwrap_or(0.0),
            LaneTarget::Mute | LaneTarget::Crossfader => 0.0,
        };
        (value, false)
    }

    /// After a graph swap: mark the lanes of the mixer values that automation
    /// controls as applied, and end the automation of mixer values without a
    /// lane. Does not allocate.
    ///
    /// The device and instrument parameters need nothing here: the swap sets
    /// them to the model values, and the next automation read sets them again.
    fn continue_automation(&mut self) {
        let (volume, pan, mute) = self.strip.automated();
        let is_automated = |target: LaneTarget, sends: &[SendNode]| match target {
            LaneTarget::Volume => volume,
            LaneTarget::Pan => pan,
            LaneTarget::Mute => mute,
            LaneTarget::Send(index) => sends.get(index).is_some_and(|s| s.auto.is_some()),
            LaneTarget::Device(..) | LaneTarget::Instrument(_) | LaneTarget::Crossfader => false,
        };
        for lane in self
            .automation
            .iter_mut()
            .chain(self.slot_automation.iter_mut().flatten())
            .chain(self.clip_automation.iter_mut().flat_map(|c| &mut c.lanes))
        {
            lane.applied = is_automated(lane.target, &self.sends);
        }
        if volume && !self.has_lane(LaneTarget::Volume) {
            self.strip.automate_volume(None);
        }
        if pan && !self.has_lane(LaneTarget::Pan) {
            self.strip.automate_pan(None);
        }
        if mute && !self.has_lane(LaneTarget::Mute) {
            self.strip.automate_mute(None);
        }
        for index in 0..self.sends.len() {
            if self.sends[index].auto.is_some() && !self.has_lane(LaneTarget::Send(index)) {
                self.sends[index].automate(None);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::{TempoMap, TimeSignature};
    use sounder_model::{ClipModel, ClipParams, ClipSource};

    use super::*;
    use crate::transport::{LoopRange, Transport};

    const RATE: u32 = 48_000;

    /// Add a track with a constant clip of `value` on both sides, without fades.
    fn add_constant_track(project: &mut Project, value: f32, start: f64) -> TrackId {
        let buffer = AudioBuffer::new(RATE, vec![vec![value; 48_000], vec![value; 48_000]]);
        let params = ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(48_000, start, RATE as f32)
        };
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: RATE,
            params,
        };
        project.add_audio_track("t", None, clip)
    }

    fn playing_transport() -> Transport {
        let mut transport = Transport::new(
            TempoMap::new(f64::from(RATE), 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, 3_840.0).unwrap(),
            false,
        );
        transport.play();
        transport
    }

    /// Run the graph with a transport for `frames` frames. Give the left output.
    fn run(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> Vec<f32> {
        run_with(graph, transport, frames, None)
    }

    /// Run the graph in blocks of [`MAX_BLOCK`] frames, with or without a worker pool.
    fn run_with(
        graph: &mut RenderGraph,
        transport: &mut Transport,
        frames: usize,
        pool: Option<&WorkerPool>,
    ) -> Vec<f32> {
        let (mut midi_out, _midi_rx) = rtrb::RingBuffer::new(16);
        let mut out = Vec::with_capacity(frames);
        while out.len() < frames {
            let count = (frames - out.len()).min(MAX_BLOCK);
            let transports: Vec<TransportFrame> = (0..count)
                .map(|_| {
                    let frame = TransportFrame {
                        playing: transport.is_playing(),
                        position: transport.position(),
                        generation: transport.generation(),
                        samples_per_tick: transport.samples_per_tick(),
                        loop_start: transport.active_loop_start(),
                        read_ahead: 0.0,
                        tempo_generation: transport.tempo_generation(),
                    };
                    transport.step();
                    frame
                })
                .collect();
            let times = vec![0; count];
            let input = BlockInput {
                audio_in: &[],
                audio_channels: 0,
                transports: &transports,
                times: &times,
                grid: None,
                bar_origin: 0.0,
                signature: transport.signature(),
                midi_in: &[],
                clock: &[],
                clock_ports: 0,
                frame_offset: 0,
                count_in: None,
                next_tempo: None,
            };
            let mut mix = vec![(0.0, 0.0); count];
            graph.process_block(&input, &mut mix, &mut midi_out, pool);
            out.extend(mix.iter().map(|frame| frame.0));
        }
        out
    }

    /// Run the graph with a cable from the output to input channel 0 with a
    /// delay of `delay` frames, in blocks of `block` frames. Give the frames.
    fn run_loopback(
        graph: &mut RenderGraph,
        transport: &mut Transport,
        frames: usize,
        block: usize,
        delay: usize,
    ) -> Vec<f32> {
        let (mut midi_out, _midi_rx) = rtrb::RingBuffer::new(16);
        let mut out: Vec<f32> = Vec::with_capacity(frames);
        while out.len() < frames {
            let count = block.min(frames - out.len());
            let start = out.len();
            // The input of frame n is the output of frame n - delay: one channel.
            let audio_in: Vec<f32> = (start..start + count)
                .map(|n| n.checked_sub(delay).map_or(0.0, |m| out[m]))
                .collect();
            let transports: Vec<TransportFrame> = (0..count)
                .map(|_| {
                    let frame = TransportFrame {
                        playing: transport.is_playing(),
                        position: transport.position(),
                        generation: transport.generation(),
                        samples_per_tick: transport.samples_per_tick(),
                        loop_start: transport.active_loop_start(),
                        read_ahead: 0.0,
                        tempo_generation: transport.tempo_generation(),
                    };
                    transport.step();
                    frame
                })
                .collect();
            let times = vec![0; count];
            let input = BlockInput {
                audio_in: &audio_in,
                audio_channels: 1,
                transports: &transports,
                times: &times,
                grid: None,
                bar_origin: 0.0,
                signature: transport.signature(),
                midi_in: &[],
                clock: &[],
                clock_ports: 0,
                frame_offset: 0,
                count_in: None,
                next_tempo: None,
            };
            let mut mix = vec![(0.0, 0.0); count];
            graph.process_block(&input, &mut mix, &mut midi_out, None);
            out.extend(mix.iter().map(|frame| frame.0));
        }
        out
    }

    #[test]
    fn the_measure_of_an_external_instrument_finds_the_delay_of_a_cable() {
        use sounder_dsp::external::{MEASURE, PARAMS, STEREO};
        for delay in [256, 1_000, 4_800] {
            let mut project = Project::new();
            let mut params = sounder_dsp::param::defaults(&PARAMS);
            params[STEREO] = 0.0;
            let track = project.add_midi_track(
                "hardware",
                Some(InstrumentModel {
                    kind: InstrumentKind::External,
                    params,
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
            let mut graph = compile(&project, RATE);
            let mut transport = playing_transport();
            run_loopback(&mut graph, &mut transport, 1_024, 128, delay);
            graph.set_instrument_param(track, MEASURE, 1.0);
            run_loopback(&mut graph, &mut transport, 12_000, 128, delay);
            let mut display = None;
            graph.take_instrument_meters(|id, meter| {
                if id == track {
                    display = Some(meter.display);
                }
            });
            let measured = display.unwrap() * RATE as f32 / 1000.0;
            // The click goes out at the block start after the change: the measure
            // is exact to one block.
            assert!(
                (measured - delay as f32).abs() <= 128.0,
                "delay {delay}: measured {measured} frames"
            );
        }
    }

    fn last(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> f32 {
        run(graph, transport, frames).pop().unwrap()
    }

    #[test]
    fn tracks_sum_into_master() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.25, 0.0);
        add_constant_track(&mut project, 0.125, 0.0);
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.375).abs() < 1e-6);
    }

    #[test]
    fn clips_of_one_track_play_at_their_positions() {
        // Two clips on one track: 0.25 from tick 0, 0.5 from tick 2000 (sample 50000).
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.25, 0.0);
        let buffer = AudioBuffer::new(RATE, vec![vec![0.5; 48_000], vec![0.5; 48_000]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: RATE,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(48_000, 2_000.0, RATE as f32)
            },
        };
        let content = TimelineContent::Audio(sounder_model::AudioTimelineClip::new(clip));
        project.add_clip(track, "b", None, content).unwrap();
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 60_000);
        assert!((out[1_000] - 0.25).abs() < 1e-6);
        assert!(out[49_000].abs() < 1e-6);
        assert!((out[55_000] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn master_volume_applies_to_sum() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.5, 0.0);
        project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.5;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn pre_fader_send_ignores_volume_and_mute() {
        // A muted track at volume 0.5: only the pre-fader send reaches the return.
        for (pre_fader, expected) in [(false, 0.0), (true, 0.25)] {
            let mut project = Project::new();
            let track = add_constant_track(&mut project, 0.5, 0.0);
            let ret = project.add_return("A");
            project.set_send(track, ret, 0.5, pre_fader);
            project
                .channel_mut(ChannelTarget::Track(track))
                .unwrap()
                .volume = 0.5;
            let mut graph = compile(&project, RATE);
            graph.set_channel(ChannelTarget::Track(track), ChannelParam::Mute(true));
            let out = last(&mut graph, &mut playing_transport(), 2_000);
            assert!(
                (out - expected).abs() < 1e-6,
                "pre_fader {pre_fader}: {out}"
            );
        }
    }

    #[test]
    fn send_adds_return_to_master() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.25, 0.0);
        let ret = project.add_return("A");
        project.set_send(track, ret, 1.0, false);
        let mut graph = compile(&project, RATE);
        // Dry 0.25 plus the return 0.25.
        assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn solo_silences_other_tracks_but_not_returns() {
        let mut project = Project::new();
        let a = add_constant_track(&mut project, 0.25, 0.0);
        let b = add_constant_track(&mut project, 0.125, 0.0);
        let ret = project.add_return("A");
        project.set_send(a, ret, 1.0, false);
        let mut graph = compile(&project, RATE);
        graph.set_channel(ChannelTarget::Track(b), ChannelParam::Solo(true));
        // Track a is silent (no solo), so its post-fader send is silent too.
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.125).abs() < 1e-6);
    }

    #[test]
    fn a_solo_safe_return_plays_while_another_return_is_soloed() {
        let mut project = Project::new();
        let a = add_constant_track(&mut project, 0.25, 0.0);
        let b = add_constant_track(&mut project, 0.125, 0.0);
        for track in [a, b] {
            project
                .channel_mut(ChannelTarget::Track(track))
                .unwrap()
                .volume = 0.0;
        }
        let first = project.add_return("A");
        let second = project.add_return("B");
        project.set_send(a, first, 1.0, true);
        project.set_send(b, second, 1.0, true);
        let mut graph = compile(&project, RATE);
        graph.set_channel(ChannelTarget::Return(first), ChannelParam::Solo(true));
        // Return B is silent: return A has the solo.
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.25).abs() < 1e-6);
        project
            .channel_mut(ChannelTarget::Return(second))
            .unwrap()
            .solo_safe = true;
        project
            .channel_mut(ChannelTarget::Return(first))
            .unwrap()
            .solo = true;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.375).abs() < 1e-6);
    }

    /// D84: a convolution reverb keeps its state over a swap, but it is no
    /// plugin: its track runs on the worker threads too.
    #[test]
    fn a_track_with_a_convolution_reverb_is_not_audio_thread_only() {
        use sounder_model::DeviceKind;
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.25, 0.0);
        let params = sounder_dsp::param::defaults(&sounder_dsp::effects::convolution::PARAMS);
        project
            .add_device(ChannelTarget::Track(track), DeviceKind::Convolution, params)
            .unwrap();
        let graph = compile(&project, RATE);
        assert!(!graph.tracks[0].audio_thread_only);
    }

    /// Add a compressor with a lookahead of `frames` frames that does not compress.
    fn add_lookahead(project: &mut Project, target: ChannelTarget, frames: u32) -> DeviceId {
        use sounder_dsp::effects::compressor;
        use sounder_model::DeviceKind;

        let mut params = sounder_dsp::param::defaults(&compressor::PARAMS);
        params[compressor::THRESHOLD] = 0.0;
        params[compressor::LOOKAHEAD] = frames as f32 / RATE as f32;
        project
            .add_device(target, DeviceKind::Compressor, params)
            .unwrap()
    }

    #[test]
    fn latency_compensation_aligns_tracks_with_transport() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.25, 960.0); // sample 24000
        let slow = add_constant_track(&mut project, 0.125, 960.0);
        add_lookahead(&mut project, ChannelTarget::Track(slow), 96);
        let mut graph = compile(&project, RATE);
        assert_eq!(graph.latency(), 96);
        let out = run(&mut graph, &mut playing_transport(), 25_000);
        assert_eq!(out[23_999], 0.0);
        assert!(
            (out[24_000] - 0.375).abs() < 1e-6,
            "both tracks start in time"
        );
    }

    #[test]
    fn group_sums_members_through_its_channel() {
        let mut project = Project::new();
        let a = add_constant_track(&mut project, 0.1, 0.0);
        let b = add_constant_track(&mut project, 0.2, 0.0);
        let group = project.add_group("Group", 0, &[a, b]);
        project
            .channel_mut(ChannelTarget::Track(group))
            .unwrap()
            .volume = 0.5;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.15).abs() < 1e-6);
        // Solo of a member keeps its group and silences the other member.
        graph.set_channel(ChannelTarget::Track(a), ChannelParam::Solo(true));
        assert!((last(&mut graph, &mut playing_transport(), 4_000) - 0.05).abs() < 1e-6);
        graph.set_channel(ChannelTarget::Track(a), ChannelParam::Solo(false));
        graph.set_channel(ChannelTarget::Track(group), ChannelParam::Mute(true));
        assert_eq!(last(&mut graph, &mut playing_transport(), 4_000), 0.0);
    }

    #[test]
    fn group_with_latency_stays_in_time() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.25, 960.0); // sample 24000
        let member = add_constant_track(&mut project, 0.125, 960.0);
        let slow = add_constant_track(&mut project, 0.0625, 960.0);
        add_lookahead(&mut project, ChannelTarget::Track(slow), 40);
        let group = project.add_group("Group", 0, &[member, slow]);
        add_lookahead(&mut project, ChannelTarget::Track(group), 96);
        let mut graph = compile(&project, RATE);
        assert_eq!(graph.latency(), 136);
        let out = run(&mut graph, &mut playing_transport(), 25_000);
        assert_eq!(out[23_999], 0.0);
        assert!((out[24_000] - 0.4375).abs() < 1e-6, "{}", out[24_000]);
    }

    #[test]
    fn sidechain_opens_a_gate() {
        use sounder_model::{DeviceKind, Sidechain, Tap};
        for (source_level, expected) in [(0.0, 0.0), (0.3, 0.8)] {
            let mut project = Project::new();
            let pad = add_constant_track(&mut project, 0.5, 0.0);
            let source = add_constant_track(&mut project, source_level, 0.0);
            let params = sounder_dsp::param::defaults(&sounder_dsp::effects::gate::PARAMS);
            let gate = project
                .add_device(ChannelTarget::Track(pad), DeviceKind::Gate, params)
                .unwrap();
            let sidechain = Sidechain {
                track: source,
                tap: Tap::PostMixer,
            };
            project.set_sidechain(gate, Some(sidechain)).unwrap();
            let mut graph = compile(&project, RATE);
            let out = last(&mut graph, &mut playing_transport(), 10_000);
            assert!((out - expected).abs() < 1e-3, "{source_level}: {out}");
        }
    }

    #[test]
    fn sidechain_reaches_a_gate_in_a_rack() {
        use sounder_model::{AudioInput, DeviceKind, Sidechain, Tap};
        for (source_level, expected) in [(0.0, 0.0), (0.3, 0.8)] {
            let mut project = Project::new();
            let pad = add_constant_track(&mut project, 0.5, 0.0);
            let source = add_constant_track(&mut project, source_level, 0.0);
            let params = sounder_dsp::param::defaults(&sounder_dsp::effects::gate::PARAMS);
            let gate = project
                .add_device(ChannelTarget::Track(pad), DeviceKind::Gate, params)
                .unwrap();
            let rack_params = sounder_dsp::param::defaults(crate::rack::rack_params());
            project
                .group_device(gate, DeviceKind::AudioRack, rack_params)
                .unwrap();
            let sidechain = Sidechain {
                track: source,
                tap: Tap::PostMixer,
            };
            project.set_sidechain(gate, Some(sidechain)).unwrap();
            let mut graph = compile(&project, RATE);
            let out = last(&mut graph, &mut playing_transport(), 10_000);
            assert!((out - expected).abs() < 1e-3, "{source_level}: {out}");

            // The side-chain in the rack counts for the cycle check.
            let input = AudioInput {
                track: pad,
                tap: Tap::PostMixer,
            };
            let err = project.set_audio_input(source, Some(input)).unwrap_err();
            assert!(err.contains("cycle"), "{err}");
        }
    }

    #[test]
    fn sidechain_reaches_a_gate_in_an_instrument_rack_chain() {
        use sounder_model::{
            DeviceKind, DeviceModel, InstrumentModel, RackChain, RackModel, Sidechain, Tap,
        };
        let mut project = Project::new();
        let source = add_constant_track(&mut project, 0.3, 0.0);
        let rack = RackModel {
            chains: vec![RackChain::new("Chain 1")],
            ..RackModel::default()
        };
        let instrument = InstrumentModel {
            kind: InstrumentKind::Rack,
            params: sounder_dsp::param::defaults(crate::rack::rack_params()),
            samples: Vec::new(),
            plugin: None,
            rack: Some(Box::new(rack)),
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        };
        let keys = project.add_midi_track("Keys", Some(instrument));
        let gate = project
            .insert_device_model(
                sounder_model::ChainRef::InstrumentRack(keys, 0),
                None,
                DeviceModel {
                    old_ranges: false,
                    modulation: Vec::new(),
                    modulator: None,
                    id: sounder_model::DeviceId(0),
                    kind: DeviceKind::Gate,
                    params: sounder_dsp::param::defaults(&sounder_dsp::effects::gate::PARAMS),
                    bypass: false,
                    plugin: None,
                    rack: None,
                    sidechain: None,
                    impulse: None,
                    patch: None,
                },
            )
            .unwrap();
        let sidechain = Sidechain {
            track: source,
            tap: Tap::PostMixer,
        };
        project.set_sidechain(gate, Some(sidechain)).unwrap();
        let mut graph = compile(&project, RATE);
        let index = project.track_index(keys).unwrap();
        let rack = graph.tracks[index]
            .instrument
            .as_mut()
            .and_then(rack_of)
            .unwrap();
        assert!(rack.chain_devices().any(DeviceChain::has_side_inputs));
        // The block runs with the side input and does not allocate.
        last(&mut graph, &mut playing_transport(), 2_000);
    }

    #[test]
    fn audio_input_plays_the_source_while_monitored() {
        use sounder_model::{AudioInput, Monitor, Tap};
        let mut project = Project::new();
        let source = add_constant_track(&mut project, 0.25, 0.0);
        let resample = project.add_track("Resample");
        let input = AudioInput {
            track: source,
            tap: Tap::PostMixer,
        };
        project.set_audio_input(resample, Some(input)).unwrap();
        let mut graph = compile(&project, RATE);
        // Monitor "Auto" plays the input only when the track is armed.
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.25).abs() < 1e-6);
        project.track_mut(resample).unwrap().monitor = Monitor::In;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn crossfader_fades_assigned_tracks() {
        use sounder_model::Crossfade;
        let mut project = Project::new();
        let a = add_constant_track(&mut project, 0.25, 0.0);
        add_constant_track(&mut project, 0.125, 0.0);
        project.track_mut(a).unwrap().routing.crossfade = Crossfade::A;
        let mut graph = compile(&project, RATE);
        assert!((last(&mut graph, &mut playing_transport(), 2_000) - 0.375).abs() < 1e-6);
        graph.set_crossfader(1.0);
        let out = last(&mut graph, &mut playing_transport(), 4_000);
        assert!((out - 0.125).abs() < 1e-6, "{out}");
    }

    #[test]
    fn cycle_is_rejected() {
        let mut project = Project::new();
        let a = project.add_track("A");
        let group = project.add_group("G", 0, &[a]);
        let err = project.set_output(group, Some(a)).unwrap_err();
        assert!(err.contains("cycle"), "{err}");
        assert_eq!(project.track(group).unwrap().routing.output, None);
    }

    #[test]
    fn return_and_master_latency_stay_in_time() {
        // A dry track, and a send into a return with a lookahead, and a master lookahead:
        // the dry signal and the return signal start at the same sample, in time with the transport.
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.25, 960.0);
        let ret = project.add_return("A");
        project.set_send(track, ret, 1.0, false);
        add_lookahead(&mut project, ChannelTarget::Return(ret), 48);
        add_lookahead(&mut project, ChannelTarget::Master, 24);
        let mut graph = compile(&project, RATE);
        assert_eq!(graph.latency(), 72);
        let out = run(&mut graph, &mut playing_transport(), 25_000);
        assert_eq!(out[23_999], 0.0);
        assert!((out[24_000] - 0.5).abs() < 1e-6, "{}", out[24_000]);
    }

    #[test]
    fn device_commands_reach_chains() {
        use sounder_dsp::effects::utility;
        use sounder_model::DeviceKind;

        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        let mut params = sounder_dsp::param::defaults(&utility::PARAMS);
        params[utility::GAIN] = -6.0206;
        let device = project
            .add_device(ChannelTarget::Track(track), DeviceKind::Utility, params)
            .unwrap();
        let mut graph = compile(&project, RATE);
        let mut transport = playing_transport();
        assert!((last(&mut graph, &mut transport, 2_000) - 0.25).abs() < 1e-3);
        assert!(graph.has_device(device));
        assert!(graph.set_device_param(device, utility::GAIN, 0.0));
        assert!((last(&mut graph, &mut transport, 2_000) - 0.5).abs() < 1e-3);
        assert!(graph.set_device_bypass(device, true));
        assert!(!graph.set_device_bypass(DeviceId(99), true));
    }

    #[test]
    fn clip_with_other_sample_rate_is_silent() {
        let mut project = Project::new();
        add_constant_track(&mut project, 0.5, 0.0);
        let mut graph = compile(&project, 44_100);
        assert_eq!(last(&mut graph, &mut playing_transport(), 1_000), 0.0);
    }

    #[test]
    fn swap_keeps_playing_without_restart() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        let mut transport = playing_transport();
        let mut old = compile(&project, RATE);
        run(&mut old, &mut transport, 1_000);

        // A structural change: a new return track. The clip continues at full level.
        project.add_return("A");
        let mut new = compile(&project, RATE);
        new.take_state_from(&mut old);
        let out = run(&mut new, &mut transport, 100);
        assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
        assert_eq!(new.return_count(), 1);
        assert!(new.set_send(track, project.returns()[0].id, 0.5, false));
    }

    #[test]
    fn meters_report_each_channel() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.add_return("A");
        let mut graph = compile(&project, RATE);
        run(&mut graph, &mut playing_transport(), 1_000);
        let mut reports = Vec::new();
        graph.take_meters(|target, levels| reports.push((target, levels)));
        assert_eq!(reports.len(), 3);
        assert_eq!(reports[0].0, ChannelTarget::Track(track));
        assert!((reports[0].1.peak[0] - 0.5).abs() < 1e-6);
        assert_eq!(reports[2].0, ChannelTarget::Master);
    }

    #[test]
    fn missing_targets_are_rejected() {
        let mut graph = RenderGraph::empty(RATE);
        assert!(!graph.set_channel(ChannelTarget::Track(TrackId(1)), ChannelParam::Mute(true)));
        assert!(!graph.set_send(TrackId(1), ReturnId(1), 1.0, false));
        assert!(graph.set_channel(ChannelTarget::Master, ChannelParam::Volume(0.5)));
    }

    fn envelope(points: &[(f64, f32)]) -> sounder_model::Envelope {
        sounder_model::Envelope::new(
            points
                .iter()
                .map(|&(tick, value)| sounder_model::AutomationPoint::new(tick, value))
                .collect(),
        )
    }

    fn lane(
        target: sounder_model::AutomationTarget,
        points: &[(f64, f32)],
    ) -> sounder_model::AutomationLane {
        sounder_model::AutomationLane {
            target,
            envelope: envelope(points),
            overridden: false,
        }
    }

    #[test]
    fn volume_lane_fades_track() {
        // At 120 BPM, one tick is 25 samples: tick 960 is sample 24000.
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.track_mut(track).unwrap().automation = vec![lane(
            sounder_model::AutomationTarget::Volume,
            &[(0.0, 1.0), (1_920.0, 0.0)],
        )];
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 47_000);
        assert!((out[24_000] - 0.25).abs() < 0.002, "{}", out[24_000]);
        assert!((out[36_000] - 0.125).abs() < 0.002, "{}", out[36_000]);
        assert!(out[46_999] < 0.02);
    }

    #[test]
    fn overridden_lane_does_not_play_and_swap_gives_value_back() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.track_mut(track).unwrap().automation =
            vec![lane(sounder_model::AutomationTarget::Volume, &[(0.0, 0.0)])];
        let mut graph = compile(&project, RATE);
        let mut transport = playing_transport();
        assert!(last(&mut graph, &mut transport, 2_000).abs() < 1e-6);

        project.track_mut(track).unwrap().automation[0].overridden = true;
        let mut next = compile(&project, RATE);
        next.take_state_from(&mut graph);
        let out = run(&mut next, &mut transport, 2_000);
        assert!(out[0] < 0.01, "the release ramps from the automated value");
        assert!((out[1_999] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn mute_lane_switches_at_its_points() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.track_mut(track).unwrap().automation = vec![lane(
            sounder_model::AutomationTarget::Mute,
            &[(0.0, 0.0), (400.0, 1.0)],
        )];
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 12_000);
        assert!((out[9_000] - 0.5).abs() < 1e-6);
        assert_eq!(out[11_000], 0.0, "muted from sample 10000");
    }

    #[test]
    fn device_lane_sets_parameter() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        let device = project
            .add_device(
                ChannelTarget::Track(track),
                sounder_model::DeviceKind::Utility,
                sounder_dsp::param::defaults(&sounder_dsp::effects::utility::PARAMS),
            )
            .unwrap();
        project.track_mut(track).unwrap().automation = vec![lane(
            sounder_model::AutomationTarget::Device(device, sounder_dsp::effects::utility::GAIN),
            &[(0.0, -6.0206)],
        )];
        let mut graph = compile(&project, RATE);
        let out = last(&mut graph, &mut playing_transport(), 10_000);
        assert!((out - 0.25).abs() < 1e-3, "{out}");
    }

    #[test]
    fn clip_envelope_plays_with_slot_and_replaces_arrangement_lane() {
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 0.0);
        project.add_scene("A");
        let buffer = AudioBuffer::new(RATE, vec![vec![0.5; 48_000], vec![0.5; 48_000]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: RATE,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                looped: true,
                ..ClipParams::full(48_000, 0.0, RATE as f32)
            },
        };
        let mut slot =
            sounder_model::SlotModel::new("s", None, sounder_model::SlotClip::Audio(clip.into()));
        // The clip is 1920 ticks long: the envelope repeats with it.
        slot.envelopes = vec![lane(
            sounder_model::AutomationTarget::Volume,
            &[(0.0, 0.0), (1_920.0, 1.0)],
        )];
        project.set_slot(track, 0, Some(slot)).unwrap();
        project.track_mut(track).unwrap().automation = vec![lane(
            sounder_model::AutomationTarget::Volume,
            &[(0.0, 0.25)],
        )];
        let mut graph = compile(&project, RATE);
        let mut transport = playing_transport();
        let out = run(&mut graph, &mut transport, 2_000);
        assert!(
            (out[1_999] - 0.125).abs() < 1e-3,
            "the arrangement lane plays"
        );

        graph.press_slot(track, 0, true);
        let out = run(&mut graph, &mut transport, 72_000);
        // Half of the clip after the launch: the clip envelope is at 0.5.
        assert!((out[24_000] - 0.25).abs() < 0.01, "{}", out[24_000]);
        // The envelope starts again with the second pass of the clip.
        assert!(out[48_100] < 0.01, "{}", out[48_100]);
    }

    #[test]
    fn timeline_clip_envelope_plays_with_the_clip_and_replaces_the_track_lane() {
        // A clip of 1 s (1920 ticks at 120 BPM) at tick 960, after a gap of 0.5 s.
        let mut project = Project::new();
        let track = add_constant_track(&mut project, 0.5, 960.0);
        project.track_mut(track).unwrap().automation = vec![lane(
            sounder_model::AutomationTarget::Volume,
            &[(0.0, 0.25)],
        )];
        let clip = project.track(track).unwrap().clips[0].id;
        project
            .change_clip(clip, |clip| {
                clip.envelopes = vec![lane(
                    sounder_model::AutomationTarget::Volume,
                    &[(0.0, 0.0), (1_920.0, 1.0)],
                )];
            })
            .unwrap();
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 96_000);
        // Half of the clip: the envelope is at 0.5 (gain 0.5 of 0.5).
        assert!((out[48_000] - 0.25).abs() < 0.01, "{}", out[48_000]);
        // Near the clip start the envelope is near 0.
        assert!(out[24_400] < 0.02, "{}", out[24_400]);
        // After the clip end the track lane is back: a second clip without
        // envelopes plays at the volume of the track lane.
        let buffer = AudioBuffer::new(RATE, vec![vec![0.5; 48_000], vec![0.5; 48_000]]);
        let second = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: RATE,
            params: ClipParams {
                fade_in: 0,
                fade_out: 0,
                ..ClipParams::full(48_000, 3_840.0, RATE as f32)
            },
        };
        project.add_clip(track, "second", None, TimelineContent::Audio(second.into()));
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 120_000);
        assert!(
            (out[110_000] - 0.125).abs() < 1e-3,
            "the track lane plays: {}",
            out[110_000]
        );
    }

    #[test]
    fn track_note_plays_instrument() {
        let mut project = Project::new();
        let instrument = sounder_model::InstrumentModel {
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
        };
        let track = project.add_midi_track("synth", Some(instrument));
        let mut graph = compile(&project, RATE);
        graph.track_note(track, 60, 100);
        let out = run(&mut graph, &mut playing_transport(), 4_000);
        assert!(out.iter().any(|s| s.abs() > 0.01));
    }

    #[test]
    fn a_graph_swap_moves_a_new_voice_route_into_the_running_synth() {
        use sounder_core::route::{Link, Node};
        let mut project = Project::new();
        let instrument = sounder_model::InstrumentModel {
            kind: InstrumentKind::Synth2,
            params: sounder_dsp::param::defaults(&sounder_dsp::synth2::PARAMS),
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
        };
        let track = project.add_midi_track("synth", Some(instrument));
        let mut transport = playing_transport();
        let mut old = compile(&project, RATE);
        old.track_note(track, 57, 100);
        run(&mut old, &mut transport, 4_800);
        // Oscillator 2 only: the note keeps playing through the swap with the new route.
        let route = &mut project
            .track_mut(track)
            .unwrap()
            .instrument
            .as_mut()
            .unwrap()
            .route;
        route.links = vec![Link::new(Node::Osc(1), Node::Out)];
        let mut new = compile(&project, RATE);
        new.take_state_from(&mut old);
        let out = run(&mut new, &mut transport, 4_800);
        let quiet = out[230..250].iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        let after = out[2_400..].iter().fold(0.0_f32, |p, s| p.max(s.abs()));
        assert!(
            quiet < 0.5 * after,
            "the voices fade around the swap: {quiet} {after}"
        );
        assert!(after > 0.01, "the note goes on: {after}");
        let node = new.track_mut(track).unwrap().instrument.as_mut().unwrap();
        let order = node
            .instrument
            .voice_route()
            .unwrap()
            .current()
            .schedule()
            .order();
        assert_eq!(order, vec![Node::Out]);
    }

    #[test]
    fn a_warped_sampler_sample_plays_its_render_at_the_same_pitch() {
        // The sample: 1 s of a 440 Hz sine. The render for the tempo: 0.5 s
        // of the same sine (the loop at twice its tempo).
        let sine = |frames: usize| {
            (0..frames)
                .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin() * 0.5)
                .collect::<Vec<f32>>()
        };
        let sample = |warp: bool| {
            let mut sample = sounder_model::SamplerSample::new(
                Arc::new(AudioBuffer::new(RATE, vec![sine(48_000)])),
                None,
            );
            if warp {
                let warp = sounder_model::SampleWarp {
                    tempo: 60.0,
                    mode: sounder_core::warp::WarpMode::Complex,
                };
                sample.warp = Some(warp);
                sample.render = Some(sounder_model::SampleRender {
                    tempo: 120.0,
                    warp,
                    buffer: Arc::new(AudioBuffer::new(RATE, vec![sine(24_000)])),
                });
            }
            sample
        };
        let sounding = |warp: bool| {
            let mut params = sounder_dsp::param::defaults(&sounder_dsp::sampler::PARAMS);
            params[sounder_dsp::sampler::SUSTAIN] = 1.0;
            let instrument = sounder_model::InstrumentModel {
                kind: InstrumentKind::Sampler,
                params,
                samples: vec![Some(sample(warp))],
                plugin: None,
                rack: None,
                pad_chains: Vec::new(),
                zones: Vec::new(),
                mods: Default::default(),
                waves: Default::default(),
                route: Default::default(),
                patch: None,
                compare: None,
            };
            let mut project = Project::new();
            let track = project.add_midi_track("sampler", Some(instrument));
            let mut graph = compile(&project, RATE);
            graph.track_note(track, 60, 127);
            let out = run(&mut graph, &mut playing_transport(), 60_000);
            let last = out.iter().rposition(|s| s.abs() > 0.01).unwrap_or(0);
            let rising = out[1_000..20_000]
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count();
            (last, rising)
        };
        let (plain_end, plain_rising) = sounding(false);
        let (warp_end, warp_rising) = sounding(true);
        assert!(plain_end > 46_000, "the sample plays 1 s: {plain_end}");
        assert!(
            (22_000..26_000).contains(&warp_end),
            "the render plays 0.5 s: {warp_end}"
        );
        assert_eq!(plain_rising, warp_rising, "the same pitch");
    }

    /// Notes of a clip bring their pitch, pan and decay changes to the drum
    /// machine: each hit of a ratchet, through MIDI effects and from another track.
    #[test]
    fn note_offsets_reach_the_drum_machine() {
        use sounder_core::midi::NoteOffsets;
        use sounder_model::{DeviceKind, Note, StepSettings};

        let settings = StepSettings::new(240.0);
        let hits = |offsets: NoteOffsets| {
            let step = sounder_model::Step {
                ratchet: 3,
                offsets,
                ..Default::default()
            };
            settings.write(&[], 36, 0, Some(step), 960.0)
        };
        let left_peak = |notes: Vec<Note>, effect: Option<DeviceKind>, routed: bool| {
            let mut project = Project::new();
            let instrument = sounder_model::InstrumentModel {
                kind: InstrumentKind::Drums,
                params: sounder_dsp::param::defaults(sounder_dsp::drums::params()),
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
            };
            let drums = project.add_midi_track("drums", Some(instrument));
            let mut source = drums;
            if routed {
                source = project.add_midi_track("notes", None);
                project.set_midi_input_track(drums, Some(source)).unwrap();
            }
            if let Some(kind) = effect {
                let defaults =
                    sounder_dsp::param::defaults(crate::midi_effect_params(kind).unwrap());
                project
                    .add_device(ChannelTarget::Track(source), kind, defaults)
                    .unwrap();
            }
            let clip = Arc::new(sounder_model::MidiClip::new(notes, 960.0, false));
            let id = project.new_clip_id();
            let clip = sounder_model::TimelineClip {
                color: None,
                id,
                name: "beat".into(),
                file: None,
                content: TimelineContent::Midi(sounder_model::MidiArrangementClip {
                    clip,
                    start: 0.0,
                    length: 960.0,
                    offset: 0.0,
                }),
                envelopes: Vec::new(),
            };
            assert!(project.insert_clip(source, clip));
            let mut graph = compile(&project, RATE);
            let out = run(&mut graph, &mut playing_transport(), 6_000);
            out.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
        };
        let pan = |pan: i8| NoteOffsets {
            pan,
            ..Default::default()
        };
        for (effect, routed) in [
            (None, false),
            (Some(DeviceKind::Velocity), false),
            (Some(DeviceKind::NoteLength), false),
            (Some(DeviceKind::Velocity), true),
        ] {
            // The left channel: hard right is silent, hard left is 3 dB louder than the center.
            let [left, center, right] =
                [-100, 0, 100].map(|p| left_peak(hits(pan(p)), effect, routed));
            assert!(right < 1e-6, "{effect:?} {routed}: {right}");
            assert!(
                (left / center - 2.0_f32.sqrt()).abs() < 1e-3,
                "{left} {center}"
            );
        }
    }

    /// A project with a drum machine track that has the default values and `changes`.
    fn drum_project(changes: &[(usize, f32)]) -> (Project, TrackId) {
        let mut project = Project::new();
        let mut params = sounder_dsp::param::defaults(sounder_dsp::drums::params());
        for &(index, value) in changes {
            params[index] = value;
        }
        let instrument = sounder_model::InstrumentModel {
            kind: InstrumentKind::Drums,
            params,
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
        };
        let track = project.add_midi_track("drums", Some(instrument));
        (project, track)
    }

    fn loudest(out: &[f32]) -> f32 {
        out.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
    }

    /// D-3: a note of the keys follows the mute of its pad, a click on the pad
    /// does not, also when it repeats and through a MIDI effect.
    #[test]
    fn a_pad_click_plays_a_muted_pad_and_the_keys_do_not() {
        use sounder_dsp::drums::{FIRST_NOTE, mute_param, solo_param};
        for (param, effect) in [(mute_param(0), false), (solo_param(3), true)] {
            let (mut project, track) = drum_project(&[(param, 1.0)]);
            if effect {
                let kind = sounder_model::DeviceKind::Velocity;
                let values = sounder_dsp::param::defaults(crate::midi_effect_params(kind).unwrap());
                project
                    .add_device(ChannelTarget::Track(track), kind, values)
                    .unwrap();
            }
            let mut graph = compile(&project, RATE);
            let mut transport = playing_transport();
            graph.track_note(track, FIRST_NOTE, 127);
            assert_eq!(loudest(&run(&mut graph, &mut transport, 4_000)), 0.0);
            graph.track_note(track, FIRST_NOTE, 0);
            // Six thousand frames are a sixteenth note at 120 BPM.
            graph.set_note_repeat(track, 240.0);
            graph.pad_note(track, FIRST_NOTE, 127);
            assert!(loudest(&run(&mut graph, &mut transport, 4_000)) > 0.05);
            run(&mut graph, &mut transport, 60_000);
            assert!(
                loudest(&run(&mut graph, &mut transport, 6_000)) > 0.05,
                "the repeats sound too"
            );
            // The tag ends with the click: the next key press is silent.
            graph.pad_note(track, FIRST_NOTE, 0);
            run(&mut graph, &mut transport, 48_000);
            graph.track_note(track, FIRST_NOTE, 127);
            assert_eq!(loudest(&run(&mut graph, &mut transport, 12_000)), 0.0);
        }
    }

    /// D-4: a lane of the pad mute stops the hits of its range. Then the pad
    /// has the value of the model again.
    #[test]
    fn automation_mutes_a_drum_pad() {
        use sounder_dsp::drums::{FIRST_NOTE, mute_param};
        let (mut project, track) = drum_project(&[]);
        let notes = (0..4)
            .map(|beat| sounder_model::Note::new(f64::from(beat) * 960.0, 240.0, FIRST_NOTE, 127))
            .collect();
        let clip = Arc::new(sounder_model::MidiClip::new(notes, 3_840.0, false));
        let id = project.new_clip_id();
        let clip = sounder_model::TimelineClip {
            color: None,
            id,
            name: "beat".into(),
            file: None,
            content: TimelineContent::Midi(sounder_model::MidiArrangementClip {
                clip,
                start: 0.0,
                length: 3_840.0,
                offset: 0.0,
            }),
            envelopes: Vec::new(),
        };
        assert!(project.insert_clip(track, clip));
        let mut lane = sounder_model::AutomationLane::new(
            sounder_model::AutomationTarget::Instrument(mute_param(0)),
        );
        for (tick, value) in [(0.0, 0.0), (900.0, 1.0), (2_800.0, 0.0)] {
            lane.envelope
                .insert(sounder_model::AutomationPoint::new(tick, value));
        }
        project.track_mut(track).unwrap().automation = vec![lane];
        let mut graph = compile(&project, RATE);
        let out = run(&mut graph, &mut playing_transport(), 96_000);
        let beats: Vec<bool> = out
            .chunks(24_000)
            .map(|beat| loudest(&beat[..6_000]) > 0.05)
            .collect();
        assert_eq!(beats, [true, false, false, true]);
    }

    #[test]
    fn drum_pad_chain_plays_through_track() {
        use sounder_dsp::drums::{self, OUTPUT, pad_param};
        use sounder_dsp::effects::utility;

        let mut project = Project::new();
        let mut params = sounder_dsp::param::defaults(drums::params());
        params[pad_param(0, OUTPUT)] = 1.0;
        let mut gain = sounder_dsp::param::defaults(&utility::PARAMS);
        gain[utility::GAIN] = -36.0;
        let instrument = sounder_model::InstrumentModel {
            kind: InstrumentKind::Drums,
            params,
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: vec![vec![sounder_model::DeviceModel {
                old_ranges: false,
                modulation: Vec::new(),
                modulator: None,
                sidechain: None,
                id: DeviceId(1),
                kind: sounder_model::DeviceKind::Utility,
                params: gain,
                bypass: false,
                plugin: None,
                rack: None,
                impulse: None,
                patch: None,
            }]],
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        };
        let track = project.add_midi_track("drums", Some(instrument));
        let peak = |project: &Project, note: u8| {
            let mut graph = compile(project, RATE);
            graph.track_note(track, note, 127);
            let out = run(&mut graph, &mut playing_transport(), 4_000);
            out.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
        };
        // Pad 1 (the kick) goes through its chain at -36 dB. Pad 3 (the snare) does not.
        let kick = peak(&project, drums::FIRST_NOTE);
        let snare = peak(&project, drums::FIRST_NOTE + 2);
        assert!(kick > 0.0 && kick < 0.02, "{kick}");
        assert!(snare > 0.05, "{snare}");
        // The pad chain output goes through the track channel: the mute stops it.
        project
            .channel_mut(ChannelTarget::Track(track))
            .expect("the track exists")
            .mute = true;
        assert!(peak(&project, drums::FIRST_NOTE) < 1e-6);
    }

    #[test]
    fn worker_pool_gives_same_output_as_one_thread() {
        let mut project = Project::new();
        let fx = project.add_return("FX");
        for index in 0..12 {
            let track = add_constant_track(&mut project, 0.01 * (index + 1) as f32, 0.0);
            project.set_send(track, fx, 0.3, index % 2 == 0);
            add_lookahead(&mut project, ChannelTarget::Track(track), 16 * (index % 3));
        }
        let pool = WorkerPool::new(3).unwrap();
        let mut single = compile(&project, RATE);
        let mut multi = compile(&project, RATE);
        let mut transport_a = playing_transport();
        let mut transport_b = playing_transport();
        let a = run_with(&mut single, &mut transport_a, 5_000, None);
        let b = run_with(&mut multi, &mut transport_b, 5_000, Some(&pool));
        assert_eq!(a, b);
        assert!(a.iter().any(|&sample| sample != 0.0));
    }
}
