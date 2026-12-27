//! Instruments, patches and the recording of notes.

use super::*;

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
