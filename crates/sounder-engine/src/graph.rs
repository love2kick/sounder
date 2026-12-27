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

use rtrb::Producer;
use sounder_core::midi::{MidiEvent, NoteOffsets};
use sounder_core::time::{TempoChange, TempoTimeline};
use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::{
    ClipId, Crossfade, ExternalInput, MidiInputRoute, MidiOutputRoute, Monitor, Project,
    RecordedEvent, ReturnId, Tap, TrackId,
};

use crate::automation::LaneNode;
use crate::clip::ClipPlayer;
use crate::devices::DeviceChain;
use crate::level::Level;
use crate::midi::{MidiMessage, NoteBuffer};
use crate::midi_fx::MidiChain;
use crate::midi_player::MidiPlayer;
use crate::mixer::ChannelStrip;
use crate::modulation::ModNode;
use crate::note_repeat::NoteRepeat;
use crate::scenes::SceneNode;
use crate::session::{SessionLane, Source};
use instrument::InstrumentNode;
use live_input::LiveInput;
use track_channel::SendNode;
use track_lanes::ClipLanes;

mod block;
mod channel_lanes;
mod compile;
mod controls;
mod instrument;
mod live_input;
mod modulated;
mod process;
mod reports;
mod returns;
mod session_calls;
mod take_state;
mod track;
mod track_channel;
mod track_lanes;
mod track_midi;
mod track_sleep;
mod track_source;

pub(crate) use block::BlockInput;
pub use compile::{compile, compile_with};
pub(crate) use instrument::InstrumentMeter;
pub use live_input::KeysInput;

/// The largest number of frames in one graph block.
pub(crate) const MAX_BLOCK: usize = 256;

/// The number of MIDI output events of one track that one block can hold.
const TRACK_MIDI_OUT_CAPACITY: usize = 256;

/// The number of recorded MIDI events of one track that one block can hold.
const TRACK_RECORD_CAPACITY: usize = 256;

/// The length of a send level ramp in seconds.
const SEND_RAMP_SECONDS: f32 = 0.02;

/// Give the bit of a pitch in a note set: bit `n` is pitch `n` (0 to 127).
fn note_bit(pitch: u8) -> u128 {
    1 << (pitch & 0x7f)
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

impl RenderGraph {
    /// Make a graph without tracks and return tracks.
    pub fn empty(sample_rate: u32) -> Box<Self> {
        compile(&Project::new(), sample_rate)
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

    /// The changes of the tempo map.
    pub fn tempo_changes(&self) -> &[TempoChange] {
        &self.tempo_changes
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

    fn track_mut(&mut self, track: TrackId) -> Option<&mut TrackNode> {
        self.tracks.iter_mut().find(|t| t.id == track)
    }
}

#[cfg(test)]
mod tests;
