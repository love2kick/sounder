//! The MIDI effects in the engine: the notes come at the same frames for blocks of each size, no
//! note at the MIDI output stays without its end after a new graph, and nothing allocates.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_dsp::param::defaults;
use sounder_engine::midi_effects::{arp, chord, length, random, scale};
use sounder_engine::{
    Command, Engine, EngineHandle, EngineSettings, MAX_TRACED, MidiMessage, MidiPoint, Status,
    TimedMidi, compile, device_params,
};
use sounder_model::{
    ChannelTarget, DeviceId, DeviceKind, MidiArrangementClip, MidiClip, MidiOutputRoute, Note,
    Project, TimelineContent, TrackId,
};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;

/// Add a track without an instrument whose notes go to the MIDI output: a chord of 4 notes, 8
/// times one after the other.
fn track(project: &mut Project, effects: &[(DeviceKind, &[(usize, f32)])]) -> TrackId {
    let track = project.add_midi_track("notes", None);
    let notes = (0..32).map(|n| Note {
        start: f64::from(n / 4) * 700.0,
        length: 610.0,
        pitch: 50 + 4 * (n % 4) as u8 + (n / 8) as u8,
        velocity: 60 + 2 * n as u8,
        ..Note::default()
    });
    let length = 8.0 * 700.0;
    let clip = MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes.collect(), length, false)),
        start: 0.0,
        length,
        offset: 0.0,
    };
    project.add_clip(track, "notes", None, TimelineContent::Midi(clip));
    project.track_mut(track).unwrap().midi_output = Some(MidiOutputRoute::default());
    for (kind, changes) in effects {
        let mut params = defaults(device_params(*kind));
        for (index, value) in *changes {
            params[*index] = *value;
        }
        let target = ChannelTarget::Track(track);
        project.add_device(target, *kind, params).unwrap();
    }
    track
}

fn engine() -> (Engine, EngineHandle) {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    Engine::new(RATE as f32, &settings)
}

/// Play a project in blocks. Give the start or the end of each note with its frame.
fn play(project: &Project, block: usize, frames: usize) -> Vec<(u64, MidiMessage)> {
    let (mut engine, mut handle) = engine();
    engine.set_graph(compile(project, RATE));
    let mut output = handle.take_midi_output().unwrap();
    handle.send(Command::Play).unwrap();
    let mut buffer = vec![0.0; 2 * block];
    let mut events = Vec::new();
    let nanoseconds = |frame: usize| frame as f64 * 1e9 / f64::from(RATE);
    for start in (0..frames + block).step_by(block) {
        engine.process_at(&mut buffer, 2, nanoseconds(start) as u64);
        while let Ok(TimedMidi { time, message, .. }) = output.pop() {
            // An event goes out one block later than its frame.
            let frame = (time as f64 - nanoseconds(block)) * f64::from(RATE) / 1e9;
            events.push((frame.round() as u64, message));
        }
        while handle.pop_status().is_some() {}
    }
    events.retain(|(frame, _)| *frame < frames as u64);
    events
}

/// A device with the values that are not the defaults.
type Effect<'a> = (DeviceKind, &'a [(usize, f32)]);

