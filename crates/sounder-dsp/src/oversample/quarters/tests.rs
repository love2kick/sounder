use std::f64::consts::PI;

use super::*;
use crate::oversample::{FrameDelay, LATENCY};

const RATE: f64 = 48_000.0;

fn sine(hz: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| (0.8 * (2.0 * PI * hz * n as f64 / RATE).sin()) as f32)
        .collect()
}

fn clip(x: f32) -> f32 {
    (4.0 * x).tanh()
}

/// Run `curve` in parts of `size` frames with the part `share` of the samples in between.
fn run(input: &[f32], size: usize, share: f32, curve: impl Fn(f32) -> f32) -> Vec<f32> {
    let (mut over, mut quarters) = (BlockOversampler2x::new(), Quarters::new());
    let taps = QuarterTaps::new();
    let mut out = input.to_vec();
    for part in out.chunks_mut(size) {
        let bend = |lists: [&mut [f32]; 4]| {
            let all = lists.into_iter().flatten();
            all.for_each(|x| *x = curve(*x));
        };
        over.process_4x((&mut quarters, &taps), part, |_| share, bend);
    }
    out
}

/// Four times the rate in the direct form: zero stuffing, all taps, the curve, all taps.
fn direct(input: &[f32]) -> Vec<f32> {
    let length = 4 * LATENCY + 1;
    let mut taps: Vec<f64> = (0..length)
        .map(|n| {
            let x = (n as f64 - 2.0 * LATENCY as f64) / 4.0;
            let sinc = if x == 0.0 {
                1.0
            } else {
                (PI * x).sin() / (PI * x)
            };
            let w = 2.0 * PI * n as f64 / (length - 1) as f64;
            sinc * (0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
        })
        .collect();
    let sum: f64 = taps.iter().sum();
    taps.iter_mut().for_each(|tap| *tap /= sum);
    let filter = |signal: &[f64], at: usize| -> f64 {
        let pairs = taps.iter().zip(signal[..=at].iter().rev());
        pairs.map(|(tap, x)| tap * x).sum()
    };
    let stuffed: Vec<f64> = (input.iter())
        .flat_map(|x| [4.0 * f64::from(*x), 0.0, 0.0, 0.0])
        .collect();
    let bent: Vec<f64> = (0..stuffed.len())
        .map(|n| f64::from(clip(filter(&stuffed, n) as f32)))
        .collect();
    (0..input.len())
        .map(|n| filter(&bent, 4 * n) as f32)
        .collect()
}

#[test]
fn the_two_sums_give_the_direct_filter_for_each_size_of_the_parts() {
    let input = sine(3_100.0, 1_000);
    let fast = run(&input, PART, SHARE, clip);
    for (n, (a, b)) in fast.iter().zip(direct(&input)).enumerate() {
        assert!((a - b).abs() < 2e-5, "{n}: {a} {b}");
    }
    for size in [1, 7, 31] {
        assert_eq!(run(&input, size, SHARE, clip), fast, "{size}");
    }
}

/// With no part of the samples in between the output is the one of two times the rate.
#[test]
fn without_the_samples_in_between_the_output_is_the_one_of_2x() {
    let input = sine(3_100.0, 1_000);
    let mut over = BlockOversampler2x::new();
    let mut out = input.clone();
    for part in out.chunks_mut(PART) {
        over.process(part, |a, b| {
            a.iter_mut().chain(b).for_each(|x| *x = clip(*x))
        });
    }
    assert_eq!(run(&input, PART, 0.0, clip), out);
}

/// A sound without a curve has the same level and the same delay with 2x and 4x: a
/// line between them is no comb filter, and a dry path fits to both.
#[test]
fn both_rates_have_the_same_delay_and_level() {
    for hz in [100.0, 5_000.0, 15_000.0, 20_000.0] {
        let input = sine(hz, 4_800);
        let [two, four] = [0.0, SHARE].map(|share| run(&input, PART, share, |x| x));
        for (a, b) in two.iter().zip(&four).skip(100) {
            assert!((a - b).abs() < 2e-3, "{hz} Hz: {a} {b}");
        }
        let mut dry = vec![0.0; input.len()];
        let mut delay = FrameDelay::new();
        for (x, y) in input.chunks(PART).zip(dry.chunks_mut(PART)) {
            delay.process(x, y);
        }
        let level = crate::analysis::rms(&four[100..]) / crate::analysis::rms(&dry[100..]);
        for (x, y) in dry.iter().zip(&four).skip(100) {
            assert!((x * level - y).abs() < 1e-3, "{hz} Hz: {x} {y}");
        }
    }
}

#[test]
fn a_reset_clears_the_samples_in_between() {
    let (mut over, mut quarters) = (BlockOversampler2x::new(), Quarters::new());
    let taps = QuarterTaps::new();
    over.process_4x((&mut quarters, &taps), &mut [1.0; PART], |_| SHARE, |_| {});
    assert!(!quarters.is_clear());
    quarters.reset();
    assert!(quarters.is_clear());
}
