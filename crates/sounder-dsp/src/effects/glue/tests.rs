//! Tests of the glue compressor.

use super::*;
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn glue(changes: &[(usize, f32)]) -> Glue {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Glue::new(RATE, &params)
}

fn settle(device: &mut Glue, level: f32) -> f32 {
    let mut out = 0.0;
    for _ in 0..96_000 {
        out = device.process(level, level).0;
    }
    out
}

#[test]
fn ratio_two_halves_the_level_over_the_threshold() {
    // 10 dB over the threshold at 2:1 gives 5 dB of reduction.
    let mut device = glue(&[(THRESHOLD, -20.0), (RELEASE, 0.0)]);
    settle(&mut device, db_to_gain(-10.0));
    assert!(
        (device.gain_reduction() + 5.0).abs() < 0.1,
        "{}",
        device.gain_reduction()
    );
}

#[test]
fn range_limits_the_reduction() {
    let mut device = glue(&[(THRESHOLD, -40.0), (RATIO, 2.0), (RANGE, 3.0)]);
    settle(&mut device, 1.0);
    assert!((device.gain_reduction() + 3.0).abs() < 0.05);
}

#[test]
fn auto_release_is_slower_after_a_long_loud_part() {
    let mut short = glue(&[(THRESHOLD, -30.0)]);
    let mut long = glue(&[(THRESHOLD, -30.0)]);
    for _ in 0..480 {
        short.process(1.0, 1.0);
    }
    settle(&mut long, 1.0);
    for _ in 0..9_600 {
        short.process(0.0, 0.0);
        long.process(0.0, 0.0);
    }
    // 200 ms after the end the long part still holds more reduction.
    assert!(long.gain_reduction() < short.gain_reduction() - 1.0);
}

#[test]
fn soft_clip_keeps_the_output_below_one() {
    let mut device = glue(&[(MAKEUP, 20.0), (SOFT_CLIP, 1.0), (RANGE, 1.0)]);
    let out = settle(&mut device, 0.9);
    assert!(out <= 1.0 && out > 0.99, "{out}");
    assert_eq!(soft_clip(0.5), 0.5);
}

#[test]
fn sidechain_controls_the_gain() {
    let mut device = glue(&[(THRESHOLD, -30.0)]);
    for _ in 0..48_000 {
        device.set_sidechain(1.0, 1.0);
        device.process(0.01, 0.01);
    }
    assert!(device.gain_reduction() < -10.0);
}

/// An old project (8 values) and all neutral values give the same samples as
/// the formulas of format 39 and older, also while a panel shows the levels.
#[test]
fn neutral_values_keep_the_bits_of_the_old_glue_compressor() {
    let old_values = [-25.0, 1.0, 2.0, 6.0, 4.0, 12.0, 1.0, 0.8];
    let mut all_values = old_values.to_vec();
    all_values.extend(&defaults(&PARAMS)[KNEE..]);
    let time = |seconds| time_coefficient(seconds, RATE);
    let input = noise(48_000, 0.8);
    let (mut fast, mut slow) = (0.0, 0.0);
    let wanted: Vec<(f32, f32)> = (input.iter())
        .map(|&(left, right)| {
            let over = level_db(left.abs().max(right.abs())) + 25.0;
            let slope = 1.0 / 4.0 - 1.0;
            let target: f32 = if 2.0 * over <= -6.0 {
                0.0
            } else if 2.0 * over.abs() <= 6.0 {
                slope * (over + 6.0_f32 / 2.0).powi(2) / (2.0 * 6.0)
            } else {
                slope * over
            };
            let target = target.max(-12.0);
            fast = follow(fast, target, time(0.000_3), time(0.1));
            slow = follow(slow, target, time(0.3), time(1.2));
            let gain = db_to_gain(fast.min(slow) + 4.0);
            let wet = (soft_clip(left * gain), soft_clip(right * gain));
            mix((left, right), wet, 0.8)
        })
        .collect();
    for (values, traced) in [
        (&old_values[..], false),
        (&all_values, false),
        (&all_values, true),
    ] {
        let mut device = Glue::new(RATE, values);
        device.set_traced(traced);
        let mut got = input.clone();
        for part in got.chunks_mut(100) {
            device.process_frames(part);
        }
        assert!(got == wanted, "{} values, traced {traced}", values.len());
    }
}

#[test]
fn the_knee_is_wide_or_hard() {
    let at_threshold = |knee: f32| {
        let mut device = glue(&[(THRESHOLD, -20.0), (KNEE, knee), (RELEASE, 0.0)]);
        settle(&mut device, db_to_gain(-20.0));
        device.gain_reduction()
    };
    assert!(at_threshold(0.0).abs() < 1e-3);
    // An eighth of the knee width, times 1 - 1 / ratio.
    assert!((at_threshold(12.0) + 0.75).abs() < 0.01);
}

#[test]
fn the_side_chain_filter_and_the_rms_level_act_on_the_detector() {
    let reduction = |changes: &[(usize, f32)]| {
        let mut device = glue(&[&[(THRESHOLD, -20.0), (RATIO, 2.0)], changes].concat());
        device.process_frames(&mut sine(50.0, 0.9, 96_000));
        device.gain_reduction()
    };
    assert!(reduction(&[]) < -10.0);
    assert_eq!(reduction(&[(LOW_CUT, 500.0)]), 0.0);
    // The RMS level of a sine is 3 dB under its peak. The attack takes a part of the difference.
    let less = reduction(&[(DETECTOR, 1.0)]) - reduction(&[]);
    assert!(less > 1.0 && less < 3.5, "{less}");
}

#[test]
fn listen_ends_with_new_values_and_has_no_click() {
    let mut device = glue(&[(THRESHOLD, -30.0), (MAKEUP, 10.0)]);
    let input = sine(100.0, 0.5, 96_000);
    let mut frames = input.clone();
    device.process_frames(&mut frames[..48_000]);
    device.set_param(LISTEN, 1.0);
    device.process_frames(&mut frames[48_000..72_000]);
    // Without a cut the side-chain is the input.
    assert_eq!(frames[71_999], input[71_999]);
    device.set_params(&defaults(&PARAMS));
    device.set_param(MAKEUP, 10.0);
    device.process_frames(&mut frames[72_000..]);
    assert_ne!(frames[95_000], input[95_000]);
    assert!(clicks(&frames[40_000..]) < 5e-3);
}

/// The steps of the ratio handle.
#[test]
fn the_nearest_ratio_step_wins() {
    for (step, wanted) in RATIOS.into_iter().enumerate() {
        assert_eq!(ratio(step as f32), wanted);
        assert_eq!(ratio_step(wanted), step);
    }
    assert_eq!([1.0, 2.6, 5.0, 40.0].map(ratio_step), [0, 0, 1, 2]);
}
