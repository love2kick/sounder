//! The MIDI input and output, the routes, the monitor and the instruments.

use sounder_model::ChannelTarget;

use super::*;
use crate::midi_clock::ClockSettings;

#[test]
fn midi_input_plays_armed_instrument_at_exact_frame() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    let mut input = handle.take_midi_input().unwrap();
    assert!(handle.take_midi_input().is_none());

    // The block ends at 1000 ms and plays the period from 990 ms: 995 ms is frame 240.
    input.push(note_on(995 * MS, 57)).unwrap();
    let out = block_at(&mut engine, 1_000 * MS);
    let first = out.iter().position(|&s| s != 0.0).unwrap();
    assert!((240..=241).contains(&first), "first sound at {first}");
}

#[test]
fn disarmed_track_ignores_midi_input() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = false;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    input.push(note_on(995 * MS, 57)).unwrap();
    assert!(block_at(&mut engine, 1_000 * MS).iter().all(|&s| s == 0.0));

    handle.send(Command::SetArmed(TrackId(1), true)).unwrap();
    input.push(note_on(1_005 * MS, 57)).unwrap();
    assert!(block_at(&mut engine, 1_010 * MS).iter().any(|&s| s != 0.0));
}

#[test]
fn midi_out_track_sends_timed_notes() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();

    input.push(note_on(995 * MS, 64)).unwrap();
    block_at(&mut engine, 1_000 * MS);
    let sent = output.pop().unwrap();
    assert_eq!(
        sent.message,
        crate::midi::MidiMessage::NoteOn {
            channel: 0,
            pitch: 64,
            velocity: 100
        }
    );
    // Frame 240 of a block that plays one block (10 ms) after 1000 ms.
    assert_eq!(sent.time, 1_015 * MS);
}

#[test]
fn midi_track_without_instrument_is_silent_and_sends_notes() {
    let mut project = synth_project();
    project.set_instrument(TrackId(1), None).unwrap();
    project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();

    input.push(note_on(995 * MS, 64)).unwrap();
    assert!(block_at(&mut engine, 1_000 * MS).iter().all(|&s| s == 0.0));
    let sent = output.pop().unwrap();
    assert_eq!(sent.time, 1_015 * MS);
    assert!(matches!(
        sent.message,
        crate::midi::MidiMessage::NoteOn { pitch: 64, .. }
    ));
}

/// Give all messages in the MIDI output queue.
fn drain(output: &mut rtrb::Consumer<TimedMidi>) -> Vec<TimedMidi> {
    std::iter::from_fn(|| output.pop().ok()).collect()
}

fn message_on(channel: u8, pitch: u8) -> TimedMidi {
    TimedMidi {
        time: 995 * MS,
        message: crate::midi::MidiMessage::NoteOn {
            channel,
            pitch,
            velocity: 100,
        },
        port: 0,
    }
}

#[test]
fn input_route_selects_port_and_channel() {
    let mut project = synth_project();
    let track = project.track_mut(TrackId(1)).unwrap();
    track.midi_input = sounder_model::MidiInputRoute {
        port: Some("keys".into()),
        channel: Some(2),
        mpe: false,
        track: None,
    };
    track.midi_output = Some(MidiOutputRoute {
        port: Some("synth".into()),
        channel: 9,
        mpe: false,
    });
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut graph = crate::graph::compile(&project, 48_000);
    graph.set_midi_ports(&["other".into(), "keys".into()], &["synth".into()]);
    engine.set_graph(graph);
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();

    // The wrong channel, then the wrong port, then the right port and channel.
    input.push(message_on(0, 60)).unwrap();
    input
        .push(TimedMidi {
            port: 0,
            ..message_on(2, 61)
        })
        .unwrap();
    input
        .push(TimedMidi {
            port: 1,
            ..message_on(2, 62)
        })
        .unwrap();
    block_at(&mut engine, 1_000 * MS);
    let sent = drain(&mut output);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].port, 0);
    assert_eq!(
        sent[0].message,
        crate::midi::MidiMessage::NoteOn {
            channel: 9,
            pitch: 62,
            velocity: 100
        }
    );
}

