//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.
//!
//! The check runs only in debug builds: the feature `disable_release` of
//! `assert_no_alloc` removes it from release builds.
#![cfg(debug_assertions)]

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache};
use sounder_core::time::TimeSignature;
use sounder_dsp::effects::{compressor, distortion, echo, eq, reverb};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine,
    EngineSettings, LaunchMode, LoopRange, Quantization, Reference, Status, TrackId, WorkerPool,
    compile, device_params,
};
use sounder_model::{
    AutomationTarget, ClipModel, ModulationTarget, Project, SlotClip, SlotModel, TimelineContent,
};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;

fn memory_clip() -> ClipModel {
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

fn stream_clip() -> ClipModel {
    let frames = STREAM_CHUNK_FRAMES as u64 * 4;
    let cache = Arc::new(StreamCache::new(2, frames, 3));
    cache.write_chunk(0, 0, &vec![0.3; STREAM_CHUNK_FRAMES * 2]);
    ClipModel {
        source: ClipSource::Stream(cache),
        sample_rate: 48_000,
        params: ClipParams::full(frames, 960.0, SAMPLE_RATE),
    }
}

#[test]
fn process_does_not_allocate() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    // Four channels: the cue output (channels 3 and 4) runs too.
    let mut block = vec![0.0_f32; 512 * 4];
    let signature = TimeSignature::new(7, 8).unwrap();
    let loop_range = LoopRange::new(0.0, 1_920.0).unwrap();

    let mut project = Project::new();
    let first = project.add_audio_track("memory", None, memory_clip());
    let second = project.add_audio_track("stream", None, stream_clip());
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();

    // The preview keeps a reference here, so the engine never frees the buffer.
    let preview = Arc::new(AudioBuffer::new(48_000, vec![vec![0.5; 40_000]]));

    let references =
        [40_000, 12_000].map(|n| Arc::new(AudioBuffer::new(48_000, vec![vec![0.4; n]])));

    let mut graphs_sent = 0;
    for i in 0..200 {
        if i % 7 == 0 {
            // A walk through a list: a new preview before the last one ends.
            let sound = (i % 35 != 0).then(|| (Arc::clone(&preview), i as f32 / 200.0));
            handle.send(Command::Preview(sound)).unwrap();
        }
        // The monitor stage: each block of 512 frames comes inside a fade of the last one.
        let (gain, mono) = (0.25 + (i % 3) as f32 * 0.25, i % 5 == 0);
        handle.send(Command::SetOutput { gain, mono }).unwrap();
        let heard = (i % 11 != 0).then_some(gain);
        handle.send(Command::HearReference(heard)).unwrap();
        if i % 9 == 0 {
            // A new file while the last one can still fade out: the end of the short one
            // comes too.
            let buffer = Arc::clone(&references[i / 9 % 2]);
            let (frame, gain) = (i * 100, 0.5);
            let reference = Reference {
                buffer,
                frame,
                gain,
            };
            handle.send(Command::SetReference(reference)).unwrap();
        } else if i % 4 == 0 {
            handle.send(Command::SeekReference(i * 150)).unwrap();
        }
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
        if i == 10 {
            handle.send(Command::SetCue(Some(0.5))).unwrap();
        }
        if i == 20 {
            // Structural changes: a new return track, sends and a device latency.
            let ret = project.add_return("A");
            project.set_send(first, ret, 0.5, false);
            project.set_send(second, ret, 0.3, true);
            let mut lookahead = defaults(&compressor::PARAMS);
            lookahead[compressor::LOOKAHEAD] = 0.002;
            project.add_device(
                ChannelTarget::Track(second),
                DeviceKind::Compressor,
                lookahead,
            );
            project.add_audio_track("third", None, memory_clip());
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 30 {
            let ret = project.returns()[0].id;
            let track = ChannelTarget::Track(first);
            handle
                .send(Command::SetChannel(track, ChannelParam::Volume(0.3)))
                .unwrap();
            handle
                .send(Command::SetChannel(track, ChannelParam::Pan(-0.5)))
                .unwrap();
            handle
                .send(Command::SetChannel(track, ChannelParam::Solo(true)))
                .unwrap();
            handle
                .send(Command::SetChannel(
                    ChannelTarget::Return(ret),
                    ChannelParam::Mute(true),
                ))
                .unwrap();
            handle
                .send(Command::SetChannel(
                    ChannelTarget::Master,
                    ChannelParam::Volume(4.0),
                ))
                .unwrap();
            handle
                .send(Command::SetSend {
                    track: first,
                    target: ret,
                    level: 1.0,
                    pre_fader: true,
                })
                .unwrap();
            let clip = project.track(first).expect("the track exists").clips[0].id;
            project.change_clip(clip, |clip| clip.set_start(480.0));
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 50 {
            handle.send(Command::SetTempo(171.0)).unwrap();
            handle.send(Command::SetTimeSignature(signature)).unwrap();
            handle.send(Command::SetLoopRange(loop_range)).unwrap();
            handle.send(Command::SetLoopEnabled(true)).unwrap();
        }
        if i == 100 {
            project.remove_track(TrackId(3));
            let ret = project.returns()[0].id;
            project.remove_return(ret);
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 150 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Locate(960.0)).unwrap();
            handle.send(Command::Play).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 4));
        while handle.pop_status().is_some() {}
    }

    // Free the old graphs here, outside the audio thread.
    let returned = std::iter::from_fn(|| handle.pop_returned()).count();
    assert_eq!(returned, graphs_sent);
    assert_eq!(engine.graph().track_count(), 2);
    assert!(block.iter().all(|s| s.abs() <= 1.0));
}

