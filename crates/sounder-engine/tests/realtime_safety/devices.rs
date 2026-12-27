//! Effects, racks and routes.

use super::*;

#[test]
fn devices_do_not_allocate() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut block = vec![0.0_f32; 256 * 2];

    // All effect kinds on a track, a reverb return with a delay, and a master chain.
    let mut project = Project::new();
    let track = project.add_audio_track("memory", None, memory_clip());
    let ret = project.add_return("FX");
    project.set_send(track, ret, 0.5, false);
    let mut devices = Vec::new();
    for kind in DeviceKind::ALL {
        let params = defaults(device_params(kind));
        devices.push(
            project
                .add_device(ChannelTarget::Track(track), kind, params)
                .unwrap(),
        );
    }
    let device_of = |wanted: DeviceKind| {
        let place = DeviceKind::ALL.iter().position(|kind| *kind == wanted);
        devices[place.unwrap()]
    };
    let equalizer = device_of(DeviceKind::Eq);
    let distortion = device_of(DeviceKind::Distortion);
    let space = device_of(DeviceKind::Reverb);
    let moved = [
        DeviceKind::Saturator,
        DeviceKind::Redux,
        DeviceKind::Filter,
        DeviceKind::AutoFilter,
        DeviceKind::Chorus,
        DeviceKind::Phaser,
        DeviceKind::AutoPan,
        DeviceKind::GrainDelay,
        DeviceKind::FilterDelay,
        DeviceKind::BeatRepeat,
        DeviceKind::TimeShaper,
        DeviceKind::Vocoder,
        DeviceKind::Lfo,
        DeviceKind::EnvelopeFollower,
        DeviceKind::StepModulator,
        DeviceKind::RandomModulator,
    ]
    .map(|kind| (kind, device_of(kind)));
    let mut verb = defaults(&reverb::PARAMS);
    verb[reverb::MIX] = 1.0;
    let delay = project
        .add_device(
            ChannelTarget::Return(ret),
            DeviceKind::Delay,
            defaults(&echo::PARAMS),
        )
        .unwrap();
    project.add_device(ChannelTarget::Return(ret), DeviceKind::Reverb, verb);
    project.add_device(
        ChannelTarget::Master,
        DeviceKind::Compressor,
        defaults(&compressor::PARAMS),
    );
    // The modulators move the channel, a send, the EQ and each other.
    for (device, kind) in devices.iter().zip(DeviceKind::ALL) {
        if kind.is_modulator() {
            for target in [
                AutomationTarget::Volume,
                AutomationTarget::Pan,
                AutomationTarget::Send(ret),
                AutomationTarget::Device(devices[0], 0),
                AutomationTarget::Device(devices[DeviceKind::ALL.len() - 4], 1),
            ] {
                project.set_modulation(*device, target, Some(0.3)).unwrap();
            }
        }
    }
    for channel in [ChannelTarget::Return(ret), ChannelTarget::Master] {
        let lfo = project
            .add_device(
                channel,
                DeviceKind::Lfo,
                defaults(device_params(DeviceKind::Lfo)),
            )
            .unwrap();
        project
            .set_modulation(lfo, AutomationTarget::Volume, Some(-0.2))
            .unwrap();
    }
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    // The spectrum display follows the EQ through the graph swaps.
    handle.send(Command::SetScope(Some(devices[0]))).unwrap();

    let mut graphs_sent = 0;
    let mut device_meters = 0;
    let mut scope = Vec::with_capacity(120 * 256);
    for i in 0..120 {
        if i == 10 {
            // Value changes of all parameters of all devices, and bypass changes.
            for (device, kind) in devices.iter().zip(DeviceKind::ALL) {
                for (index, info) in device_params(kind).iter().enumerate() {
                    handle
                        .send(Command::SetDeviceParam(*device, index, info.max))
                        .unwrap();
                }
                handle
                    .send(Command::SetDeviceBypass(*device, true))
                    .unwrap();
            }
            handle.send(Command::SetTempo(90.0)).unwrap();
        }
        if i == 32 {
            // The depth and the polarity of a target change in place.
            let route = ModulationTarget {
                bipolar: Some(false),
                ..ModulationTarget::new(AutomationTarget::Volume, -0.4)
            };
            let lfo = device_of(DeviceKind::Lfo);
            handle.send(Command::SetModulation(lfo, route)).unwrap();
        }
        if i == 30 {
            for device in &devices {
                handle
                    .send(Command::SetDeviceBypass(*device, false))
                    .unwrap();
                // Only a device with a loudness has values: the other devices ignore it.
                handle.send(Command::ResetLoudness(Some(*device))).unwrap();
            }
            handle.send(Command::ResetLoudness(None)).unwrap();
        }
        if (31..50).contains(&i) {
            // The points of the EQ change their type and state, and the user listens.
            for point in eq::POINT {
                for (index, value) in [(point.kind, (i % 10) as f32), (point.state, (i % 3) as f32)]
                {
                    let change = Command::SetDeviceParam(equalizer, index, value);
                    handle.send(change).unwrap();
                }
            }
            let listen = Command::SetDeviceParam(equalizer, eq::LISTEN, (i % 9) as f32);
            handle.send(listen).unwrap();
            // The types of the reverb, its lengths and its freeze.
            let changes = [
                (reverb::TYPE, (i / 3 % 5) as f32),
                (reverb::SIZE, (i % 7) as f32 / 6.0),
                (reverb::PRE_DELAY, (i % 3) as f32 * 0.1),
                (reverb::FREEZE, (i / 5 % 2) as f32),
                (reverb::BALANCE, (i % 3) as f32 - 1.0),
                (reverb::MODULATION, (i % 2) as f32),
                (reverb::DUCKING, (i / 2 % 2) as f32),
                (reverb::LOW_CUT, [20.0, 300.0][i % 2]),
                (reverb::HIGH_CUT, [2_000.0, 20_000.0][i / 2 % 2]),
            ];
            for (index, value) in changes {
                let change = Command::SetDeviceParam(space, index, value);
                handle.send(change).unwrap();
            }
            // All values of the delay, each with its own period.
            for (index, info) in echo::PARAMS.iter().enumerate() {
                let value = match info.steps.len() {
                    0 => info.from_normalized((i % (index + 3)) as f32 / (index + 2) as f32),
                    steps => (i / (1 + index % 4) % steps) as f32,
                };
                handle
                    .send(Command::SetDeviceParam(delay, index, value))
                    .unwrap();
            }
            // The curves, the points and the cuts of the saturator and the redux, and the types,
            // the slope and the drive of the filters.
            for (kind, device) in moved {
                for (index, info) in device_params(kind).iter().enumerate() {
                    let value = match info.steps.len() {
                        0 => info.from_normalized((i % (index + 3)) as f32 / (index + 2) as f32),
                        steps => (i / 2 % steps) as f32,
                    };
                    handle
                        .send(Command::SetDeviceParam(device, index, value))
                        .unwrap();
                }
            }
            // The bands of the distortion change in the same way.
            let mut changes = vec![
                (distortion::COUNT, (i / 4 % 4) as f32),
                (distortion::SPLIT, 100.0 * i as f32),
                (distortion::SOLO, (i % 5) as f32),
                (distortion::WATCH, (i % 5) as f32),
                (distortion::OVERSAMPLING, (i / 3 % 2) as f32),
            ];
            for band in distortion::BAND {
                changes.push((band.kind, (i % 10) as f32));
                changes.push((band.state, (i % 3) as f32));
                changes.push((band.filter, (i % 4) as f32));
                changes.push((band.drive, i as f32));
                changes.push((band.gate, -4.0 * (i % 21) as f32));
                changes.push((band.dynamics, (i % 3) as f32 - 1.0));
                changes.push((band.feedback, 0.4 * (i % 3) as f32));
                changes.push((band.feedback_freq, [16.0, 1_024.0][i % 2]));
                changes.push((band.spread, (i % 3) as f32 - 1.0));
                changes.push((band.width, (i % 3) as f32));
            }
            for (index, value) in changes {
                let change = Command::SetDeviceParam(distortion, index, value);
                handle.send(change).unwrap();
            }
        }
        if i == 50 {
            // Chain changes: move, remove and add devices, and a new lookahead.
            project.move_device(devices[0], 5);
            project.remove_device(devices[2]);
            project.move_device(delay, 1);
            let mut lookahead = defaults(&compressor::PARAMS);
            lookahead[compressor::LOOKAHEAD] = 0.005;
            project.add_device(
                ChannelTarget::Track(track),
                DeviceKind::Compressor,
                lookahead,
            );
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 80 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Play).unwrap();
        }
        if i == 90 {
            handle.send(Command::SetScope(Some(delay))).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while let Some(status) = handle.pop_status() {
            device_meters += usize::from(matches!(status, Status::Device(..)));
        }
        handle.read_scope(&mut scope);
    }
    assert_eq!(
        std::iter::from_fn(|| handle.pop_returned()).count(),
        graphs_sent
    );
    assert!(engine.graph().has_device(delay));
    assert!(device_meters > 0);
    assert_eq!(scope.len(), 120 * 256);
}

