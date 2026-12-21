//! A tempo change never changes the pitch of a warped clip (D50).
//!
//! The render of a warped clip is for one tempo. At another tempo the engine
//! stretches the render in real time until the render of the new tempo comes.
//! The stretch keeps the pitch and the grid. These tests render a looped
//! 440 Hz sine offline and measure the pitch by zero crossings.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{ClipParams, ClipSource, EngineSettings, RenderSettings};
use sounder_model::{AudioTimelineClip, ClipModel, ClipTempo, Project, Stretched, TimelineContent};

const RATE: u32 = 48_000;

/// Two bars at 4/4: 8 beats of 960 ticks.
const TWO_BARS: f64 = 960.0 * 8.0;

fn sine(seconds: f64, hz: f64) -> Vec<f32> {
    let frames = (seconds * f64::from(RATE)) as usize;
    (0..frames)
        .map(|i| (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() as f32 * 0.5)
        .collect()
}

/// Give the frequency in Hz from the rising zero crossings of the middle half.
fn frequency(samples: &[f32]) -> f64 {
    let part = &samples[samples.len() / 4..samples.len() * 3 / 4];
    let rising: Vec<usize> = (1..part.len())
        .filter(|&i| part[i - 1] < 0.0 && part[i] >= 0.0)
        .collect();
    match (rising.first(), rising.last()) {
        (Some(first), Some(last)) if last > first => {
            (rising.len() - 1) as f64 * f64::from(RATE) / (last - first) as f64
        }
        _ => 0.0,
    }
}

/// A project with one looped clip of a 440 Hz sine with warp at 120 BPM. With
/// `rendered`, the clip has its render for 120 BPM (the audio itself).
fn sine_project(rendered: bool) -> Project {
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![sine(4.0, 440.0)]));
    let frames = buffer.frames() as u64;
    let params = ClipParams {
        looped: true,
        loop_length: TWO_BARS,
        fade_in: 0,
        fade_out: 0,
        ..ClipParams::full(frames, 0.0, RATE as f32)
    };
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::clone(&buffer)),
        sample_rate: RATE,
        params,
    };
    let mut audio = AudioTimelineClip::new(clip);
    audio.warp = Some(120.0);
    if rendered {
        let tempo = ClipTempo::constant(120.0);
        audio.stretched = Some(Stretched {
            key: audio.render_key_for(&tempo),
            tempo,
            source: ClipSource::Memory(buffer),
        });
    }
    let mut project = Project::new();
    let track = project.add_track("sine");
    project.add_clip(track, "sine", None, TimelineContent::Audio(audio));
    project
}

/// Render the two bars of `project` at `tempo` BPM. Give the left channel.
fn render(project: &Project, tempo: f64) -> Vec<f32> {
    let settings = EngineSettings {
        tempo,
        ..EngineSettings::default()
    };
    let range = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: TWO_BARS,
        tail_seconds: 0.0,
        limiter: false,
        workers: 0,
    };
    let mut left = Vec::new();
    let Ok(_) = sounder_engine::render(
        project,
        &settings,
        &range,
        |block| {
            left.extend(block.iter().step_by(2));
            Ok::<(), Infallible>(())
        },
        |_| {},
    );
    left
}

#[test]
fn warped_clip_keeps_its_pitch_before_the_render() {
    for rendered in [true, false] {
        let project = sine_project(rendered);
        for tempo in [120.0, 140.0, 100.0] {
            let out = render(&project, tempo);
            let hz = frequency(&out);
            assert!(
                (hz - 440.0).abs() < 4.4,
                "render {rendered}, {tempo} BPM: {hz:.1} Hz"
            );
        }
    }
}

#[test]
fn the_stretch_has_no_clicks_and_a_steady_level() {
    let out = render(&sine_project(true), 140.0);
    // Skip the fade in of the play start and the end of the range.
    let part = &out[4_800..out.len() - 4_800];
    // A 440 Hz sine of amplitude 0.5 moves at most 0.029 for each sample.
    let step = part
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(step < 0.04, "a step of {step}");
    // The level of each 20 ms window stays near the level of the sine.
    let full = 0.5 / 2.0_f32.sqrt();
    for window in part.as_chunks::<960>().0 {
        let rms = (window.iter().map(|s| s * s).sum::<f32>() / 960.0).sqrt();
        assert!((rms - full).abs() < full * 0.15, "rms {rms}, sine {full}");
    }
}
