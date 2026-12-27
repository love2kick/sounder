//! The block time of tracks with 8 held notes at 1/32 through three MIDI effects. A timing, so it
//! does not run by default:
//! `cargo test --release -p sounder-engine --test midi_effect_cost -- --ignored --nocapture`.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;
use std::time::Instant;

use sounder_dsp::param::defaults;
use sounder_engine::{Command, Engine, EngineSettings, compile, device_params};
use sounder_model::{
    ChannelTarget, DeviceKind, MidiArrangementClip, MidiClip, Note, Project, TimelineContent,
};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// Make 16 tracks without an instrument: only the MIDI effects take time. Each one holds 8 notes
/// for two minutes.
fn song(effects: &[(DeviceKind, &[(usize, f32)])]) -> Project {
    let mut project = Project::new();
    let length = 960.0 * 240.0;
    for _ in 0..16 {
        let track = project.add_midi_track("notes", None);
        let notes = (0..8).map(|n| Note {
            start: 0.0,
            length,
            pitch: 40 + 3 * n,
            velocity: 100,
            ..Note::default()
        });
        let clip = MidiArrangementClip {
            clip: Arc::new(MidiClip::new(notes.collect(), length, false)),
            start: 0.0,
            length,
            offset: 0.0,
        };
        project.add_clip(track, "notes", None, TimelineContent::Midi(clip));
        for (kind, changes) in effects {
            let mut params = defaults(device_params(*kind));
            for (index, value) in *changes {
                params[*index] = *value;
            }
            let target = ChannelTarget::Track(track);
            project.add_device(target, *kind, params).unwrap();
        }
    }
    project
}

/// Give the median, the 99 % and the 99.9 % value of the block time, and the lowest maximum of 5
/// rounds, in microseconds.
fn block_times(project: &Project) -> [f64; 4] {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    engine.set_graph(compile(project, RATE));
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0_f32; BLOCK * 2];
    let mut all = Vec::new();
    let mut highest = f64::MAX;
    for round in 0..6 {
        let mut round_highest = 0.0_f64;
        for _ in 0..2_000 {
            let start = Instant::now();
            engine.process(&mut block, 2);
            let time = start.elapsed().as_secs_f64() * 1e6;
            while handle.pop_status().is_some() {}
            if round > 0 {
                all.push(time);
                round_highest = round_highest.max(time);
            }
        }
        if round > 0 {
            highest = highest.min(round_highest);
        }
    }
    all.sort_by(f64::total_cmp);
    let part = |part: f64| all[(all.len() as f64 * part) as usize];
    [part(0.5), part(0.99), part(0.999), highest]
}

#[test]
#[ignore = "timing"]
fn block_time_with_midi_effects() {
    use DeviceKind::{Arpeggiator, Chord, NoteLength, Random, Scale, Velocity};
    for (name, effects) in [
        ("no effect", &[][..]),
        (
            "repeat 1/32, chord, length",
            &[
                (Arpeggiator, &[(0, 5.0), (1, 0.0)][..]),
                (Chord, &[(2, 12.0)]),
                (NoteLength, &[(0, 0.0)]),
            ],
        ),
        (
            "chord, arpeggiator 1/32, scale",
            &[(Chord, &[]), (Arpeggiator, &[(1, 0.0)]), (Scale, &[])],
        ),
        (
            "repeat 1/32, velocity, random",
            &[
                (Arpeggiator, &[(0, 5.0), (1, 0.0)]),
                (Velocity, &[(2, 10.0)]),
                (Random, &[]),
            ],
        ),
    ] {
        let times = block_times(&song(effects)).map(|time| format!("{time:.1}"));
        println!("{name}: {} µs", times.join(" / "));
    }
}
