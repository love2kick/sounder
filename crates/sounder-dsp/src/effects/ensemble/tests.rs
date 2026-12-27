use std::f32::consts::TAU;

use super::*;
use crate::analysis::{has_subnormal, rms, zero_crossing_pitch};
use crate::effects::old_moves::{compare, old_ensemble};
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE_HZ: f32 = 48_000.0;

fn run(changes: &[(usize, f32)], frames: usize) -> Vec<(f32, f32)> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Ensemble::new(RATE_HZ, &params);
    (0..frames)
        .map(|n| {
            let x = 0.5 * (TAU * 440.0 * n as f32 / RATE_HZ).sin();
            device.process(x, x)
        })
        .collect()
}

#[test]
fn dry_mix_passes_the_input() {
    for (n, (l, _)) in run(&[(MIX, 0.0)], 1_000).into_iter().enumerate() {
        let x = 0.5 * (TAU * 440.0 * n as f32 / RATE_HZ).sin();
        assert_eq!(l, x);
    }
}

#[test]
fn modes_keep_the_level_and_make_stereo() {
    for mode in 0..2 {
        let out = run(&[(MODE, mode as f32), (MIX, 1.0), (FEEDBACK, 0.5)], 48_000);
        let left: Vec<f32> = out.iter().map(|f| f.0).collect();
        let right: Vec<f32> = out.iter().map(|f| f.1).collect();
        let level = rms(&left[4_800..]);
        assert!(level > 0.2 && level < 0.8, "mode {mode}: {level}");
        assert!(left != right, "mode {mode}");
        assert!(!has_subnormal(&left));
    }
}

#[test]
fn vibrato_moves_the_pitch_around_the_input_pitch() {
    let out = run(&[(MODE, 2.0), (AMOUNT, 1.0), (RATE, 1.0)], 48_000);
    let left: Vec<f32> = out.iter().map(|f| f.0).collect();
    // Over whole LFO cycles the mean pitch stays the input pitch.
    let mean = zero_crossing_pitch(&left[2_000..], RATE_HZ).unwrap();
    assert!((mean - 440.0).abs() < 2.0, "{mean}");
    let rising = zero_crossing_pitch(&left[0..4_000], RATE_HZ).unwrap();
    let falling = zero_crossing_pitch(&left[24_000..28_000], RATE_HZ).unwrap();
    assert!((rising - falling).abs() > 2.0, "{rising} {falling}");
}

/// Give the output of a device with `changes` for `input`.
fn play(changes: &[(usize, f32)], input: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    let mut device = Ensemble::new(RATE_HZ, &params);
    let mut frames = input.to_vec();
    device.process_frames(&mut frames);
    frames
}

/// With the defaults of the new values the samples are the ones of version 44. A device
/// with the mark of an old project also jumps between the modes as before.
#[test]
fn the_old_values_give_the_old_samples() {
    let new = |params: &[f32]| Ensemble::new(RATE_HZ, params);
    compare(&PARAMS, OLD_COUNT, &[MODE], |params| {
        [Box::new(new(params)), old_ensemble(params)]
    });
    compare(&PARAMS, OLD_COUNT, &[], |params| {
        [Box::new(new(params).keep_jumps(true)), old_ensemble(params)]
    });
    assert_eq!(PARAMS[..OLD_COUNT], OLD_PARAMS);
}

/// Without a movement all voices are one echo at the delay. More voices
/// get the gain of [`Voices::gain`], and the feedback does not.
#[test]
fn each_number_of_voices_has_its_gain() {
    let mut input = vec![(0.0, 0.0); 2_000];
    input[0] = (1.0, 1.0);
    let fixed = [(AMOUNT, 0.0), (MIX, 1.0), (DELAY, 0.01), (FEEDBACK, 0.5)];
    for count in 0..=MAX_VOICES {
        let voices = Voices::new(0.0, count as f32, 0.0);
        assert_eq!(voices.count(), if count == 0 { 2 } else { count });
        let out = play(&[&fixed[..], &[(VOICES, count as f32)]].concat(), &input);
        let gain = voices.gain();
        assert!((1.0..1.42).contains(&gain) && (count < 3) == (gain == 1.0));
        assert!((out[480].0 - gain).abs() < 1e-4, "{count}: {}", out[480].0);
        // The echo of the feedback comes one frame after the delay.
        assert!((out[961].0 - 0.5 * gain).abs() < 1e-4, "{count}");
    }
    // The vibrato has one voice.
    assert_eq!(Voices::new(VIBRATO, 8.0, 0.0).count(), 1);
}

