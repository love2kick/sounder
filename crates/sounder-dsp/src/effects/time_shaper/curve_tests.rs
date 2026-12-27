//! Tests of the drawn curves of the time shaper: the lines, the repeats, the volume and the
//! patterns as points.

use super::*;
use crate::effects::testing::{sine, step};
use crate::param::defaults;

const RATE: f32 = 48_000.0;
/// The frames of a quarter note at 120 BPM.
const BEAT: usize = 24_000;

fn info(beats: f64) -> TransportInfo {
    TransportInfo {
        playing: true,
        tempo: 120.0,
        beats,
        beats_per_frame: 1.0 / BEAT as f64,
        ..TransportInfo::default()
    }
}

fn with(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    params
}

/// Give the values of a drawn curve.
fn drawn(of: &CurveParams, points: &[(f32, f32, LineKind)], repeats: usize) -> Vec<(usize, f32)> {
    let points: Vec<CurvePoint> = (points.iter())
        .map(|(time, value, line)| CurvePoint::new(*time, *value, *line))
        .collect();
    let switch = if *of == TIME_CURVE {
        (PATTERN, DRAWN as f32)
    } else {
        (VOLUME_ON, 1.0)
    };
    let mut changes = point_params(of, &points);
    changes.extend([switch, (of.repeats, repeats as f32)]);
    changes
}

/// Play frames in blocks from the song start. `change` can change the device before each block.
fn play(
    device: &mut TimeShaper,
    frames: &mut [(f32, f32)],
    mut change: impl FnMut(&mut TimeShaper, usize),
) {
    for (n, block) in frames.chunks_mut(256).enumerate() {
        change(device, n);
        device.set_transport(&info((n * 256) as f64 / BEAT as f64));
        device.process_frames(block);
    }
}

use LineKind::{Corners, Smooth, Steps};

/// A curve with all three lines: the output reads where the picture shows it.
#[test]
fn the_sound_reads_where_the_picture_shows_it() {
    let points = [
        (0.0, 0.0, Corners),
        (0.25, 0.1, Smooth),
        (0.4, 0.2, Smooth),
        (0.6, 0.35, Steps),
        (0.75, 0.05, Steps),
        (0.9, 0.2, Corners),
    ];
    for repeats in [0, 1, 3] {
        let params = with(&drawn(&TIME_CURVE, &points, repeats));
        let curves = Curves::new(&params, 4.0);
        let mut device = TimeShaper::new(RATE, &params);
        // Each frame has its number.
        let mut frames: Vec<_> = (0..8 * BEAT).map(|n| (n as f32, 0.0)).collect();
        play(&mut device, &mut frames, |_, _| {});
        let mut checked = 0;
        for n in (4 * BEAT..8 * BEAT).step_by(97) {
            let x = (n - 4 * BEAT) as f32 / (4 * BEAT) as f32;
            // Away from the end of a line, where the sound fades to the next line, and from a
            // stopped tape.
            let count = REPEATS[repeats] as f32;
            let place = (x * count).fract();
            let ends = points.iter().map(|point| point.0).chain([1.0]);
            let fades = ends
                .map(|end| (end - place) / count)
                .any(|far| (0.0..0.002).contains(&far));
            let near = [-0.002, 0.0, 0.002].map(|far| curves.back((x + far).clamp(0.0, 0.9999)));
            let speed = 1.0 - (near[2] - near[0]) / 0.004;
            if fades || (near[2] - near[0]).abs() > 0.03 || speed.abs() < 0.1 {
                continue;
            }
            let wanted = n as f32 - near[1] * (4 * BEAT) as f32;
            assert!(
                (frames[n].0 - wanted).abs() < 2.0,
                "{x}: {} {wanted}",
                frames[n].0
            );
            checked += 1;
        }
        assert!(checked > 700, "{checked}");
    }
}

