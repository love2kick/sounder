//! Real-time safety tests: the engine must not allocate or free memory in `process`.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates.

use std::sync::Arc;

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache};
use sounder_core::time::TimeSignature;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, Engine, EngineSettings,
    LoopRange, Status, TrackId, compile,
};
use sounder_model::{ClipModel, Project};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;

fn memory_clip() -> ClipModel {
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 20_000], vec![0.2; 20_000]]);
    ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: 48_000,
        params: ClipParams {
            looped: true,
            loop_length: 3_840.0,
            ..ClipParams::full(20_000, 0.0, SAMPLE_RATE)
        },
    }
}

fn stream_clip() -> ClipModel {
    let frames = STREAM_CHUNK_FRAMES as u64 * 4;
    let cache = Arc::new(StreamCache::new(2, frames, 3));
    cache.write_chunk(0, 0, &vec![0.3; STREAM_CHUNK_FRAMES * 2]);
    ClipModel {
        source: ClipSource::Stream(cache),
        sample_rate: 48_000,
        params: ClipParams::full(frames, 960.0, SAMPLE_RATE),
    }
}

#[test]
fn process_does_not_allocate() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut block = vec![0.0_f32; 512 * 2];
    let signature = TimeSignature::new(7, 8).unwrap();
    let loop_range = LoopRange::new(0.0, 1_920.0).unwrap();

    let mut project = Project::new();
    let first = project.add_track("memory", None, Some(memory_clip()));
    let second = project.add_track("stream", None, Some(stream_clip()));
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();

    let mut graphs_sent = 0;
    for i in 0..200 {
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
        if i == 20 {
            // Structural changes: a new return track, sends and a test device latency.
            let ret = project.add_return("A");
            project.set_send(first, ret, 0.5, false);
            project.set_send(second, ret, 0.3, true);
            project.track_mut(second).unwrap().test_latency = 64;
            project.add_track("third", None, Some(memory_clip()));
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 30 {
            let ret = project.returns()[0].id;
            let track = ChannelTarget::Track(first);
            handle
                .send(Command::SetChannel(track, ChannelParam::Volume(0.3)))
                .unwrap();
            handle
                .send(Command::SetChannel(track, ChannelParam::Pan(-0.5)))
                .unwrap();
            handle
                .send(Command::SetChannel(track, ChannelParam::Solo(true)))
                .unwrap();
            handle
                .send(Command::SetChannel(
                    ChannelTarget::Return(ret),
                    ChannelParam::Mute(true),
                ))
                .unwrap();
            handle
                .send(Command::SetChannel(
                    ChannelTarget::Master,
                    ChannelParam::Volume(4.0),
                ))
                .unwrap();
            handle
                .send(Command::SetSend {
                    track: first,
                    target: ret,
                    level: 1.0,
                    pre_fader: true,
                })
                .unwrap();
            let moved = ClipParams::full(20_000, 480.0, SAMPLE_RATE);
            handle.send(Command::SetClipParams(first, moved)).unwrap();
        }
        if i == 50 {
            handle.send(Command::SetTempo(171.0)).unwrap();
            handle.send(Command::SetTimeSignature(signature)).unwrap();
            handle.send(Command::SetLoopRange(loop_range)).unwrap();
            handle.send(Command::SetLoopEnabled(true)).unwrap();
        }
        if i == 100 {
            project.remove_track(TrackId(3));
            let ret = project.returns()[0].id;
            project.remove_return(ret);
            handle
                .send(Command::SwapGraph(compile(&project, 48_000)))
                .unwrap();
            graphs_sent += 1;
        }
        if i == 150 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Locate(960.0)).unwrap();
            handle.send(Command::Play).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }

    // Free the old graphs here, outside the audio thread.
    let returned = std::iter::from_fn(|| handle.pop_returned()).count();
    assert_eq!(returned, graphs_sent);
    assert_eq!(engine.graph().track_count(), 2);
    assert!(block.iter().all(|s| s.abs() <= 1.0));
}

#[test]
fn meters_need_no_allocation() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut project = Project::new();
    project.add_track("memory", None, Some(memory_clip()));
    project.add_return("A");
    engine.set_graph(compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    let mut block = vec![0.0_f32; 256 * 2];
    let mut meters = 0;
    for _ in 0..100 {
        assert_no_alloc(|| engine.process(&mut block, 2));
        while let Some(status) = handle.pop_status() {
            if matches!(status, Status::Meter(..)) {
                meters += 1;
            }
        }
    }
    assert!(meters > 0);
}
