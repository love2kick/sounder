//! The recording of notes and slots, the keys track and the audio input.

use super::*;
use crate::graph::KeysInput;

#[test]
fn slot_record_after_count_in_starts_with_the_play() {
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    handle.send(Command::CountIn(1)).unwrap();
    handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
    // One bar of 4/4 at 120 BPM is 96000 samples: 375 blocks of 256 frames.
    render(&mut engine, 1, 380);
    let mut beats = Vec::new();
    let mut recording = None;
    while let Some(status) = handle.pop_status() {
        match status {
            Status::Block(block) if block.count_in > 0 => {
                assert!(!block.playing, "no play during the count-in");
                if beats.last() != Some(&block.count_in) {
                    beats.push(block.count_in);
                }
            }
            Status::Session(TrackId(1), lane) if lane.recording.is_some() => {
                recording.get_or_insert(lane.changed_at);
            }
            _ => {}
        }
    }
    assert_eq!(beats, [4, 3, 2, 1]);
    assert!(
        recording.is_some(),
        "the recording starts after the count-in"
    );
}

#[test]
fn cancelled_slot_record_makes_no_clip() {
    let settings = EngineSettings {
        launch_quantization: Quantization::Bar,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    handle.send(Command::Play).unwrap();
    render(&mut engine, 1, 4);
    // The record waits for the next bar. The cancel comes before it.
    handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
    render(&mut engine, 1, 4);
    handle.send(Command::CancelRecord(TrackId(1))).unwrap();
    // Two bars at 120 BPM: 192000 samples, 750 blocks.
    render(&mut engine, 1, 760);
    let mut queued = false;
    while let Some(status) = handle.pop_status() {
        match status {
            Status::Session(TrackId(1), lane) => {
                queued |= lane.queued == Some(crate::Queued::Record(0));
                assert_eq!(lane.recording, None, "the recording never starts");
            }
            Status::RecordingFinished(..) => panic!("no recording ends"),
            _ => {}
        }
    }
    assert!(queued, "the record waited for the grid first");
}

fn note_off(time: u64, pitch: u8) -> TimedMidi {
    TimedMidi {
        time,
        message: crate::midi::MidiMessage::NoteOff {
            channel: 0,
            pitch,
            velocity: 64,
        },
        port: 0,
    }
}

/// Two MIDI tracks with a synth (1 and 2) and two scenes. No track is armed.
fn two_synths() -> sounder_model::Project {
    let mut project = synth_project();
    project.add_scene("two");
    project.track_mut(TrackId(1)).unwrap().armed = false;
    let instrument = project.track(TrackId(1)).unwrap().instrument.clone();
    let second = project.add_midi_track("second", instrument);
    assert_eq!(second, TrackId(2));
    project
}

/// The keys track `track` with no recording.
fn keys(track: u32) -> KeysInput {
    KeysInput {
        track: Some(TrackId(track)),
        ..KeysInput::default()
    }
}

#[test]
fn the_keys_track_plays_without_the_arm_and_ends_its_notes_when_the_keys_move() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut held = std::collections::HashMap::new();
    handle.send(Command::SetKeys(keys(1))).unwrap();
    input.push(note_on(5 * MS, 57)).unwrap();
    assert!(block_at(&mut engine, 10 * MS).iter().any(|&s| s != 0.0));
    for n in 2..12 {
        block_at(&mut engine, n * 10 * MS);
    }
    let events = recorded(&mut handle, &mut held);
    assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (1, 0));
    assert!(events.iter().all(|(t, e)| *t == TrackId(1) && e.step));

    // The key is down while the keys move: the note of track 1 ends. A
    // graph swap in the same block keeps the held notes.
    handle.send(Command::SetKeys(keys(2))).unwrap();
    handle
        .send(Command::SwapGraph(crate::graph::compile(
            &two_synths(),
            48_000,
        )))
        .unwrap();
    for n in 12..24 {
        block_at(&mut engine, n * 10 * MS);
    }
    recorded(&mut handle, &mut held);
    assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (0, 0));

    // The new track plays, also after the late end of the old key.
    input.push(note_off(241 * MS, 57)).unwrap();
    input.push(note_on(245 * MS, 60)).unwrap();
    for n in 25..36 {
        block_at(&mut engine, n * 10 * MS);
    }
    recorded(&mut handle, &mut held);
    assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (0, 1));
}