/// The buffer of the time shaper is made one time for the lowest tempo. No
/// tempo, pattern, jump or bar length makes a new one, also at 384 kHz.
#[test]
fn the_time_shaper_does_not_allocate_at_the_highest_rate_and_the_lowest_tempo() {
    use sounder_dsp::effects::{clipper, time_shaper};
    use sounder_dsp::{Clipper, Device, TimeShaper, TransportInfo};

    const RATE: f32 = 384_000.0;
    const BLOCK: usize = 1_024;
    let mut params = defaults(&time_shaper::PARAMS);
    params[time_shaper::PATTERN] = 3.0;
    params[time_shaper::LENGTH] = 1.0;
    let mut shaper = TimeShaper::new(RATE, &params);
    let mut clip = Clipper::new(RATE, &defaults(&clipper::PARAMS));
    let (mut left, mut right) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
    let per_frame = 20.0 / 60.0 / f64::from(RATE);
    // 26 seconds: two bars at 20 BPM are 24 seconds.
    let blocks = 26 * RATE as usize / BLOCK;
    let mut peak = 0.0_f32;
    assert_no_alloc(|| {
        for block in 0..blocks {
            let part = block * 8 / blocks;
            if block * 8 % blocks < 8 && part >= 4 {
                shaper.set_param(time_shaper::PATTERN, part as f32);
                shaper.set_param(time_shaper::LENGTH, (part % 2) as f32);
            }
            // A jump back near the end.
            let place = if part == 7 { block / 2 } else { block };
            shaper.set_transport(&TransportInfo {
                playing: true,
                tempo: 20.0,
                beats: (place * BLOCK) as f64 * per_frame,
                beats_per_frame: per_frame,
                ..TransportInfo::default()
            });
            for (n, (l, r)) in left.iter_mut().zip(&mut right).enumerate() {
                *l = if n % 64 < 32 { 0.5 } else { -0.5 };
                *r = *l;
            }
            shaper.process_block(&mut left, &mut right);
            clip.process_block(&mut left, &mut right);
            peak = left.iter().fold(peak, |peak, x| peak.max(x.abs()));
        }
    });
    assert!(peak > 0.3 && peak <= 1.0, "{peak}");
}

