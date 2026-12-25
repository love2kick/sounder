//! The monitor stage (phase 196): "Dim", "Mono" and "Ref" change only what the person
//! hears, not the meters, the recordings and the offline render.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, Engine, EngineHandle, EngineSettings,
    MonitorState, Reference, RenderSettings, ResampleSet, ResampleSource, Status, compile, render,
};
use sounder_model::{ClipModel, Project};

const RATE: u32 = 48_000;
/// The gain of "Dim" at -12 dB.
const DIM: f32 = 0.251_188_64;

/// A song of 4 s with another wave on each side.
fn project() -> Project {
    let wave = |step: f32| {
        (0..192_000)
            .map(|n| (n as f32 * step).sin() * 0.4)
            .collect::<Vec<f32>>()
    };
    let buffer = AudioBuffer::new(RATE, vec![wave(0.05), wave(0.031)]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: RATE,
        params: ClipParams::full(192_000, 0.0, RATE as f32),
    };
    let mut project = Project::new();
    project.add_audio_track("a", None, clip);
    project
}

fn settings() -> EngineSettings {
    EngineSettings {
        metronome: false,
        playing: true,
        ..EngineSettings::default()
    }
}

fn engine(project: &Project) -> (Engine, EngineHandle) {
    let (mut engine, handle) = Engine::new(RATE as f32, &settings());
    engine.set_graph(compile(project, RATE));
    (engine, handle)
}

/// Give `blocks` blocks of 480 frames for a device with `channels` channels.
fn play(engine: &mut Engine, channels: usize, blocks: usize) -> Vec<f32> {
    let mut out = vec![0.0; 480 * channels * blocks];
    for block in out.chunks_mut(480 * channels) {
        engine.process(block, channels);
    }
    out
}

fn reference() -> Arc<AudioBuffer> {
    let wave = |step: f32| {
        (0..96_000)
            .map(|n| (n as f32 * step).cos() * 0.7)
            .collect::<Vec<f32>>()
    };
    Arc::new(AudioBuffer::new(RATE, vec![wave(0.02), wave(0.07)]))
}

fn statuses(handle: &mut EngineHandle) -> Vec<Status> {
    std::iter::from_fn(|| handle.pop_status()).collect()
}

/// The master meter, the loudness and the output peak of a run, as text.
fn meters(statuses: &[Status]) -> Vec<String> {
    let value = |status: &Status| match status {
        Status::Meter(ChannelTarget::Master, levels) => Some(format!("{levels:?}")),
        Status::MasterLoudness(loudness) => Some(format!("{loudness:?}")),
        Status::Block(block) => Some(format!("{} {}", block.peak, block.limiter_gain)),
        _ => None,
    };
    statuses.iter().filter_map(value).collect()
}

/// Acceptance test 1 of phase 196: "Dim" at -12 dB, the offline render, the meters and a
/// recording of the master.
#[test]
fn the_monitor_stage_changes_only_the_device_output() {
    let project = project();
    let sound = reference();
    let mut results = Vec::new();
    for on in [false, true] {
        let (mut engine, mut handle) = engine(&project);
        let mut recorded = handle.take_resample().unwrap();
        let set = ResampleSet::new(&[ResampleSource::Master]).unwrap();
        handle.send(Command::Resample(set)).unwrap();
        if on {
            let (gain, mono) = (DIM, false);
            handle.send(Command::SetOutput { gain, mono }).unwrap();
        }
        let dim = play(&mut engine, 2, 50);
        if on {
            let (gain, mono) = (DIM, true);
            handle.send(Command::SetOutput { gain, mono }).unwrap();
            let buffer = Arc::clone(&sound);
            let (frame, gain) = (0, 1.0);
            let reference = Reference {
                buffer,
                frame,
                gain,
            };
            handle.send(Command::SetReference(reference)).unwrap();
            handle.send(Command::HearReference(Some(1.0))).unwrap();
        }
        play(&mut engine, 2, 100);
        let take: Vec<f32> = std::iter::from_fn(|| recorded.pop().ok()).collect();
        let mut offline = Vec::new();
        let range = RenderSettings {
            sample_rate: RATE,
            start: 0.0,
            end: 3_840.0,
            tail_seconds: 0.1,
            limiter: true,
            workers: 0,
        };
        let sink = |block: &[f32]| {
            offline.extend_from_slice(block);
            Ok::<(), Infallible>(())
        };
        render(&project, &settings(), &range, sink, |_| {}).unwrap();
        results.push((dim, take, offline, meters(&statuses(&mut handle))));
    }
    let [
        (plain, take, offline, levels),
        (dim, dim_take, dim_offline, dim_levels),
    ] = &results[..]
    else {
        unreachable!("two runs");
    };
    // After the ramp of 20 ms (two blocks).
    for (a, b) in plain.iter().zip(dim).skip(960 * 2) {
        assert!((a * DIM - b).abs() < 1e-7);
    }
    assert!(take.len() > 100_000 && take == dim_take);
    assert_eq!(offline, dim_offline);
    // The live engine and the offline render give the same song.
    assert_eq!(plain[..], offline[..plain.len()]);
    assert_eq!(levels, dim_levels);
}

