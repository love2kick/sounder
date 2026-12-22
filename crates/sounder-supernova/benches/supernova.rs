//! Benchmarks of Supernova: one block of 512 stereo frames at 48 kHz.

use criterion::{Criterion, criterion_group, criterion_main};
use sounder_core::denormal::flush_denormals;
use sounder_dsp::TransportInfo;
use sounder_dsp::synth2::INSERT_TYPE;
use sounder_supernova::{PARAMS, Supernova, index};
use sounder_synths::SynthEngine;
use sounder_synths::testing::engine_with;

const RATE: f32 = 48_000.0;
const FRAMES: usize = 512;

fn bench_voices(c: &mut Criterion, name: &str, notes: u8, changes: &[(usize, f64)]) {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    for (index, value) in changes {
        values[*index] = *value;
    }
    let mut engine = engine_with::<Supernova>(RATE, &values);
    for key in 0..notes {
        engine.note_on(48 + key, 0.8);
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
    bench_voices(c, "supernova idle", 0, &[]);
    bench_voices(c, "supernova supersaw, 8 voices", 8, &[]);
    bench_voices(c, "supernova supersaw, 16 voices", 16, &[]);
    bench_voices(
        c,
        "supernova supersaw, 16 voices, osc 2, cross mod, chorus, delay",
        16,
        &[
            (index::BALANCE, 0.3),
            (index::CROSS_MOD, 0.2),
            (index::CHORUS_MIX, 0.5),
            (index::DELAY_MIX, 0.3),
        ],
    );
    bench_voices(
        c,
        "supernova saw, 16 voices",
        16,
        &[(index::OSC1_WAVE, 5.0)],
    );
    bench_voices(
        c,
        "supernova noise, 16 voices",
        16,
        &[(index::OSC1_WAVE, 3.0)],
    );
    bench_voices(
        c,
        "supernova table, 16 voices, 1 copy",
        16,
        &[(index::TABLE_MIX, 1.0), (index::TABLE, 1.0)],
    );
    bench_voices(
        c,
        "supernova table, 16 voices, 16 copies",
        16,
        &[
            (index::TABLE_MIX, 1.0),
            (index::TABLE, 1.0),
            (index::TABLE_UNISON, 15.0),
        ],
    );
    bench_voices(
        c,
        "supernova supersaw, 16 voices, fold and comb inserts",
        16,
        &[
            (index::insert(0, INSERT_TYPE), 4.0),
            (index::insert(1, INSERT_TYPE), 6.0),
        ],
    );
}

criterion_group!(benches, engine);
criterion_main!(benches);
