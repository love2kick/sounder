//! The clips, the automation lanes, the devices and the instruments of a track.

use sounder_model::{ChannelTarget, DeviceId, InstrumentKind, TimelineContent};

use super::*;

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
            let defaults = sounder_dsp::param::defaults(crate::midi_effect_params(kind).unwrap());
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
        let [left, center, right] = [-100, 0, 100].map(|p| left_peak(hits(pan(p)), effect, routed));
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
    let mut lane = sounder_model::AutomationLane::new(sounder_model::AutomationTarget::Instrument(
        mute_param(0),
    ));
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
