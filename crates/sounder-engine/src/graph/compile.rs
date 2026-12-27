//! The compiler from the project model to the render graph.

use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::{
    ChannelTarget, ClipId, InstrumentKind, Project, ReturnModel, Tap, TimelineContent, TrackModel,
};

use super::instrument::{InstrumentNode, instrument_node, rack_of};
use super::live_input::KeysInput;
use super::reports::TrackReports;
use super::track_buffers::{Buffers, PartState};
use super::track_channel::{Delays, SendNode};
use super::track_lanes::TrackLanes;
use super::track_midi::{MidiInput, MidiOutput};
use super::track_wires::Wires;
use super::{MAX_BLOCK, RenderGraph, ReturnNode, SEND_RAMP_SECONDS, TrackNode};
use crate::automation::{compile_channel_lanes, resolve_channel_mod};
use crate::clip::ClipPlayer;
use crate::devices::DeviceChain;
use crate::level::Level;
use crate::midi::NoteBuffer;
use crate::midi_fx::MidiChain;
use crate::midi_player::MidiPlayer;
use crate::mixer::ChannelStrip;
use crate::modulation::compile_mods;
use crate::plugins::{NoPlugins, PluginProvider};
use crate::routing::Routing;
use crate::scenes::SceneNode;
use crate::session::{SessionLane, Source};

/// Compile the project into a render graph for a sample rate in Hz.
///
/// Call this in the UI thread: it allocates. A clip with a different sample
/// rate does not play: its track is silent until the import for this rate is
/// ready.
pub fn compile(project: &Project, sample_rate: u32) -> Box<RenderGraph> {
    compile_with(project, sample_rate, &mut NoPlugins)
}

/// Make the players of the MIDI clips on the timeline of a track.
fn midi_players(track: &TrackModel) -> Vec<(ClipId, MidiPlayer)> {
    let mut players = Vec::new();
    for clip in &track.clips {
        if let TimelineContent::Midi(midi) = &clip.content {
            let player = MidiPlayer::new(midi.clip.played(), midi.start, midi.length)
                .with_offset(midi.offset);
            players.push((clip.id, player));
        }
    }
    players
}

/// The device chains and the instruments of a project.
struct Chains {
    /// The device chain of each track.
    tracks: Vec<DeviceChain>,
    /// The instrument of each track, or `None`.
    instruments: Vec<Option<InstrumentNode>>,
    /// The device chain of each return track.
    returns: Vec<DeviceChain>,
    master: DeviceChain,
}

impl Chains {
    fn new(project: &Project, sample_rate: u32, plugins: &mut dyn PluginProvider) -> Self {
        let tracks = project.tracks();
        Self {
            tracks: tracks
                .iter()
                .map(|t| DeviceChain::new(&t.devices, sample_rate, plugins))
                .collect(),
            instruments: tracks
                .iter()
                .map(|t| {
                    t.instrument
                        .as_ref()
                        .map(|model| instrument_node(t.id, model, sample_rate, plugins))
                })
                .collect(),
            returns: project
                .returns()
                .iter()
                .map(|r| DeviceChain::new(&r.devices, sample_rate, plugins))
                .collect(),
            master: DeviceChain::new(
                project.devices(ChannelTarget::Master).unwrap_or_default(),
                sample_rate,
                plugins,
            ),
        }
    }

    /// Give the latency of the instrument of each track.
    fn instrument_latencies(&self) -> Vec<u32> {
        self.instruments
            .iter()
            .map(|i| i.as_ref().map_or(0, |i| i.instrument.latency()))
            .collect()
    }

    /// Give the latency of the slowest return chain.
    fn return_latency(&self) -> u32 {
        let latencies = self.returns.iter().map(DeviceChain::latency);
        latencies.max().unwrap_or(0)
    }
}