#[test]
fn a_slot_recording_takes_the_keys_until_it_ends() {
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    // The ends of a recording: a second press, a cancel and a transport stop.
    for end in [
        Command::PressSlot(TrackId(2), 0),
        Command::CancelRecord(TrackId(2)),
        Command::Stop,
    ] {
        let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
        engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
        let mut input = handle.take_midi_input().unwrap();
        let mut held = std::collections::HashMap::new();
        handle.send(Command::SetKeys(keys(1))).unwrap();
        handle.send(Command::RecordSlot(TrackId(2), 0)).unwrap();
        block_at(&mut engine, 10 * MS);
        input.push(note_on(15 * MS, 60)).unwrap();
        block_at(&mut engine, 20 * MS);
        let events = recorded(&mut handle, &mut held);
        assert_eq!(events.len(), 1, "only the track that records");
        assert_eq!(events[0].0, TrackId(2));
        assert!(!events[0].1.captured && !events[0].1.step);

        handle.send(end).unwrap();
        block_at(&mut engine, 30 * MS);
        block_at(&mut engine, 40 * MS);
        recorded(&mut handle, &mut held);
        input.push(note_on(45 * MS, 62)).unwrap();
        for n in 5..16 {
            block_at(&mut engine, n * 10 * MS);
        }
        let events = recorded(&mut handle, &mut held);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].0, TrackId(1), "the keys are back");
        assert_eq!((held[&TrackId(1)], held[&TrackId(2)]), (1, 0));
    }
}

#[test]
fn a_stop_in_the_count_in_gives_the_keys_back() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&two_synths(), 48_000));
    let mut input = handle.take_midi_input().unwrap();
    handle.send(Command::SetKeys(keys(1))).unwrap();
    handle.send(Command::CountIn(1)).unwrap();
    handle.send(Command::RecordSlot(TrackId(2), 0)).unwrap();
    block_at(&mut engine, 10 * MS);
    handle.send(Command::Stop).unwrap();
    input.push(note_on(15 * MS, 60)).unwrap();
    block_at(&mut engine, 20 * MS);
    let mut waits = None;
    let mut tracks = Vec::new();
    while let Some(status) = handle.pop_status() {
        match status {
            Status::Session(TrackId(2), lane) => waits = lane.queued,
            Status::Recorded(track, _) => tracks.push(track),
            _ => {}
        }
    }
    assert_eq!(waits, None, "the recording does not wait any more");
    assert_eq!(tracks, [TrackId(1)]);
}

#[test]
fn a_take_has_the_armed_tracks_and_the_keys_track_only_on_request() {
    let mut project = two_synths();
    project.track_mut(TrackId(2)).unwrap().armed = true;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut held = std::collections::HashMap::new();
    handle.send(Command::SetKeys(keys(1))).unwrap();
    handle.send(Command::SetRecordMidi(true)).unwrap();
    handle.send(Command::Play).unwrap();
    block_at(&mut engine, 10 * MS);
    input.push(note_on(15 * MS, 60)).unwrap();
    block_at(&mut engine, 20 * MS);
    let captured: Vec<_> = recorded(&mut handle, &mut held)
        .iter()
        .map(|(t, e)| (*t, e.captured))
        .collect();
    assert_eq!(captured, [(TrackId(1), true), (TrackId(2), false)]);

    handle
        .send(Command::SetKeys(KeysInput {
            records: true,
            ..keys(1)
        }))
        .unwrap();
    input.push(note_on(25 * MS, 62)).unwrap();
    block_at(&mut engine, 30 * MS);
    let events = recorded(&mut handle, &mut held);
    assert!(events.iter().all(|(_, e)| !e.captured));
    assert_eq!(events.len(), 2);
}

