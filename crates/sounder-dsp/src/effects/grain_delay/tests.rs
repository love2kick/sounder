//! Tests of the grain delay.

use std::f32::consts::TAU;

use super::*;
use crate::analysis::{has_subnormal, rms, zero_crossing_pitch};
use crate::effects::testing::{clicks, noise, sine};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn device(changes: &[(usize, f32)]) -> GrainDelay {
    GrainDelay::new(RATE, &params(changes))
}

fn params(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    params
}

fn run(device: &mut GrainDelay, mut sound: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    device.process_frames(&mut sound);
    sound
}

fn left(frames: &[(f32, f32)]) -> Vec<f32> {
    frames.iter().map(|frame| frame.0).collect()
}

const WET: [(usize, f32); 3] = [(SPRAY, 0.0), (FEEDBACK, 0.0), (MIX, 1.0)];

#[test]
fn signal_comes_out_after_the_delay_time() {
    for grains in [0.0, 1.0, 2.0] {
        let mut d = device(&[&WET[..], &[(TIME, 0.1), (GRAINS, grains)]].concat());
        let mut sound = vec![(0.5, 0.5); 2_400];
        sound.resize(9_600, (0.0, 0.0));
        let out = left(&run(&mut d, sound));
        assert!(rms(&out[..4_000]) < 1e-6, "nothing before the delay time");
        assert!(rms(&out[5_000..7_000]) > 0.3);
    }
}

#[test]
fn pitch_up_an_octave_doubles_the_frequency() {
    let mut d = device(&[&WET[..], &[(PITCH, 12.0)]].concat());
    let out = left(&run(&mut d, sine(220.0, 0.5, 48_000)));
    let pitch = zero_crossing_pitch(&out[24_000..], RATE).unwrap();
    assert!((pitch - 440.0).abs() < 25.0, "{pitch}");
    assert!(!has_subnormal(&out));
}

#[test]
fn synced_time_follows_the_tempo() {
    let mut d = device(&[(SYNC, 4.0)]);
    d.set_tempo(60.0);
    assert!((d.start_frames() - RATE).abs() < RATE * 0.011);
}