/// What the nodes of a graph need of the project and of each other.
struct Plan<'a> {
    project: &'a Project,
    sample_rate: u32,
    routing: Routing,
    /// The MIDI source track of each track. A routing with a cycle has none.
    midi_sources: Vec<Option<usize>>,
    /// The latency of the slowest return chain.
    return_latency: u32,
    /// The length of a level ramp in frames.
    ramp: u32,
}

impl<'a> Plan<'a> {
    /// Make the plan. `instruments` are the instrument latencies of `chains`.
    fn new(project: &'a Project, sample_rate: u32, chains: &Chains, instruments: &[u32]) -> Self {
        let track_latencies: Vec<u32> = chains
            .tracks
            .iter()
            .zip(instruments)
            .map(|(chain, instrument)| chain.latency() + instrument)
            .collect();
        let midi_sources = project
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
        Self {
            project,
            sample_rate,
            routing: Routing::new(project, &track_latencies, sample_rate),
            midi_sources,
            return_latency: chains.return_latency(),
            ramp: SmoothedValue::ramp_samples_for(SEND_RAMP_SECONDS, sample_rate as f32),
        }
    }

    /// Make the players of the audio clips on the timeline of a track. A clip with another
    /// sample rate has none.
    fn clip_players(&self, track: &TrackModel) -> Vec<(ClipId, ClipPlayer)> {
        let mut players = Vec::new();
        for clip in &track.clips {
            if let TimelineContent::Audio(audio) = &clip.content {
                let model = audio.playback();
                if model.sample_rate == self.sample_rate {
                    let rate = self.sample_rate as f32;
                    let mut player = ClipPlayer::new(model.source, model.params, rate);
                    player.set_render_tempo(
                        audio.playback_tempo(),
                        audio.warp_mode == sounder_core::warp::WarpMode::RePitch,
                    );
                    players.push((clip.id, player));
                }
            }
        }
        players
    }

    /// Make a send to each return track. A send that the track does not have is silent.
    fn sends(&self, track: &TrackModel) -> Vec<SendNode> {
        let ramp = self.ramp;
        self.project
            .returns()
            .iter()
            .map(|ret| {
                let send = track.sends.iter().find(|s| s.target == ret.id);
                SendNode {
                    level: SmoothedValue::new(send.map_or(0.0, |s| s.level.max(0.0)), ramp),
                    pre_fader: send.is_some_and(|s| s.pre_fader),
                    auto: None,
                    ramp,
                }
            })
            .collect()
    }

    /// Give the number of separate outputs of an instrument: a drum machine has one for each
    /// return track.
    fn aux_count(&self, instrument: Option<&InstrumentNode>) -> usize {
        match instrument {
            Some(node) if node.kind == InstrumentKind::Drums => {
                let returns = self.project.returns().len();
                returns.min(sounder_dsp::drums::MAX_RETURNS)
            }
            _ => 0,
        }
    }

