//! Offline renders of MIDI clips that start after the song start (D89).

use std::convert::Infallible;
use std::sync::Arc;

use sounder_engine::{EngineSettings, RenderSettings, render};
use sounder_model::{
    InstrumentKind, InstrumentModel, MidiArrangementClip, MidiClip, Note, Project, TimelineContent,
};

const BAR: f64 = 3840.0;

/// Render one synth track with one note at the start of a clip at `bar`
/// (0 is the first bar). Give the peak and the first frame with sound.
fn render_clip_at(tempo: f64, bar: f64) -> (f32, usize) {
    let params = sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS);
    let mut project = Project::new();
    let track = project.add_midi_track(
        "Synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params,
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
        }),
    );
    let note = Note {
        start: 0.0,
        length: 900.0,
        pitch: 60,
        velocity: 100,
        ..Default::default()
    };
    let clip = Arc::new(MidiClip::new(vec![note], BAR, false));
    project.add_clip(
        track,
        "Clip",
        None,
        TimelineContent::Midi(MidiArrangementClip {
            clip,
            start: bar * BAR,
            length: BAR,
            offset: 0.0,
        }),
    );
    let settings = EngineSettings {
        tempo,
        ..EngineSettings::default()
    };
    let render_settings = RenderSettings {
        sample_rate: 48_000,
        start: 0.0,
        end: (bar + 1.0) * BAR,
        tail_seconds: 0.2,
        limiter: false,
    };
    let mut out = Vec::new();
    render(
        &project,
        &settings,
        &render_settings,
        |block| {
            out.extend_from_slice(block);
            Ok::<(), Infallible>(())
        },
        |_| {},
    )
    .unwrap();
    let first = out.iter().position(|s| s.abs() > 0.001).unwrap_or(0) / 2;
    (out.iter().fold(0.0_f32, |m, s| m.max(s.abs())), first)
}

#[test]
fn a_late_midi_clip_plays_its_first_note_at_each_tempo() {
    for tempo in [120.0, 140.0, 133.0, 97.5] {
        for bar in [0.0, 1.0, 4.0] {
            let (peak, first) = render_clip_at(tempo, bar);
            assert!(
                peak > 0.01,
                "silence at {tempo} BPM, clip at bar {}",
                bar + 1.0
            );
            let expected = bar * 4.0 * 60.0 / tempo * 48_000.0;
            assert!(
                (first as f64 - expected).abs() < 64.0,
                "{tempo} BPM, bar {}: first sound at frame {first}, expected {expected}",
                bar + 1.0
            );
        }
    }
}
