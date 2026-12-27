//! The new values of the modulators, and what the window shows of them.

use super::*;

/// Give the output after each part of 32 frames.
fn reads(device: &mut dyn Device, count: usize, input: f32) -> Vec<f32> {
    (0..count)
        .map(|_| {
            device.process_frames(&mut [(input, input); 32]);
            device.modulation().unwrap()
        })
        .collect()
}

/// A drawing of a fixed shape gives the output of the shape. A point that moves changes it at once.
#[test]
fn a_drawn_lfo_plays_its_points() {
    use crate::lfo::LfoShape;
    for shape in [LfoShape::Triangle, LfoShape::SawDown, LfoShape::Square] {
        let step = LfoShape::ALL.iter().position(|s| *s == shape).unwrap() as f32;
        let mut fixed = LfoModulator::new(RATE, &[step, 2.0]);
        let mut drawn = LfoModulator::new(RATE, &[step, 2.0]);
        for (index, value) in lfo::DRAWING.draw(shape).unwrap() {
            drawn.set_param(index, value);
        }
        for (a, b) in std::iter::zip(reads(&mut fixed, 700, 0.0), reads(&mut drawn, 700, 0.0)) {
            assert!((a - b).abs() < 1e-3, "{shape:?}: {a} {b}");
        }
        for (index, value) in lfo::DRAWING.point_changes(&[[0.2, 0.75]]) {
            drawn.set_param(index, value);
        }
        assert_eq!(reads(&mut drawn, 1, 0.0), [0.5]);
    }
}

#[test]
fn soften_rounds_the_edges_for_each_size_of_a_part() {
    let mut params = defaults(&lfo::PARAMS);
    (params[lfo::SHAPE], params[lfo::RATE]) = (4.0, 5.0);
    params[lfo::SOFTEN] = 0.01;
    let mut one = LfoModulator::new(RATE, &params);
    let mut parts = one.clone();
    let all = outputs(&mut one, 20_000, 0.0);
    let mut end = 0;
    for part in [32, 9, 23, 100, 256, 1].into_iter().cycle().take(200) {
        parts.process_frames(&mut vec![(0.0, 0.0); part]);
        end += part;
        assert_eq!(parts.modulation().unwrap(), all[end - 1]);
    }
    // The edge at 4 800 frames: after 10 ms the output has gone 63 % of the way from 1 to -1.
    let part = (1.0 - all[4_800 + 480]) / 2.0;
    assert!((part - 0.632).abs() < 0.01, "{part}");
}

#[test]
fn the_floor_and_the_cuts_of_the_follower_take_sound_away() {
    for (input, floor, wanted) in [
        (0.5, 0.5, 0.0),
        (0.4, 0.5, 0.0),
        (0.75, 0.5, 0.5),
        (1.0, 0.5, 1.0),
    ] {
        let mut params = defaults(&follower::PARAMS);
        params[follower::FLOOR] = floor;
        let mut device = EnvelopeFollower::new(RATE, &params);
        let last = *reads(&mut device, 200, input).last().unwrap();
        assert!((last - wanted).abs() < 0.01, "{input}: {last}");
    }
    let tone = |hz: f32, cut: (usize, f32)| {
        let mut params = defaults(&follower::PARAMS);
        params[cut.0] = cut.1;
        let mut device = EnvelopeFollower::new(RATE, &params);
        for n in 0..48_000 {
            let x = (std::f32::consts::TAU * hz * n as f32 / RATE).sin();
            device.process(x, x);
        }
        device.modulation().unwrap()
    };
    assert!(tone(60.0, (follower::LOW_CUT, 1_000.0)) < 0.05);
    assert!(tone(8_000.0, (follower::HIGH_CUT, 300.0)) < 0.05);
    assert!(tone(8_000.0, (follower::LOW_CUT, 1_000.0)) > 0.9);
    assert!(tone(60.0, (follower::HIGH_CUT, 1_000.0)) > 0.9);
}

