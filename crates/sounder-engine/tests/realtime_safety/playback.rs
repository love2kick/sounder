//! Clips, slots, automation and the workers.

use super::*;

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
