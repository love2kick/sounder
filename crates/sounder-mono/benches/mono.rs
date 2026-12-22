//! Benchmarks of Mono: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_mono::filter::{FilterMode, MonoFilter};
use sounder_mono::{Mono, PARAMS, index};
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_engine(c: &mut Criterion, name: &str, note: Option<u8>, changes: &[(usize, f64)]) {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    for (index, value) in changes {
        values[*index] = *value;
    }
    let mut engine = engine_with::<Mono>(RATE, &values);
    if let Some(note) = note {
        engine.note_on(note, 0.8);
    }
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let transport = TransportInfo::default();
    c.bench_function(name, |b| {
        b.iter(|| engine.render(&mut left, &mut right, &transport));
    });
}

fn engine(c: &mut Criterion) {
    // The audio threads of the program run in this mode.
    flush_denormals();
    bench_engine(c, "mono idle", None, &[]);
    bench_engine(c, "mono saw", Some(45), &[]);
    bench_engine(
        c,
        "mono all sources, metalizer, drive, brute factor",
        Some(45),
        &[
            (index::ULTRA, 1.0),
            (index::PULSE, 0.5),
            (index::TRIANGLE, 0.5),
            (index::METAL, 0.8),
            (index::SUB, 0.5),
            (index::NOISE, 0.2),
            (index::DRIVE, 0.5),
            (index::BRUTE, 0.5),
            (index::LFO1_CUTOFF, 1.0),
        ],
    );
    bench_engine(
        c,
        "mono saw, filter 2 diode in parallel",
        Some(45),
        &[(index::FILTER2_TYPE, 11.0), (index::FILTER_ROUTING, 1.0)],
    );
    bench_engine(
        c,
        "mono saw, filter 2 vowel in series",
        Some(45),
        &[(index::FILTER2_TYPE, 16.0)],
    );
    bench_sequencer(c);
}

/// The preset "Seq Acid Line": the sequencer on a playing transport.
fn bench_sequencer(c: &mut Criterion) {
    let preset = sounder_mono::kit_presets()
        .into_iter()
        .find(|p| p.name == "Seq Acid Line")
        .expect("a sequencer preset");
    let values = sounder_synths::params::preset_values(&PARAMS, &preset.changes);
    let mut engine = engine_with::<Mono>(RATE, &values);
    engine.swap_kit(&mut sounder_modkit::Kit::new(&preset.kit));
    engine.note_on(45, 0.8);
    let mut left = vec![0.0; FRAMES];
    let mut right = vec![0.0; FRAMES];
    let mut transport = TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    c.bench_function("mono sequencer (Seq Acid Line)", |b| {
        b.iter(|| {
            engine.render(&mut left, &mut right, &transport);
            transport = transport.advanced(FRAMES as u32);
        });
    });
}

fn filter(c: &mut Criterion) {
    let mut filter = MonoFilter::new();
    let input: Vec<f32> = (0..2 * FRAMES)
        .map(|i| ((i % 64) as f32 / 32.0) - 1.0)
        .collect();
    c.bench_function("mono filter, 1024 samples (one block at 2x)", |b| {
        b.iter(|| {
            input
                .iter()
                .map(|x| filter.process(*x, FilterMode::LowPass, 1_000.0, 0.7, 2.0 * RATE))
                .sum::<f32>()
        });
    });
}

criterion_group!(benches, engine, filter);
criterion_main!(benches);