    /// Make the node of the track `index`.
    fn track(
        &self,
        index: usize,
        devices: DeviceChain,
        instrument: Option<InstrumentNode>,
    ) -> TrackNode {
        let track = &self.project.tracks()[index];
        let route = &self.routing.tracks[index];
        let rate = self.sample_rate as f32;
        let aux_count = self.aux_count(instrument.as_ref());
        let audio_thread_only = devices.needs_audio_thread()
            || instrument
                .as_ref()
                .is_some_and(|node| node.instrument.needs_audio_thread());
        let instrument_input = instrument
            .as_ref()
            .is_some_and(|node| node.instrument.takes_audio_input());
        let receives = !route.members.is_empty() || route.audio_input.is_some();
        let crossfade = track.routing.crossfade;
        TrackNode {
            id: track.id,
            players: self.clip_players(track),
            instrument,
            midi_players: midi_players(track),
            midi: track.is_midi(),
            armed: track.armed,
            monitor: track.monitor,
            midi_in: MidiInput::new(track, self.midi_sources[index]),
            midi_out: MidiOutput::new(
                track.midi_output.as_ref(),
                self.midi_sources.contains(&Some(index)),
            ),
            midi_fx: MidiChain::new(&track.devices, f64::from(self.sample_rate)),
            notes: NoteBuffer::default(),
            session: SessionLane::new(track, self.sample_rate),
            lanes: TrackLanes::new(track, self.project),
            devices,
            strip: ChannelStrip::new(&track.channel, rate),
            part: PartState::default(),
            sends: self.sends(track),
            reports: TrackReports::default(),
            held_notes: 0,
            lost_notes: 0,
            transport_generation: u64::MAX,
            audio_thread_only,
            wires: Wires::new(track, route, instrument_input),
            buffers: Buffers::new(
                self.project.returns().len(),
                aux_count,
                receives,
                Tap::ALL.map(|tap| self.routing.tap_used(index, tap)),
            ),
            delays: Delays::new(route, aux_count, self.return_latency, self.routing.master),
            crossfade,
            crossfade_gain: SmoothedValue::new(
                crossfade.gain(self.project.crossfader()),
                self.ramp,
            ),
            solo_keep: false,
            quiet_frames: 0,
            source_peak: 0.0,
        }
    }

    /// Make the play levels of the tracks, in play order.
    fn levels(&self, tracks: &[TrackNode]) -> Box<[Level]> {
        let routes = &self.routing.tracks;
        let level_count = routes.iter().map(|r| r.level + 1).max().unwrap_or(1);
        (0..level_count)
            .map(|level| {
                let of_level = (0..tracks.len()).filter(|&index| routes[index].level == level);
                Level::new(of_level, |index| tracks[index].audio_thread_only)
            })
            .collect()
    }

    /// Make the node of a return track.
    fn return_node(&self, ret: &ReturnModel, devices: DeviceChain) -> ReturnNode {
        ReturnNode {
            id: ret.id,
            compensation: DelayLine::new((self.return_latency - devices.latency()) as usize),
            devices,
            strip: ChannelStrip::new(&ret.channel, self.sample_rate as f32),
            block: vec![(0.0, 0.0); MAX_BLOCK].into_boxed_slice(),
            automation: compile_channel_lanes(&ret.automation, &ret.devices, false),
            mods: compile_mods(&ret.devices, |target| {
                resolve_channel_mod(target, &ret.devices)
            })
            .into_boxed_slice(),
            quiet_frames: 0,
        }
    }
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
    let chains = Chains::new(project, sample_rate, plugins);
    let instrument_latencies = chains.instrument_latencies();
    let plan = Plan::new(project, sample_rate, &chains, &instrument_latencies);
    let return_latency = plan.return_latency;
    let latency = plan.routing.master + return_latency + chains.master.latency();

    let tracks: Vec<TrackNode> = chains
        .tracks
        .into_iter()
        .zip(chains.instruments)
        .enumerate()
        .map(|(index, (devices, instrument))| plan.track(index, devices, instrument))
        .collect();
    let levels = plan.levels(&tracks);
    let returns: Vec<ReturnNode> = project
        .returns()
        .iter()
        .zip(chains.returns)
        .map(|(ret, devices)| plan.return_node(ret, devices))
        .collect();
    let return_level = Level::new(0..returns.len(), |index| {
        returns[index].devices.needs_audio_thread()
    });

    let master_models = project.devices(ChannelTarget::Master).unwrap_or_default();
    let mut graph = Box::new(RenderGraph {
        sample_rate,
        tracks,
        returns,
        master_devices: chains.master,
        master_quiet: 0,
        master: ChannelStrip::new(project.master(), sample_rate as f32),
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
    graph.connect_sidechains(
        project,
        &plan.routing,
        &instrument_latencies,
        return_latency,
    );
    graph.set_transport_leads(&plan.routing, &instrument_latencies, return_latency);
    graph.update_solo();
    graph
}

impl RenderGraph {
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
}
