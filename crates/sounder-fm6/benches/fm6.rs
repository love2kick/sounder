//! Benchmarks of FM6: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_dsp::TransportInfo;
use sounder_fm6::patches::PATCHES;
use sounder_fm6::{Fm6, voice_values};
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_patch(c: &mut Criterion, name: &str, notes: u8) {
    let patch = PATCHES
        .iter()
        .find(|p| p.name == name)
        .expect("a factory patch");
    let mut engine = engine_with::<Fm6>(RATE, &voice_values(&patch.voice()));
    for key in 0..notes {
        engine.note_on(36 + 2 * key, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    c.bench_function(&format!("fm6 {name}, {notes} voices"), |b| {
        b.iter(|| engine.render(&mut left, &mut right, &transport));
    });
}

fn engine(c: &mut Criterion) {
    bench_patch(c, "Strings", 8);
    bench_patch(c, "Strings", 16);
    bench_patch(c, "Organ Bars", 16);
}

criterion_group!(benches, engine);
criterion_main!(benches);
