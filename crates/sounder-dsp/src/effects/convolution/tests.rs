//! Tests of the convolution reverb: the convolution, its bits and its cost.

use std::sync::Arc;

use super::*;
use crate::Device;
use crate::effects::testing::{Hash, Noise};
use crate::param::defaults;

mod exchange;
mod shape;
mod sound;

fn noise(count: usize, mut seed: u32) -> Vec<f32> {
    (0..count)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 - 0.5
        })
        .collect()
}

fn direct(input: &[f32], impulse: &[f32]) -> Vec<f32> {
    (0..input.len())
        .map(|n| {
            (0..impulse.len().min(n + 1))
                .map(|k| input[n - k] * impulse[k])
                .sum()
        })
        .collect()
}

#[test]
fn the_output_is_the_direct_convolution_one_block_later() {
    let left_impulse = noise(1_500, 7);
    let mut right_impulse = noise(900, 11);
    right_impulse.iter_mut().for_each(|v| *v *= 0.3);
    let mut values = defaults(&PARAMS);
    values[DRY] = 0.0;
    values[WET] = 1.0;
    let mut reverb = Convolution::new(48_000.0, &values, Some([&left_impulse, &right_impulse]));
    assert_eq!(reverb.parts(), 3);
    let input_left = noise(6_000, 3);
    let input_right = noise(6_000, 5);
    let output: Vec<(f32, f32)> = input_left
        .iter()
        .zip(&input_right)
        .map(|(l, r)| reverb.process(*l, *r))
        .collect();
    let expected_left = direct(&input_left, &left_impulse);
    let expected_right = direct(&input_right, &right_impulse);
    let mut worst = 0.0_f32;
    for n in BLOCK..output.len() {
        worst = worst
            .max((output[n].0 - expected_left[n - BLOCK]).abs())
            .max((output[n].1 - expected_right[n - BLOCK]).abs());
    }
    assert!(worst < 1e-4, "largest difference {worst}");
    assert_eq!(reverb.latency(), BLOCK as u32);
}

#[test]
fn a_long_impulse_with_head_and_tail_is_the_direct_convolution() {
    // A dense start and single taps in the head, at the tail start and in
    // later tail parts. The direct sum runs over the taps that are not zero.
    let length = TAIL_START + 3 * TAIL_BLOCK + 700;
    let mut left_impulse = vec![0.0_f32; length];
    let mut right_impulse = vec![0.0_f32; length - 2_000];
    for (n, v) in noise(600, 13).into_iter().enumerate() {
        left_impulse[n] = v;
        right_impulse[n] = -0.5 * v;
    }
    for (i, at) in [
        700,
        BLOCK * 7 + 3,
        TAIL_START - 1,
        TAIL_START,
        TAIL_START + 1,
    ]
    .into_iter()
    .chain((1..40).map(|k| TAIL_START + k * 300))
    .enumerate()
    {
        left_impulse[at] = 0.7 - 0.01 * i as f32;
        if at < right_impulse.len() {
            right_impulse[at] = 0.3 + 0.005 * i as f32;
        }
    }
    let mut values = defaults(&PARAMS);
    values[DRY] = 0.0;
    values[WET] = 1.0;
    let mut reverb = Convolution::new(48_000.0, &values, Some([&left_impulse, &right_impulse]));
    assert_eq!(reverb.parts(), TAIL_START / BLOCK + 4);
    let input_left = noise(length + 3 * TAIL_BLOCK, 3);
    let input_right = noise(length + 3 * TAIL_BLOCK, 5);
    let output: Vec<(f32, f32)> = input_left
        .iter()
        .zip(&input_right)
        .map(|(l, r)| reverb.process(*l, *r))
        .collect();
    let sparse = |impulse: &[f32], input: &[f32], n: usize| -> f32 {
        impulse
            .iter()
            .enumerate()
            .take(n + 1)
            .filter(|(_, h)| **h != 0.0)
            .map(|(k, h)| input[n - k] * h)
            .sum()
    };
    let mut worst = 0.0_f32;
    for (n, (left, right)) in output.iter().enumerate().skip(BLOCK) {
        worst = worst
            .max((left - sparse(&left_impulse, &input_left, n - BLOCK)).abs())
            .max((right - sparse(&right_impulse, &input_right, n - BLOCK)).abs());
    }
    assert!(worst < 1e-4, "largest difference {worst}");
    // After a reset the reverb starts again from silence.
    reverb.reset();
    let again: Vec<(f32, f32)> = input_left
        .iter()
        .zip(&input_right)
        .map(|(l, r)| reverb.process(*l, *r))
        .collect();
    assert_eq!(again, output);
}

#[test]
fn the_dry_signal_has_the_delay_of_the_wet_signal() {
    let mut values = defaults(&PARAMS);
    values[DRY] = 1.0;
    values[WET] = 0.0;
    let mut reverb = Convolution::new(48_000.0, &values, Some([&[1.0], &[1.0]]));
    let mut out = Vec::new();
    for n in 0..2 * BLOCK {
        out.push(reverb.process(if n == 0 { 1.0 } else { 0.0 }, 0.0).0);
    }
    assert_eq!(out.iter().position(|v| *v > 0.5), Some(BLOCK));
}