/// Acceptance test 2: both sides are equal, and no step is larger than the wave with its ramp.
#[test]
fn mono_plays_the_sum_on_both_sides() {
    let (mut engine, mut handle) = engine(&project());
    let before = play(&mut engine, 2, 10);
    let (gain, mono) = (1.0, true);
    handle.send(Command::SetOutput { gain, mono }).unwrap();
    let out = play(&mut engine, 2, 10);
    assert!(before.chunks(2).skip(500).any(|f| f[0] != f[1]));
    for frame in out.chunks(2).skip(960) {
        assert_eq!(frame[0], frame[1]);
    }
    let left: Vec<f32> = before.iter().chain(&out).step_by(2).copied().collect();
    // The wave moves by 0.4 * 0.05 = 0.02 for each frame, the ramp by 0.8 / 960.
    let largest = left.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(largest.skip(500).fold(0.0, f32::max) < 0.021);
}

/// Acceptance test 3: the samples of the reference times the gain, and the song goes on.
#[test]
fn ref_plays_the_reference_in_place_of_the_mix() {
    let (mut engine, mut handle) = engine(&project());
    let sound = reference();
    play(&mut engine, 2, 5);
    let buffer = Arc::clone(&sound);
    let reference = Reference {
        buffer,
        frame: 1_000,
        gain: 0.5,
    };
    handle.send(Command::SetReference(reference)).unwrap();
    handle.send(Command::HearReference(Some(0.5))).unwrap();
    let position = |handle: &mut EngineHandle| {
        let last = statuses(handle).into_iter().rev();
        let mut blocks = last.filter_map(|s| match s {
            Status::Block(block) => Some((block.position, block.playing)),
            _ => None,
        });
        blocks.next().unwrap()
    };
    let (start, _) = position(&mut handle);
    let out = play(&mut engine, 2, 20);
    // After the fade of 30 ms (three blocks).
    for (n, frame) in out.chunks(2).enumerate().skip(1_440) {
        let (left, right) = sound.stereo_frame(1_000 + n);
        assert_eq!(frame, [left * 0.5, right * 0.5], "{n}");
    }
    let (end, playing) = position(&mut handle);
    // 9 600 frames at 120 BPM are 0.4 quarter notes of 960 ticks.
    assert!(playing && (end - start - 384.0).abs() < 1e-6);
    // The transport stops: the reference goes on. A cue output has no part of it.
    handle.send(Command::Stop).unwrap();
    let out = play(&mut engine, 4, 20);
    let peak = |channel: usize| {
        let samples = out.iter().skip(channel).step_by(4);
        samples.fold(0.0_f32, |m, x| m.max(x.abs()))
    };
    assert!(peak(0) > 0.3 && peak(1) > 0.3);
    assert_eq!((peak(2), peak(3)), (0.0, 0.0));
    assert_eq!(position(&mut handle), (end, false));
    // Off: the stopped song is silent again.
    handle.send(Command::HearReference(None)).unwrap();
    play(&mut engine, 2, 10);
    assert!(play(&mut engine, 2, 5).iter().all(|x| *x == 0.0));
}

/// The metronome belongs to the song: "Dim" and "Mono" act on it, and the reference takes
/// its place. The cue output keeps its level.
#[test]
fn the_click_goes_through_the_stage_and_the_cue_output_does_not() {
    let click = |state: MonitorState| {
        let settings = EngineSettings {
            playing: true,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_monitor(state);
        let sound = Arc::new(AudioBuffer::new(RATE, vec![vec![0.5; 48_000]]));
        handle.send(Command::SetCue(Some(1.0))).unwrap();
        handle
            .send(Command::Preview(Some((Arc::clone(&sound), 1.0))))
            .unwrap();
        let out = play(&mut engine, 4, 4);
        let peak = |channel: usize| {
            let samples = out.iter().skip(channel).step_by(4);
            samples.fold(0.0_f32, |m, x| m.max(x.abs()))
        };
        (peak(0), peak(2))
    };
    let (plain, cue) = click(MonitorState::default());
    assert!(plain > 0.2 && cue == 0.5);
    let dim = MonitorState {
        gain: DIM,
        ..MonitorState::default()
    };
    let (quiet, cue) = click(dim);
    assert!((quiet - plain * DIM).abs() < 1e-6 && cue == 0.5);
    let silent = MonitorState {
        reference: Some(Reference {
            buffer: Arc::new(AudioBuffer::new(RATE, vec![vec![0.0; 48_000]])),
            frame: 0,
            gain: 1.0,
        }),
        hear_reference: true,
        ..MonitorState::default()
    };
    assert_eq!(click(silent), (0.0, 0.5));
}

/// The status for the listening time: what comes out, not the master.
#[test]
fn the_status_tells_what_the_person_hears() {
    let (mut engine, mut handle) = Engine::new(
        RATE as f32,
        &EngineSettings {
            playing: false,
            ..settings()
        },
    );
    let heard = |handle: &mut EngineHandle| {
        let last = statuses(handle).into_iter().rev();
        let mut last = last.filter_map(|s| match s {
            Status::Monitor(status) => Some(status),
            _ => None,
        });
        last.next().unwrap()
    };
    play(&mut engine, 2, 10);
    let status = heard(&mut handle);
    assert_eq!((status.peak, status.reference_frame), (0.0, None));
    let sound = reference();
    let buffer = Arc::clone(&sound);
    let reference = Reference {
        buffer,
        frame: 0,
        gain: 0.5,
    };
    handle.send(Command::SetReference(reference)).unwrap();
    handle.send(Command::HearReference(Some(0.5))).unwrap();
    play(&mut engine, 2, 30);
    let status = heard(&mut handle);
    assert!((status.peak - 0.35).abs() < 0.01, "{status:?}");
    // The meter interval has three blocks: the last one ended a block ago.
    assert_eq!(status.reference_frame, Some(13_920));
    handle.send(Command::SeekReference(48_000)).unwrap();
    play(&mut engine, 2, 3);
    assert_eq!(heard(&mut handle).reference_frame, Some(48_960));
}
