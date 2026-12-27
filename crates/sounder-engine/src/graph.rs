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
//! other in this step, so a [`WorkerPool`](crate::workers::WorkerPool) can process them at the same
//! time. Then the graph sums the sends in the track order, and the return tracks
//! process the block, in an export also with the pool ([`returns`]). The sums into the master
//! are in the order of the tracks and the return tracks. Thus the result does not
//! depend on the number of threads. A track or a return track with a plugin always runs on the
//! audio thread, because the host does not tell plugins about worker threads.
//!
//! Automation: each track has its arrangement lanes and the clip envelopes of
//! its slots. The graph reads them every [`AUTOMATION_STEP`](crate::automation::AUTOMATION_STEP) frames at the
//! position of the clip players (see [`crate::automation`]). The arrangement
//! lanes run while the track plays its arrangement. The clip envelopes of a
//! slot run while its clip plays.

use std::sync::Arc;

use sounder_core::time::{TempoChange, TempoTimeline};
use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::{ClipId, Crossfade, Monitor, Project, ReturnId, TrackId};

use crate::automation::LaneNode;
use crate::clip::ClipPlayer;
use crate::devices::DeviceChain;
use crate::level::Level;
use crate::midi::NoteBuffer;
use crate::midi_fx::MidiChain;
use crate::midi_player::MidiPlayer;
use crate::mixer::ChannelStrip;
use crate::modulation::ModNode;
use crate::scenes::SceneNode;
use crate::session::{SessionLane, Source};
use instrument::InstrumentNode;
use reports::TrackReports;
use track_buffers::{Buffers, PartState};
use track_channel::{Delays, SendNode};
use track_lanes::TrackLanes;
use track_midi::{MidiInput, MidiOutput};
use track_wires::Wires;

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
mod track_buffers;
mod track_channel;
mod track_lanes;
mod track_midi;
mod track_sleep;
mod track_source;
mod track_wires;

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
    /// When the track plays the MIDI input.
    monitor: Monitor,
    /// The MIDI that the track gets.
    midi_in: MidiInput,
    /// The MIDI that the track gives.
    midi_out: MidiOutput,
    /// The MIDI effects before the instrument.
    midi_fx: MidiChain,
    /// The MIDI events of the current frame.
    notes: NoteBuffer,
    session: SessionLane,
    /// The automation lanes and the modulators.
    lanes: TrackLanes,
    devices: DeviceChain,
    strip: ChannelStrip,
    sends: Vec<SendNode>,
    /// The part of the block that the track makes now.
    part: PartState,
    /// The measured values for the window.
    reports: TrackReports,
    /// The notes that the instrument holds now: bit `n` is pitch `n`.
    held_notes: u128,
    /// The notes that play and that nothing else ends after a change of the graph.
    lost_notes: u128,
    /// The transport generation of the last transport report to the devices.
    transport_generation: u64,
    /// Tells if the track must run on the audio thread: it has a plugin
    /// that is not a built-in Sounder synth.
    audio_thread_only: bool,
    /// The connections to other tracks and to the input device.
    wires: Wires,
    /// The signals of the block.
    buffers: Buffers,
    /// The delays of the latency compensation.
    delays: Delays,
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
    /// The frames since the device chain last gave a sound (see [`run_or_sleep`](process::run_or_sleep)).
    quiet_frames: usize,
}

/// The compiled mix. The engine processes it one frame at a time.
pub struct RenderGraph {
    sample_rate: u32,
    tracks: Vec<TrackNode>,
    returns: Vec<ReturnNode>,
    master_devices: DeviceChain,
    /// The frames since the master chain last gave a sound (see [`run_or_sleep`](process::run_or_sleep)).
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
