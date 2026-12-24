//! Benchmark of the engine with many tracks: one thread against the worker pool.
//!
//! Each track plays a looped clip through an EQ, a compressor and a reverb.
//! One iteration is one engine block of 512 stereo frames at 48 kHz (10.7 ms
//! of audio). Run with `cargo bench -p sounder-engine --bench tracks`.
//!
//! `SOUNDER_BENCH_RT=1` gives the workers real-time priority
//! (`sounder_io::realtime`), like the workers of the program. The bench
//! thread keeps its normal priority: the statistics of `criterion` run on it
//! without a pause and would reach the CPU time limit of RTKit. `SOUNDER_BENCH_PAUSE_MS` sets a pause after each block
//! (2 ms with real-time priority, else none). The time of the pause does not
//! count. `SOUNDER_BENCH_WORKERS` sets the number of workers and
//! `SOUNDER_BENCH_TRACKS` the track counts (for example `8,32`).
//!
//! The group `rack_block_512` measures one track with an audio rack of 1 and
//! 8 chains, each chain with an EQ, a compressor and a reverb.
//!
//! The group `offline_render` measures the offline render (the export) of
//! 2 seconds of 16 tracks, on one thread and with the parked workers of
//! phase 119.
//!
//! The group `cheap_block_512` measures the fixed costs of phase 80 on one
//! thread: 64 empty tracks while the transport plays, 32 tracks of
//! `project` after the stop (the tracks sleep), and one track with 16 LFOs
//! on its volume.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine, EngineSettings,
    RenderSettings, WorkerPool, compile, device_params,
};
use sounder_model::{ClipModel, Project};

const RATE: u32 = 48_000;
const BLOCK: usize = 512;

/// Make a project with `tracks` tracks. Each has a looped noise clip and three effects.
fn project(tracks: usize) -> Project {
    let mut state = 0x9E37_79B9_u32;
    let noise: Vec<f32> = (0..48_000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 - 0.5) * 0.1
        })
        .collect();
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![noise.clone(), noise]));
    let mut project = Project::new();
    for _ in 0..tracks {
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::clone(&buffer)),
            sample_rate: RATE,
            params: ClipParams {
                looped: true,
                loop_length: 3_840.0 * 64.0,
                ..ClipParams::full(48_000, 0.0, RATE as f32)
            },
        };
        let id = project.add_audio_track("t", None, clip);
        for kind in [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Reverb] {
            project.add_device(
                ChannelTarget::Track(id),
                kind,
                defaults(device_params(kind)),
            );
        }
    }
    project
}

fn bench_tracks(c: &mut Criterion) {
    let workers = std::env::var("SOUNDER_BENCH_WORKERS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            sounder_io::realtime::physical_core_count()
                .or_else(|| {
                    std::thread::available_parallelism()
                        .map(|n| n.get() / 2)
                        .ok()
                })
                .map_or(1, |cores| cores.saturating_sub(1))
        });
    let realtime = std::env::var("SOUNDER_BENCH_RT").is_ok_and(|v| v == "1");
    // A pause after each block, like the wait for the next audio callback.
    // The workers then park as in the program. Real-time threads need it: a
    // real-time thread that never pauses reaches the CPU time limit of RTKit.
    let pause = std::env::var("SOUNDER_BENCH_PAUSE_MS")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map(|ms| Duration::from_secs_f64(ms / 1000.0))
        .or(realtime.then_some(Duration::from_millis(2)));
    let pool = if realtime {
        let pool = WorkerPool::with_start(workers.max(1), |index| {
            // The CPU set is a hint: a refusal does not matter.
            let _ = sounder_io::realtime::keep_worker_apart(index);
            sounder_io::realtime::promote_current_thread()
        })
        .expect("the threads start");
        for error in pool.start_errors() {
            eprintln!("No real-time priority for a worker: {error}");
        }
        pool
    } else {
        WorkerPool::with_start(workers.max(1), |index| {
            let _ = sounder_io::realtime::keep_worker_apart(index);
            Ok(())
        })
        .expect("the threads start")
    };
    let pool = Arc::new(pool);
    let mut group = c.benchmark_group("engine_block_512");
    let counts: Vec<usize> = std::env::var("SOUNDER_BENCH_TRACKS").map_or_else(
        |_| vec![8, 32, 64],
        |v| v.split(',').filter_map(|n| n.parse().ok()).collect(),
    );
    for tracks in counts {
        let project = project(tracks);
        for (name, pool) in [
            ("one_thread", None),
            ("worker_pool", Some(Arc::clone(&pool))),
        ] {
            let settings = EngineSettings {
                metronome: false,
                ..EngineSettings::default()
            };
            let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
            engine.set_graph(compile(&project, RATE));
            engine.set_worker_pool(pool);
            handle.send(Command::Play).expect("the queue is empty");
            let mut block = vec![0.0_f32; BLOCK * 2];
            group.bench_function(BenchmarkId::new(name, tracks), |b| {
                b.iter_custom(|iterations| {
                    let mut total = Duration::ZERO;
                    for _ in 0..iterations {
                        let start = Instant::now();
                        engine.process(black_box(&mut block), 2);
                        total += start.elapsed();
                        while handle.pop_status().is_some() {}
                        if let Some(pause) = pause {
                            std::thread::sleep(pause);
                        }
                    }
                    total
                });
            });
        }
    }
    group.finish();
}