#[test]
fn meters_need_no_allocation() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut project = Project::new();
    project.add_audio_track("memory", None, memory_clip());
    project.add_return("A");
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0_f32; 256 * 2];
    let mut meters = 0;
    for _ in 0..100 {
        assert_no_alloc(|| engine.process(&mut block, 2));
        while let Some(status) = handle.pop_status() {
            if matches!(status, Status::Meter(..)) {
                meters += 1;
            }
        }
    }
    assert!(meters > 0);
}

#[test]
fn scrubs_need_no_allocation() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut project = Project::new();
    project.add_audio_track("memory", None, memory_clip());
    project.add_audio_track("stream", None, stream_clip());
    engine.set_graph(compile(&project, 48_000));
    let mut block = vec![0.0_f32; 256 * 2];
    let mut sound = false;
    for i in 0..120 {
        // A drag of the pointer forward and back, a pause, the end and a play.
        let command = match i {
            0..40 => Some(Command::Scrub(f64::from(i) * 60.0)),
            40..60 => Some(Command::Scrub(f64::from(80 - i) * 60.0)),
            70 => Some(Command::ScrubEnd),
            80 => Some(Command::Play),
            90 => Some(Command::Scrub(1_920.0)),
            100 => Some(Command::Stop),
            _ => None,
        };
        if let Some(command) = command {
            handle.send(command).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        sound |= block.iter().any(|s| *s != 0.0);
        while handle.pop_status().is_some() {}
    }
    assert!(sound, "the scrub plays the clips");
}

fn session_slot(mode: LaunchMode, looped: bool) -> SlotModel {
    let mut clip = memory_clip();
    clip.params.looped = looped;
    SlotModel {
        color: None,
        name: "slot".into(),
        file: None,
        clip: SlotClip::Audio(clip.into()),
        mode,
        envelopes: Vec::new(),
        launch: sounder_model::ClipLaunch::default(),
        line: None,
    }
}

