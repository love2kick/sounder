use super::*;

fn point(tick: f64, value: f32) -> AutomationPoint {
    AutomationPoint::new(tick, value)
}

#[test]
fn curve_bends_the_segment_and_keeps_the_ends() {
    assert_eq!(shape(0.3, 0.0), 0.3);
    assert!(shape(0.5, 0.5) < 0.5);
    assert!(shape(0.5, -0.5) > 0.5);
    for curve in [-0.95, -0.3, 0.4, 0.95] {
        assert_eq!(shape(0.0, curve), 0.0);
        assert_eq!(shape(1.0, curve), 1.0);
    }
    let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
    assert!(envelope.set_curve(0, 0.5));
    assert!(envelope.value_at(50.0, false).unwrap() < 0.5);
    assert!(!envelope.set_curve(5, 0.5));
}

#[test]
fn remove_many_removes_the_listed_points() {
    let mut envelope = Envelope::new(
        [0.0, 100.0, 200.0, 300.0]
            .into_iter()
            .map(|t| point(t, 0.0))
            .collect(),
    );
    envelope.remove_many(&[1, 3, 9]);
    let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
    assert_eq!(ticks, [0.0, 200.0]);
}

#[test]
fn insert_sorts_and_replaces_same_position() {
    let mut envelope = Envelope::new(vec![point(960.0, 0.5), point(0.0, 1.0)]);
    assert_eq!(envelope.points(), [point(0.0, 1.0), point(960.0, 0.5)]);
    assert_eq!(envelope.insert(point(960.0, 0.25)), Some(1));
    assert_eq!(envelope.points().len(), 2);
    assert_eq!(envelope.points()[1].value, 0.25);
    assert_eq!(envelope.insert(point(-1.0, 0.0)), None);
    assert_eq!(envelope.insert(point(10.0, f32::NAN)), None);
}

#[test]
fn value_moves_in_a_line_between_points() {
    let envelope = Envelope::new(vec![point(100.0, 0.0), point(200.0, 1.0)]);
    assert_eq!(envelope.value_at(0.0, false), Some(0.0));
    assert_eq!(envelope.value_at(150.0, false), Some(0.5));
    assert_eq!(envelope.value_at(200.0, false), Some(1.0));
    assert_eq!(envelope.value_at(5_000.0, false), Some(1.0));
    assert_eq!(Envelope::default().value_at(0.0, false), None);
}

#[test]
fn hold_keeps_value_until_next_point() {
    let envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
    assert_eq!(envelope.value_at(99.0, true), Some(0.0));
    assert_eq!(envelope.value_at(100.0, true), Some(1.0));
}

#[test]
fn move_and_remove_points() {
    let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
    assert_eq!(envelope.move_point(0, point(200.0, 0.5)), Some(1));
    assert_eq!(envelope.points(), [point(100.0, 1.0), point(200.0, 0.5)]);
    assert_eq!(envelope.remove(0), Some(point(100.0, 1.0)));
    assert_eq!(envelope.remove(5), None);
}

#[test]
fn clear_range_keeps_start_and_removes_up_to_end() {
    let mut envelope = Envelope::new(
        [0.0, 100.0, 200.0, 300.0]
            .into_iter()
            .map(|t| point(t, 0.0))
            .collect(),
    );
    envelope.clear_range(100.0, 200.0);
    let ticks: Vec<f64> = envelope.points().iter().map(|p| p.tick).collect();
    assert_eq!(ticks, [0.0, 100.0, 300.0]);
}

#[test]
fn values_that_are_not_finite_are_refused() {
    // D44: a project file can hold an infinite value or a NaN curve.
    let envelope = Envelope::new(vec![
        AutomationPoint {
            tick: 0.0,
            value: 0.0,
            curve: f32::NAN,
        },
        point(100.0, 1.0),
        point(200.0, f32::INFINITY),
    ]);
    assert_eq!(envelope.points().len(), 2);
    assert_eq!(envelope.points()[0].curve, 0.0);
    assert_eq!(envelope.value_at(50.0, false), Some(0.5));
}

#[test]
fn a_move_to_a_bad_point_keeps_the_old_point() {
    // D44: the move removed the point first, then the insert failed.
    let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(100.0, 1.0)]);
    assert_eq!(envelope.move_point(1, point(f64::INFINITY, 1.0)), None);
    assert_eq!(envelope.move_point(1, point(50.0, f32::NAN)), None);
    assert_eq!(envelope.points(), [point(0.0, 0.0), point(100.0, 1.0)]);
}

#[test]
fn insert_time_moves_the_later_points() {
    let mut envelope = Envelope::new(vec![point(0.0, 0.0), point(200.0, 1.0)]);
    envelope.insert_time(100.0, 50.0);
    assert_eq!(
        envelope.points(),
        [point(0.0, 0.0), point(100.0, 0.5), point(250.0, 1.0)]
    );
    // Nothing after the position: no change.
    envelope.insert_time(300.0, 50.0);
    assert_eq!(envelope.points().len(), 3);
}

#[test]
fn delete_time_removes_the_range_and_keeps_both_values_at_the_cut() {
    let mut envelope = Envelope::new(vec![
        point(0.0, 0.0),
        point(100.0, 1.0),
        point(200.0, 0.0),
        point(400.0, 1.0),
    ]);
    assert!(envelope.delete_time(50.0, 250.0));
    assert_eq!(
        envelope.points(),
        [
            point(0.0, 0.0),
            point(50.0, 0.5),
            point(51.0, 0.25),
            point(200.0, 1.0)
        ]
    );
    // Nothing after the range start: no change.
    assert!(!envelope.delete_time(500.0, 600.0));
    assert_eq!(envelope.points().len(), 4);
}