/// A smooth line goes through its points and never over them, and it has no corner between two
/// smooth parts.
#[test]
fn a_smooth_line_has_no_overshoot_and_no_corner() {
    let mut noise = crate::effects::testing::Noise(3);
    for _ in 0..50 {
        let mut value = || noise.next() * 0.5 + 0.5;
        let points: Vec<_> = (0..6).map(|n| (n as f32 / 5.0, value(), Smooth)).collect();
        let curves = Curves::new(&with(&drawn(&TIME_CURVE, &points, 0)), 4.0);
        for pair in points.windows(2) {
            let ((from, a, _), (to, b, _)) = (pair[0], pair[1]);
            assert!((curves.back(from) - a).abs() < 1e-4);
            for n in 0..50 {
                let y = curves.back(from + (to - from) * n as f32 / 50.0);
                assert!(y >= a.min(b) - 1e-4 && y <= a.max(b) + 1e-4);
            }
            if to < 1.0 {
                let slope = |x: f32| (curves.back(x + 1e-3) - curves.back(x)) / 1e-3;
                let (left, right) = (slope(to - 1.1e-3), slope(to + 1e-4));
                assert!((left - right).abs() < 0.35, "{left} {right}");
            }
        }
    }
}

/// Each pattern as points has the curve of the pattern.
#[test]
fn a_pattern_becomes_a_drawn_curve() {
    for (pattern, name) in PATTERNS.iter().enumerate().take(DRAWN) {
        for (length, bar) in [(0.0, 4.0), (1.0, 4.0), (0.0, 3.0), (1.0, 3.0)] {
            let params = with(&[(PATTERN, pattern as f32), (LENGTH, length)]);
            let points = pattern_points(&params, bar);
            let (repeats, points) = points.unwrap_or_else(|| panic!("{name} {length} {bar}"));
            let mut own = params.clone();
            for (index, value) in point_params(&TIME_CURVE, &points) {
                own[index] = value;
            }
            (own[PATTERN], own[REPEAT]) = (DRAWN as f32, repeats as f32);
            let (a, b) = (Curves::new(&params, bar), Curves::new(&own, bar));
            // The scratch is a sine: its points are near it.
            let most = if pattern == 9 { 2e-3 } else { 1e-5 };
            for n in 0..997 {
                let x = n as f32 / 997.0;
                let (a, b) = (a.back(x), b.back(x));
                assert!((a - b).abs() < most, "{} {x}: {a} {b}", name);
            }
        }
    }
    // Three and a half beats have no whole number of reverse beats, and too many slices of 1/32.
    for (pattern, is_there) in [(4.0, false), (6.0, true), (7.0, true), (8.0, false)] {
        let points = pattern_points(&with(&[(PATTERN, pattern)]), 3.5);
        assert_eq!(points.is_some(), is_there, "{pattern}");
    }
    assert!(pattern_points(&with(&[(PATTERN, 1.0)]), 3.5).is_some());
    assert_eq!(pattern_points(&with(&[(PATTERN, DRAWN as f32)]), 4.0), None);
}

/// The volume curve gives its level, and its jumps do not click.
#[test]
fn the_volume_curve_shapes_the_level() {
    let params = with(&[(VOLUME_ON, 1.0)]);
    let curves = Curves::new(&params, 4.0);
    let mut device = TimeShaper::new(RATE, &params);
    let mut frames = vec![(1.0, 1.0); 8 * BEAT];
    play(&mut device, &mut frames, |_, _| {});
    for n in (0..8 * BEAT).step_by(501).filter(|n| n % BEAT > 1_000) {
        let wanted = curves.level((n % (4 * BEAT)) as f32 / (4 * BEAT) as f32);
        assert!(
            (frames[n].0 - wanted).abs() < 0.01,
            "{n}: {} {wanted}",
            frames[n].0
        );
    }
    // Low at each beat, full in the middle of it.
    assert!(frames[5 * BEAT + 300].0 < 0.05 && frames[5 * BEAT + BEAT / 2].0 > 0.97);
    // A jump of the curve takes some milliseconds.
    assert!(step(&frames[100..]) < 0.025, "{}", step(&frames[100..]));
    // The gate and the curve work together.
    let both = with(&[(VOLUME_ON, 1.0), (GATE, 3.0)]);
    assert_eq!(Curves::new(&both, 4.0).level(0.05), 0.0);
}