#[test]
fn a_clip_overdub_records_only_into_its_clip() {
    let mut project = two_synths();
    for track in [TrackId(1), TrackId(2)] {
        for scene in [0, 1] {
            let clip = sounder_model::MidiClip::new(Vec::new(), 960.0, true);
            let clip = sounder_model::SlotClip::Midi(Arc::new(clip));
            let slot = sounder_model::SlotModel::new("clip", None, clip);
            project.set_slot(track, scene, Some(slot));
        }
    }
    project.track_mut(TrackId(2)).unwrap().armed = true;
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut held = std::collections::HashMap::new();
    let own = KeysInput {
        overdub_slot: Some(0),
        ..keys(1)
    };
    handle.send(Command::SetKeys(own)).unwrap();
    handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
    handle.send(Command::PressSlot(TrackId(2), 0)).unwrap();
    block_at(&mut engine, 10 * MS);
    input.push(note_on(15 * MS, 60)).unwrap();
    block_at(&mut engine, 20 * MS);
    let events = recorded(&mut handle, &mut held);
    let slots: Vec<_> = events
        .iter()
        .map(|(t, e)| (*t, e.overdub.map(|(slot, _)| slot), e.captured))
        .collect();
    assert_eq!(
        slots,
        [(TrackId(1), Some(0), false), (TrackId(2), None, true)]
    );
    // Another clip of the track plays: its notes stay out of the clip.
    handle.send(Command::PressSlot(TrackId(1), 1)).unwrap();
    block_at(&mut engine, 30 * MS);
    input.push(note_on(35 * MS, 62)).unwrap();
    block_at(&mut engine, 40 * MS);
    let events = recorded(&mut handle, &mut held);
    assert!(events.iter().all(|(_, e)| e.overdub.is_none()));
}

#[test]
fn recording_reports_notes_and_end() {
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    let mut input = handle.take_midi_input().unwrap();

    handle.send(Command::RecordSlot(TrackId(1), 0)).unwrap();
    block_at(&mut engine, 10 * MS);
    input.push(note_on(15 * MS, 60)).unwrap();
    block_at(&mut engine, 20 * MS);
    input.push(note_off(25 * MS, 60)).unwrap();
    block_at(&mut engine, 30 * MS);
    handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
    block_at(&mut engine, 40 * MS);

    let mut recorded = Vec::new();
    let mut finished = None;
    while let Some(status) = handle.pop_status() {
        match status {
            Status::Recorded(TrackId(1), event) => recorded.push(event),
            Status::RecordingFinished(TrackId(1), f) => finished = Some(f),
            _ => {}
        }
    }
    // 120 BPM at 48 kHz: one tick is 25 frames. The note starts at frame 720 (28.8 ticks).
    assert_eq!(recorded.len(), 2);
    assert!((recorded[0].tick - 28.8).abs() < 0.1, "{:?}", recorded[0]);
    assert_eq!(
        recorded[0].event,
        MidiEvent::NoteOn {
            pitch: 60,
            velocity: 100
        }
    );
    assert_eq!(recorded[1].event, MidiEvent::note_off(60));
    let finished = finished.unwrap();
    assert_eq!(finished.slot, 0);
    assert_eq!(finished.start, 0.0);
    assert!((finished.end - 57.6).abs() < 0.1, "{finished:?}");
}