#[test]
fn a_track_plays_the_midi_of_another_track_after_its_midi_effects() {
    let mut project = synth_project();
    // Track 1 takes the keys and adds a fifth with its chord effect.
    let chord = sounder_model::DeviceModel {
        old_ranges: false,
        id: sounder_model::DeviceId(50),
        kind: sounder_model::DeviceKind::Chord,
        params: vec![7.0, 0.0, 0.0],
        bypass: false,
        plugin: None,
        rack: None,
        sidechain: None,
        modulation: Vec::new(),
        modulator: None,
        impulse: None,
        patch: None,
    };
    project.track_mut(TrackId(1)).unwrap().devices.push(chord);
    let layer = project.add_midi_track(
        "layer",
        project.track(TrackId(1)).unwrap().instrument.clone(),
    );
    project
        .set_midi_input_track(layer, Some(TrackId(1)))
        .unwrap();
    project.track_mut(layer).unwrap().midi_output = Some(MidiOutputRoute {
        port: Some("synth".into()),
        channel: 0,
        mpe: false,
    });
    // A cycle back to track 1 is refused.
    assert!(
        project
            .set_midi_input_track(TrackId(1), Some(layer))
            .is_err()
    );
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    let mut graph = crate::graph::compile(&project, 48_000);
    graph.set_midi_ports(&["keys".into()], &["synth".into()]);
    engine.set_graph(graph);
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();
    input.push(note_on(995 * MS, 60)).unwrap();
    block_at(&mut engine, 1_000 * MS);
    let pitches: Vec<u8> = drain(&mut output)
        .into_iter()
        .filter_map(|m| match m.message {
            crate::midi::MidiMessage::NoteOn { pitch, .. } => Some(pitch),
            _ => None,
        })
        .collect();
    assert_eq!(
        pitches,
        [60, 67],
        "the layer track plays the notes of the chord"
    );
    // The instrument of the layer track plays too.
    for n in 1..40 {
        block_at(&mut engine, (1_000 + n * 2) * MS);
    }
    let voices = std::iter::from_fn(|| handle.pop_status())
        .filter_map(|status| match status {
            Status::Instrument(id, status) if id == layer => Some(status.voices),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    assert!(voices >= 2, "voices {voices}");
}

#[test]
fn monitor_setting_controls_play_and_record() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = false;
    project.track_mut(TrackId(1)).unwrap().monitor = Monitor::In;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    input.push(note_on(995 * MS, 57)).unwrap();
    assert!(
        block_at(&mut engine, 1_000 * MS).iter().any(|&s| s != 0.0),
        "monitor In plays without the arm"
    );

    // Monitor Off: the armed track records the input but does not play it.
    handle
        .send(Command::SetMonitor(TrackId(1), Monitor::Off))
        .unwrap();
    handle.send(Command::SetArmed(TrackId(1), true)).unwrap();
    handle.send(Command::SetRecordMidi(true)).unwrap();
    for n in 101..120 {
        block_at(&mut engine, n * 10 * MS);
    }
    input.push(note_on(1_205 * MS, 60)).unwrap();
    let out = block_at(&mut engine, 1_210 * MS);
    assert!(out.iter().all(|s| s.abs() < 1e-3), "no new note");
    let recorded = std::iter::from_fn(|| handle.pop_status())
        .filter(|s| matches!(s, Status::Recorded(..)))
        .count();
    assert_eq!(recorded, 1);
}

#[test]
fn midi_effects_change_the_output_events() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
    let chord = sounder_model::DeviceKind::Chord;
    project.add_device(
        ChannelTarget::Track(TrackId(1)),
        chord,
        vec![12.0, 0.0, 0.0],
    );
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    let mut output = handle.take_midi_output().unwrap();
    input.push(note_on(995 * MS, 60)).unwrap();
    block_at(&mut engine, 1_000 * MS);
    let pitches: Vec<_> = drain(&mut output)
        .iter()
        .map(|m| m.message.event())
        .collect();
    assert_eq!(
        pitches,
        [
            Some(MidiEvent::NoteOn {
                pitch: 60,
                velocity: 100
            }),
            Some(MidiEvent::NoteOn {
                pitch: 72,
                velocity: 100
            })
        ]
    );
}

