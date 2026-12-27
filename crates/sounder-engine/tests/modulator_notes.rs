//! The notes of a track start its modulators again: at the frame of the note, for blocks of each
//! size, and only on their own track.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

use sounder_dsp::modulator::{lfo, steps};
use sounder_dsp::param::defaults;
use sounder_engine::{Command, Engine, EngineSettings, Status, compile, device_params};
use sounder_model::{
    AutomationTarget, ChannelTarget, DeviceId, DeviceKind, InstrumentKind, InstrumentModel,
    MidiArrangementClip, MidiClip, Note, Project, TimelineContent, TrackId,
};

const RATE: u32 = 48_000;

/// The start of the note in ticks: 0.3 of a quarter note, 7 200 frames at 120 BPM.
const NOTE: f64 = 288.0;

/// Add a track with a synth that holds one note.
fn synth_track(project: &mut Project) -> TrackId {
    let instrument = InstrumentModel {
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
    };
    let track = project.add_midi_track("synth", Some(instrument));
    let note = Note {
        start: NOTE,
        length: 1_920.0,
        pitch: 45,
        velocity: 100,
        ..Note::default()
    };
    let clip = MidiClip::new(vec![note], 7_680.0, false);
    let clip = MidiArrangementClip {
        clip: Arc::new(clip),
        start: 0.0,
        length: 7_680.0,
        offset: 0.0,
    };
    project.add_clip(track, "note", None, TimelineContent::Midi(clip));
    track
}

/// Add a modulator that moves the volume of the channel.
fn modulator(
    project: &mut Project,
    channel: ChannelTarget,
    kind: DeviceKind,
    changes: &[(usize, f32)],
) -> DeviceId {
    let mut params = defaults(device_params(kind));
    for (index, value) in changes {
        params[*index] = *value;
    }
    let id = project.add_device(channel, kind, params).unwrap();
    let target = AutomationTarget::Volume;
    project.set_modulation(id, target, Some(-0.5)).unwrap();
    id
}

/// Play `project` in blocks of `block` frames. Give the left samples.
fn play(project: &Project, block: usize, frames: usize) -> Vec<f32> {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    engine.set_graph(compile(project, RATE));
    handle.send(Command::Play).unwrap();
    let mut left = Vec::new();
    while left.len() < frames {
        let mut out = vec![0.0; block * 2];
        engine.process(&mut out, 2);
        left.extend(out.iter().step_by(2));
        while handle.pop_status().is_some() {}
    }
    left.truncate(frames);
    left
}

/// The largest difference of two sounds.
fn difference(a: &[f32], b: &[f32]) -> f32 {
    let steps = a.iter().zip(b).map(|(a, b)| (a - b).abs());
    steps.fold(0.0, f32::max)
}

const RETRIGGERED: [(DeviceKind, &[(usize, f32)]); 2] = [
    // A falling saw over 0.25 s.
    (
        DeviceKind::Lfo,
        &[(lfo::SHAPE, 3.0), (lfo::RATE, 4.0), (lfo::RETRIGGER, 1.0)],
    ),
    (
        DeviceKind::StepModulator,
        &[(steps::GLIDE, 1.0), (steps::RETRIGGER, 1.0)],
    ),
];

/// The size of the blocks does not move the start of the cycle.
#[test]
fn a_note_starts_the_modulators_at_its_frame_for_blocks_of_each_size() {
    for (kind, changes) in RETRIGGERED {
        let mut project = Project::new();
        let track = ChannelTarget::Track(synth_track(&mut project));
        let source = modulator(&mut project, track, kind, changes);
        let with = play(&project, 256, 24_000);
        let index = changes.last().unwrap().0;
        project.device_mut(source).unwrap().params[index] = 0.0;
        let without = play(&project, 256, 24_000);
        project.device_mut(source).unwrap().params[index] = 1.0;
        assert!(
            difference(&with, &without) > 0.05,
            "{kind:?}: the note counts"
        );
        assert!(with[7_000..7_190].iter().all(|x| x.abs() < 1e-3));
        for block in [32, 96, 240, 441, 480, 1_024] {
            let other = play(&project, block, 24_000);
            let far = difference(&with, &other);
            assert!(far < 2e-3, "{kind:?} {block}: {far}");
        }
    }
}

/// A note of another track, and a channel without notes, start nothing again.
#[test]
fn only_the_notes_of_the_own_track_count() {
    for (kind, changes) in RETRIGGERED {
        let outputs = [true, false].map(|has_note| {
            let mut project = Project::new();
            synth_track(&mut project);
            let own = project.add_track("own");
            if !has_note {
                project = Project::new();
                project.add_track("synth");
                project.add_track("own");
            }
            let ids = [ChannelTarget::Track(own), ChannelTarget::Master]
                .map(|channel| modulator(&mut project, channel, kind, changes));
            let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
            engine.set_graph(compile(&project, RATE));
            handle.send(Command::Play).unwrap();
            let mut seen = Vec::new();
            for _ in 0..90 {
                engine.process(&mut [0.0; 512], 2);
                while let Some(status) = handle.pop_status() {
                    if let Status::Device(id, status) = status
                        && let Some(place) = ids.iter().position(|own| *own == id)
                    {
                        seen.push((place, status.display.to_bits()));
                    }
                }
            }
            assert!(!seen.is_empty());
            seen
        });
        assert_eq!(outputs[0], outputs[1], "{kind:?}");
    }
}

/// A modulator of an older file has only the old values. It sounds as one with the neutral new ones.
#[test]
fn the_short_value_lists_of_an_old_file_are_neutral() {
    for (kind, count) in [
        (DeviceKind::Lfo, 5),
        (DeviceKind::EnvelopeFollower, 3),
        (DeviceKind::StepModulator, 20),
        (DeviceKind::RandomModulator, 3),
    ] {
        let mut project = Project::new();
        let track = ChannelTarget::Track(synth_track(&mut project));
        let source = modulator(&mut project, track, kind, &[]);
        let full = play(&project, 240, 48_000);
        project.device_mut(source).unwrap().params.truncate(count);
        assert_eq!(play(&project, 240, 48_000), full, "{kind:?}");
    }
}
