//! The way of the sound: channels, sends, groups, sidechains, latency, the workers.

use sounder_model::{ChannelTarget, DeviceId, InstrumentKind, InstrumentModel};

use super::*;
use crate::clip::TransportFrame;
use crate::graph::instrument::rack_of;
use crate::mixer::ChannelParam;
use crate::workers::WorkerPool;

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

#[test]
fn tracks_sum_into_master() {
    let mut project = Project::new();
    add_constant_track(&mut project, 0.25, 0.0);
    add_constant_track(&mut project, 0.125, 0.0);
    let mut graph = compile(&project, RATE);
    assert!((last(&mut graph, &mut playing_transport(), 1_000) - 0.375).abs() < 1e-6);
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
