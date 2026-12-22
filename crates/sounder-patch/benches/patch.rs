//! Benchmarks of Sounder Patch: the factory patches for one block of 512
//! frames, and the compile of the factory synth.
//!
//! Run with `cargo bench -p sounder-patch`. The throughput is in frames per second.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::{Device, Instrument};
use sounder_patch::library::KNOBS;
use sounder_patch::{PatchEffect, PatchSynth, compile, factory};

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn benches(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    let mut group = c.benchmark_group("patch");
    group.throughput(Throughput::Elements(FRAMES as u64));
    let mut synth = PatchSynth::new(&factory::subtractive(), RATE, &[0.5; KNOBS]);
    for note in 0..8 {
        synth.note_on(48 + note * 3, 100);
    }
    let mut out = vec![(0.0, 0.0); FRAMES];
    group.bench_function("subtractive 8 voices", |b| {
        b.iter(|| {
            for _ in 0..FRAMES {
                synth.next_frame();
            }
            synth.render_block(black_box(&mut out));
        });
    });
    let mut effect = PatchEffect::new(&factory::dub_delay(), RATE, &[0.5; KNOBS]);
    let mut frames = vec![(0.1, -0.1); FRAMES];
    group.bench_function("dub delay", |b| {
        b.iter(|| effect.process_frames(black_box(&mut frames)));
    });
    group.finish();
    let patch = factory::subtractive();
    c.bench_function("compile subtractive", |b| {
        b.iter(|| compile(black_box(&patch)));
    });
}

criterion_group!(patch, benches);
criterion_main!(patch);