/// More voices keep the loudness of noise within 4 dB of two voices, and the feedback at its
/// limit stays stable.
#[test]
fn more_voices_keep_the_loudness_and_stay_stable() {
    let input = noise(96_000, 0.3);
    let level = |changes: &[(usize, f32)]| -> f32 {
        let out = play(changes, &input);
        let left: Vec<f32> = out[48_000..].iter().map(|f| f.0).collect();
        rms(&left)
    };
    let all = |count: f32| [(MIX, 1.0), (AMOUNT, 1.0), (VOICES, count)];
    let two = level(&all(2.0));
    for count in 3..=MAX_VOICES {
        for mode in 0..2 {
            let mode = [(MODE, mode as f32)];
            let more = level(&[&all(count as f32)[..], &mode].concat());
            let db = 20.0 * (more / two).log10();
            assert!((-4.0..1.0).contains(&db), "{count}: {db}");
            let loud = level(&[&all(count as f32)[..], &mode, &[(FEEDBACK, 0.9)]].concat());
            assert!(loud < 1.5, "{count}: {loud}");
        }
    }
}

/// The delays between two calculations are near the exact ones: the window paints these.
#[test]
fn the_steps_of_the_delays_follow_the_lfo() {
    let changes = [
        (MODE, 1.0),
        (VOICES, 5.0),
        (RATE, 8.0),
        (AMOUNT, 1.0),
        (MIX, 1.0),
    ];
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[index] = value;
    }
    let mut device = Ensemble::new(RATE_HZ, &params);
    for _ in 0..10_000 {
        device.process(0.0, 0.0);
        let player = &device.voices.now;
        for side in 0..2 {
            for voice in 0..5 {
                let offset = side as f32 * player.voices.ahead(1.0);
                let lfo = (player.voices).lfo(device.phase, player.voices.place(offset, voice));
                let exact = (params[DELAY] + MAX_SWING_SECONDS * lfo) * RATE_HZ;
                let delay = player.delays_of(side)[voice];
                assert!((delay - exact).abs() < 0.3, "{delay} {exact}");
            }
        }
    }
}

/// A new mode, number of voices or shape has no click, also in the fade of the change before it.
/// A device with the mark of an old project jumps between the modes.
#[test]
fn a_change_has_no_click() {
    let changes = [
        (VOICES, 8.0),
        (SHAPE, 1.0),
        (MODE, 1.0),
        (VOICES, 3.0),
        (MODE, 2.0),
        (VOICES, 0.0),
        (MODE, 0.0),
        (SHAPE, 0.0),
    ];
    let loudest = |is_old: bool, every: usize| {
        let mut params = defaults(&PARAMS);
        params[MIX] = 1.0;
        let mut device = Ensemble::new(RATE_HZ, &params).keep_jumps(is_old);
        let mut frames = sine(150.0, 0.5, 60_000);
        for (n, block) in frames.chunks_mut(every).enumerate() {
            if n >= 12_000 / every {
                let (index, value) = changes[n % changes.len()];
                device.set_param(index, value);
            }
            device.process_frames(block);
        }
        clicks(&frames[9_000..])
    };
    for every in [100, 3_000] {
        let click = loudest(false, every);
        assert!(click < 0.004, "{every}: {click}");
    }
    let click = loudest(true, 3_000);
    assert!(click > 0.02, "{click}");
}

/// The spread moves the right side: 0 % gives the same sound on both sides.
#[test]
fn the_spread_moves_the_right_side() {
    let input = noise(20_000, 0.3);
    let input: Vec<_> = input.iter().map(|frame| (frame.0, frame.0)).collect();
    for voices in [0.0, 6.0] {
        let same = |spread: f32| {
            let out = play(&[(VOICES, voices), (SPREAD, spread)], &input);
            out.iter().all(|frame| frame.0 == frame.1)
        };
        assert!(same(0.0) && !same(1.0) && !same(3.0));
    }
}

/// The movement of the trace gives the delays that sound.
#[test]
fn the_trace_has_the_phases() {
    let mut device = Ensemble::new(RATE_HZ, &defaults(&PARAMS));
    assert!(device.take_trace(0.1).is_none());
    device.set_traced(true);
    device.process_frames(&mut sine(150.0, 0.5, 30_000));
    let point = device.take_trace(0.1).unwrap();
    assert!((point.level + 6.0).abs() < 0.1);
    assert!((point.movement.phase - 0.5).abs() < 1e-3);
    assert!((point.movement.fast_phase - 0.65).abs() < 1e-2);
}
