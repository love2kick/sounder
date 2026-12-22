//! The time shaper and the clipper in the engine: automation of the pattern,
//! the latency before the device, and playback against the offline render.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::{clipper, time_shaper};
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine, EngineSettings,
    RenderSettings, compile,
};
use sounder_model::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, ClipModel, Envelope,
    Project, SignatureChange, TempoPoint,
};

const RATE: u32 = 48_000;

/// The ticks of a bar in 4/4.
const BAR: f64 = 3_840.0;

/// The frames of a bar at 120 BPM.
const BAR_FRAMES: usize = 96_000;

/// The step of the pattern "Stutter 1/16".
const STUTTER: f32 = 7.0;

/// Smooth noise without a repeat: each part of the song has its own shape.
fn noise(frames: usize) -> Vec<f32> {
    let mut state = 0x1234_5678_u32;
    let mut low = 0.0;
    (0..frames)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            low += 0.05 * (state as f32 / u32::MAX as f32 - 0.5 - low);
            low
        })
        .collect()
}

/// A project with four bars of noise and `chain` on the track. The pattern of
/// the time shaper is off in bar 1 and "Stutter 1/16" from bar 2.
fn project(chain: &[DeviceKind]) -> Project {
    let samples = noise(5 * BAR_FRAMES);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(
            RATE,
            vec![samples.clone(), samples],
        ))),
        sample_rate: RATE,
        params: ClipParams::full(5 * BAR_FRAMES as u64, 0.0, RATE as f32),
    };
    let mut project = Project::new();
    let track = project.add_audio_track("noise", None, clip);
    for kind in chain {
        let params = match kind {
            DeviceKind::TimeShaper => defaults(&time_shaper::PARAMS),
            _ => defaults(&clipper::PARAMS),
        };
        let id = project
            .add_device(ChannelTarget::Track(track), *kind, params)
            .expect("the track exists");
        if *kind == DeviceKind::TimeShaper {
            let target = AutomationTarget::Device(id, time_shaper::PATTERN);
            let points = vec![
                AutomationPoint::new(0.0, 0.0),
                AutomationPoint::new(BAR, 0.0),
                AutomationPoint::new(BAR, STUTTER),
            ];
            project
                .lanes_mut(AutomationOwner::Track(track))
                .expect("the track exists")
                .push(AutomationLane {
                    envelope: Envelope::new(points),
                    ..AutomationLane::new(target)
                });
        }
    }
    project
}

/// Render the first four bars. Give the left channel.
fn render(project: &Project) -> Vec<f32> {
    let range = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: 4.0 * BAR,
        tail_seconds: 0.0,
        limiter: false,
        workers: 0,
    };
    let mut left = Vec::new();
    let Ok(_) = sounder_engine::render(
        project,
        &EngineSettings::default(),
        &range,
        |block| {
            left.extend(block.iter().step_by(2));
            Ok::<(), Infallible>(())
        },
        |_| {},
    );
    left
}

/// Play `frames` frames of the live engine in blocks of `block` frames.
fn play(project: &Project, frames: usize, block: usize) -> Vec<f32> {
    let mut settings = EngineSettings::default();
    settings.tone.volume = 0.0;
    settings.metronome = false;
    settings.loop_enabled = false;
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    let timeline =
        (project.song()).timeline(f64::from(RATE), settings.tempo, settings.time_signature);
    let mut graph = compile(project, RATE);
    graph.set_tempo_timeline(&timeline);
    engine.set_graph(graph);
    engine.set_limiter_enabled(false);
    handle.send(Command::Play).expect("the queue has room");
    let mut buffer = vec![0.0; 2 * block];
    let mut left = Vec::new();
    while left.len() < frames {
        engine.process(&mut buffer, 2);
        left.extend(buffer.iter().step_by(2));
        while handle.pop_status().is_some() {}
    }
    left.truncate(frames);
    left
}

