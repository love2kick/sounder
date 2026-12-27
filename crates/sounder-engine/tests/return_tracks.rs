//! The return tracks on the worker threads of an export: the calling thread
//! does not allocate or free memory (see `realtime_safety.rs`).
#![cfg(debug_assertions)]

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::reverb;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, DeviceKind, Engine,
    EngineSettings, WorkerPool, compile,
};
use sounder_model::{ClipModel, Project};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

/// A high rate gives a short block time, so the load turns the pool on.
const RATE: u32 = 192_000;

#[test]
fn return_tracks_on_the_workers_need_no_allocation() {
    let mut project = Project::new();
    let buffer = AudioBuffer::new(RATE, vec![vec![0.1; 40_000], vec![0.2; 40_000]]);
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: RATE,
        params: ClipParams {
            looped: true,
            loop_length: 3_840.0,
            ..ClipParams::full(40_000, 0.0, RATE as f32)
        },
    };
    // One track gives no job, so each job is one of the return tracks.
    let track = project.add_audio_track("t", None, clip);
    let mut returns = Vec::new();
    for n in 0..4 {
        let ret = project.add_return(format!("R{n}"));
        project.set_send(track, ret, 0.5, false);
        for _ in 0..24 {
            let target = ChannelTarget::Return(ret);
            project.add_device(target, DeviceKind::Reverb, reverb::start_values());
        }
        returns.push(ret);
    }
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile(&project, RATE));
    let pool = Arc::new(WorkerPool::parked(2).unwrap());
    engine.set_worker_pool(Some(Arc::clone(&pool)));
    let mut block = vec![0.0_f32; 1_024 * 2];
    handle.send(Command::Play).unwrap();
    for i in 0..60 {
        if i == 20 {
            let mute =
                Command::SetChannel(ChannelTarget::Return(returns[1]), ChannelParam::Mute(true));
            handle.send(mute).unwrap();
        }
        if i == 40 {
            let graph = compile(&project, RATE);
            handle.send(Command::SwapGraph(graph)).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    assert!(pool.take_jobs() > 0, "the return tracks used the workers");
    assert!(block.iter().all(|s| s.is_finite()));
}
