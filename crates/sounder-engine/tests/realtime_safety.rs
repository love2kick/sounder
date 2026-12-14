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
    AudioTrack, ClipParams, ClipPlayer, ClipSource, Command, Engine, EngineSettings, LoopRange,
    TrackId,
};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;

fn memory_track(id: u32) -> Box<AudioTrack> {
    let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 20_000], vec![0.2; 20_000]]);
    let params = ClipParams {
        looped: true,
        loop_length: 3_840.0,
        ..ClipParams::full(20_000, 0.0, SAMPLE_RATE)
    };
    let player = ClipPlayer::new(ClipSource::Memory(Arc::new(buffer)), params, SAMPLE_RATE);
    Box::new(AudioTrack::new(TrackId(id), player, 0.8, SAMPLE_RATE))
}

fn stream_track(id: u32) -> (Box<AudioTrack>, Arc<StreamCache>) {
    let frames = STREAM_CHUNK_FRAMES as u64 * 4;
    let cache = Arc::new(StreamCache::new(2, frames, 3));
    cache.write_chunk(0, 0, &vec![0.3; STREAM_CHUNK_FRAMES * 2]);
    let params = ClipParams::full(frames, 960.0, SAMPLE_RATE);
    let player = ClipPlayer::new(ClipSource::Stream(Arc::clone(&cache)), params, SAMPLE_RATE);
    (
        Box::new(AudioTrack::new(TrackId(id), player, 1.0, SAMPLE_RATE)),
        cache,
    )
}

#[test]
fn process_does_not_allocate() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    let mut block = vec![0.0_f32; 512 * 2];
    let signature = TimeSignature::new(7, 8).unwrap();
    let loop_range = LoopRange::new(0.0, 1_920.0).unwrap();
    let (stream, _cache) = stream_track(2);

    engine.add_track(memory_track(1)).unwrap();
    handle.send(Command::AddTrack(stream)).unwrap();
    handle.send(Command::Play).unwrap();
    for i in 0..200 {
        handle
            .send(Command::SetFrequency(200.0 + i as f32))
            .unwrap();
        handle.send(Command::SetVolume(0.5)).unwrap();
        if i == 30 {
            handle.send(Command::AddTrack(memory_track(3))).unwrap();
            handle.send(Command::SetTrackGain(TrackId(1), 0.3)).unwrap();
            let moved = ClipParams::full(20_000, 480.0, SAMPLE_RATE);
            handle
                .send(Command::SetClipParams(TrackId(3), moved))
                .unwrap();
        }
        if i == 50 {
            handle.send(Command::SetTempo(171.0)).unwrap();
            handle.send(Command::SetTimeSignature(signature)).unwrap();
            handle.send(Command::SetLoopRange(loop_range)).unwrap();
            handle.send(Command::SetLoopEnabled(true)).unwrap();
        }
        if i == 100 {
            handle.send(Command::RemoveTrack(TrackId(3))).unwrap();
        }
        if i == 150 {
            handle.send(Command::Stop).unwrap();
            handle.send(Command::Locate(960.0)).unwrap();
            handle.send(Command::Play).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
    }
    // Free the removed track here, outside the audio thread.
    assert_eq!(handle.pop_returned().map(|t| t.id()), Some(TrackId(3)));
}