/// Make a project with one track with an audio rack of `chains` chains: each
/// chain has an EQ, a compressor and a reverb.
fn rack_project(chains: usize) -> Project {
    let mut project = project(1);
    let track = project.tracks()[0].id;
    let rack = project
        .add_device(
            ChannelTarget::Track(track),
            DeviceKind::AudioRack,
            defaults(device_params(DeviceKind::AudioRack)),
        )
        .expect("the track exists");
    let mut id = 1_000;
    let model = sounder_model::RackModel {
        chains: (0..chains)
            .map(|index| {
                let mut chain = sounder_model::RackChain::new(format!("c{index}"));
                for kind in [DeviceKind::Eq, DeviceKind::Compressor, DeviceKind::Reverb] {
                    id += 1;
                    chain.devices.push(sounder_model::DeviceModel {
                        old_ranges: false,
                        modulation: Vec::new(),
                        modulator: None,
                        sidechain: None,
                        id: sounder_engine::DeviceId(id),
                        kind,
                        params: defaults(device_params(kind)),
                        bypass: false,
                        plugin: None,
                        rack: None,
                        impulse: None,
                        patch: None,
                    });
                }
                chain
            })
            .collect(),
        ..sounder_model::RackModel::default()
    };
    project.device_mut(rack).expect("the rack exists").rack = Some(Box::new(model));
    project
}

/// One track with an audio rack of 1 and 8 chains.
fn bench_racks(c: &mut Criterion) {
    let mut group = c.benchmark_group("rack_block_512");
    for chains in [1, 8] {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_graph(compile(&rack_project(chains), RATE));
        handle.send(Command::Play).expect("the queue is empty");
        let mut block = vec![0.0_f32; BLOCK * 2];
        group.bench_function(BenchmarkId::new("chains", chains), |b| {
            b.iter(|| {
                engine.process(black_box(&mut block), 2);
                while handle.pop_status().is_some() {}
            });
        });
    }
    group.finish();
}

/// The fixed costs of a block on one thread (phase 80).
fn bench_cheap(c: &mut Criterion) {
    let mut group = c.benchmark_group("cheap_block_512");
    let mut empty = Project::new();
    for _ in 0..64 {
        empty.add_track("t");
    }
    let mut lfos = project(1);
    let track = lfos.tracks()[0].id;
    for _ in 0..16 {
        let id = lfos
            .add_device(
                ChannelTarget::Track(track),
                DeviceKind::Lfo,
                defaults(device_params(DeviceKind::Lfo)),
            )
            .expect("the track exists");
        lfos.set_modulation(id, sounder_model::AutomationTarget::Volume, Some(0.5))
            .expect("the device exists");
    }
    for (name, project, play) in [
        ("empty_tracks_64", empty, true),
        ("stopped_tracks_32", project(32), false),
        ("lfos_16", lfos, true),
    ] {
        let settings = EngineSettings {
            metronome: false,
            ..EngineSettings::default()
        };
        let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
        engine.set_graph(compile(&project, RATE));
        if play {
            handle.send(Command::Play).expect("the queue is empty");
        }
        let mut block = vec![0.0_f32; BLOCK * 2];
        // Two seconds first: the silent tracks of a stopped project go to sleep.
        for _ in 0..200 {
            engine.process(&mut block, 2);
            while handle.pop_status().is_some() {}
        }
        group.bench_function(name, |b| {
            b.iter(|| {
                engine.process(black_box(&mut block), 2);
                while handle.pop_status().is_some() {}
            });
        });
    }
    group.finish();
}

/// The offline render of 2 seconds of 16 tracks, with 0 and `workers` workers.
fn bench_offline(c: &mut Criterion) {
    let workers = sounder_io::realtime::physical_core_count()
        .map_or(1, |cores| cores.saturating_sub(1).max(1));
    let project = project(16);
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let mut group = c.benchmark_group("offline_render");
    group.sample_size(10);
    for workers in [0, workers] {
        let render = RenderSettings {
            sample_rate: RATE,
            start: 0.0,
            end: 3_840.0,
            tail_seconds: 0.0,
            limiter: true,
            workers,
        };
        group.bench_function(BenchmarkId::new("workers", workers), |b| {
            b.iter(|| {
                sounder_engine::render(
                    &project,
                    &settings,
                    &render,
                    |block| {
                        black_box(block);
                        Ok::<(), std::convert::Infallible>(())
                    },
                    |_| {},
                )
            });
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_tracks,
    bench_racks,
    bench_cheap,
    bench_offline
);
criterion_main!(benches);
