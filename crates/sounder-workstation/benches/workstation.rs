//! Benchmarks of Workstation: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_dsp::TransportInfo;
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;
use sounder_workstation::programs::{COMBIS, PROGRAMS};
use sounder_workstation::{Workstation, index, preset_parameter_values};

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_preset(c: &mut Criterion, name: &str, notes: u8) {
    let (_, changes) = PROGRAMS
        .iter()
        .chain(COMBIS.iter())
        .find(|(n, _)| *n == name)
        .expect("a factory preset");
    let mut values = preset_parameter_values(changes);
    // 64 voices: the benchmark measures the voices, not the voice limit.
    values[index::VOICES] = 4.0;
    let mut engine = engine_with::<Workstation>(RATE, &values);
    for key in 0..notes {
        engine.note_on(36 + key, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    c.bench_function(&format!("workstation {name}, {notes} notes"), |b| {
        b.iter(|| engine.render(&mut left, &mut right, &transport));
    });
}

fn engine(c: &mut Criterion) {
    // Sustained sounds with loops: the voices play for the whole benchmark.
    bench_preset(c, "Ensemble Strings", 16);
    bench_preset(c, "Ensemble Strings", 64);
    bench_preset(c, "Slow Strings", 32);
    bench_preset(c, "Combi Big Pad", 16);
}

criterion_group!(benches, engine);
criterion_main!(benches);