/// Give a rack model with `chains` chains: each has an EQ, a compressor and a reverb.
/// The device IDs start at `first`.
fn rack_chains(chains: usize, first: u32, instrument: bool) -> sounder_model::RackModel {
    let mut id = first;
    let mut next = || {
        id += 1;
        sounder_engine::DeviceId(id)
    };
    sounder_model::RackModel {
        chains: (0..chains)
            .map(|index| {
                let mut chain = sounder_model::RackChain::new(format!("c{index}"));
                chain.volume_db = -6.0;
                if instrument {
                    chain.instrument = Some(sounder_model::ChainInstrument {
                        kind: sounder_engine::InstrumentKind::Synth,
                        params: defaults(&sounder_dsp::synth::PARAMS),
                        plugin: None,
                        id: None,
                        sample: None,
                        mods: Default::default(),
                        waves: Default::default(),
                        route: Default::default(),
                        patch: None,
                        patch_samples: Vec::new(),
                        compare: None,
                    });
                    chain.keys = sounder_model::Zone {
                        low: (index * 12) as u8,
                        high: 127,
                    };
                }
                for kind in [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Reverb] {
                    chain.devices.push(sounder_model::DeviceModel {
                        old_ranges: false,
                        modulation: Vec::new(),
                        modulator: None,
                        sidechain: None,
                        id: next(),
                        kind,
                        params: defaults(device_params(kind)),
                        bypass: false,
                        plugin: None,
                        rack: None,
                        impulse: None,
                        patch: None,
                    });
                }
                chain
            })
            .collect(),
        maps: vec![sounder_model::MacroMap {
            index: 0,
            target: sounder_model::MacroTarget::Device(sounder_engine::DeviceId(first + 1), 0),
            min: 100.0,
            max: 4_000.0,
        }],
        macro_names: Vec::new(),
    }
}

