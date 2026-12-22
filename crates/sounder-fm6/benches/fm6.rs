//! Benchmarks of FM6: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_fm6::designs::design_presets;
use sounder_fm6::patches::PATCHES;
use sounder_fm6::{Fm6, PARAMS, index, matrix_values, voice_values};
use sounder_synths::SynthEngine;
use sounder_synths::params::preset_values;
use sounder_synths::testing::engine_with;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_patch(c: &mut Criterion, name: &str, notes: u8) {
    let patch = PATCHES
        .iter()
        .find(|p| p.name == name)
        .expect("a factory patch");
    bench_values(c, name, &voice_values(&patch.voice()), notes);
}

/// Bench the matrix form of the factory patch `name` (see [`matrix_values`]),
/// with operators 7 and 8 on top for `eight`.
fn bench_matrix(c: &mut Criterion, name: &str, notes: u8, eight: bool) {
    let patch = PATCHES
        .iter()
        .find(|p| p.name == name)
        .expect("a factory patch");
    let mut values = voice_values(&patch.voice());
    let mut changes = matrix_values(f32::from(patch.algorithm - 1), f32::from(patch.feedback));
    if eight {
        changes.extend([
            (index::op(7, index::LEVEL), 80.0),
            (index::op(8, index::LEVEL), 70.0),
            (index::fm(8, 7), 0.5),
            (index::fm(7, 1), 0.3),
            (index::WAVE1 + 7, 2.0),
        ]);
    }
    for (index, value) in changes {
        values[index] = f64::from(value);
    }
    let operators = if eight { 8 } else { 6 };
    bench_values(
        c,
        &format!("{name} as matrix, {operators} operators"),
        &values,
        notes,
    );
}

/// Bench the design preset `name` (see [`design_presets`]).
fn bench_design(c: &mut Criterion, name: &str, notes: u8) {
    let preset = design_presets()
        .into_iter()
        .find(|p| p.name == name)
        .expect("a design preset");
    bench_values(c, name, &preset_values(&PARAMS, &preset.changes), notes);
}

fn bench_values(c: &mut Criterion, name: &str, values: &[f64], notes: u8) {
    let mut engine = engine_with::<Fm6>(RATE, values);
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
    // The audio threads of the program run in this mode.
    flush_denormals();
    bench_patch(c, "Strings", 0);
    bench_patch(c, "Strings", 8);
    bench_patch(c, "Strings", 16);
    bench_patch(c, "Organ Bars", 16);
    bench_matrix(c, "Strings", 16, false);
    bench_matrix(c, "Strings", 16, true);
    bench_design(c, "Table Organ FM", 16);
}

criterion_group!(benches, engine);
criterion_main!(benches);
