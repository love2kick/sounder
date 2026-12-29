use super::*;

const MIX: ParamInfo = ParamInfo::linear("Mix", 0.0, 1.0, 0.5, Unit::Percent);

/// One point of a knob drag.
const POINT: f32 = 1.0 / 160.0;

fn hand(value: f32, way: Way) -> Hand {
    Hand::on(&MIX, value, way, 1.0, 0.0)
}

/// Move the hand by `points` in small parts and give the values.
fn drag(hand: &mut Hand, mut value: f32, points: i32) -> Vec<f32> {
    let step = POINT * points.signum() as f32;
    let moves = (0..points.abs()).map(|_| {
        value = hand.go(&MIX, value, step);
        value
    });
    moves.collect()
}

#[test]
fn a_mark_holds_for_a_short_way_and_goes_on_without_a_jump() {
    let mut hand = hand(0.45, Way::Marks);
    let values = drag(&mut hand, 0.45, 30);
    let held = values.iter().filter(|value| **value == 0.5).count();
    assert!((8..=12).contains(&held), "{held} points: {values:?}");
    for pair in values.windows(2) {
        let way = pair[1] - pair[0];
        assert!((0.0..=0.0201).contains(&way), "{values:?}");
    }
    let last = values.last().unwrap();
    assert!((last - (0.45 + 30.0 * POINT)).abs() < 0.011, "{last}");
}

#[test]
fn the_way_back_is_the_same() {
    for start in [0.45, 0.49, 0.5, 0.52, 0.3337] {
        let mut hand = hand(start, Way::Marks);
        let there = *drag(&mut hand, start, 25).last().unwrap();
        let back = *drag(&mut hand, there, -25).last().unwrap();
        assert!((back - start).abs() < 0.0101, "{start}: {back}");
    }
}

#[test]
fn a_place_and_its_reverse_agree() {
    let zones = zones(&MIX, 1.0);
    for n in 0..=200 {
        let at = n as f32 / 200.0;
        assert!(
            (pull(&zones, free_place(&zones, at)).0 - at).abs() < 1e-4,
            "{at}"
        );
    }
}

#[test]
fn a_slow_drag_moves_a_value_between_two_steps() {
    let mut hand = hand(0.3337, Way::Steps);
    let mut value = 0.3337;
    let mut seen = Vec::new();
    for _ in 0..20 {
        let new = hand.go(&MIX, value, 0.1 * POINT);
        if new != value {
            seen.push(new);
        }
        value = new;
    }
    assert_eq!(seen, [0.34]);
}

#[test]
fn shift_during_a_drag_does_not_move_the_value() {
    let mut hand = hand(0.45, Way::Marks);
    let value = *drag(&mut hand, 0.45, 10).last().unwrap();
    assert_eq!(value, 0.5);
    let mut fine = hand.with_way(&MIX, Way::Fine);
    let new = fine.go(&MIX, value, 0.2 * POINT);
    assert_eq!(new, 0.501);
}

#[test]
fn a_jump_goes_only_to_marks_and_ends() {
    let mut hand = hand(0.3337, Way::Jumps);
    let mut values = drag(&mut hand, 0.3337, 120);
    values.dedup();
    assert_eq!(values, [0.3337, 0.5, 0.75, 1.0]);
}

#[test]
fn many_marks_do_not_touch_each_other() {
    let threshold = ParamInfo::linear("Threshold", -80.0, 0.0, -40.0, Unit::Decibels);
    for pair in zones(&threshold, 1.0).windows(2) {
        let gap = pair[1].at - pair[0].at;
        assert!(2.0 * (pair[0].hold + pair[1].hold) <= gap + 1e-6);
    }
}