#[test]
fn the_pattern_has_32_steps_and_a_swing() {
    let mut params = defaults(&steps::PARAMS);
    for step in 0..steps::STEPS {
        params[steps::param_of(step)] = step as f32 / 100.0;
    }
    for (index, value) in [
        (steps::SYNC, 0.0),
        (steps::RATE, 10.0),
        (steps::LENGTH, 32.0),
    ] {
        params[index] = value;
    }
    let out = outputs(&mut StepModulator::new(RATE, &params), 48_000 * 4, 0.0);
    for step in 0..40 {
        assert_eq!(out[step * 4_800 + 100], (step % 32) as f32 / 100.0);
    }
    // Each second step comes half a step later, and ends in time.
    params[steps::SWING] = 0.5;
    let out = outputs(&mut StepModulator::new(RATE, &params), 48_000, 0.0);
    for (frame, step) in [
        (7_100, 0),
        (7_300, 1),
        (9_500, 1),
        (9_700, 2),
        (16_700, 2),
        (16_900, 3),
    ] {
        assert_eq!(out[frame], step as f32 / 100.0, "{frame}");
    }
    assert_eq!(steps::place(&params, 1.75), (1, 0.5));
    assert_eq!(steps::place(&params, 33.0).0, 0);
}

#[test]
fn the_random_values_have_a_range_and_a_chance() {
    let run = |changes: &[(usize, f32)]| {
        let mut params = defaults(&random::PARAMS);
        params[random::RATE] = 40.0;
        for (index, value) in changes {
            params[*index] = *value;
        }
        reads(&mut RandomModulator::new(RATE, &params), 15_000, 0.0)
    };
    let changes = |out: &[f32]| out.windows(2).filter(|w| w[0] != w[1]).count();
    let all = run(&[]);
    assert_eq!(changes(&all), 399);
    let half = changes(&run(&[(random::CHANCE, 0.5)]));
    assert!((150..250).contains(&half), "{half}");
    assert_eq!(changes(&run(&[(random::CHANCE, 0.0)])), 0);
    // A glide without a chance goes to its value and stays.
    let still = run(&[(random::CHANCE, 0.0), (random::SMOOTH, 1.0)]);
    assert_eq!(changes(&still[100..]), 0);
    let ranged = run(&[(random::LOW, 0.25), (random::HIGH, 0.5)]);
    assert!(ranged.iter().all(|v| (0.25..=0.5).contains(v)));
    for (a, b) in std::iter::zip(&all, &ranged) {
        assert!((0.25 + 0.25 * (0.5 + 0.5 * a) - b).abs() < 1e-6);
    }
}

/// The points for the window have the output and its place in the cycle, and only while a panel
/// shows them.
#[test]
fn the_trace_has_the_output_and_the_place() {
    let make = [
        Box::new(LfoModulator::new(RATE, &[2.0, 2.0])) as Box<dyn Device>,
        Box::new(StepModulator::new(RATE, &[0.0, 8.0, 4.0])),
        Box::new(RandomModulator::new(RATE, &[2.0])),
        Box::new(EnvelopeFollower::new(RATE, &[6.0])),
    ];
    for (n, mut device) in make.into_iter().enumerate() {
        assert_eq!(device.take_trace(0.1), None);
        device.set_traced(true);
        reads(&mut *device, 375, 0.25);
        let point = device.take_trace(0.25).unwrap();
        let now = device.modulation().unwrap();
        let output = point.modulator.unwrap();
        assert_eq!(point.seconds, 0.25);
        assert_eq!(output.high, now);
        if n < 3 {
            // A quarter of a second at 2 Hz, or two steps of four.
            assert!((point.movement.phase - 0.5).abs() < 1e-3, "{n}");
            assert_eq!((point.movement.lfo, output.low), ([now; 2], now));
        } else {
            assert!((output.input - 0.4988).abs() < 1e-3 && output.low < 0.05);
        }
        device.set_traced(false);
        assert_eq!(device.take_trace(0.1), None);
    }
}