/// More grains without a random part give the same sound. Their level is a little higher,
/// for grains with their own places.
#[test]
fn the_number_of_grains_keeps_the_level() {
    for (step, count) in VOICES.into_iter().enumerate() {
        let gain = (count as f32 / 2.0).powf(0.25);
        let changes = [&WET[..], &[(GRAINS, step as f32), (TIME, 0.05)]].concat();
        let out = left(&run(&mut device(&changes), sine(200.0, 0.5, 48_000)));
        let level = rms(&out[24_000..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2);
        assert!((level / gain - 1.0).abs() < 0.01, "{count}: {level}");
        // With the spray they add up like noise.
        let changes = [&changes[..], &[(SPRAY, 0.2)]].concat();
        let out = left(&run(&mut device(&changes), noise(96_000, 0.5)));
        let level = rms(&out[24_000..]) / rms(&left(&noise(96_000, 0.5)));
        assert!((0.5..1.1).contains(&level), "{count}: {level}");
    }
}

/// The trace has the grains that play, with their delays, pitches, directions and pans.
#[test]
fn the_trace_has_the_grains_that_play() {
    let mut d = device(&[
        (TIME, 0.2),
        (SPRAY, 0.1),
        (FREQUENCY, 10.0),
        (PITCH, 7.0),
        (GRAINS, 2.0),
        (RANDOM_PITCH, 5.0),
        (REVERSE, 0.5),
        (SPREAD, 0.6),
    ]);
    assert!(d.take_trace(0.1).is_none());
    d.set_traced(true);
    let mut seen = Vec::new();
    for _ in 0..400 {
        run(&mut d, noise(512, 0.5));
        let point = d.take_trace(512.0 / RATE).unwrap();
        assert!(point.level > -60.0 || seen.len() < 200, "{}", point.level);
        let grains: Vec<Grain> = point.grains().into_iter().flatten().collect();
        assert_eq!(grains.len(), 8);
        seen.extend(grains);
    }
    let all = |is: &dyn Fn(&Grain) -> bool| seen.iter().all(is);
    let any = |is: &dyn Fn(&Grain) -> bool| seen.iter().any(is);
    assert!(all(&|g| (0.2..=0.3).contains(&g.delay) && g.length == 0.1));
    assert!(any(&|g| g.delay < 0.21) && any(&|g| g.delay > 0.29));
    assert!(all(&|g| (1.99..=12.01).contains(&g.semitones())));
    assert!(any(&|g| g.semitones() < 3.0) && any(&|g| g.semitones() > 11.0));
    assert!(all(&|g| g.pan.abs() <= 0.6 && (0.0..=1.0).contains(&g.age)));
    assert!(any(&|g| g.pan < -0.5) && any(&|g| g.pan > 0.5));
    let back = seen.iter().filter(|g| g.is_reversed()).count() as f32 / seen.len() as f32;
    assert!((0.4..0.6).contains(&back), "{back}");
}

/// The grains of the trace make the sound: a sum of them from the input is the output.
#[test]
fn the_grains_of_the_trace_are_the_sound() {
    let mut d = device(&[
        (TIME, 0.05),
        (SPRAY, 0.05),
        (FEEDBACK, 0.0),
        (MIX, 1.0),
        (GRAINS, 1.0),
        (RANDOM_PITCH, 7.0),
        (REVERSE, 0.5),
        (SPREAD, 1.0),
    ]);
    d.set_traced(true);
    let input = |n: f32| 0.5 * (TAU * 100.0 * n / RATE).sin();
    for n in 0..30_000 {
        let grains = d.take_trace(0.0).unwrap().grains();
        let x = input(n as f32);
        let out = d.process(x, x);
        if n < 24_000 || n % 97 != 0 {
            continue;
        }
        let (mut wanted, mut sum) = ((0.0, 0.0), 0.0);
        for grain in grains.into_iter().flatten() {
            let position = grain.age * grain.length * RATE;
            let delay = grain.delay * RATE - (grain.speed - 1.0) * position;
            let (l, r) = constant_power_pan(grain.pan);
            let level = grain.level();
            let sample = input(n as f32 - delay) * level;
            wanted = (wanted.0 + sample * l, wanted.1 + sample * r);
            sum += level;
        }
        // The age is exact to a frame, and a grain can move by some frames in it.
        let gain = loudness(sum) / sum;
        let wanted = (wanted.0 * gain, wanted.1 * gain);
        let far = (out.0 - wanted.0).abs().max((out.1 - wanted.1).abs());
        assert!(far < 0.03, "{n}: {out:?}, not {wanted:?}");
    }
}

/// A backward grain plays a rising sweep as a falling one.
#[test]
fn a_reversed_grain_plays_backward() {
    let sweep: Vec<(f32, f32)> = (0..96_000)
        .map(|n| n as f32 / RATE)
        .map(|t| 0.5 * (TAU * (200.0 * t + 400.0 * t * t)).sin())
        .map(|x| (x, x))
        .collect();
    let falls = |reverse: f32| {
        let changes = [(TIME, 0.4), (FREQUENCY, 2.0), (REVERSE, reverse)];
        let mut d = device(&[&WET[..], &changes].concat());
        let out = left(&run(&mut d, sweep.clone()));
        // Grain 0 is alone around its middle, here at 1.75 s.
        let pitch = |from: usize| zero_crossing_pitch(&out[from..from + 2_400], RATE).unwrap();
        pitch(81_600) > pitch(84_000)
    };
    assert!(!falls(0.0) && falls(1.0));
}

/// Two devices with the same values give the same bytes, in each block size.
#[test]
fn the_random_values_are_the_same_each_time() {
    let changes = [
        (SPRAY, 0.2),
        (GRAINS, 2.0),
        (RANDOM_PITCH, 12.0),
        (REVERSE, 0.4),
        (SPREAD, 1.0),
    ];
    let render = |size: usize| {
        let mut d = device(&changes);
        let mut sound = noise(96_000, 0.5);
        sound.chunks_mut(size).for_each(|b| d.process_frames(b));
        sound
    };
    assert_eq!(render(256), render(1_000));
}

/// A new number of grains comes in one cycle, in both directions.
#[test]
fn a_new_number_of_grains_starts_and_ends_the_voices() {
    let mut d = device(&[]);
    let cycle = (RATE / d.ramps.get(FREQUENCY)) as usize + 2;
    for step in [2.0, 0.0, 1.0, 2.0, 1.0, 0.0] {
        d.set_param(GRAINS, step);
        run(&mut d, noise(cycle, 0.5));
        let count = d.voices.iter().flatten().count();
        assert_eq!((count, d.used), (voices(step), voices(step)));
    }
}

/// A change of a value during a low sine has no click.
#[test]
fn a_change_has_no_click() {
    let sound = || sine(60.0, 0.5, 48_000);
    let start = [(FEEDBACK, 0.5), (TIME, 0.12), (SPRAY, 0.0)];
    let still = clicks(&run(&mut device(&start), sound()));
    for (index, values) in [
        (TIME, [0.4, 0.05]),
        (SYNC, [4.0, 1.0]),
        (GRAINS, [2.0, 0.0]),
        (GRAINS, [1.0, 2.0]),
        (REVERSE, [1.0, 0.0]),
        (SPREAD, [1.0, 0.0]),
        (SPRAY, [0.2, 0.0]),
        (FREQUENCY, [60.0, 5.0]),
        (RANDOM_PITCH, [12.0, 0.0]),
    ] {
        let mut d = device(&start);
        let mut out = Vec::new();
        for (n, block) in sound().chunks(480).enumerate() {
            if n % 7 == 3 {
                d.set_param(index, values[n / 7 % 2]);
            }
            out.extend(run(&mut d, block.to_vec()));
        }
        // The edges of short grains are a little brighter than the sine.
        let level = clicks(&out);
        assert!(level < still + 2e-3, "{index}: {level}, still {still}");
    }
}

/// The loop does not get louder at the highest feedback with all grains.
#[test]
fn the_highest_feedback_is_stable() {
    for (pitch, spread) in [(0.0, 0.0), (0.0, 1.0), (12.0, 1.0), (-24.0, 1.0)] {
        for grains in [0.0, 2.0] {
            let mut d = device(&[
                (FEEDBACK, 0.95),
                (TIME, 0.01),
                (GRAINS, grains),
                (PITCH, pitch),
                (SPREAD, spread),
                (REVERSE, spread / 2.0),
                (MIX, 1.0),
            ]);
            let loud = run(&mut d, noise(96_000, 1.0));
            let peak = loud.iter().fold(0.0_f32, |p, f| p.max(f.0.abs()));
            assert!(peak < 30.0, "{peak}");
            let mut last = f32::MAX;
            for _ in 0..4 {
                let level = rms(&left(&run(&mut d, vec![(0.0, 0.0); 96_000])));
                assert!(level < 0.5 * last, "{pitch} {grains}: {level} {last}");
                last = level.max(1e-6);
            }
        }
    }
}

/// The grains start one by one, so no block has the work of many of them.
#[test]
fn two_grains_never_start_in_one_frame() {
    let mut d = device(&[(GRAINS, 2.0), (FREQUENCY, 100.0)]);
    for _ in 0..48_000 {
        let before = d.voices.map(|voice| voice.map(|v| v.position));
        d.process(0.1, 0.1);
        let starts = (d.voices.iter().zip(before))
            .filter(|(voice, old)| voice.is_some_and(|v| v.position == 0.0) && *old != Some(0.0));
        assert!(starts.count() <= 1);
    }
}

/// The fields of the picture are where a short sound comes out.
#[test]
fn the_picture_has_the_repeats_of_the_sound() {
    let changes = [
        (TIME, 0.2),
        (SPRAY, 0.0),
        (FEEDBACK, 0.5),
        (MIX, 0.8),
        (GRAINS, 1.0),
    ];
    let response = Response::new(&params(&changes), 120.0);
    let mut d = device(&changes);
    let mut sound = sine(400.0, 0.5, 2_400);
    let level = rms(&left(&sound));
    sound.resize(48_000, (0.0, 0.0));
    let out = left(&run(&mut d, sound));
    let repeats: Vec<Repeat> = response.repeats().collect();
    assert_eq!(repeats.len(), 10);
    for repeat in &repeats[..4] {
        let from = (repeat.seconds.0 * RATE) as usize;
        let gain = rms(&out[from..from + 2_400]) / level;
        assert!((gain / repeat.gain - 1.0).abs() < 0.02, "{repeat:?} {gain}");
        assert!(rms(&out[from - 4_800..from - 100]) < 1e-4);
    }
    // Each turn adds the pitch, the spray and the random pitch again.
    let changes = [(SYNC, 4.0), (SPRAY, 0.1), (PITCH, 5.0), (RANDOM_PITCH, 2.0)];
    let response = Response::new(&params(&changes), 60.0);
    let second = response.repeats().nth(1).unwrap();
    assert_eq!(second.seconds, (2.0, 2.2));
    assert_eq!((second.semitones, second.scatter), (10.0, 4.0));
    assert_eq!(response.length(), 0.05);
}
