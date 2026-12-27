//! Tests of the time shaper with its old values.

use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;
/// The frames of a quarter note at 120 BPM.
const BEAT: usize = 24_000;

fn shaper(changes: &[(usize, f32)]) -> TimeShaper {
    let mut params = defaults(&PARAMS);
    params[SMOOTH] = 0.001;
    for (index, value) in changes {
        params[*index] = *value;
    }
    TimeShaper::new(RATE, &params)
}

fn pattern(name: &str) -> (usize, f32) {
    let step = PATTERNS.iter().position(|p| *p == name).unwrap();
    (PATTERN, step as f32)
}

fn at(beats: f64, tempo: f64) -> TransportInfo {
    TransportInfo {
        playing: true,
        tempo,
        beats,
        beats_per_frame: tempo / 60.0 / f64::from(RATE),
        ..TransportInfo::default()
    }
}

/// Run the device from the song start at 120 BPM in blocks of `block` frames.
fn run(device: &mut TimeShaper, input: &[f32], block: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(input.len());
    for (n, part) in input.chunks(block).enumerate() {
        device.set_transport(&at((n * block) as f64 / BEAT as f64, 120.0));
        out.extend(part.iter().map(|x| device.process(*x, -*x).0));
    }
    out
}

/// An input where each frame has its own number: the output tells the read position.
fn numbers(frames: usize) -> Vec<f32> {
    (0..frames).map(|n| n as f32).collect()
}

fn sine(hz: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| 0.5 * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
        .collect()
}

