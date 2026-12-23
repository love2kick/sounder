//! The classic synth sounds the same as before the synth version 2.
//!
//! `data/classic_synth_v10.sounder` is a project file of version 10 with the
//! built-in synth of the versions before (`kind: Synth`), a pitch bend and a
//! mod wheel. The test renders it and compares a hash of the samples with
//! the hash of the render before the change (x86_64 Linux, release and debug).

use std::convert::Infallible;

use sounder_engine::{EngineSettings, RenderSettings, render};
use sounder_model::project_file::ProjectFile;

/// The hash of the render of the fixture with the code of phase 38.
const REFERENCE: u64 = 0x22c8_f11c_d540_ed8d;

/// Give the FNV-1a hash of the bits of the samples.
fn hash(samples: &[f32]) -> u64 {
    samples.iter().fold(0xcbf2_9ce4_8422_2325, |hash, sample| {
        sample.to_bits().to_le_bytes().iter().fold(hash, |h, byte| {
            (h ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
    })
}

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
    // The mathematical functions of other systems give other last bits.
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        assert_eq!(hash(&out), REFERENCE, "hash {:#x}", hash(&out));
    }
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
