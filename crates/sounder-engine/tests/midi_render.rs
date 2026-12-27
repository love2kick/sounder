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
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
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
        workers: 0,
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

/// Render a Synth v2 track with an overdrive and a compressor: a note in bar
/// 1 and a note in bar 6. With `fill`, an empty clip covers the gap, so the
/// track cannot sleep there. Give the stereo output.
fn render_gap(fill: bool) -> Vec<f32> {
    use sounder_engine::{ChannelTarget, DeviceKind};
    let mut project = Project::new();
    let track = project.add_midi_track(
        "Synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth2,
            params: sounder_dsp::param::defaults(&sounder_dsp::synth2::PARAMS),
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
    for device in [DeviceKind::Overdrive, DeviceKind::Compressor] {
        let params = sounder_dsp::param::defaults(sounder_engine::device_params(device));
        project.add_device(ChannelTarget::Track(track), device, params);
    }
    let note = Note {
        start: 0.0,
        length: 700.0,
        pitch: 48,
        velocity: 110,
        ..Default::default()
    };
    let mut clips = vec![(0.0, 1.0, vec![note]), (5.0, 1.0, vec![note])];
    if fill {
        clips.push((1.0, 4.0, Vec::new()));
    }
    for (bar, bars, notes) in clips {
        let clip = Arc::new(MidiClip::new(notes, bars * BAR, false));
        project.add_clip(
            track,
            "Clip",
            None,
            TimelineContent::Midi(MidiArrangementClip {
                clip,
                start: bar * BAR,
                length: bars * BAR,
                offset: 0.0,
            }),
        );
    }
    let settings = EngineSettings {
        tempo: 140.0,
        ..EngineSettings::default()
    };
    let render_settings = RenderSettings {
        sample_rate: 48_000,
        start: 0.0,
        end: 6.0 * BAR,
        tail_seconds: 0.5,
        limiter: false,
        workers: 0,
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
    out
}

/// A silent track sleeps between its clips while the song plays (phase 92):
/// the sound is the same. The states that a sleep keeps are under -140 dBFS
/// (the filters) or under 1e-5 dB (the gain reduction of the compressor), so
/// the second note differs by less than 1e-6 (-120 dB).
#[test]
fn a_track_that_sleeps_between_clips_sounds_the_same() {
    let slept = render_gap(false);
    let awake = render_gap(true);
    assert_eq!(slept.len(), awake.len());
    let second = (5.0 * 4.0 * 60.0 / 140.0 * 48_000.0) as usize * 2;
    assert!(
        slept[second..].iter().any(|s| s.abs() > 0.01),
        "no second note"
    );
    let error = slept
        .iter()
        .zip(&awake)
        .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(error < 1e-6, "{error}");
}