/// The largest step between two samples.
fn largest_step(signal: &[f32]) -> f32 {
    signal
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn off_gives_the_input() {
    let mut device = shaper(&[]);
    let input = numbers(5 * BEAT);
    assert_eq!(run(&mut device, &input, 256), input);
    // A stopped transport: the input passes in each pattern.
    let mut device = shaper(&[pattern("Stutter 1/16")]);
    assert!((0..1_000).all(|n| device.process(n as f32, 1.0) == (n as f32, 1.0)));
    assert!(device.display_value().is_nan());
}

#[test]
fn stutter_repeats_a_click_train_at_exact_frames() {
    let mut device = shaper(&[pattern("Stutter 1/16")]);
    // One click on each 1/16, each with its own level.
    let slice = BEAT / 4;
    let mut input = vec![0.0; 8 * BEAT];
    for n in 0..32 {
        input[n * slice] = (n + 1) as f32;
    }
    let out = run(&mut device, &input, 256);
    for (n, x) in out.iter().enumerate() {
        let expected = if n % slice == 0 {
            // Each quarter note plays its first click four times.
            (n / BEAT * 4 + 1) as f32
        } else {
            0.0
        };
        // The fade in front of a slice reads the audio before the first click.
        assert!((x - expected).abs() < 1e-6, "{n}: {x} {expected}");
    }
}

#[test]
fn patterns_read_at_their_positions() {
    let input = numbers(8 * BEAT);
    let beat = BEAT as f32;
    let mut half = shaper(&[pattern("Half-time")]);
    let out = run(&mut half, &input, 200);
    for n in [10_000, 50_000, 90_000, 4 * BEAT + 10_000] {
        let bar = (n / (4 * BEAT) * 4 * BEAT) as f32;
        assert!(
            (out[n] - (bar + (n as f32 - bar) / 2.0)).abs() < 0.02,
            "{n}"
        );
    }
    let mut reverse = shaper(&[pattern("Reverse 1/4")]);
    let out = run(&mut reverse, &input, 200);
    // The first quarter note has no past: the input plays.
    assert_eq!(out[60..BEAT - 60], input[60..BEAT - 60]);
    // Then each quarter note plays the one before it backwards.
    for n in [100, 12_000, 23_000] {
        assert!((out[BEAT + n] - (beat - n as f32)).abs() < 0.02, "{n}");
        assert!((out[5 * BEAT + n] - (5.0 * beat - n as f32)).abs() < 0.05);
    }
    let mut stop = shaper(&[pattern("Tape stop"), (LENGTH, 1.0)]);
    let out = run(&mut stop, &input, 200);
    // Two bars: after one bar the tape has half the speed and is a quarter of a bar late.
    assert!(
        (out[4 * BEAT] - 3.0 * beat).abs() < 0.05,
        "{}",
        out[4 * BEAT]
    );
    // The brake plays the first three quarters as they are.
    let mut brake = shaper(&[pattern("Brake")]);
    let out = run(&mut brake, &input, 200);
    assert_eq!(out[..3 * BEAT - 60], input[..3 * BEAT - 60]);
    assert!(out[3 * BEAT + 12_000] < input[3 * BEAT + 9_100]);
    // The scratch is back at the song position on each quarter note.
    let mut scratch = shaper(&[pattern("Scratch")]);
    let out = run(&mut scratch, &input, 200);
    assert!((out[2 * BEAT] - 2.0 * beat).abs() < 0.1);
    assert!((out[2 * BEAT + 12_000] - (2.5 - 0.75) * beat).abs() < 0.1);
}

#[test]
fn a_drawn_curve_reads_its_points_in_any_order() {
    // The default curve plays the first half of the bar two times.
    let mut device = shaper(&[pattern("Drawn")]);
    let input = numbers(8 * BEAT);
    let out = run(&mut device, &input, 256);
    assert_eq!(out[BEAT], input[BEAT]);
    assert_eq!(out[2 * BEAT], input[0]);
    assert_eq!(out[3 * BEAT + 100], input[BEAT + 100]);
    assert_eq!(out[6 * BEAT], input[4 * BEAT]);
    let drawn = [[0.0, 0.0], [0.5, 0.0], [0.5, 0.25], [1.0, 0.5]]
        .map(|[time, back]| CurvePoint::new(time, back, LineKind::Corners));
    let mut params = defaults(&PARAMS);
    for (index, value) in point_params(&TIME_CURVE, &drawn) {
        params[index] = value;
    }
    assert_eq!(points(&TIME_CURVE, &params), drawn);
    // The same points, given from the last to the first.
    for (n, p) in [drawn[3], drawn[0], drawn[1], drawn[2]].iter().enumerate() {
        params[FIRST_POINT + 2 * n] = p.time;
        params[FIRST_POINT + 2 * n + 1] = p.value;
    }
    assert_eq!(points(&TIME_CURVE, &params), drawn);
    params[PATTERN] = DRAWN as f32;
    assert_eq!(Curves::new(&params, 4.0).back(0.25), 0.0);
    assert!((Curves::new(&params, 4.0).back(0.75) - 0.375).abs() < 1e-5);
    assert_eq!(
        point_params(&TIME_CURVE, &[drawn[0]; 20]).len(),
        1 + 3 * MAX_POINTS
    );
}

#[test]
fn slices_stay_on_the_grid_over_tempo_changes() {
    // The tempo changes in each block of 256 frames: 90 to about 200 BPM.
    let mut device = shaper(&[pattern("Stutter 1/16")]);
    let (mut beats, mut positions) = (0.0, Vec::new());
    let mut out = Vec::new();
    for block in 0..700 {
        let info = at(beats, 90.0 + f64::from(block) * 0.16);
        device.set_transport(&info);
        for n in 0..256 {
            positions.push(beats + f64::from(n) * info.beats_per_frame);
            let number = (out.len()) as f32;
            out.push(device.process(number, 0.0).0);
        }
        beats += 256.0 * info.beats_per_frame;
    }
    let mut checked = 0;
    for (n, position) in positions.iter().enumerate().skip(1) {
        // The place in the slice, away from the fades.
        let place = position.rem_euclid(0.25);
        if !(0.0..0.2).contains(&place) || n % 97 != 0 {
            continue;
        }
        let target = position.floor() + place;
        let after = positions.partition_point(|p| *p <= target);
        let (a, b) = (positions[after - 1], positions[after]);
        let expected = (after - 1) as f64 + (target - a) / (b - a);
        assert!(
            (f64::from(out[n]) - expected).abs() < 0.6,
            "{n}: {} {expected}",
            out[n]
        );
        checked += 1;
    }
    assert!(checked > 1_000);
}

#[test]
fn a_new_time_signature_moves_the_bar_lines() {
    // One bar of 4/4, then 3/4 from quarter note 4 on.
    let mut device = shaper(&[pattern("Half-time")]);
    let mut out = Vec::new();
    for block in 0..11 * BEAT / 250 {
        let beats = (block * 250) as f64 / BEAT as f64;
        let mut info = at(beats, 120.0);
        if beats >= 4.0 {
            (info.numerator, info.bar_origin) = (3, 4.0);
        }
        device.set_transport(&info);
        for n in 0..250 {
            out.push(device.process((block * 250 + n) as f32, 0.0).0);
        }
    }
    for bar in [4, 7, 10] {
        let n = bar * BEAT + 1;
        assert!((out[n] - n as f32).abs() < 1.0, "bar at {bar}: {}", out[n]);
    }
    let expected = (4 * BEAT + BEAT) as f32;
    assert!((out[6 * BEAT] - expected).abs() < 0.05, "{}", out[6 * BEAT]);
}

#[test]
fn the_block_size_does_not_change_the_output() {
    let input = sine(330.0, 9 * BEAT);
    for (step, name) in PATTERNS.iter().enumerate() {
        let changes = [(PATTERN, step as f32), (GATE, 3.0)];
        let a = run(&mut shaper(&changes), &input, 256);
        let b = run(&mut shaper(&changes), &input, 441);
        let difference = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        assert!(difference < 1e-5, "{}: {difference}", name);
    }
}

#[test]
fn steps_of_the_curve_and_new_patterns_do_not_click() {
    // A sine of 107 Hz with a level of 0.5 moves at most 0.007 for each
    // frame. The patterns play up to 3.4 times faster, and the fades of
    // 3 ms add up to 0.01. A cut without a fade gives steps up to 1.
    let input = sine(107.0, 8 * BEAT);
    for (step, name) in PATTERNS.iter().enumerate() {
        let mut device = shaper(&[(PATTERN, step as f32), (SMOOTH, 0.003)]);
        let out = run(&mut device, &input, 256);
        assert!(
            largest_step(&out) < 0.035,
            "{}: {}",
            name,
            largest_step(&out)
        );
    }
    // A new pattern, length or curve every 7000 frames.
    for change in [0.0, 1.0] {
        let mut device = shaper(&[(SMOOTH, 0.003), (CHANGE, change)]);
        let mut out = Vec::new();
        for (n, part) in input.chunks(250).enumerate() {
            device.set_transport(&at((n * 250) as f64 / BEAT as f64, 120.0));
            if n % 28 == 0 {
                device.set_param(PATTERN, (n / 28 * 7 % PATTERNS.len()) as f32);
                device.set_param(LENGTH, (n / 28 % 2) as f32);
                device.set_param(FIRST_POINT + 5, (n % 9) as f32 / 9.0);
            }
            out.extend(part.iter().map(|x| device.process(*x, *x).0));
        }
        assert!(largest_step(&out) < 0.035, "{}", largest_step(&out));
    }
}

#[test]
fn a_change_waits_for_its_grid_line() {
    // The parameter changes 10 frames after the bar line (the automation
    // read) and in the middle of a 1/16.
    let first_difference = |frame: usize| {
        let input = numbers(8 * BEAT);
        let mut device = shaper(&[]);
        let mut out = Vec::new();
        for (n, x) in input.iter().enumerate() {
            if n % 250 == 0 {
                device.set_transport(&at(n as f64 / BEAT as f64, 120.0));
            }
            if n == frame {
                device.set_param(PATTERN, 4.0);
            }
            out.push(device.process(*x, 0.0).0);
        }
        (0..out.len()).find(|n| out[*n] != input[*n]).unwrap()
    };
    let line = first_difference(4 * BEAT);
    assert!((4 * BEAT + 60..4 * BEAT + 70).contains(&line), "{line}");
    // The same frame for each delay of the automation read.
    assert_eq!(first_difference(4 * BEAT + 10), line);
    assert_eq!(first_difference(4 * BEAT + 31), line);
    let later = first_difference(4 * BEAT + 3_000);
    assert!(
        (4 * BEAT + 6_060..4 * BEAT + 6_070).contains(&later),
        "{later}"
    );
}

#[test]
fn a_jump_is_clean_and_starts_new() {
    let input = sine(107.0, 6 * BEAT);
    let changes = [pattern("Half-time"), (SMOOTH, 0.003)];
    let mut device = shaper(&changes);
    let before = run(&mut device, &input[..3 * BEAT + 17], 256);
    // A loop back to the song start. The input goes on without a step.
    let mut fresh = shaper(&changes);
    let mut out = before.clone();
    let mut expected = Vec::new();
    for (n, part) in input[3 * BEAT + 17..].chunks(256).enumerate() {
        let info = at((n * 256) as f64 / BEAT as f64, 120.0);
        device.set_transport(&info);
        fresh.set_transport(&info);
        out.extend(part.iter().map(|x| device.process(*x, *x).0));
        expected.extend(part.iter().map(|x| fresh.process(*x, *x).0));
    }
    assert!(largest_step(&out) < 0.035, "{}", largest_step(&out));
    // After the fade nothing of the audio before the jump is left.
    assert_eq!(out[before.len() + 200..], expected[200..]);
    // A stop fades to the input.
    device.set_transport(&TransportInfo::default());
    let last = *out.last().unwrap();
    assert!((device.process(0.0, 0.0).0 - last).abs() < 0.5);
    for _ in 0..200 {
        device.process(0.0, 0.0);
    }
    assert_eq!(device.process(0.25, 0.5), (0.25, 0.5));
}

#[test]
fn the_lead_moves_the_grid_to_the_audio() {
    // A device before this one delays the audio by 100 frames.
    let mut device = shaper(&[pattern("Stutter 1/16")]);
    device.set_transport_lead(-100);
    let mut input = vec![0.0; 4 * BEAT];
    input[BEAT + 100] = 1.0;
    let out = run(&mut device, &input, 256);
    let clicks: Vec<usize> = (0..out.len()).filter(|n| out[*n].abs() > 0.5).collect();
    let slice = BEAT / 4;
    let first = BEAT + 100;
    assert_eq!(
        clicks,
        [first, first + slice, first + 2 * slice, first + 3 * slice]
    );
}

#[test]
fn the_gate_opens_at_full_level() {
    let mut device = shaper(&[(GATE, 3.0), (GATE_WIDTH, 0.5)]);
    let out = run(&mut device, &vec![1.0; 2 * BEAT], 256);
    let slice = BEAT / 4;
    for n in 0..8 {
        assert_eq!(out[n * slice], 1.0);
        assert_eq!(out[n * slice + slice / 2 - 2], 1.0);
        assert_eq!(out[n * slice + slice * 3 / 4], 0.0);
    }
    assert!(largest_step(&out) < 0.025);
    let level = |params: &[f32], x| Curves::new(params, 4.0).level(x);
    let mut params = defaults(&PARAMS);
    params[GATE] = 3.0;
    assert_eq!((level(&params, 0.01), level(&params, 0.05)), (1.0, 0.0));
    // A full width is no gate.
    params[GATE_WIDTH] = 1.0;
    assert_eq!(level(&params, 0.05), 1.0);
}

#[test]
fn a_stopped_tape_is_silent() {
    // A constant input: the stopped tape must not hold its level.
    let mut device = shaper(&[pattern("Tape stop")]);
    let out = run(&mut device, &vec![1.0; 4 * BEAT], 256);
    assert_eq!(out[BEAT], 1.0);
    assert!(out[4 * BEAT - 100] < 0.05);
}

#[test]
fn bars_longer_than_the_buffer_play_the_input() {
    // 20 BPM and bars of 32/4: the buffer has 24 s, the pattern needs more.
    let mut device = shaper(&[pattern("Drawn"), (FIRST_POINT + 1, 1.0), (POINT_COUNT, 1.0)]);
    let mut last = (0.0, 0.0);
    for block in 0..40_u32 {
        let mut info = at(f64::from(block) * 256.0 * 20.0 / 60.0 / 48_000.0, 20.0);
        info.numerator = 32;
        device.set_transport(&info);
        for _ in 0..256 {
            last = device.process(0.5, 0.25);
            assert_eq!(last, (0.5, 0.25));
        }
    }
    assert_eq!(last, (0.5, 0.25));
}
