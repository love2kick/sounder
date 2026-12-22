//! Benchmarks of Workstation: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;
use sounder_workstation::programs::{COMBIS, PROGRAMS};
use sounder_workstation::{Workstation, index, preset_parameter_values};

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_preset(c: &mut Criterion, name: &str, notes: u8) {
    bench_with(c, name, notes, &[]);
}

/// Benchmark a factory preset with `extra` (index, value) on top.
fn bench_with(c: &mut Criterion, name: &str, notes: u8, extra: &[(usize, f32)]) {
    let (_, changes) = PROGRAMS
        .iter()
        .chain(COMBIS.iter())
        .find(|(n, _)| *n == name)
        .expect("a factory preset");
    let mut values = preset_parameter_values(changes);
    // 64 voices: the benchmark measures the voices, not the voice limit.
    values[index::VOICES] = 4.0;
    for (index, value) in extra {
        values[*index] = f64::from(*value);
    }
    let mut engine = engine_with::<Workstation>(RATE, &values);
    for key in 0..notes {
        engine.note_on(36 + key, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    let label = if extra.is_empty() {
        format!("workstation {name}, {notes} notes")
    } else {
        format!("workstation {name}, {notes} notes, {extra:?}")
    };
    c.bench_function(&label, |b| {
        b.iter(|| engine.render(&mut left, &mut right, &transport));
    });
}

fn engine(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    // Sustained sounds with loops: the voices play for the whole benchmark.
    bench_preset(c, "Ensemble Strings", 0);
    bench_preset(c, "Ensemble Strings", 16);
    bench_preset(c, "Ensemble Strings", 64);
    bench_preset(c, "Slow Strings", 32);
    bench_preset(c, "Combi Big Pad", 16);
    // Phase 110: a filter type of the synths (Low 24, Diode) on each voice.
    bench_with(c, "Ensemble Strings", 16, &[(index::FILTER_TYPE, 2.0)]);
    bench_with(c, "Ensemble Strings", 16, &[(index::FILTER_TYPE, 11.0)]);
    bench_kit(c);
}

/// "Ensemble Strings" with a kit LFO on the cutoff of each voice.
fn bench_kit(c: &mut Criterion) {
    use sounder_modkit::{Kit, LfoDef, ModPatch, Route, Source};
    let (_, changes) = PROGRAMS
        .iter()
        .find(|(n, _)| *n == "Ensemble Strings")
        .expect("a factory preset");
    let mut values = preset_parameter_values(changes);
    values[index::VOICES] = 4.0;
    let mut engine = engine_with::<Workstation>(RATE, &values);
    engine.swap_kit(&mut Kit::new(&ModPatch {
        routes: vec![Route::new(Source::Lfo(1), index::CUTOFF as u16, 0.2)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    }));
    for key in 0..16 {
        engine.note_on(36 + key, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    c.bench_function(
        "workstation Ensemble Strings, 16 notes, kit LFO on the cutoff",
        |b| {
            b.iter(|| engine.render(&mut left, &mut right, &transport));
        },
    );
}

criterion_group!(benches, engine);
criterion_main!(benches);