#[test]
fn the_pre_delay_moves_the_wet_signal() {
    let mut values = defaults(&PARAMS);
    values[DRY] = 0.0;
    values[WET] = 1.0;
    values[PRE_DELAY] = 10.0;
    let mut reverb = Convolution::new(48_000.0, &values, Some([&[1.0], &[1.0]]));
    let out: Vec<f32> = (0..3 * BLOCK)
        .map(|n| reverb.process(if n == 0 { 1.0 } else { 0.0 }, 0.0).0)
        .collect();
    assert_eq!(out.iter().position(|v| *v > 0.5), Some(BLOCK + 480));
}

/// The cost of the hall (the longest factory space) on one core. Run it
/// with `cargo test --release -p sounder-dsp convolution_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn convolution_cost() {
    let on = [
        (LOW_GAIN, -6.0),
        (HIGH_GAIN, -6.0),
        (LOW_CUT, 100.0),
        (HIGH_CUT, 8_000.0),
        (WIDTH, 0.5),
        (DUCKING, 0.5),
    ];
    let mut all_on = defaults(&PARAMS);
    on.into_iter()
        .for_each(|(index, value)| all_on[index] = value);
    let input = noise(48_000 * 10, 9);
    for (name, values, exchanges) in [
        ("hall", defaults(&PARAMS), false),
        ("hall, all on", all_on, false),
        ("hall, exchanges without a pause", defaults(&PARAMS), true),
    ] {
        let mut reverb = Convolution::new(48_000.0, &values, None);
        let kernel = Arc::new(Kernel::new(
            factory_impulse(2, 48_000.0).each_ref().map(Vec::as_slice),
            48_000.0,
        ));
        let mut fresh: Vec<Convolution> = (0..if exchanges { 40 } else { 0 })
            .map(|_| Convolution::with_kernel(48_000.0, &values, Arc::clone(&kernel)))
            .collect();
        let start = std::time::Instant::now();
        let mut sum = 0.0;
        for (n, v) in input.iter().enumerate() {
            if n % 12_000 == 0
                && let Some(fresh) = fresh.get_mut(n / 12_000)
            {
                reverb.take_from(fresh);
            }
            sum += reverb.process(*v, -*v).0;
        }
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{name}, {} parts: {:.2} % of one core, {:.1} µs for each block of {BLOCK} frames ({sum})",
            reverb.parts(),
            seconds / 10.0 * 100.0,
            seconds * 1e6 / (input.len() / BLOCK) as f64
        );
    }
}

#[test]
fn factory_spaces_decay_and_have_the_same_energy() {
    for space in 0..SPACES.len() {
        let [left, right] = factory_impulse(space, 48_000.0);
        for side in [&left, &right] {
            let energy: f32 = side.iter().map(|v| v * v).sum();
            assert!((energy - 0.5).abs() < 1e-3, "{space}: {energy}");
            let tenth = side.len() / 10;
            let head: f32 = side[..tenth].iter().map(|v| v * v).sum();
            let tail: f32 = side[side.len() - tenth..].iter().map(|v| v * v).sum();
            assert!(tail < head * 1e-3, "{space}: {head} {tail}");
        }
        assert_eq!(factory_impulse(space, 48_000.0)[0], left);
    }
}

/// The values of an old project (4) and all values at their defaults give the
/// same bits, also while the old values move and after a reset.
#[test]
fn the_new_values_at_their_defaults_change_no_bit() {
    let run = |values: &[f32]| {
        let mut reverb = Convolution::new(48_000.0, values, None);
        let (mut source, mut hash) = (Noise(0x1234_5678), Hash::new());
        for n in 0..48_000 * 3 {
            if n % 7_001 == 0 {
                let place = source.next() * 0.5 + 0.5;
                let index = 1 + n / 7_001 % 3;
                let value = if index == PRE_DELAY {
                    place * 250.0
                } else {
                    place
                };
                reverb.set_param(index, value);
            }
            if n == 48_000 * 2 {
                reverb.reset();
            }
            hash.add(reverb.process(source.next() * 0.5, source.next() * 0.5));
        }
        (hash.0, reverb.instance_key())
    };
    let old = [1.0, 20.0, 0.8, 0.4];
    let mut all = defaults(&PARAMS);
    all[..4].copy_from_slice(&old);
    assert_eq!(run(&old), run(&all));
}

/// The neutral shape gives the engine the samples of the source.
#[test]
fn the_neutral_impulse_is_the_source() {
    let [left, right] = factory_impulse(0, 48_000.0);
    let sides = [&left[..], &right[..]];
    let shape = Shape::new(&[1.0, 0.0, 1.0, 0.3]);
    assert!(shape.is_neutral());
    let (kernel, picture) = prepare(sides, &shape, 48_000.0);
    assert_eq!(kernel.key, Kernel::new(sides, 48_000.0).key);
    assert_eq!(picture.whole, picture.sound);
    let applied = shape.apply(sides, 48_000.0);
    assert_eq!([&*applied[0], &*applied[1]], sides);
}
