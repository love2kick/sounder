use super::*;
use crate::analysis::{has_subnormal, magnitude, rms};
use crate::effects::old_moves::{compare, old_phaser};
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE_HZ: f32 = 48_000.0;

fn run(changes: &[(usize, f32)], hz: f32) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Phaser::new(RATE_HZ, &params);
    (0..48_000)
        .map(|n| {
            let x = 0.5 * (std::f32::consts::TAU * hz * n as f32 / RATE_HZ).sin();
            device.process(x, x).0
        })
        .collect()
}

#[test]
fn all_pass_chain_keeps_the_level() {
    let out = run(&[(MIX, 1.0), (FEEDBACK, 0.0)], 1_000.0);
    assert!((rms(&out[4_800..]) - 0.5 / 2.0_f32.sqrt()).abs() < 0.005);
    assert!(!has_subnormal(&out));
}

#[test]
fn flanger_comb_has_a_notch_at_half_the_center() {
    // A fixed 1 ms delay mixed 50 % with the dry signal cancels 500 Hz and keeps 1 kHz.
    let fixed = [
        (MODE, 1.0),
        (AMOUNT, 0.0),
        (FEEDBACK, 0.0),
        (CENTER, 1_000.0),
    ];
    let notch = magnitude(&run(&fixed, 500.0)[4_800..], 500.0, RATE_HZ);
    let peak = magnitude(&run(&fixed, 1_000.0)[4_800..], 1_000.0, RATE_HZ);
    assert!(notch < 0.01, "{notch}");
    assert!((peak - 0.5).abs() < 0.01, "{peak}");
}

#[test]
fn phaser_mix_makes_a_notch_that_moves() {
    let fixed = [
        (AMOUNT, 0.0),
        (FEEDBACK, 0.0),
        (CENTER, 1_000.0),
        (STAGES, 0.0),
    ];
    // Two stages give a 180° shift at the center: the 50 % mix cancels it.
    let notch = magnitude(&run(&fixed, 1_000.0)[4_800..], 1_000.0, RATE_HZ);
    assert!(notch < 0.01, "{notch}");
    let moving = [
        (AMOUNT, 1.0),
        (FEEDBACK, 0.0),
        (CENTER, 1_000.0),
        (STAGES, 0.0),
        (RATE, 2.0),
    ];
    assert!(magnitude(&run(&moving, 1_000.0)[4_800..], 1_000.0, RATE_HZ) > 0.05);
}

fn device(changes: &[(usize, f32)]) -> Phaser {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Phaser::new(RATE_HZ, &params)
}

/// With the default of the new value the samples are the ones of version 44. A device with
/// the mark of an old project also jumps as before.
#[test]
fn the_old_values_give_the_old_samples() {
    let new = |params: &[f32]| Phaser::new(RATE_HZ, params);
    compare(&PARAMS, OLD_COUNT, &[MODE, STAGES], |params| {
        [Box::new(new(params)), old_phaser(params)]
    });
    compare(&PARAMS, OLD_COUNT, &[], |params| {
        [Box::new(new(params).keep_jumps(true)), old_phaser(params)]
    });
    assert_eq!(PARAMS[..OLD_COUNT], OLD_PARAMS);
}

/// The curve of the pictures is the gain of the device, measured with sines. The LFO stands
/// at a frequency away from the center.
#[test]
fn the_response_is_the_one_of_the_sound() {
    for (mode, stages) in [(0.0, 0.0), (0.0, 1.0), (0.0, 4.0), (1.0, 0.0)] {
        for (feedback, mixed) in [(0.0, 0.5), (0.8, 0.5), (-0.7, 1.0), (0.5, 0.8)] {
            for amount in [0.0, 0.4] {
                let changes = [
                    (MODE, mode),
                    (STAGES, stages),
                    (FEEDBACK, feedback),
                    (MIX, mixed),
                    (AMOUNT, amount),
                    // The first half of a square: the LFO stands at 1.
                    (SHAPE, 4.0),
                    (RATE, 0.01),
                    (CENTER, 700.0),
                ];
                let values: Vec<f32> = {
                    let mut params = defaults(&PARAMS);
                    changes.iter().for_each(|(n, value)| params[*n] = *value);
                    params
                };
                let shape = Response::new(&values, RATE_HZ);
                for hz in [90.0, 370.0, 700.0, 1_310.0, 3_000.0, 9_000.0] {
                    let mut device = Phaser::new(RATE_HZ, &values);
                    device.set_traced(true);
                    let mut frames = sine(hz, 0.5, 24_000);
                    device.process_frames(&mut frames);
                    let left: Vec<f32> = frames[14_400..].iter().map(|f| f.0).collect();
                    let gain = magnitude(&left, hz, RATE_HZ) / 0.5;
                    let now = device.take_trace(0.5).unwrap().movement.cutoff[0];
                    assert!((now / 700.0 / (2.0 * amount).exp2() - 1.0).abs() < 1e-3);
                    let drawn = 10.0_f32.powf(shape.at(now).db(hz) / 20.0);
                    let limit = 0.01 + 0.01 * drawn;
                    assert!(
                        (gain - drawn).abs() < limit,
                        "{changes:?} {hz} Hz: {gain} {drawn}"
                    );
                }
            }
        }
    }
}

/// A new mode, number of stages or shape has no click, also in the fade of the change before
/// it. A device with the mark of an old project jumps.
#[test]
fn a_change_has_no_click() {
    let changes = [
        (STAGES, 4.0),
        (MODE, 1.0),
        (SHAPE, 4.0),
        (STAGES, 0.0),
        (MODE, 0.0),
        (STAGES, 3.0),
        (SHAPE, 5.0),
        (STAGES, 1.0),
        (SHAPE, 0.0),
    ];
    let loudest = |is_old: bool, every: usize| {
        let mut device = device(&[(MIX, 0.7), (RATE, 3.0)]).keep_jumps(is_old);
        let mut frames = sine(110.0, 0.4, 90_000);
        for (n, block) in frames.chunks_mut(every).enumerate() {
            if n >= 9_000 / every {
                let (index, value) = changes[n % changes.len()];
                device.set_param(index, value);
            }
            device.process_frames(block);
        }
        clicks(&frames[6_000..])
    };
    for every in [100, 2_900] {
        let click = loudest(false, every);
        assert!(click < 0.01, "{every}: {click}");
    }
    let click = loudest(true, 2_900);
    assert!(click > 0.05, "{click}");
}

/// Each shape with a fast LFO and the full feedback stays finite and small.
#[test]
fn each_shape_stays_stable() {
    for mode in [0.0, 1.0] {
        for shape in 0..LfoShape::NAMES.len() {
            let mut device = device(&[
                (MODE, mode),
                (SHAPE, shape as f32),
                (RATE, 10.0),
                (AMOUNT, 1.0),
                (FEEDBACK, 0.95),
                (STAGES, 4.0),
            ]);
            let mut frames = noise(96_000, 0.3);
            device.process_frames(&mut frames);
            let peak = frames.iter().fold(0.0_f32, |peak, f| peak.max(f.0.abs()));
            assert!(peak > 0.2 && peak < 8.0, "{mode} {shape}: {peak}");
        }
    }
}
