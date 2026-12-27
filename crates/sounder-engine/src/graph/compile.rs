//! The compiler from the project model to the render graph.

use sounder_core::midi::MidiEvent;
use sounder_dsp::{DelayLine, SmoothedValue};
use sounder_model::{ChannelTarget, ExternalInput, InstrumentKind, Project, Tap, TimelineContent};

use super::instrument::{InstrumentMeter, InstrumentNode, instrument_node, rack_of};
use super::live_input::{KeysInput, LiveInput};
use super::track_channel::SendNode;
use super::track_lanes::ClipLanes;
use super::{
    MAX_BLOCK, RenderGraph, ReturnNode, SEND_RAMP_SECONDS, TRACK_MIDI_OUT_CAPACITY,
    TRACK_RECORD_CAPACITY, TrackNode,
};
use crate::automation::{
    compile_channel_lanes, compile_lanes, resolve_channel_mod, resolve_track_mod,
};
use crate::clip::ClipPlayer;
use crate::devices::DeviceChain;
use crate::level::Level;
use crate::midi::{ALL_PORTS, NO_PORT, NoteBuffer};
use crate::midi_fx::MidiChain;
use crate::midi_player::MidiPlayer;
use crate::mixer::ChannelStrip;
use crate::modulation::compile_mods;
use crate::note_repeat::NoteRepeat;
use crate::plugins::{NoPlugins, PluginProvider};
use crate::routing::Routing;
use crate::scenes::SceneNode;
use crate::session::{SessionLane, Source};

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
