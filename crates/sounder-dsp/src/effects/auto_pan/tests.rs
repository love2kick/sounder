use super::*;
use crate::effects::drawn_shape::LineKind;
use crate::effects::old_moves::{compare, old_auto_pan};
use crate::effects::testing::{clicks, sine};
use crate::param::defaults;

const RATE_HZ: f32 = 48_000.0;

fn pan(changes: &[(usize, f32)]) -> AutoPan {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    AutoPan::new(RATE_HZ, &params)
}

#[test]
fn sides_move_in_opposite_directions_at_180_degrees() {
    let mut device = pan(&[]);
    for _ in 0..48_000 {
        let (l, r) = device.process(1.0, 1.0);
        // A sine at 180°: the two gains add up to 1 + (1 - amount) = 1.
        assert!((l + r - 1.0).abs() < 1e-4, "{l} {r}");
    }
}

#[test]
fn zero_amount_changes_nothing() {
    let mut device = pan(&[(AMOUNT, 0.0)]);
    for _ in 0..1_000 {
        assert_eq!(device.process(0.5, -0.5), (0.5, -0.5));
    }
}

#[test]
fn synced_lfo_has_the_period_of_the_note_value() {
    // Sync 1/4 at 120 BPM: one cycle in 0.5 s = 24000 frames.
    let mut device = pan(&[(SYNC, 5.0), (SHAPE, 4.0)]);
    device.set_transport(&TransportInfo {
        playing: true,
        tempo: 120.0,
        beats_per_frame: 2.0 / RATE_HZ as f64,
        ..TransportInfo::default()
    });
    let left: Vec<f32> = (0..96_000).map(|_| device.process(1.0, 1.0).0).collect();
    let rises: Vec<usize> = left
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.5 && w[1] > 0.5)
        .map(|(n, _)| n)
        .collect();
    assert_eq!(rises.len(), 3, "{rises:?}");
    for pair in rises.windows(2) {
        assert_eq!(pair[1] - pair[0], 24_000);
    }
}

/// Give the values of an auto pan with the drawn `points`.
fn drawn(line: LineKind, points: &[[f32; 2]], changes: &[(usize, f32)]) -> Vec<f32> {
    let mut params = defaults(&PARAMS);
    let own = [(SHAPE, DRAWN), (LINE, line as usize as f32)];
    let points = DRAWING.point_changes(points);
    for (index, value) in own.iter().chain(&points).chain(changes) {
        params[*index] = *value;
    }
    params
}

/// With the defaults of the new values the samples are the ones of version 44. A device
/// with the mark of an old project also jumps between the shapes as before.
#[test]
fn the_old_values_give_the_old_samples() {
    let new = |params: &[f32]| AutoPan::new(RATE_HZ, params);
    // Step 7 of the shape is the drawn one.
    let old_shape = |params: &[f32]| params[SHAPE] < DRAWN;
    compare(&OLD_RANGE_PARAMS, 6, &[SHAPE], |params| {
        assert!(old_shape(params));
        [Box::new(new(params)), old_auto_pan(params)]
    });
    compare(&OLD_RANGE_PARAMS, 6, &[], |params| {
        [Box::new(new(params).keep_jumps(true)), old_auto_pan(params)]
    });
    assert_eq!(PARAMS[SHAPE].steps[7], "Drawn");
    assert_eq!(PARAMS[SHAPE].steps[..7], LfoShape::NAMES);
}

/// The level of each side is the drawn shape: steps make a gate for both sides.
#[test]
fn drawn_steps_are_a_gate() {
    let gate = [[0.0, 1.0], [0.25, 0.0], [0.5, 0.5], [0.75, 0.0]];
    let params = drawn(LineKind::Steps, &gate, &[(PHASE, 0.0), (RATE, 1.0)]);
    let mut device = AutoPan::new(RATE_HZ, &params);
    let mut frames = vec![(1.0, 1.0); 48_000];
    device.process_frames(&mut frames);
    for (part, level) in [1.0, 0.0, 0.5, 0.0].into_iter().enumerate() {
        for frame in [part * 12_000 + 600, part * 12_000 + 11_900] {
            let (left, right) = frames[frame];
            assert!((left - level).abs() < 1e-3, "{frame}: {left}");
            assert_eq!(left, right);
        }
    }
    // The amount brings the closed parts up.
    device.set_param(AMOUNT, 0.4);
    let mut frames = vec![(1.0, 1.0); 24_000];
    device.process_frames(&mut frames);
    assert!((frames[20_000].0 - 0.6).abs() < 1e-3);
}

/// A new shape and a moved point have no click, also in a fast drag, and an edge of the drawn
/// shape is soft. An old project jumps.
#[test]
fn a_change_has_no_click() {
    let loudest = |is_old: bool, moves: &dyn Fn(usize) -> (usize, f32)| {
        let points = [[0.0, 1.0], [0.5, 0.3]];
        let params = drawn(LineKind::Smooth, &points, &[(RATE, 0.5)]);
        let mut device = AutoPan::new(RATE_HZ, &params).keep_jumps(is_old);
        let mut frames = sine(110.0, 0.5, 48_000);
        for (n, block) in frames.chunks_mut(256).enumerate() {
            let (index, value) = moves(n);
            device.set_param(index, value);
            device.process_frames(block);
        }
        clicks(&frames)
    };
    let shapes = |n: usize| (SHAPE, [7.0, 1.0, 3.0, 0.0][n / 20 % 4]);
    let drag = |n: usize| (FIRST_POINT + 1, (n % 50) as f32 / 50.0);
    let lines = |n: usize| (LINE, (n / 10 % 2) as f32);
    for (name, moves) in [
        ("shapes", &shapes as &dyn Fn(usize) -> _),
        ("drag", &drag),
        ("lines", &lines),
    ] {
        let click = loudest(false, moves);
        assert!(click < 0.004, "{name}: {click}");
    }
    let click = loudest(true, &shapes);
    assert!(click > 0.02, "{click}");
}

/// The drawings of the fixed shapes have their values.
#[test]
fn a_drawing_copies_its_shape() {
    for shape in LfoShape::ALL {
        let Some((line, points)) = drawn_points::drawing(shape) else {
            assert!(LfoWave::Fixed(shape).is_random());
            continue;
        };
        assert!(points.len() <= MAX_POINTS);
        let params = drawn(line, &points, &[]);
        assert_eq!(DRAWING.points(|n| params[n]), points);
        let wave = wave(&params);
        for n in 0..200 {
            let mut lfo = crate::lfo::Lfo::new(0.0, 5);
            lfo.reset((n as f32 + 0.5) / 200.0);
            let (new, old) = (wave.value(&lfo, 0.0), lfo.value_at(shape, 0.0));
            assert!((new - old).abs() < 0.03, "{shape:?} {n}: {new} {old}");
        }
    }
}

/// The trace has the place in the drawn shape, with the offset, and the LFO of both sides.
#[test]
fn the_trace_has_the_place_in_the_shape() {
    let mut device = pan(&[(RATE, 1.0), (OFFSET, 90.0)]);
    device.set_traced(true);
    device.process_frames(&mut vec![(0.5, 0.5); 12_000]);
    let point = device.take_trace(0.25).unwrap();
    assert!((point.movement.phase - 0.5).abs() < 1e-3);
    assert!(point.movement.lfo[0].abs() < 0.01 && point.level > -6.1);
}
