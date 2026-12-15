//! Benchmark of the engine with many tracks: one thread against the worker pool.
//!
//! Each track plays a looped clip through an EQ, a compressor and a reverb.
//! One iteration is one engine block of 512 stereo frames at 48 kHz (10.7 ms
//! of audio). Run with `cargo bench -p sounder-engine --bench tracks`.
//!
//! The group `rack_block_512` measures one track with an audio rack of 1 and
//! 8 chains, each chain with an EQ, a compressor and a reverb.

use std::hint::black_box;
use std::sync::Arc;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine, EngineSettings, WorkerPool,
    compile, device_params,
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
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get() / 2));
    let pool = Arc::new(WorkerPool::new(workers.max(1)).expect("the threads start"));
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
                b.iter(|| {
                    engine.process(black_box(&mut block), 2);
                    while handle.pop_status().is_some() {}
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
                        sidechain: None,
                        id: sounder_engine::DeviceId(id),
                        kind,
                        params: defaults(device_params(kind)),
                        bypass: false,
                        plugin: None,
                        rack: None,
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

criterion_group!(benches, bench_tracks, bench_racks);
criterion_main!(benches);