#[test]
fn audio_track_monitors_the_input_device() {
    let mut project = sounder_model::Project::new();
    let track = project.add_track("vocal");
    project.track_mut(track).unwrap().routing.external = sounder_model::ExternalInput {
        first: 1,
        stereo: false,
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_limiter_enabled(false);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let link = handle.input_link();
    link.set_format(2, 48_000);
    // Channel 1 has 0.25, channel 2 has 0.5.
    let push = |frames: usize| assert!(link.push(frames * 2, |i| [0.25, 0.5][i % 2]));
    let mut block = vec![0.0; 480 * 2];
    // The reader drops the samples of a new stream format and then waits
    // for its reserve: run some blocks for each state.
    let mut run = |engine: &mut Engine| {
        for _ in 0..4 {
            push(480);
            engine.process(&mut block, 2);
        }
        (block[958], block[959])
    };
    assert_eq!(run(&mut engine), (0.0, 0.0), "Auto: not armed, no input");
    handle.send(Command::SetArmed(track, true)).unwrap();
    let (left, right) = run(&mut engine);
    assert!(
        (left - 0.5).abs() < 0.01 && (right - 0.5).abs() < 0.01,
        "{left} {right}"
    );
    handle
        .send(Command::SetMonitor(track, Monitor::Off))
        .unwrap();
    assert_eq!(run(&mut engine), (0.0, 0.0), "Off: armed, no input");
    assert!(assert_no_alloc::assert_no_alloc(|| run(&mut engine)) == (0.0, 0.0));
}

#[test]
fn pad_notes_and_their_repeats_are_recorded() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = true;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    // A sixteenth note is 240 ticks of 25 frames: 6000 frames, 125 ms at 48 kHz.
    handle.send(Command::NoteRepeat(TrackId(1), 240.0)).unwrap();
    handle.send(Command::PadNote(TrackId(1), 36, 100)).unwrap();
    for n in 1..=30 {
        block_at(&mut engine, n * 10 * MS);
    }
    let starts = std::iter::from_fn(|| handle.pop_status())
        .filter(|s| {
            matches!(
                s,
                Status::Recorded(_, event)
                    if event.step && matches!(event.event, MidiEvent::NoteOn { pitch: 36, .. })
            )
        })
        .count();
    // The press and two repeats in 300 ms while the transport is stopped.
    assert_eq!(starts, 3);
}

#[test]
fn overdub_reports_clip_position() {
    let mut project = synth_project();
    let clip = sounder_model::MidiClip::new(Vec::new(), 960.0, true);
    let slot =
        sounder_model::SlotModel::new("loop", None, sounder_model::SlotClip::Midi(Arc::new(clip)));
    project.set_slot(TrackId(1), 0, Some(slot)).unwrap();
    let settings = EngineSettings {
        launch_quantization: Quantization::None,
        ..silent_settings()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    handle.send(Command::PressSlot(TrackId(1), 0)).unwrap();
    handle.send(Command::SetOverdub(true)).unwrap();
    // 960 ticks at 25 frames each: 0.5 s. Play 0.6 s, then a note.
    for n in 1..=60 {
        block_at(&mut engine, n * 10 * MS);
    }
    input.push(note_on(605 * MS, 60)).unwrap();
    block_at(&mut engine, 610 * MS);
    let event = std::iter::from_fn(|| handle.pop_status())
        .find_map(|s| match s {
            Status::Recorded(_, event) => Some(event),
            _ => None,
        })
        .unwrap();
    let (slot, phase) = event.overdub.unwrap();
    assert_eq!(slot, 0);
    // 60 blocks are 1152 ticks, frame 240 of the next block adds 9.6
    // ticks: transport tick 1161.6 is clip tick 201.6.
    assert!((phase - (event.tick - 960.0)).abs() < 1e-6, "{event:?}");
    assert!((phase - 201.6).abs() < 0.1, "{phase}");
}

#[test]
fn armed_track_without_input_is_silent() {
    // The engine has no input stream: the input reader gives no channels.
    let mut project = constant_project(&[0.0]);
    project.track_mut(TrackId(1)).unwrap().armed = true;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    let mut block = vec![1.0; BLOCK_FRAMES * 2];
    for _ in 0..4 {
        engine.process(&mut block, 2);
    }
    assert!(block.iter().all(|s| *s == 0.0));
}
