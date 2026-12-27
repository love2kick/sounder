//! The clips and the projects that the tests share.

use super::*;

pub(super) fn memory_clip() -> ClipModel {
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 20_000], vec![0.2; 20_000]]);
    ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams {
            looped: true,
            loop_length: 3_840.0,
            ..ClipParams::full(20_000, 0.0, SAMPLE_RATE)
        },
    }
}

/// A project with a synth track (1), a sampler track (2), a drum machine track (3)
/// and a MIDI clip in a slot of each. All tracks are armed. Track 1 sends its
/// notes to the MIDI output. Pad 13 of the drum machine plays a sample to a return track.
pub(super) fn midi_project() -> Project {
    use sounder_dsp::param::defaults;
    use sounder_model::{
        InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, Note, SamplerSample,
    };

    let notes = (0..8)
        .map(|n| Note {
            start: f64::from(n) * 240.0,
            length: 200.0,
            pitch: 48 + n as u8 * 3,
            velocity: 100,
            // Chance, velocity range and mute use the random numbers of the player.
            chance: if n % 3 == 0 {
                50
            } else {
                sounder_model::FULL_CHANCE
            },
            velocity_range: if n % 2 == 0 { -30 } else { 0 },
            muted: n == 7,
            ..Default::default()
        })
        .collect();
    // The loop repeats from the second bar: the passes after the first start there.
    let clip = Arc::new(MidiClip::new(notes, 3_840.0, true).with_loop(960.0, 3_840.0));
    let sample = AudioBuffer::new(48_000, vec![vec![0.2; 24_000]]);

    let mut project = Project::new();
    project.add_scene("one");
    project.add_scene("two");
    // The synth version 2 with unison, an LFO on the cutoff, two filters,
    // oversampling and all effects: its most expensive path.
    let synth2_params = {
        use sounder_dsp::synth2::*;
        let mut values = defaults(&PARAMS);
        values[UNISON_VOICES] = 15.0;
        values[UNISON_WARP_SPREAD] = 0.5;
        values[UNISON_PHASE] = 1.0;
        // The user table with two warps on oscillator 1, a spectral filter
        // and a flip on oscillator 2, a remap on oscillator 3.
        values[osc_param(0, WAVE)] = 4.0;
        values[osc_param(0, TABLE)] = USER_TABLE as f32;
        values[warp_param(0, WARP1_MODE)] = 1.0;
        values[warp_param(0, WARP1_AMOUNT)] = 0.4;
        values[warp_param(0, WARP2_MODE)] = 11.0;
        values[warp_param(0, WARP2_AMOUNT)] = 0.3;
        values[warp_param(1, WARP1_MODE)] = 15.0;
        values[warp_param(1, WARP1_AMOUNT)] = 0.5;
        values[warp_param(1, WARP2_MODE)] = 7.0;
        values[warp_param(1, WARP2_AMOUNT)] = 0.3;
        values[osc_param(2, LEVEL)] = 0.3;
        values[warp_param(2, WARP1_MODE)] = 10.0;
        values[warp_param(2, WARP1_AMOUNT)] = 1.0;
        values[warp_param(2, WARP_SOURCE)] = 3.0;
        values[NOISE_LEVEL] = 0.2;
        values[NOISE_TYPE] = 6.0;
        values[SUB_LEVEL] = 0.3;
        values[SUB_WAVE] = 3.0;
        values[SUB_OCTAVE] = 1.0;
        values[FILTER2 + FILTER_TYPE] = 8.0;
        values[OVERSAMPLE] = 1.0;
        values[slot_param(3, SOURCE)] = SRC_LFO1 as f32;
        values[slot_param(3, TARGET)] = 23.0;
        values[slot_param(3, AMOUNT)] = 0.3;
        for on in [DRIVE_ON, CHORUS_ON, DELAY_ON, REVERB_ON] {
            values[on] = 1.0;
        }
        // The inserts of the route: fold, comb, delay, shift. Filter 1 is a comb.
        for (n, kind) in [4.0, 6.0, 9.0, 7.0].into_iter().enumerate() {
            values[insert_param(n, INSERT_TYPE)] = kind;
        }
        values[FILTER1 + FILTER_TYPE] = 12.0;
        values
    };
    let synth = project.add_midi_track(
        "synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth2,
            params: synth2_params,
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: synth2_mods(),
            waves: synth2_waves(),
            route: synth2_route(),
            patch: None,
            compare: None,
        }),
    );
    let sampler = project.add_midi_track(
        "sampler",
        Some(InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: defaults(&sounder_dsp::sampler::PARAMS),
            // The sample follows the tempo: the sampler plays the render.
            samples: vec![Some(SamplerSample {
                warp: Some(sounder_model::SampleWarp {
                    tempo: 100.0,
                    mode: sounder_model::WarpMode::Complex,
                }),
                render: Some(sounder_model::SampleRender {
                    tempo: 120.0,
                    warp: sounder_model::SampleWarp {
                        tempo: 100.0,
                        mode: sounder_model::WarpMode::Complex,
                    },
                    buffer: Arc::new(sample.clone()),
                }),
                ..SamplerSample::new(Arc::new(sample), None)
            })],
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
    let mut drum_params = defaults(sounder_dsp::drums::params());
    let pad = |param| sounder_dsp::drums::pad_param(12, param);
    drum_params[pad(sounder_dsp::drums::VOICE)] = 0.0;
    drum_params[pad(sounder_dsp::drums::OUTPUT)] = 1.0;
    drum_params[pad(sounder_dsp::drums::FILTER)] = 1.0;
    let mut drum_samples = vec![None; sounder_dsp::drums::PADS];
    drum_samples[12] = Some(SamplerSample {
        buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.2; 4_800]])),
        file: None,
        warp: None,
        render: None,
    });
    let drums = project.add_midi_track(
        "drums",
        Some(InstrumentModel {
            kind: InstrumentKind::Drums,
            params: drum_params,
            samples: drum_samples,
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
    // A sampler with zones: two velocity layers and a round-robin pair.
    let zone_sample = || {
        Some(SamplerSample {
            buffer: Arc::new(AudioBuffer::new(48_000, vec![vec![0.1; 9_600]])),
            file: None,
            warp: None,
            render: None,
        })
    };
    let zone = |sample, velocities, group| sounder_model::SampleZone {
        sample,
        keys: (0, 127),
        root: 60,
        velocities,
        group,
    };
    let zoned = project.add_midi_track(
        "zones",
        Some(InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: defaults(&sounder_dsp::sampler::PARAMS),
            samples: vec![zone_sample(), zone_sample(), zone_sample()],
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: vec![
                zone(0, (1, 63), 0),
                zone(1, (64, 127), 1),
                zone(2, (64, 127), 1),
            ],
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    // A layer track that plays the MIDI of the synth, and an external instrument.
    let layer = project.add_midi_track(
        "layer",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params: defaults(&sounder_dsp::synth::PARAMS),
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
    project
        .set_midi_input_track(layer, Some(synth))
        .expect("the layer takes the synth");
    project.add_midi_track(
        "external",
        Some(InstrumentModel {
            kind: InstrumentKind::External,
            params: defaults(&sounder_dsp::external::PARAMS),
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
    project.add_return("pads");
    for track in [synth, sampler, drums, zoned] {
        project.track_mut(track).expect("the track exists").armed = true;
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::clone(&clip),
            start: 0.0,
            length: 3_840.0 * 4.0,
            offset: 0.0,
        });
        project.add_clip(track, "midi", None, content);
        let slot = SlotModel {
            color: None,
            name: "midi".into(),
            file: None,
            clip: SlotClip::Midi(Arc::clone(&clip)),
            mode: LaunchMode::Trigger,
            envelopes: Vec::new(),
            launch: sounder_model::ClipLaunch::default(),
            line: None,
        };
        project
            .set_slot(track, 0, Some(slot))
            .expect("the slot exists");
    }
    let model = project.track_mut(synth).expect("the track exists");
    model.midi_output = Some(sounder_model::MidiOutputRoute::default());
    // MIDI effects before the synth: an arpeggiator and a chord.
    for kind in [DeviceKind::Chord, DeviceKind::Arpeggiator] {
        project.add_device(
            ChannelTarget::Track(synth),
            kind,
            defaults(device_params(kind)),
        );
    }
    project
}

/// A project with many timeline clips: audio clips with loop offsets, a warped
/// clip with stretched audio, and MIDI clips with content offsets.
pub(super) fn timeline_project() -> Project {
    use sounder_model::{AudioTimelineClip, MidiArrangementClip, Stretched};

    let mut project = midi_project();
    let synth = project.tracks()[0].id;
    let audio = project.add_track("audio");
    for index in 0..40_u32 {
        let mut clip = memory_clip();
        clip.params.start = f64::from(index) * 960.0;
        clip.params.loop_length = 960.0;
        clip.params.loop_offset = u64::from(index) * 100;
        let content = TimelineContent::Audio(AudioTimelineClip::new(clip));
        project.add_clip(audio, "loop", None, content);
    }
    let stretched = AudioBuffer::new(48_000, vec![vec![0.2; 40_000], vec![0.1; 40_000]]);
    let mut warped = AudioTimelineClip::new(memory_clip());
    warped.warp = Some(240.0);
    warped.stretched = Some(Stretched {
        tempo: sounder_model::ClipTempo::constant(120.0),
        key: warped.render_key(),
        source: ClipSource::Memory(Arc::new(stretched)),
    });
    project.add_clip(audio, "warped", None, TimelineContent::Audio(warped));
    let notes = project.tracks()[0].clips[0].clone();
    if let TimelineContent::Midi(midi) = &notes.content {
        for index in 0..8 {
            let content = TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::clone(&midi.clip),
                start: f64::from(index) * 1_920.0,
                length: 1_920.0,
                offset: f64::from(index) * 240.0,
            });
            project.add_clip(synth, "notes", None, content);
        }
    }
    project
}

/// The user table (four frames) and the remap curve of oscillator 3 of the
/// synth version 2 of the real-time test.
pub(super) fn synth2_waves() -> sounder_core::wave::WavePatch {
    use sounder_core::wave::{FRAME_SIZE, TableData, WavePatch};
    let samples = (0..4 * FRAME_SIZE)
        .map(|n| {
            let x = (n % FRAME_SIZE) as f32 / FRAME_SIZE as f32;
            (std::f32::consts::TAU * x).sin() + 0.3 * (n / FRAME_SIZE) as f32 * (2.0 * x - 1.0)
        })
        .collect();
    let table = TableData::new("Test", samples).map(Arc::new);
    WavePatch {
        tables: [table, None, None],
        remaps: [
            Vec::new(),
            Vec::new(),
            vec![[0.0, 0.0], [0.2, 0.7], [1.0, 1.0]],
        ],
    }
}

/// The voice route of the synth version 2 of the real-time test: oscillator
/// 1 through filter 1, a fold and filter 2, next to oscillator 2 through a
/// comb, a loop from filter 2 back into filter 1, a delay and a shifter in
/// series, and filter 1 into the phase of oscillator 3.
pub(super) fn synth2_route() -> sounder_core::route::RoutePatch {
    use sounder_core::route::{Link, Node, RoutePatch};
    RoutePatch {
        links: vec![
            Link::new(Node::Osc(0), Node::Filter(0)),
            Link::new(Node::Filter(0), Node::Insert(0)),
            Link::new(Node::Insert(0), Node::Filter(1)),
            Link::new(Node::Filter(1), Node::Out),
            Link::new(Node::Osc(1), Node::Insert(1)),
            Link::new(Node::Insert(1), Node::Out),
            Link {
                level: 0.3,
                ..Link::new(Node::Filter(1), Node::Filter(0))
            },
            Link::new(Node::Noise, Node::Insert(3)),
            Link::new(Node::Insert(3), Node::Insert(2)),
            Link::new(Node::Sub, Node::Insert(2)),
            Link {
                level: 0.5,
                ..Link::new(Node::Filter(0), Node::Osc(2))
            },
            Link::new(Node::Osc(2), Node::Out),
        ],
        responses: [Vec::new(), vec![[0.0, 0.2], [0.5, 0.9], [1.0, 0.1]]],
    }
}

/// The Mod kit of the synth version 2 of the real-time test: a drawn LFO,
/// a DAHDSR envelope, a performer lane, the follower, an audio-rate target
/// and a route on the amount of a route.
pub(super) fn synth2_mods() -> sounder_modkit::ModPatch {
    use sounder_dsp::synth2::{AMP_LEVEL, CUTOFF, FILTER1, SHAPE, osc_param};
    use sounder_modkit::{EnvDef, LaneDef, LfoDef, ModPatch, Route, Source, Target};
    ModPatch {
        routes: vec![
            Route::new(Source::Lfo(2), (FILTER1 + CUTOFF) as u16, 0.3),
            Route {
                target: Target::Route(0),
                ..Route::new(Source::Env(3), 0, 0.2)
            },
            Route {
                bipolar: true,
                curve: 0.4,
                aux: Source::ModWheel,
                ..Route::new(Source::Lane(0), osc_param(0, SHAPE) as u16, 0.5)
            },
            Route::new(Source::Lfo(2), AMP_LEVEL as u16, -0.3),
            Route::new(Source::Follower, (FILTER1 + CUTOFF) as u16, 0.1),
        ],
        lfos: vec![LfoDef::default()],
        envelopes: vec![EnvDef::default()],
        lanes: vec![LaneDef::default()],
        ..ModPatch::default()
    }
}