/// The exchange of the impulse of a convolution reverb that plays: a new
/// space, a short impulse without a tail, a long one, and a change during an exchange.
#[test]
fn a_new_impulse_needs_no_allocation() {
    use sounder_dsp::effects::convolution::{DUCKING, LENGTH, LOW_CUT, SPACE, STRETCH};
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut block = vec![0.0_f32; 256 * 2];
    let mut project = timeline_project();
    let params = defaults(device_params(DeviceKind::Convolution));
    let id = project
        .add_device(ChannelTarget::Master, DeviceKind::Convolution, params)
        .unwrap();
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    for (index, value, blocks) in [
        (SPACE, 0.0, 100),
        (LENGTH, 0.05, 100),
        (LENGTH, 1.0, 5),
        (STRETCH, 2.0, 5),
        (SPACE, 1.0, 100),
        (LOW_CUT, 200.0, 20),
        (DUCKING, 1.0, 20),
    ] {
        project.device_mut(id).unwrap().params[index] = value;
        handle
            .send(Command::SwapGraph(compile(&project, 48_000)))
            .unwrap();
        for _ in 0..blocks {
            assert_no_alloc(|| engine.process(&mut block, 2));
        }
        // The old graphs and the old impulses end here.
        while handle.pop_returned().is_some() {}
    }
}