#[test]
fn session_launches_need_no_allocation() {
    let settings = EngineSettings {
        launch_quantization: Quantization::Sixteenth,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut project = Project::new();
    let first = project.add_audio_track("a", None, memory_clip());
    let second = project.add_audio_track("b", None, stream_clip());
    for _ in 0..3 {
        project.add_scene("scene");
    }
    project
        .set_slot(first, 0, Some(session_slot(LaunchMode::Trigger, true)))
        .unwrap();
    project
        .set_slot(first, 1, Some(session_slot(LaunchMode::Repeat, true)))
        .unwrap();
    project
        .set_slot(second, 0, Some(session_slot(LaunchMode::Gate, false)))
        .unwrap();
    project
        .set_slot(second, 2, Some(session_slot(LaunchMode::Toggle, true)))
        .unwrap();
    engine.set_graph(compile(&project, 48_000));

    let mut block = vec![0.0_f32; 256 * 2];
    let mut session_reports = 0;
    let mut graphs_sent = 0;
    for i in 0..300 {
        let command = match i {
            // A launch with the transport stopped starts the transport.
            0 => Some(Command::PressSlot(first, 0)),
            10 => Some(Command::PressSlot(second, 0)),
            30 => Some(Command::ReleaseSlot(second, 0)),
            40 => Some(Command::PressSlot(first, 1)),
            70 => Some(Command::ReleaseSlot(first, 1)),
            80 => Some(Command::LaunchScene(2, 127)),
            90 => Some(Command::SetLaunchQuantization(Quantization::Bar)),
            100 => Some(Command::SetSlotMode(first, 0, LaunchMode::Toggle)),
            110 => Some(Command::LaunchScene(0, 127)),
            120 => {
                // A new scene at the top moves all slots one row down.
                project.remove_scene(1);
                project.add_scene("new");
                graphs_sent += 1;
                Some(Command::SwapGraph(compile(&project, 48_000)))
            }
            150 => Some(Command::StopClips(Some(first))),
            160 => Some(Command::SetLaunchQuantization(Quantization::None)),
            170 => Some(Command::StopClips(None)),
            180 => Some(Command::BackToArrangement),
            200 => Some(Command::PressSlot(second, 2)),
            220 => Some(Command::Stop),
            _ => None,
        };
        if let Some(command) = command {
            handle.send(command).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while let Some(status) = handle.pop_status() {
            if matches!(status, Status::Session(..)) {
                session_reports += 1;
            }
        }
    }
    assert!(session_reports > 10);
    assert_eq!(
        std::iter::from_fn(|| handle.pop_returned()).count(),
        graphs_sent
    );
}

/// A project with a synth track (1), a sampler track (2), a drum machine track (3)
/// and a MIDI clip in a slot of each. All tracks are armed. Track 1 sends its
/// notes to the MIDI output. Pad 13 of the drum machine plays a sample to a return track.
fn midi_project() -> Project {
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

#[test]
fn midi_instruments_and_recording_need_no_allocation() {
    use sounder_engine::{MidiMessage, TimedMidi};

    let settings = EngineSettings {
        launch_quantization: Quantization::Sixteenth,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut project = midi_project();
    engine.set_graph(compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();
    let mut block = vec![0.0_f32; 480 * 2];
    let ms = 1_000_000_u64;
    let (synth, sampler) = (TrackId(1), TrackId(2));

    handle.send(Command::Play).unwrap();
    for i in 0..400_u64 {
        let now = (i + 1) * 10 * ms;
        // Chords from the input: notes on and off inside the block.
        for (offset, pitch) in [(1, 60), (4, 64), (7, 67)] {
            let message = if i % 2 == 0 {
                MidiMessage::NoteOn {
                    channel: 0,
                    pitch,
                    velocity: 90,
                }
            } else {
                MidiMessage::NoteOff {
                    channel: 0,
                    pitch,
                    velocity: 64,
                }
            };
            let _ = input.push(TimedMidi {
                time: now - 10 * ms + offset * ms,
                message,
                port: 0,
            });
        }
        // Controller data: pitch bend, sustain pedal and pressure.
        for message in [
            MidiMessage::PitchBend {
                channel: 0,
                value: (i * 40 % 16_384) as u16,
            },
            MidiMessage::ControlChange {
                channel: 0,
                controller: 64,
                value: if i % 8 < 4 { 127 } else { 0 },
            },
            MidiMessage::ChannelPressure {
                channel: 0,
                value: (i % 128) as u8,
            },
        ] {
            let _ = input.push(TimedMidi {
                time: now - 5 * ms,
                message,
                port: 0,
            });
        }
        match i {
            20 => handle.send(Command::PressSlot(synth, 0)).unwrap(),
            40 => handle.send(Command::RecordSlot(sampler, 1)).unwrap(),
            60 => handle
                .send(Command::SetInstrumentParam(
                    synth,
                    sounder_dsp::synth2::FILTER1 + sounder_dsp::synth2::CUTOFF,
                    400.0,
                ))
                .unwrap(),
            70 => {
                // Mod kit edits: a new route, a new shape point, a lane step.
                let mut new = synth2_mods();
                new.routes[0].amount = -0.4;
                new.routes.push(sounder_modkit::Route::new(
                    sounder_modkit::Source::Follower,
                    sounder_dsp::synth2::FM as u16,
                    0.2,
                ));
                new.lfos[0].points[1].y = 0.5;
                new.lanes[0].steps[3].value = -1.0;
                for edit in new.diff(&synth2_mods()) {
                    handle
                        .send(Command::EditInstrumentMods(synth, edit))
                        .unwrap();
                }
            }
            // Mutes and solos of drum pads while the drum clip plays, and a click on a silent pad.
            71..=79 => {
                use sounder_dsp::drums::{END, PITCH_AMOUNT, mute_param, pad_param, solo_param};
                let on = f32::from(u8::from(i % 2 == 1));
                for param in [mute_param(12), solo_param(3)] {
                    let command = Command::SetInstrumentParam(TrackId(3), param, on);
                    handle.send(command).unwrap();
                }
                // Another part of the sample and a pitch envelope for each hit.
                for (param, value) in [(END, 1.0 - 0.6 * on), (PITCH_AMOUNT, 24.0 * on)] {
                    let command =
                        Command::SetInstrumentParam(TrackId(3), pad_param(12, param), value);
                    handle.send(command).unwrap();
                }
                handle.send(Command::PadNote(TrackId(3), 48, 100)).unwrap();
            }
            80 => handle.send(Command::PressSlot(sampler, 1)).unwrap(),
            100 => {
                // A structural change while notes play: the instruments move to the new graph.
                project.add_scene("three");
                handle
                    .send(Command::SwapGraph(compile(&project, 48_000)))
                    .unwrap();
            }
            105 | 110 => {
                // A new route topology (the voices fade, the route swaps), then new levels only.
                let instrument = project.track_mut(synth).unwrap().instrument.as_mut();
                let route = &mut instrument.unwrap().route;
                if i == 105 {
                    route.links.push(sounder_core::route::Link::new(
                        sounder_core::route::Node::Insert(2),
                        sounder_core::route::Node::Out,
                    ));
                } else {
                    route.links[0].level = 0.4;
                }
                handle
                    .send(Command::SwapGraph(compile(&project, 48_000)))
                    .unwrap();
            }
            120 => handle.send(Command::PlaySlotFrom(sampler, 0, 0.0)).unwrap(),
            150 => handle.send(Command::SetArmed(synth, false)).unwrap(),
            // The keys move while notes are down, and a clip overdub starts.
            165 | 175 | 185 => handle
                .send(Command::SetKeys(sounder_engine::KeysInput {
                    track: Some(if i == 175 { sampler } else { synth }),
                    records: i == 165,
                    overdub_slot: (i == 185).then_some(0),
                }))
                .unwrap(),
            130 => handle.send(Command::SetOverdub(true)).unwrap(),
            140 => handle
                .send(Command::SetClock(sounder_engine::ClockSettings {
                    ports: 0b11,
                }))
                .unwrap(),
            160 => handle
                .send(Command::SetMonitor(synth, sounder_model::Monitor::In))
                .unwrap(),
            170 => handle.send(Command::SetRecordMidi(true)).unwrap(),
            180 => handle.send(Command::SetOverdub(false)).unwrap(),
            200 => handle.send(Command::StopClips(None)).unwrap(),
            250 => handle.send(Command::BackToArrangement).unwrap(),
            300 => handle.send(Command::Stop).unwrap(),
            320 => handle.send(Command::Play).unwrap(),
            _ => {}
        }
        assert_no_alloc(|| engine.process_at(&mut block, 2, now));
        while handle.pop_status().is_some() {}
        while output.pop().is_ok() {}
        while let Some(graph) = handle.pop_returned() {
            drop(graph);
        }
    }
    assert!(block.iter().all(|s| s.is_finite()));
}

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

/// A project with many timeline clips: audio clips with loop offsets, a warped
/// clip with stretched audio, and MIDI clips with content offsets.
fn timeline_project() -> Project {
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

#[test]
fn timeline_clips_and_warp_need_no_allocation() {
    let settings = EngineSettings {
        loop_range: LoopRange::new(0.0, 7_680.0).unwrap(),
        loop_enabled: true,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut project = timeline_project();
    engine.set_graph(compile(&project, 48_000));
    let mut block = vec![0.0_f32; 512 * 2];
    let mut graphs_sent = 0;

    handle.send(Command::Play).unwrap();
    for i in 0..400 {
        if i == 100 {
            // A structural edit: a moved and a removed clip, as after a drag and a delete.
            let audio = project
                .tracks()
                .iter()
                .find(|t| t.name == "audio")
                .expect("the audio track exists")
                .id;
            let first = project.track(audio).unwrap().clips[0].id;
            let second = project.track(audio).unwrap().clips[1].id;
            project.change_clip(first, |clip| clip.set_start(5_000.0));
            project.remove_clip(second);
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 150 {
            // A tempo nudge: the warped clip reads its render faster.
            handle.send(Command::SetTempo(123.6)).unwrap();
        }
        if i == 200 {
            handle.send(Command::SetTempo(97.0)).unwrap();
            handle.send(Command::Locate(3_000.0)).unwrap();
        }
        if i == 300 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Play).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }

    // Free the old graphs here, outside the audio thread.
    let returned = std::iter::from_fn(|| handle.pop_returned()).count();
    assert_eq!(returned, graphs_sent);
    assert!(block.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
}

/// Give a lane with points (tick, value).
fn automation_lane(
    target: sounder_model::AutomationTarget,
    points: &[(f64, f32)],
) -> sounder_model::AutomationLane {
    let points = points
        .iter()
        .map(|&(tick, value)| sounder_model::AutomationPoint::new(tick, value))
        .collect();
    sounder_model::AutomationLane {
        target,
        envelope: sounder_model::Envelope::new(points),
        overridden: false,
    }
}

#[test]
fn automation_and_note_edits_need_no_allocation() {
    use sounder_model::AutomationTarget;

    let settings = EngineSettings {
        launch_quantization: Quantization::Sixteenth,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut block = vec![0.0_f32; 256 * 2];

    // An audio track with mixer, send and device lanes, and a slot with clip envelopes.
    let mut project = midi_project();
    let ret = project.add_return("FX");
    let audio = project.add_audio_track("audio", None, memory_clip());
    project.set_send(audio, ret, 0.5, false);
    let utility = project
        .add_device(
            ChannelTarget::Track(audio),
            DeviceKind::Utility,
            defaults(device_params(DeviceKind::Utility)),
        )
        .unwrap();
    let filter = project
        .add_device(
            ChannelTarget::Track(audio),
            DeviceKind::Filter,
            defaults(device_params(DeviceKind::Filter)),
        )
        .unwrap();
    let ramp = [(0.0, 0.0), (1_920.0, 1.0), (3_840.0, 0.2)];
    project.track_mut(audio).unwrap().automation = vec![
        automation_lane(AutomationTarget::Volume, &ramp),
        automation_lane(AutomationTarget::Pan, &[(0.0, -1.0), (3_840.0, 1.0)]),
        automation_lane(
            AutomationTarget::Mute,
            &[(0.0, 0.0), (2_000.0, 1.0), (2_400.0, 0.0)],
        ),
        automation_lane(AutomationTarget::Send(ret), &ramp),
        automation_lane(
            AutomationTarget::Device(utility, 0),
            &[(0.0, -12.0), (3_840.0, 6.0)],
        ),
        automation_lane(
            AutomationTarget::Device(filter, 0),
            &[(0.0, 0.0), (960.0, 1.0)],
        ),
    ];
    // Lanes of the return track and the master, with a curve and the crossfader.
    let mut curved = automation_lane(AutomationTarget::Volume, &ramp);
    curved.envelope.set_curve(0, 0.6);
    project
        .lanes_mut(sounder_model::AutomationOwner::Return(ret))
        .unwrap()
        .extend([
            curved.clone(),
            automation_lane(AutomationTarget::Pan, &[(0.0, -1.0), (3_840.0, 1.0)]),
        ]);
    project
        .lanes_mut(sounder_model::AutomationOwner::Master)
        .unwrap()
        .extend([
            curved,
            automation_lane(AutomationTarget::Crossfader, &[(0.0, -1.0), (3_840.0, 1.0)]),
        ]);
    let mut slot = session_slot(LaunchMode::Trigger, true);
    slot.envelopes = vec![
        automation_lane(AutomationTarget::Volume, &ramp),
        automation_lane(
            AutomationTarget::Device(utility, 1),
            &[(0.0, -1.0), (960.0, 1.0)],
        ),
    ];
    project.set_slot(audio, 0, Some(slot)).unwrap();
    // The timeline clip of the audio track gets clip envelopes.
    let clip = project.track(audio).unwrap().clips[0].id;
    project.change_clip(clip, |clip| {
        clip.envelopes = vec![
            automation_lane(AutomationTarget::Volume, &[(0.0, 1.0), (960.0, 0.2)]),
            automation_lane(AutomationTarget::Device(utility, 0), &[(0.0, -6.0)]),
        ];
    });
    // The synth (track 1) gets an instrument lane.
    project.track_mut(TrackId(1)).unwrap().automation = vec![automation_lane(
        AutomationTarget::Instrument(sounder_dsp::synth2::FILTER1 + sounder_dsp::synth2::CUTOFF),
        &[(0.0, 200.0), (3_840.0, 4_000.0)],
    )];
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();

    for i in 0..400 {
        match i {
            40 => handle.send(Command::PressSlot(audio, 0)).unwrap(),
            // The note repeats at each sixteenth note while it is held.
            50 => handle.send(Command::NoteRepeat(TrackId(1), 240.0)).unwrap(),
            60 => handle
                .send(Command::TrackNote(TrackId(1), 64, 100))
                .unwrap(),
            70 => handle.send(Command::TrackNote(TrackId(1), 64, 0)).unwrap(),
            // A drum pad of the window plays, repeats and records like the MIDI input.
            72 => handle.send(Command::PadNote(TrackId(1), 36, 100)).unwrap(),
            78 => handle.send(Command::PadNote(TrackId(1), 36, 0)).unwrap(),
            80 => handle.send(Command::NoteRepeat(TrackId(1), 0.0)).unwrap(),
            100 => {
                // A manual change overrides the volume lane: a new graph without it.
                project.track_mut(audio).unwrap().automation[0].overridden = true;
                // The new graph also has a tempo map with a ramp and a time signature change.
                let song = project.song_mut();
                song.tempo = vec![
                    sounder_model::TempoPoint {
                        tick: 0.0,
                        tempo: 120.0,
                        ramp: true,
                    },
                    sounder_model::TempoPoint {
                        tick: 1_920.0,
                        tempo: 140.0,
                        ramp: false,
                    },
                ];
                song.signatures = vec![sounder_model::SignatureChange {
                    tick: 3_840.0,
                    numerator: 3,
                    denominator: 4,
                }];
                let timeline = project.song().timeline(
                    48_000.0,
                    120.0,
                    sounder_core::time::TimeSignature::default(),
                );
                let mut graph = compile(&project, 48_000);
                graph.set_tempo_timeline(&timeline);
                handle.send(Command::SwapGraph(graph)).unwrap();
            }
            150 => handle.send(Command::BackToArrangement).unwrap(),
            200 => {
                // A note edit of the MIDI clip, and the removal of the pan lane.
                let track = project.track_mut(TrackId(1)).unwrap();
                if let TimelineContent::Midi(midi) = &mut track.clips[0].content {
                    let notes = vec![sounder_model::Note {
                        start: 120.0,
                        length: 480.0,
                        pitch: 72,
                        velocity: 100,
                        chance: sounder_model::FULL_CHANCE,
                        ..Default::default()
                    }];
                    midi.clip = Arc::new(midi.clip.with_notes(notes));
                }
                project.track_mut(audio).unwrap().automation.remove(1);
                handle
                    .send(Command::SwapGraph(compile(&project, 48_000)))
                    .unwrap();
            }
            250 => handle.send(Command::Locate(960.0)).unwrap(),
            300 => handle.send(Command::Stop).unwrap(),
            320 => handle.send(Command::Play).unwrap(),
            _ => {}
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
        while let Some(graph) = handle.pop_returned() {
            drop(graph);
        }
    }
    assert!(block.iter().all(|s| s.is_finite()));
}

#[test]
fn worker_pool_and_load_need_no_allocation() {
    let settings = EngineSettings {
        loop_range: LoopRange::new(0.0, 7_680.0).unwrap(),
        loop_enabled: true,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    let mut project = timeline_project();
    for target in project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .collect::<Vec<_>>()
    {
        project.add_device(
            target,
            DeviceKind::Reverb,
            defaults(device_params(DeviceKind::Reverb)),
        );
    }
    engine.set_graph(compile(&project, 48_000));
    // Start the threads here: the pool allocates only when it starts.
    engine.set_worker_pool(Some(Arc::new(WorkerPool::new(2).unwrap())));
    // A large block: the engine splits it into graph blocks.
    let mut block = vec![0.0_f32; 1_024 * 2];
    let mut loads = 0;
    let mut track_loads = 0;

    handle.send(Command::Play).unwrap();
    for i in 0..300 {
        if i == 100 {
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
        }
        if i == 200 {
            handle.send(Command::Locate(3_000.0)).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while let Some(status) = handle.pop_status() {
            match status {
                Status::Block(block) => {
                    assert!(block.load.is_finite() && block.load >= 0.0);
                    loads += 1;
                }
                Status::TrackLoad(..) => track_loads += 1,
                _ => {}
            }
        }
    }

    assert_eq!(std::iter::from_fn(|| handle.pop_returned()).count(), 1);
    assert_eq!(loads, 300);
    assert!(track_loads > 0);
    assert!(block.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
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

/// A project with one looped warped clip with its render for `render_tempo` BPM.
fn warped_project(render_tempo: f64) -> Project {
    use sounder_model::{AudioTimelineClip, ClipTempo, Stretched};

    let model = memory_clip();
    let mut audio = AudioTimelineClip::new(model.clone());
    audio.warp = Some(120.0);
    let tempo = ClipTempo::constant(render_tempo);
    // The render is new data: a copy of the audio in its own buffer.
    let ClipSource::Memory(buffer) = &model.source else {
        unreachable!("a clip in memory")
    };
    audio.stretched = Some(Stretched {
        key: audio.render_key_for(&tempo),
        tempo,
        source: ClipSource::Memory(Arc::new((**buffer).clone())),
    });
    let mut project = Project::new();
    let track = project.add_track("warped");
    project.add_clip(track, "warped", None, TimelineContent::Audio(audio));
    project
}

#[test]
fn the_stretch_and_the_swap_to_a_new_render_need_no_allocation() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    engine.set_graph(compile(&warped_project(120.0), 48_000));
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0_f32; 512 * 2];
    for i in 0..100 {
        if i == 10 {
            // The grains of the stretch play the render of 120 BPM at 140 BPM.
            handle.send(Command::SetTempo(140.0)).unwrap();
        }
        if i == 50 {
            // The render for 140 BPM comes: a crossfade from the old render.
            handle
                .send(Command::SwapGraph(compile(&warped_project(140.0), 48_000)))
                .unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    assert_eq!(std::iter::from_fn(|| handle.pop_returned()).count(), 1);
    assert!(block.iter().any(|s| *s != 0.0));
}

/// The user table (four frames) and the remap curve of oscillator 3 of the
/// synth version 2 of the real-time test.
fn synth2_waves() -> sounder_core::wave::WavePatch {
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
fn synth2_route() -> sounder_core::route::RoutePatch {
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
fn synth2_mods() -> sounder_modkit::ModPatch {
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

#[test]
fn sounder_patches_play_and_swap_without_allocation() {
    use sounder_dsp::param::defaults;
    use sounder_model::{InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, Note};
    use sounder_patch::{factory, library::DEVICE_PARAMS};

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut project = Project::new();
    let notes = (0..8)
        .map(|n| Note {
            start: f64::from(n) * 240.0,
            length: 400.0,
            pitch: 48 + n as u8 * 4,
            velocity: 100,
            ..Default::default()
        })
        .collect();
    let clip = Arc::new(MidiClip::new(notes, 3_840.0, true));
    let track = project.add_midi_track(
        "patch",
        Some(InstrumentModel {
            kind: InstrumentKind::Patch,
            params: defaults(&DEVICE_PARAMS),
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: Some(Box::new(factory::subtractive())),
            compare: None,
        }),
    );
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip,
        start: 0.0,
        length: 3_840.0 * 8.0,
        offset: 0.0,
    });
    project.add_clip(track, "notes", None, content);
    let effect = project
        .add_device(
            ChannelTarget::Track(track),
            DeviceKind::Patch,
            defaults(&DEVICE_PARAMS),
        )
        .unwrap();
    project.device_mut(effect).unwrap().patch = Some(Box::new(factory::dub_delay()));
    engine.set_graph(compile(&project, 48_000));
    let mut block = vec![0.0_f32; 256 * 2];
    let mut energy = 0.0;
    handle.send(Command::Play).unwrap();
    for i in 0..400 {
        let swap = match i {
            // New values of the same structure: the programs take them.
            60 | 160 => {
                let patch = project.track_mut(track).unwrap().instrument.as_mut();
                let module = &mut patch.unwrap().patch.as_mut().unwrap().graph.modules[5];
                module.params[1] = if i == 60 { 12.0 } else { 0.0 };
                let device = project.device_mut(effect).unwrap();
                device.patch.as_mut().unwrap().graph.modules[7].params[0] = 0.01;
                true
            }
            // A new structure: the new programs fade in.
            110 | 210 => {
                let patch = project.track_mut(track).unwrap().instrument.as_mut();
                patch.unwrap().patch.as_mut().unwrap().graph.cables.pop();
                let device = project.device_mut(effect).unwrap();
                device.patch.as_mut().unwrap().graph.cables.pop();
                true
            }
            _ => false,
        };
        if swap {
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        energy += block.iter().map(|s| s * s).sum::<f32>();
        while handle.pop_status().is_some() {}
        while let Some(graph) = handle.pop_returned() {
            drop(graph);
        }
    }
    assert!(block.iter().all(|s| s.is_finite()));
    assert!(energy > 1.0, "{energy}");
}