fn rms(samples: impl Iterator<Item = f32>) -> f32 {
    let (sum, count) = samples.fold((0.0, 0), |(sum, n), x| (sum + x * x, n + 1));
    (sum / count.max(1) as f32).sqrt()
}

/// The largest difference of two renders after the first `skip` frames.
fn difference(a: &[f32], b: &[f32], skip: usize) -> f32 {
    a.iter()
        .zip(b)
        .skip(skip)
        .fold(0.0, |max, (a, b)| max.max((a - b).abs()))
}

#[test]
fn automation_switches_the_pattern_on_the_bar_line() {
    let plain = render(&project(&[]));
    let shaped = render(&project(&[DeviceKind::TimeShaper]));
    // Bar 1 is the input. The change is on time, except its short crossfade.
    let before = BAR_FRAMES - 256;
    assert!(difference(&plain[..before], &shaped[..before], 0) < 1e-6);
    // In bar 2 the second 1/16 is the first one again.
    let step = BAR_FRAMES / 16;
    let first = &shaped[BAR_FRAMES + 1_000..BAR_FRAMES + step - 1_000];
    let second = &shaped[BAR_FRAMES + step + 1_000..BAR_FRAMES + 2 * step - 1_000];
    assert!(difference(first, second, 0) < 1e-5);
    let source = &plain[BAR_FRAMES + 1_000..BAR_FRAMES + step - 1_000];
    assert!(difference(first, source, 0) < 1e-5);
}

#[test]
fn a_latency_before_the_time_shaper_does_not_move_its_grid() {
    let kinds = [DeviceKind::Clipper, DeviceKind::TimeShaper];
    let after = render(&project(&kinds));
    let before = render(&project(&[kinds[1], kinds[0]]));
    let level = rms(after.iter().copied());
    let error = rms(after.iter().zip(&before).map(|(a, b)| a - b));
    assert!(level > 0.005 && error < 0.03 * level, "{error} of {level}");
}

/// Change `project` to 7/8 from bar 3. With `ramp` the tempo goes up over bar 2.
fn change_the_time(project: &mut Project, ramp: bool) {
    let song = project.song_mut();
    let point = |bar: f64, tempo, ramp| TempoPoint {
        tick: bar * BAR,
        tempo,
        ramp,
    };
    if ramp {
        song.tempo = vec![point(1.0, 120.0, true), point(2.0, 170.0, false)];
    }
    song.signatures = vec![SignatureChange {
        tick: 2.0 * BAR,
        numerator: 7,
        denominator: 8,
    }];
}

#[test]
fn playback_gives_the_export_for_all_block_sizes() {
    let mut project = project(&[DeviceKind::Clipper, DeviceKind::TimeShaper]);
    change_the_time(&mut project, false);
    let export = render(&project);
    let frames = export.len();
    assert!(rms(export[frames / 2..].iter().copied()) > 0.005);
    for block in [64, 333, 1_024] {
        let live = play(&project, frames, block);
        let error = difference(&export, &live, 0);
        assert!(error < 1e-4, "blocks of {block}: {error}");
    }
}

#[test]
fn a_tempo_ramp_moves_a_slice_by_two_frames_at_most() {
    let mut project = project(&[DeviceKind::TimeShaper]);
    change_the_time(&mut project, true);
    let export = render(&project);
    let live = play(&project, export.len(), 64);
    // A block has one tempo. In a ramp, blocks of another size can thus start
    // a slice a frame earlier or later. After the ramp all is equal again.
    let near = |n: usize| {
        (n.saturating_sub(2)..=(n + 2).min(live.len() - 1))
            .map(|m| (export[n] - live[m]).abs())
            .fold(f32::MAX, f32::min)
    };
    let error = (0..export.len()).map(near).fold(0.0, f32::max);
    assert!(error < 0.02, "{error}");
    assert!(difference(&export, &live, 2 * BAR_FRAMES) < 1e-4);
}