/// The notes of an effect do not depend on the size of the blocks.
#[test]
fn blocks_of_each_size_give_the_same_notes() {
    use DeviceKind::{Arpeggiator, Chord, NoteLength, Random, Scale, Velocity};
    let chains: [&[Effect<'_>]; 4] = [
        &[(
            Arpeggiator,
            &[
                (arp::SWING, 0.3),
                (arp::RATE, 2.0),
                (arp::tie_param(3), 1.0),
                (arp::velocity_param(1), 0.0),
            ],
        )],
        &[
            (Chord, &[(chord::STRUM, 0.0123)]),
            (Random, &[(random::LATE, 0.05)]),
        ],
        &[
            (NoteLength, &[(length::UNIT, 1.0), (length::TIME, 0.0333)]),
            (Velocity, &[(2, 30.0)]),
        ],
        &[
            (Scale, &[(scale::SHIFT, 2.0)]),
            (Chord, &[(chord::STRUM, 0.002)]),
            (Arpeggiator, &[(arp::RATE, 0.0), (arp::HOLD, 1.0)]),
        ],
    ];
    for effects in chains {
        let mut project = Project::new();
        track(&mut project, effects);
        let wanted = play(&project, 256, 90_000);
        assert!(wanted.len() > 20, "{}", wanted.len());
        for block in [32, 96, 240, 441, 480, 1_024] {
            assert_eq!(play(&project, block, 90_000), wanted, "{block}");
        }
    }
}

/// The notes that play at the MIDI output after some messages.
fn follow(notes: &mut u128, output: &mut rtrb::Consumer<TimedMidi>) {
    while let Ok(event) = output.pop() {
        match event.message {
            MidiMessage::NoteOn { pitch, .. } => *notes |= 1 << pitch,
            MidiMessage::NoteOff { pitch, .. } => *notes &= !(1 << pitch),
            _ => {}
        }
    }
}

/// A new graph without the effect, with another order or with a new effect ends the notes at the
/// MIDI output, also after another new graph that changes nothing.
#[test]
fn a_new_graph_leaves_no_note_at_the_midi_output() {
    let chord: (DeviceKind, &[(usize, f32)]) = (DeviceKind::Chord, &[]);
    let repeat: (DeviceKind, &[(usize, f32)]) = (DeviceKind::Arpeggiator, &[(arp::GATE, 1.0)]);
    let whole: (DeviceKind, &[(usize, f32)]) = (DeviceKind::NoteLength, &[(length::LENGTH, 5.0)]);
    for (before, after) in [
        (&[chord][..], &[][..]),
        (&[repeat], &[]),
        (&[whole], &[]),
        (&[], &[whole]),
        (&[], &[repeat]),
        (&[chord, whole], &[whole]),
    ] {
        for swaps in [0, 1] {
            let mut project = Project::new();
            let id = track(&mut project, before);
            let (mut engine, mut handle) = engine();
            engine.set_graph(compile(&project, RATE));
            let mut output = handle.take_midi_output().unwrap();
            handle.send(Command::Play).unwrap();
            let mut notes = 0;
            let mut run =
                |engine: &mut Engine, handle: &mut EngineHandle, blocks, notes: &mut u128| {
                    for _ in 0..blocks {
                        engine.process_at(&mut [0.0; 512], 2, 0);
                        follow(notes, &mut output);
                        while handle.pop_status().is_some() {}
                    }
                };
            // A chord starts at 700 ticks (17 500 frames) and plays for 610 ticks.
            run(&mut engine, &mut handle, 80, &mut notes);
            assert_ne!(notes, 0, "{before:?}: nothing plays");
            for _ in 0..swaps {
                let same = compile(&project, RATE);
                handle.send(Command::SwapGraph(same)).unwrap();
                run(&mut engine, &mut handle, 1, &mut notes);
            }
            let target = ChannelTarget::Track(id);
            let old: Vec<DeviceId> = (project.devices(target).unwrap().iter())
                .map(|device| device.id)
                .collect();
            for (n, device) in old.into_iter().enumerate() {
                let kind = before[n].0;
                if !after.iter().any(|(other, _)| *other == kind) {
                    project.remove_device(device);
                }
            }
            for (kind, changes) in after {
                if !before.iter().any(|(other, _)| other == kind) {
                    let mut params = defaults(device_params(*kind));
                    for (index, value) in *changes {
                        params[*index] = *value;
                    }
                    project.add_device(target, *kind, params).unwrap();
                }
            }
            let next = compile(&project, RATE);
            handle.send(Command::SwapGraph(next)).unwrap();
            // The song ends after 8 chords, and the longest note has a bar.
            run(&mut engine, &mut handle, 1_200, &mut notes);
            assert_eq!(notes, 0, "{before:?} to {after:?}, {swaps} swaps");
        }
    }
}

/// All effects with a trace, while the values move and the bypass goes on and off.
#[test]
fn moving_values_and_traces_do_not_allocate() {
    let mut project = Project::new();
    let kinds = DeviceKind::MIDI_EFFECTS.map(|kind| (kind, &[][..]));
    let id = track(&mut project, &kinds);
    let devices: Vec<(DeviceId, DeviceKind)> =
        (project.devices(ChannelTarget::Track(id)).unwrap().iter())
            .map(|device| (device.id, device.kind))
            .collect();
    let (mut engine, mut handle) = engine();
    engine.set_graph(compile(&project, RATE));
    let mut output = handle.take_midi_output().unwrap();
    let mut traced = [None; MAX_TRACED];
    for (place, (id, _)) in traced.iter_mut().zip(&devices) {
        *place = Some(*id);
    }
    handle.send(Command::SetTraced(traced)).unwrap();
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0; 2 * 441];
    let mut random = sounder_model::Random::new(9);
    let mut seen = [0_usize; 2];
    for n in 0..600 {
        let place = (random.next_f64() * devices.len() as f64) as usize;
        let (id, kind) = devices[place];
        let infos = device_params(kind);
        let index = (random.next_f64() * infos.len() as f64) as usize;
        let value = infos[index].from_normalized(random.next_f64() as f32);
        handle
            .send(Command::SetDeviceParam(id, index, value))
            .unwrap();
        if n % 50 == 49 {
            handle
                .send(Command::SetDeviceBypass(id, n % 100 == 49))
                .unwrap();
        }
        assert_no_alloc(|| engine.process_at(&mut block, 2, 0));
        while output.pop().is_ok() {}
        while let Some(status) = handle.pop_status() {
            if let Status::MidiTrace(_, point) = status {
                seen[usize::from(matches!(point, MidiPoint::Note(_)))] += 1;
            }
        }
    }
    assert!(seen[0] > 100 && seen[1] > 100, "{seen:?}");
}
