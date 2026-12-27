use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::time::{TempoMap, TimeSignature};
use sounder_model::{ClipModel, ClipParams, ClipSource};

use super::*;
use crate::clip::TransportFrame;
use crate::transport::{LoopRange, Transport};
use crate::workers::WorkerPool;

mod playback;
mod routing;

const RATE: u32 = 48_000;

/// Add a track with a constant clip of `value` on both sides, without fades.
fn add_constant_track(project: &mut Project, value: f32, start: f64) -> TrackId {
    let buffer = AudioBuffer::new(RATE, vec![vec![value; 48_000], vec![value; 48_000]]);
    let params = ClipParams {
        fade_in: 0,
        fade_out: 0,
        ..ClipParams::full(48_000, start, RATE as f32)
    };
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: RATE,
        params,
    };
    project.add_audio_track("t", None, clip)
}

fn playing_transport() -> Transport {
    let mut transport = Transport::new(
        TempoMap::new(f64::from(RATE), 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, 3_840.0).unwrap(),
        false,
    );
    transport.play();
    transport
}

/// Run the graph with a transport for `frames` frames. Give the left output.
fn run(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> Vec<f32> {
    run_with(graph, transport, frames, None)
}

/// Run the graph in blocks of [`MAX_BLOCK`] frames, with or without a worker pool.
fn run_with(
    graph: &mut RenderGraph,
    transport: &mut Transport,
    frames: usize,
    pool: Option<&WorkerPool>,
) -> Vec<f32> {
    let (mut midi_out, _midi_rx) = rtrb::RingBuffer::new(16);
    let mut out = Vec::with_capacity(frames);
    while out.len() < frames {
        let count = (frames - out.len()).min(MAX_BLOCK);
        let transports: Vec<TransportFrame> = (0..count)
            .map(|_| {
                let frame = TransportFrame {
                    playing: transport.is_playing(),
                    position: transport.position(),
                    generation: transport.generation(),
                    samples_per_tick: transport.samples_per_tick(),
                    loop_start: transport.active_loop_start(),
                    read_ahead: 0.0,
                    tempo_generation: transport.tempo_generation(),
                };
                transport.step();
                frame
            })
            .collect();
        let times = vec![0; count];
        let input = BlockInput {
            audio_in: &[],
            audio_channels: 0,
            transports: &transports,
            times: &times,
            grid: None,
            bar_origin: 0.0,
            signature: transport.signature(),
            midi_in: &[],
            clock: &[],
            clock_ports: 0,
            frame_offset: 0,
            count_in: None,
            next_tempo: None,
        };
        let mut mix = vec![(0.0, 0.0); count];
        graph.process_block(&input, &mut mix, &mut midi_out, pool);
        out.extend(mix.iter().map(|frame| frame.0));
    }
    out
}

fn last(graph: &mut RenderGraph, transport: &mut Transport, frames: usize) -> f32 {
    run(graph, transport, frames).pop().unwrap()
}
