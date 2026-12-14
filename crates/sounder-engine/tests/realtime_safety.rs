//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache};
use sounder_core::time::TimeSignature;
use sounder_dsp::effects::{compressor, echo, reverb};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine,
    EngineSettings, LaunchMode, LoopRange, Quantization, Status, TrackId, compile, device_params,
};
use sounder_model::{ClipModel, Project, SlotClip, SlotModel};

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
    let mut block = vec![0.0_f32; 512 * 2];
    let signature = TimeSignature::new(7, 8).unwrap();
    let loop_range = LoopRange::new(0.0, 1_920.0).unwrap();

    let mut project = Project::new();
    let first = project.add_track("memory", None, Some(memory_clip()));
    let second = project.add_track("stream", None, Some(stream_clip()));
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();

    let mut graphs_sent = 0;
    for i in 0..200 {
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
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
            project.add_track("third", None, Some(memory_clip()));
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
            let moved = ClipParams::full(20_000, 480.0, SAMPLE_RATE);
            handle.send(Command::SetClipParams(first, moved)).unwrap();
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
        assert_no_alloc(|| engine.process(&mut block, 2));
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
    project.add_track("memory", None, Some(memory_clip()));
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

fn session_slot(mode: LaunchMode, looped: bool) -> SlotModel {
    let mut clip = memory_clip();
    clip.params.looped = looped;
    SlotModel {
        name: "slot".into(),
        file: None,
        clip: SlotClip::Audio(clip),
        mode,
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
    let first = project.add_track("a", None, Some(memory_clip()));
    let second = project.add_track("b", None, Some(stream_clip()));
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
            80 => Some(Command::LaunchScene(2)),
            90 => Some(Command::SetLaunchQuantization(Quantization::Bar)),
            100 => Some(Command::SetSlotMode(first, 0, LaunchMode::Toggle)),
            110 => Some(Command::LaunchScene(0)),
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

/// A project with a synth track (1), a sampler track (2) and a MIDI clip in a slot of each.
/// Both tracks are armed. Track 1 sends its notes to the MIDI output.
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
        })
        .collect();
    let clip = Arc::new(MidiClip::new(notes, 3_840.0, true));
    let sample = AudioBuffer::new(48_000, vec![vec![0.2; 24_000]]);

    let mut project = Project::new();
    project.add_scene("one");
    project.add_scene("two");
    let synth = project.add_midi_track(
        "synth",
        InstrumentModel {
            kind: InstrumentKind::Synth,
            params: defaults(&sounder_dsp::synth::PARAMS),
            sample: None,
        },
    );
    let sampler = project.add_midi_track(
        "sampler",
        InstrumentModel {
            kind: InstrumentKind::Sampler,
            params: defaults(&sounder_dsp::sampler::PARAMS),
            sample: Some(SamplerSample {
                buffer: Arc::new(sample),
                file: None,
            }),
        },
    );
    for track in [synth, sampler] {
        let model = project.track_mut(track).expect("the track exists");
        model.armed = true;
        model.midi_clip = Some(MidiArrangementClip {
            clip: Arc::clone(&clip),
            start: 0.0,
            length: 3_840.0 * 4.0,
        });
        let slot = SlotModel {
            name: "midi".into(),
            file: None,
            clip: SlotClip::Midi(Arc::clone(&clip)),
            mode: LaunchMode::Trigger,
        };
        project
            .set_slot(track, 0, Some(slot))
            .expect("the slot exists");
    }
    project.track_mut(synth).expect("the track exists").midi_out = true;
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
                MidiMessage::NoteOff { channel: 0, pitch }
            };
            let _ = input.push(TimedMidi {
                time: now - 10 * ms + offset * ms,
                message,
            });
        }
        match i {
            20 => handle.send(Command::PressSlot(synth, 0)).unwrap(),
            40 => handle.send(Command::RecordSlot(sampler, 1)).unwrap(),
            60 => handle
                .send(Command::SetInstrumentParam(
                    synth,
                    sounder_dsp::synth::CUTOFF,
                    400.0,
                ))
                .unwrap(),
            80 => handle.send(Command::PressSlot(sampler, 1)).unwrap(),
            100 => {
                // A structural change while notes play: the instruments move to the new graph.
                project.add_scene("three");
                handle
                    .send(Command::SwapGraph(compile(&project, 48_000)))
                    .unwrap();
            }
            120 => handle.send(Command::PlaySlotFrom(sampler, 0, 0.0)).unwrap(),
            150 => handle.send(Command::SetArmed(synth, false)).unwrap(),
            160 => handle.send(Command::SetMidiOut(synth, false)).unwrap(),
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
    let track = project.add_track("memory", None, Some(memory_clip()));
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
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();

    let mut graphs_sent = 0;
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
        if i == 30 {
            for device in &devices {
                handle
                    .send(Command::SetDeviceBypass(*device, false))
                    .unwrap();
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
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    assert_eq!(
        std::iter::from_fn(|| handle.pop_returned()).count(),
        graphs_sent
    );
    assert!(engine.graph().has_device(delay));
}