#[test]
fn clip_controls_go_to_the_output() {
    use sounder_core::midi::{ControlKind, ControlPoint};

    let mut project = synth_project();
    let clip =
        sounder_model::MidiClip::new(Vec::new(), 960.0, true).with_controls(vec![ControlPoint {
            tick: 0.0,
            kind: ControlKind::PitchBend,
            value: 10_000,
        }]);
    let content = sounder_model::TimelineContent::Midi(sounder_model::MidiArrangementClip {
        clip: Arc::new(clip),
        start: 0.0,
        length: 960.0,
        offset: 0.0,
    });
    project.add_clip(TrackId(1), "bend", None, content);
    project.track_mut(TrackId(1)).unwrap().midi_output = Some(MidiOutputRoute::default());
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut output = handle.take_midi_output().unwrap();
    handle.send(Command::Play).unwrap();
    block_at(&mut engine, 10 * MS);
    let sent = drain(&mut output);
    assert_eq!(
        sent[0].message,
        crate::midi::MidiMessage::PitchBend {
            channel: 0,
            value: 10_000
        }
    );
}

#[test]
fn clock_output_sends_start_and_pulses() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    let mut output = handle.take_midi_output().unwrap();
    handle
        .send(Command::SetClock(ClockSettings { ports: 0b10 }))
        .unwrap();
    handle.send(Command::Play).unwrap();
    // 120 BPM: 48 pulses each second, 10 blocks of 10 ms are 0.1 s: 5 pulses.
    for n in 1..=10 {
        block_at(&mut engine, n * 10 * MS);
    }
    let sent = drain(&mut output);
    assert!(sent.iter().all(|m| m.port == 1));
    assert_eq!(sent[0].message, crate::midi::MidiMessage::Start);
    let pulses = sent
        .iter()
        .filter(|m| m.message == crate::midi::MidiMessage::Clock)
        .count();
    assert_eq!(pulses, 5);
    assert!(
        sent.windows(2).all(|w| w[0].time <= w[1].time),
        "time order"
    );
}

#[test]
fn a_pad_click_plays_on_a_track_that_is_not_armed() {
    // D71: a new MIDI track has the monitor "Auto" and is not armed.
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = false;
    let track = project.track(TrackId(1)).unwrap();
    assert_eq!(track.monitor, sounder_model::Monitor::Auto);
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
    let mut peak = 0.0f32;
    for n in 1..=10 {
        let block = block_at(&mut engine, n * 10 * MS);
        peak = block.iter().fold(peak, |p, s| p.max(s.abs()));
    }
    assert!(peak > 0.001, "the pad gave silence: {peak}");
    // Nothing is recorded on a track that is not armed.
    assert!(!std::iter::from_fn(|| handle.pop_status()).any(|s| matches!(s, Status::Recorded(..))));
}

#[test]
fn instrument_param_command_changes_level() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&synth_project(), 48_000));
    let mut input = handle.take_midi_input().unwrap();
    input.push(note_on(0, 57)).unwrap();
    let loud: f32 = (1..30)
        .flat_map(|n| block_at(&mut engine, n * 10 * MS))
        .skip(9_600)
        .fold(0.0, |m, s| m.max(s.abs()));
    handle
        .send(Command::SetInstrumentParam(
            TrackId(1),
            sounder_dsp::synth::VOLUME,
            -46.0,
        ))
        .unwrap();
    let quiet: f32 = (30..60)
        .flat_map(|n| block_at(&mut engine, n * 10 * MS))
        .skip(4_800)
        .fold(0.0, |m, s| m.max(s.abs()));
    assert!(quiet < loud * 0.02, "loud {loud}, quiet {quiet}");
}

#[test]
fn graph_swap_keeps_instrument_voices() {
    let project = synth_project();
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let mut input = handle.take_midi_input().unwrap();
    input.push(note_on(0, 57)).unwrap();
    for n in 1..10 {
        block_at(&mut engine, n * 10 * MS);
    }
    handle
        .send(Command::SwapGraph(crate::graph::compile(&project, 48_000)))
        .unwrap();
    let out = block_at(&mut engine, 100 * MS);
    let max_step = out
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(out.iter().any(|&s| s.abs() > 0.01), "the note continues");
    assert!(max_step < 0.1, "no click: {max_step}");
    // The old graph comes back with the unused new instrument.
    let mut block = vec![0.0; 2];
    engine.process_at(&mut block, 2, 101 * MS);
    assert!(handle.pop_returned().is_some());
}
