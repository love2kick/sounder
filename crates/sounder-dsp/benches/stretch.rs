//! Benchmark of the warp time-stretch: an 8 s stereo loop at 48 kHz.
//!
//! Run with `cargo bench -p sounder-dsp --bench stretch`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::stretch;

/// Give 8 s of a stereo signal: a tone with a short click on each beat at 120 BPM.
fn loop_buffer() -> AudioBuffer {
    let frames = 48_000 * 8;
    let left: Vec<f32> = (0..frames)
        .map(|n| {
            let tone = (n as f32 * 0.05).sin() * 0.3;
            let click = if n % 24_000 < 200 { 0.6 } else { 0.0 };
            tone + click
        })
        .collect();
    let right = left.iter().map(|s| s * 0.8).collect();
    AudioBuffer::new(48_000, vec![left, right])
}

fn bench_stretch(c: &mut Criterion) {
    let buffer = loop_buffer();
    let mut group = c.benchmark_group("stretch");
    group.sample_size(10);
    for factor in [0.8, 1.25] {
        group.bench_function(format!("8 s stereo, factor {factor}"), |b| {
            b.iter(|| stretch(black_box(&buffer), black_box(factor)));
        });
    }
    group.finish();
}

criterion_group!(benches, bench_stretch);
criterion_main!(benches);
