//! The classic synth sounds the same as before the synth version 2.
//!
//! `data/classic_synth_v10.sounder` is a project file of version 10 with the
//! built-in synth of the versions before (`kind: Synth`), a pitch bend and a
//! mod wheel. `data/classic_synth_v10.f32` has each 61st sample of its render
//! before the change (`f32`, little endian). The mathematical functions of
//! each system give other last bits, so the samples have a small tolerance.

use std::convert::Infallible;

use sounder_engine::{EngineSettings, RenderSettings, render};
use sounder_model::project_file::ProjectFile;

/// The distance of the samples in the reference file: a prime number, so it
/// takes the two channels in turn and fits no period of a note.
const STEP: usize = 61;

/// The largest difference of a sample to the reference (-80 dBFS).
const TOLERANCE: f32 = 1.0e-4;

#[test]
fn classic_synth_render_is_unchanged() {
    let text = include_str!("data/classic_synth_v10.sounder");
    let file = ProjectFile::from_text(text).unwrap();
    let loaded = file.into_project(None);
    let mut out = Vec::new();
    render(
        &loaded.project,
        &EngineSettings::default(),
        &RenderSettings {
            sample_rate: 48_000,
            start: 0.0,
            end: 7_680.0,
            tail_seconds: 1.0,
            limiter: false,
            workers: 0,
        },
        |block| {
            out.extend_from_slice(block);
            Ok::<(), Infallible>(())
        },
        |_| {},
    )
    .unwrap();
    assert!(out.iter().any(|s| s.abs() > 0.01), "the synth plays");
    let samples: Vec<f32> = out.iter().copied().step_by(STEP).collect();
    let reference: Vec<f32> = include_bytes!("data/classic_synth_v10.f32")
        .as_chunks()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect();
    assert_eq!(samples.len(), reference.len());
    let difference = samples
        .iter()
        .zip(&reference)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(difference <= TOLERANCE, "the difference is {difference}");
}

/// Write the fixture again. Run with `--ignored` only before a change of the format.
#[test]
#[ignore = "writes the fixture"]
fn write_fixture() {
    use sounder_core::midi::ControlKind;
    use sounder_model::{
        InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, Note, Project,
        TimelineContent, project_file::TransportFile,
    };

    let mut params = sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS);
    params[sounder_dsp::synth::RESONANCE] = 0.6;
    params[sounder_dsp::synth::WAVEFORM] = 1.0;
    let mut project = Project::new();
    let track = project.add_midi_track(
        "Classic",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params,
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
    let note = |start: f64, pitch: u8, velocity: u8| Note {
        start,
        length: 900.0,
        pitch,
        velocity,
        ..Note::default()
    };
    let clip = MidiClip::new(
        vec![
            note(0.0, 48, 100),
            note(0.0, 55, 80),
            note(960.0, 60, 127),
            note(1_920.0, 64, 40),
            note(2_880.0, 67, 90),
        ],
        7_680.0,
        false,
    )
    .with_controls(vec![
        sounder_core::midi::ControlPoint {
            tick: 1_000.0,
            kind: ControlKind::PitchBend,
            value: 12_000,
        },
        sounder_core::midi::ControlPoint {
            tick: 2_000.0,
            kind: ControlKind::Cc(1),
            value: 100,
        },
    ]);
    project.add_clip(
        track,
        "notes",
        None,
        TimelineContent::Midi(MidiArrangementClip {
            clip: std::sync::Arc::new(clip),
            start: 0.0,
            length: 7_680.0,
            offset: 0.0,
        }),
    );
    let transport = TransportFile {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        loop_start: 0.0,
        loop_end: 7_680.0,
        loop_enabled: false,
        metronome: false,
        launch_quantization: sounder_model::Quantization::Bar,
    };
    let (file, _) = ProjectFile::new(&project, transport, None);
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/classic_synth_v10.sounder"
    );
    std::fs::write(path, file.to_text().unwrap()).unwrap();
}
