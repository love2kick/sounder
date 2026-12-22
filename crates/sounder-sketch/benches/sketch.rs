//! Benchmarks of Sketch: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_sketch::{PARAMS, Sketch, index};
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_voices(c: &mut Criterion, voices: usize, unison: f64, name: &str) {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    values[index::UNISON] = unison;
    values[index::SUSTAIN] = 1.0;
    let mut engine = engine_with::<Sketch>(RATE, &values);
    for key in 0..voices / (unison as usize + 1) {
        engine.note_on(48 + key as u8, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    c.bench_function(name, |b| {
        b.iter(|| engine.render(&mut left, &mut right, &transport));
    });
}

fn voices(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    bench_voices(c, 8, 0.0, "sketch 8 voices");
    bench_voices(c, 16, 0.0, "sketch 16 voices");
    bench_voices(c, 16, 3.0, "sketch 16 voices (4 notes, unison 4)");
}

criterion_group!(benches, voices);
criterion_main!(benches);
