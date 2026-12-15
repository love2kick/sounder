//! Benchmarks of the built-in devices: one block of 512 stereo frames.
//!
//! Run with `cargo bench -p sounder-dsp`. The throughput is in frames per second.

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use sounder_dsp::effects::{compressor, echo, eq, filter, reverb, utility};
use sounder_dsp::param::defaults;
use sounder_dsp::{
    Compressor, Device, DrumMachine, Echo, Eq, FilterEffect, Instrument, Reverb, Synth, Utility,
    drums, synth,
};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 512;

/// Give a block of noise from a fixed seed.
fn noise() -> (Vec<f32>, Vec<f32>) {
    let mut state = 0x1234_5678_u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let left = (0..BLOCK).map(|_| next()).collect();
    let right = (0..BLOCK).map(|_| next()).collect();
    (left, right)
}

fn bench_device(c: &mut Criterion, name: &str, mut device: Box<dyn Device>) {
    let (left, right) = noise();
    let mut group = c.benchmark_group("devices");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function(name, |b| {
        let (mut l, mut r) = (left.clone(), right.clone());
        b.iter(|| {
            l.copy_from_slice(&left);
            r.copy_from_slice(&right);
            device.process_block(black_box(&mut l), black_box(&mut r));
        });
    });
    group.finish();
}

fn devices(c: &mut Criterion) {
    let mut compressor_params = defaults(&compressor::PARAMS);
    compressor_params[compressor::LOOKAHEAD] = 0.005;
    bench_device(c, "eq", Box::new(Eq::new(RATE, &defaults(&eq::PARAMS))));
    bench_device(
        c,
        "compressor",
        Box::new(Compressor::new(RATE, &compressor_params)),
    );
    bench_device(
        c,
        "delay",
        Box::new(Echo::new(RATE, &defaults(&echo::PARAMS))),
    );
    bench_device(
        c,
        "reverb",
        Box::new(Reverb::new(RATE, &defaults(&reverb::PARAMS))),
    );
    bench_device(
        c,
        "filter",
        Box::new(FilterEffect::new(RATE, &defaults(&filter::PARAMS))),
    );
    bench_device(
        c,
        "utility",
        Box::new(Utility::new(RATE, &defaults(&utility::PARAMS))),
    );

    // The synth with an eight-note chord.
    let mut synth = Synth::new(RATE, &defaults(&synth::PARAMS));
    for pitch in [48, 52, 55, 59, 60, 64, 67, 71] {
        synth.note_on(pitch, 100);
    }
    bench_device(c, "synth 8 voices", Box::new(synth));

    drum_machine(c);
}

/// The drum machine with all 16 pads: each block starts all pads again, so
/// all voices play in each measured block.
fn drum_machine(c: &mut Criterion) {
    let mut params = defaults(drums::params());
    for pad in 0..drums::PADS {
        // A low-pass filter on each pad: the most expensive path.
        params[drums::pad_param(pad, drums::FILTER)] = 1.0;
        params[drums::pad_param(pad, drums::CHOKE)] = 0.0;
    }
    let mut machine = DrumMachine::new(RATE, &params, Default::default());
    let (left, right) = noise();
    let mut group = c.benchmark_group("devices");
    group.throughput(Throughput::Elements(BLOCK as u64));
    group.bench_function("drum machine 16 pads", |b| {
        let (mut l, mut r) = (left.clone(), right.clone());
        b.iter(|| {
            for pad in 0..drums::PADS {
                machine.note_on(drums::FIRST_NOTE + pad as u8, 100);
            }
            machine.process_block(black_box(&mut l), black_box(&mut r));
        });
    });
    group.finish();
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(20);
    targets = devices
}
criterion_main!(benches);
