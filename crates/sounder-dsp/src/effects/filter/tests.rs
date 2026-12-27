use std::f32::consts::PI;

use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn gain(kind: f32, hz: f32) -> f32 {
    let mut values = defaults(&PARAMS);
    values[TYPE] = kind;
    values[CUTOFF] = 1_000.0;
    values[RESONANCE] = 0.0;
    let mut filter = FilterEffect::new(RATE, &values);
    let mut peak = 0.0_f32;
    for n in 0..48_000 {
        let input = (2.0 * PI * hz * n as f32 / RATE).sin();
        let (out, _) = filter.process(input, input);
        if n > 24_000 {
            peak = peak.max(out.abs());
        }
    }
    peak
}

#[test]
fn types_pass_their_band() {
    assert!(gain(0.0, 100.0) > 0.9 && gain(0.0, 10_000.0) < 0.05);
    assert!(gain(1.0, 100.0) < 0.05 && gain(1.0, 10_000.0) > 0.9);
    assert!(gain(2.0, 1_000.0) > gain(2.0, 100.0) * 5.0);
    assert!(gain(3.0, 1_000.0) < 0.05 && gain(3.0, 100.0) > 0.9);
}

#[test]
fn type_change_has_no_step() {
    let mut values = defaults(&PARAMS);
    values[CUTOFF] = 1_000.0;
    let mut filter = FilterEffect::new(RATE, &values);
    let input = |n: usize| (2.0 * PI * 200.0 * n as f32 / RATE).sin();
    let mut last = 0.0;
    for n in 0..4_800 {
        last = filter.process(input(n), input(n)).0;
    }
    // Low-pass to high-pass: at 200 Hz the output goes from nearly full to nearly 0.
    filter.set_param(TYPE, 1.0);
    let mut max_step = 0.0_f32;
    for n in 4_800..6_000 {
        let out = filter.process(input(n), input(n)).0;
        max_step = max_step.max((out - last).abs());
        last = out;
    }
    // A 200 Hz sine of amplitude 1 moves at most 2 * pi * 200 / 48000 = 0.026 for each frame.
    assert!(max_step < 0.05, "step: {max_step}");
}
