//! Tests of the return tracks on the worker threads.

use std::convert::Infallible;
use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::{compressor, echo, reverb};
use sounder_dsp::param::defaults;
use sounder_model::{
    AutomationLane, AutomationOwner, AutomationPoint, AutomationTarget, ChannelTarget, ClipModel,
    ClipParams, ClipSource, DeviceKind, Envelope, Project, ReturnId, Sidechain, Tap, TrackId,
};

use crate::{Command, Engine, EngineSettings, RenderSettings, WorkerPool, compile, device_params};

const RATE: u32 = 48_000;

/// Give a loop of noise with a pause, so the tails sound alone too.
fn clip(seed: u32) -> ClipModel {
    let mut state = seed;
    let noise: Vec<f32> = (0..RATE as usize / 2)
        .map(|n| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let level = if n < 6_000 { 0.2 } else { 0.0 };
            (state as f32 / u32::MAX as f32 - 0.5) * level
        })
        .collect();
    ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![noise.clone(), noise]))),
        sample_rate: RATE,
        params: ClipParams {
            looped: true,
            loop_length: 960.0,
            ..ClipParams::full(24_000, 0.0, RATE as f32)
        },
    }
}

/// Make a project with 4 tracks that send to `returns` return tracks, each with a wet hall.
fn song(returns: usize) -> (Project, Vec<TrackId>, Vec<ReturnId>) {
    let mut project = Project::new();
    let returns: Vec<_> = (0..returns)
        .map(|n| project.add_return(format!("R{n}")))
        .collect();
    let mut tracks = Vec::new();
    for seed in 1..5 {
        let track = project.add_audio_track("t", None, clip(seed * 7_919));
        for (n, ret) in returns.iter().enumerate() {
            let level = 0.1 * ((n as u32 + seed) % 5) as f32;
            project.set_send(track, *ret, level, n % 2 == 0);
        }
        tracks.push(track);
    }
    for (n, ret) in returns.iter().enumerate() {
        let mut values = reverb::start_values();
        values[reverb::SIZE] = 0.3 + 0.1 * n as f32;
        project.add_device(ChannelTarget::Return(*ret), DeviceKind::Reverb, values);
        let channel = project.channel_mut(ChannelTarget::Return(*ret)).unwrap();
        (channel.volume, channel.pan) = (0.9 - 0.1 * n as f32, 0.2 * n as f32 - 0.4);
    }
    (project, tracks, returns)
}

fn render(project: &Project, workers: usize) -> Vec<u32> {
    let settings = RenderSettings {
        sample_rate: RATE,
        start: 0.0,
        end: 3_840.0,
        tail_seconds: 1.0,
        limiter: true,
        workers,
    };
    let mut out = Vec::new();
    let sink = |block: &[f32]| {
        out.extend(block.iter().map(|x| x.to_bits()));
        Ok::<(), Infallible>(())
    };
    crate::render(project, &EngineSettings::default(), &settings, sink, |_| {}).unwrap();
    out
}

/// The export has the same samples with each number of workers and in each run.
#[test]
fn the_number_of_workers_does_not_change_a_sample() {
    let (mut project, tracks, returns) = song(5);
    // A latency on one return track: the other ones get a delay.
    let mut values = defaults(&compressor::PARAMS);
    values[compressor::LOOKAHEAD] = 0.002;
    let target = ChannelTarget::Return(returns[1]);
    let device = project
        .add_device(target, DeviceKind::Compressor, values)
        .unwrap();
    let sidechain = Sidechain {
        track: tracks[0],
        tap: Tap::PostMixer,
    };
    project.set_sidechain(device, Some(sidechain)).unwrap();
    let target = ChannelTarget::Return(returns[2]);
    project.add_device(target, DeviceKind::Delay, defaults(&echo::PARAMS));
    let plain = project.clone();

    // Automation and a modulator: the channels then run frame by frame on the audio thread.
    let mut lane = AutomationLane::new(AutomationTarget::Volume);
    lane.envelope = Envelope::new(vec![
        AutomationPoint::new(0.0, 0.2),
        AutomationPoint::new(3_000.0, 1.0),
    ]);
    let owner = AutomationOwner::Return(returns[0]);
    project.lanes_mut(owner).unwrap().push(lane);
    let values = defaults(device_params(DeviceKind::Lfo));
    let target = ChannelTarget::Return(returns[3]);
    let lfo = project.add_device(target, DeviceKind::Lfo, values).unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Pan, Some(0.5))
        .unwrap();

    let mut runs = Vec::new();
    for project in [plain, project] {
        let one = render(&project, 0);
        assert!(one.iter().any(|bits| f32::from_bits(*bits).abs() > 0.01));
        for workers in [1, 2, 3, 3, 3, 7] {
            assert!(render(&project, workers) == one, "{workers} workers");
        }
        runs.push(one);
    }
    assert!(runs[0] != runs[1], "the automation has an effect");
}

/// Only the pool of an export gets a job for the return tracks.
#[test]
fn the_live_engine_runs_the_return_tracks_on_the_audio_thread() {
    let (mut project, tracks, _) = song(3);
    // One track gives no job, so each job is one of the return tracks.
    for track in &tracks[1..] {
        project.remove_track(*track);
    }
    let settings = EngineSettings::default();
    for (pool, jobs) in [(WorkerPool::new(2), 0), (WorkerPool::parked(2), 40)] {
        let pool = Arc::new(pool.unwrap());
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_graph(compile(&project, RATE));
        engine.set_worker_pool(Some(Arc::clone(&pool)));
        engine.keep_pool_on();
        handle.send(Command::Play).unwrap();
        let mut block = vec![0.0; 512 * 2];
        for _ in 0..20 {
            engine.process(&mut block, 2);
        }
        assert_eq!(pool.take_jobs(), jobs);
    }
}