/// A person moves points, lines and switches while a low sine plays.
#[test]
fn a_change_of_a_curve_does_not_click() {
    let points = [(0.0, 0.0, Corners), (0.5, 0.2, Smooth), (1.0, 0.1, Steps)];
    let mut params = drawn(&TIME_CURVE, &points, 0);
    params.extend([(VOLUME_ON, 1.0), (CHANGE, 0.0)]);
    // One smooth level curve without jumps: only the changes could click.
    params.extend(drawn(
        &VOLUME_CURVE,
        &[(0.0, 0.5, Smooth), (0.5, 1.0, Smooth), (1.0, 0.5, Smooth)],
        1,
    ));
    let mut device = TimeShaper::new(RATE, &with(&params));
    let mut frames = sine(100.0, 0.5, 12 * BEAT);
    let moves = [
        (TIME_CURVE.value(1), 0.1),
        (TIME_CURVE.line(1), 2.0),
        (VOLUME_CURVE.value(1), 0.2),
        (VOLUME_CURVE.line(0), 2.0),
        (TIME_CURVE.time(1), 0.3),
        (VOLUME_ON, 0.0),
        (REPEAT, 1.0),
        (VOLUME_ON, 1.0),
        (VOLUME_CURVE.repeats, 4.0),
        (TIME_CURVE.count, 1.0),
        (VOLUME_CURVE.count, 0.0),
        (VOLUME_CURVE.count, 3.0),
    ];
    let mut moves = moves.iter().cycle();
    play(&mut device, &mut frames, |device, n| {
        if n % 7 == 6 {
            let (index, value) = moves.next().unwrap();
            device.set_param(*index, *value);
        }
    });
    // The sine alone moves 0.0065 for each frame, and it plays up to four times faster.
    let largest = step(&frames);
    assert!(largest < 0.04, "{largest}");
}

/// The trace has the place, the read position and the level.
#[test]
fn the_trace_tells_the_read_position() {
    let mut device = TimeShaper::new(RATE, &with(&[(PATTERN, 3.0)]));
    let mut frames = vec![(0.5, 0.5); 5 * BEAT];
    play(&mut device, &mut frames, |_, _| {});
    assert!(device.take_trace(0.1).is_none());
    device.set_traced(true);
    let mut frames = vec![(0.5, 0.5); BEAT];
    device.set_transport(&info(5.0));
    device.process_frames(&mut frames);
    let point = device.take_trace(0.5).unwrap();
    let Playback::Read(head) = point.playback else {
        panic!("{point:?}");
    };
    assert!((head.place - 0.5).abs() < 1e-3 && (head.back - 0.25).abs() < 1e-3);
    assert!((point.level + 6.0).abs() < 0.1);
    device.set_transport(&TransportInfo::default());
    assert_eq!(device.take_trace(0.1).unwrap().playback, Playback::Input);
}

/// Each parameter of a curve belongs to its point.
#[test]
fn the_parameters_know_their_points() {
    for curve in [TIME_CURVE, VOLUME_CURVE] {
        for n in 0..MAX_POINTS {
            for index in [curve.time(n), curve.value(n), curve.line(n)] {
                assert_eq!(curve.point_of(index), Some(n));
            }
            let name = PARAMS[curve.line(n)].name;
            assert!(name.contains(&format!("oint {} line", n + 1)), "{name}");
            assert!(PARAMS[curve.time(n)].name.ends_with("time"));
        }
        assert_eq!(curve.point_of(curve.count), None);
        assert_eq!(curve.point_of(curve.repeats), None);
    }
    assert_eq!(PARAMS[VOLUME_CURVE.count].name, "Volume points");
}