#[test]
fn racks_need_no_allocation() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut block = vec![0.0_f32; 256 * 2];
    let mut project = Project::new();
    let track = project.add_audio_track("memory", None, memory_clip());
    let rack = project
        .add_device(
            ChannelTarget::Track(track),
            DeviceKind::AudioRack,
            defaults(device_params(DeviceKind::AudioRack)),
        )
        .unwrap();
    project.device_mut(rack).unwrap().rack = Some(Box::new(rack_chains(3, 100, false)));
    let instrument = sounder_model::InstrumentModel {
        kind: sounder_engine::InstrumentKind::Rack,
        params: defaults(device_params(DeviceKind::AudioRack)),
        samples: Vec::new(),
        plugin: None,
        rack: Some(Box::new(rack_chains(2, 200, true))),
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let synth = project.add_midi_track("rack", Some(instrument));
    let mut drum_params = defaults(sounder_dsp::drums::params());
    drum_params[sounder_dsp::drums::pad_param(0, sounder_dsp::drums::OUTPUT)] = 1.0;
    let drums = sounder_model::InstrumentModel {
        kind: sounder_engine::InstrumentKind::Drums,
        params: drum_params,
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: rack_chains(1, 300, false)
            .chains
            .remove(0)
            .devices
            .into_iter()
            .map(|d| vec![d])
            .collect(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    };
    let drum_track = project.add_midi_track("drums", Some(drums));
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    let mut graphs_sent = 0;
    for i in 0..80 {
        if i == 5 {
            handle.send(Command::TrackNote(synth, 60, 100)).unwrap();
            handle.send(Command::TrackNote(synth, 30, 100)).unwrap();
            handle
                .send(Command::TrackNote(drum_track, 36, 120))
                .unwrap();
            // Macro, selector and mix of the audio rack, and a device in a chain.
            handle.send(Command::SetDeviceParam(rack, 0, 0.7)).unwrap();
            handle.send(Command::SetDeviceParam(rack, 8, 90.0)).unwrap();
            handle.send(Command::SetDeviceParam(rack, 9, 0.5)).unwrap();
            handle
                .send(Command::SetDeviceParam(
                    sounder_engine::DeviceId(102),
                    0,
                    2.0,
                ))
                .unwrap();
            handle
                .send(Command::SetDeviceBypass(
                    sounder_engine::DeviceId(103),
                    true,
                ))
                .unwrap();
            handle
                .send(Command::SetInstrumentParam(synth, 0, 0.5))
                .unwrap();
        }
        if i == 30 {
            // A new chain in each rack: the graph swap keeps the voices and the tails.
            project.device_mut(rack).unwrap().rack = Some(Box::new(rack_chains(4, 100, false)));
            if let Some(instrument) = &mut project.track_mut(synth).unwrap().instrument {
                instrument.rack = Some(Box::new(rack_chains(3, 200, true)));
            }
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 50 {
            handle.send(Command::TrackNote(synth, 60, 0)).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    assert_eq!(
        std::iter::from_fn(|| handle.pop_returned()).count(),
        graphs_sent
    );
    assert!(block.iter().all(|s| s.is_finite()));
}

#[test]
fn routing_needs_no_allocation() {
    let settings = EngineSettings {
        loop_range: LoopRange::new(0.0, 7_680.0).unwrap(),
        loop_enabled: true,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut project = timeline_project();
    let ids: Vec<TrackId> = project.tracks().iter().map(|t| t.id).collect();
    let group = project.add_group("Group", 0, &ids[..2]);
    project.add_device(
        ChannelTarget::Track(group),
        DeviceKind::Compressor,
        defaults(device_params(DeviceKind::Compressor)),
    );
    let gate = project
        .add_device(
            ChannelTarget::Track(ids[2]),
            DeviceKind::Gate,
            defaults(device_params(DeviceKind::Gate)),
        )
        .unwrap();
    let source = sounder_model::Sidechain {
        track: ids[0],
        tap: sounder_model::Tap::PostFx,
    };
    project.set_sidechain(gate, Some(source)).unwrap();
    // A second gate in an audio rack with a side-chain.
    let racked = project
        .add_device(
            ChannelTarget::Track(ids[2]),
            DeviceKind::Gate,
            defaults(device_params(DeviceKind::Gate)),
        )
        .unwrap();
    project
        .group_device(
            racked,
            DeviceKind::AudioRack,
            defaults(device_params(DeviceKind::AudioRack)),
        )
        .unwrap();
    project.set_sidechain(racked, Some(source)).unwrap();
    let resample = project.add_track("Resample");
    let input = sounder_model::AudioInput {
        track: group,
        tap: sounder_model::Tap::PostMixer,
    };
    project.set_audio_input(resample, Some(input)).unwrap();
    project.track_mut(resample).unwrap().monitor = sounder_model::Monitor::In;
    project.track_mut(ids[1]).unwrap().routing.crossfade = sounder_model::Crossfade::A;
    project.track_mut(ids[1]).unwrap().routing.delay_ms = 2.0;
    engine.set_graph(compile(&project, 48_000));
    engine.set_worker_pool(Some(Arc::new(WorkerPool::new(2).unwrap())));
    let mut block = vec![0.0_f32; 1_024 * 2];

    handle.send(Command::Play).unwrap();
    for i in 0..200 {
        if i == 50 {
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
        }
        if i == 100 {
            handle.send(Command::SetCrossfader(0.7)).unwrap();
            handle
                .send(Command::SetChannel(
                    ChannelTarget::Track(ids[0]),
                    ChannelParam::Solo(true),
                ))
                .unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    assert!(block.iter().all(|s| s.is_finite()));
}