#[test]
fn targets_parse_their_text() {
    for target in [
        AutomationTarget::Volume,
        AutomationTarget::Pan,
        AutomationTarget::Mute,
        AutomationTarget::Send(ReturnId(2)),
        AutomationTarget::Device(DeviceId(3), 1),
        AutomationTarget::Instrument(4),
        AutomationTarget::Crossfader,
    ] {
        assert_eq!(AutomationTarget::parse(&target.to_string()), Some(target));
    }
    assert_eq!(
        AutomationTarget::parse("send:2"),
        Some(AutomationTarget::Send(ReturnId(2)))
    );
    assert_eq!(AutomationTarget::parse("inst:0"), None);
    assert_eq!(AutomationTarget::parse("x3:1"), None);
    assert_eq!(AutomationTarget::parse("gain"), None);
}

#[test]
fn lane_or_insert_adds_once() {
    let mut lanes = Vec::new();
    lane_or_insert(&mut lanes, AutomationTarget::Pan)
        .envelope
        .insert(point(0.0, 0.5));
    lane_or_insert(&mut lanes, AutomationTarget::Pan);
    assert_eq!(lanes.len(), 1);
    assert!(lane(&lanes, AutomationTarget::Pan).is_some());
    assert!(lane(&lanes, AutomationTarget::Volume).is_none());
}

fn line(points: &[(f64, f32)]) -> Envelope {
    Envelope::new(
        points
            .iter()
            .map(|&(t, v)| AutomationPoint::new(t, v))
            .collect(),
    )
}

#[test]
fn arranged_parts_keep_their_curves_and_jump_in_one_tick() {
    let old = line(&[(0.0, 0.0), (1_000.0, 1.0), (2_000.0, 0.2)]);
    let mut new = old.clone();
    new.arrange(&[(0.0, 500.0), (1_000.0, 2_000.0), (500.0, 1_000.0)], false);
    let same = |new_tick: f64, old_tick: f64| {
        let (a, b) = (new.value_at(new_tick, false), old.value_at(old_tick, false));
        assert!(
            (a.unwrap() - b.unwrap()).abs() < 1e-4,
            "{new_tick}: {a:?} {b:?}"
        );
    };
    for (new_tick, old_tick) in [
        (0.0, 0.0),
        (250.0, 250.0),
        (499.0, 499.0),
        (500.0, 1_000.0),
        (900.0, 1_400.0),
        (1_499.0, 1_999.0),
        (1_500.0, 500.0),
        (1_800.0, 800.0),
    ] {
        same(new_tick, old_tick);
    }
    // The same order changes nothing.
    let mut same = old.clone();
    same.arrange(&[(0.0, f64::INFINITY)], false);
    assert_eq!(same, old);
}

#[test]
fn a_bent_segment_keeps_its_curve_at_a_cut() {
    let mut points = vec![
        AutomationPoint::new(0.0, 0.0),
        AutomationPoint::new(1_600.0, 1.0),
    ];
    points[0].curve = 0.6;
    let old = Envelope::new(points);
    let mut new = old.clone();
    new.arrange(&[(800.0, 1_600.0), (0.0, 800.0)], false);
    for tick in (0..790).step_by(37).map(f64::from) {
        let right = new.value_at(tick, false).unwrap() - old.value_at(tick + 800.0, false).unwrap();
        let left = new.value_at(tick + 800.0, false).unwrap() - old.value_at(tick, false).unwrap();
        assert!(
            right.abs() < 0.01 && left.abs() < 0.01,
            "{tick}: {right} {left}"
        );
    }
}

#[test]
fn held_values_stay_steps_in_a_new_order() {
    let mut lane = line(&[(0.0, 1.0), (1_000.0, 3.0)]);
    lane.arrange(&[(1_500.0, 2_000.0), (0.0, 1_500.0)], true);
    let values: Vec<_> = lane.points().iter().map(|p| (p.tick, p.value)).collect();
    assert_eq!(values, [(0.0, 3.0), (500.0, 1.0), (1_500.0, 3.0)]);
}

#[test]
fn a_new_range_does_not_change_the_values_outside() {
    let old = line(&[(0.0, 0.0), (4_000.0, 1.0)]);
    let mut new = old.clone();
    let shape = [
        AutomationPoint::new(1_000.0, 0.9),
        AutomationPoint::new(2_500.0, 0.1),
    ];
    new.replace_range((1_000.0, 2_000.0), &shape, 0.5, false);
    for tick in [
        0.0, 500.0, 999.0, 1_000.0, 2_000.0, 2_001.0, 3_000.0, 5_000.0,
    ] {
        let (a, b) = (new.value_at(tick, false), old.value_at(tick, false));
        assert!(
            (a.unwrap() - b.unwrap()).abs() < 1e-4,
            "{tick}: {a:?} {b:?}"
        );
    }
    assert!((new.value_at(1_001.0, false).unwrap() - 0.9).abs() < 0.01);
    assert!(new.value_at(1_998.0, false).unwrap() < 0.4);

    // An empty lane has the value of the fader outside the shape.
    let mut empty = Envelope::default();
    empty.replace_range((1_000.0, 2_000.0), &shape, 0.5, false);
    assert_eq!(empty.value_at(0.0, false), Some(0.5));
    assert_eq!(empty.value_at(2_000.0, false), Some(0.5));
    assert_eq!(empty.value_at(9_000.0, false), Some(0.5));
}
