//! Window tests of the values that a person draws: the pattern of the arpeggiator and the curve of
//! the velocity.

use super::super::modulator_panel::draw::drag;
use super::*;

/// One drag draws all steps on its way, also a fast one, in one undo step.
#[test]
fn a_drag_draws_the_pattern_in_one_undo_step() {
    for moves in [1, 3, 40] {
        let (mut harness, id) = open(ARP);
        let before = values(&harness, id);
        let steps = depth(&harness);
        let (from, to) = (step(&harness, 0, 0.0), step(&harness, 7, 0.7));
        drag(&mut harness, from, to, moves, Modifiers::NONE);
        for n in 0..8 {
            let line = 0.1 * n as f32;
            let drawn = value(&harness, id, arp::velocity_param(n));
            assert!((drawn - line).abs() < 0.11, "{moves} {n}: {drawn}");
        }
        if moves == 1 {
            // A slow drag leaves the first step at its edge, over the bottom.
            assert_eq!(value(&harness, id, arp::velocity_param(0)), 0.0, "a rest");
        }
        assert_eq!(value(&harness, id, arp::velocity_param(8)), 1.0);
        assert_eq!(depth(&harness), steps + 1);
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);
    }
}

/// The transposition has whole semitones around the middle, and a double-click gives 0 back.
#[test]
fn the_transposition_is_drawn_around_the_middle() {
    let (mut harness, id) = open(ARP);
    click(&mut harness, "Transpose");
    for (n, part, wanted) in [
        (1, 1.0, 24.0),
        (2, 0.75, 12.0),
        (3, 0.5, 0.0),
        (4, 0.0, -24.0),
    ] {
        let place = step(&harness, n, part) + Vec2::new(0.0, if part == 1.0 { 0.2 } else { 0.0 });
        click_at(&mut harness, place, Modifiers::NONE);
        frames(&mut harness, 2);
        let drawn = value(&harness, id, arp::transpose_param(n));
        assert!((drawn - wanted).abs() <= 1.0, "{n}: {drawn}");
        assert_eq!(drawn, drawn.round());
        // The other values of the step stay.
        assert_eq!(value(&harness, id, arp::velocity_param(n)), 1.0);
    }
    let steps = depth(&harness);
    let place = step(&harness, 2, 0.75);
    super::super::space::double_click(&mut harness, place);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, arp::transpose_param(2)), 0.0);
    assert!(depth(&harness) > steps);
}

/// The first step of a drag tells if the drag makes ties or takes them away.
#[test]
fn a_drag_makes_ties_or_takes_them_away() {
    let (mut harness, id) = open(ARP);
    click(&mut harness, "Tie");
    edit(&mut harness, id, &[(arp::tie_param(3), 1.0)]);
    let ties = |h: &Window| -> Vec<usize> {
        let is_tie = |n: &usize| value(h, id, arp::tie_param(*n)) == 1.0;
        (0..arp::STEPS).filter(is_tie).collect()
    };
    let way = |h: &Window, from, to| (step(h, from, 0.5), step(h, to, 0.5));
    let (from, to) = way(&harness, 1, 4);
    drag(&mut harness, from, to, 5, Modifiers::NONE);
    assert_eq!(ties(&harness), [1, 2, 3, 4]);
    let (from, to) = way(&harness, 3, 6);
    drag(&mut harness, from, to, 2, Modifiers::NONE);
    assert_eq!(ties(&harness), [1, 2]);
}

/// The keys of the arpeggiator move all three values of a step together.
#[test]
fn the_pattern_moves_with_all_its_values() {
    let (mut harness, id) = open(ARP);
    let changes = [
        (arp::velocity_param(0), 0.5),
        (arp::transpose_param(0), 7.0),
        (arp::tie_param(0), 1.0),
    ];
    edit(&mut harness, id, &changes);
    let place = step(&harness, 4, 0.5);
    menu(&mut harness, place, "Left");
    let mut wanted = defaults(&arp::PARAMS);
    for (index, value) in changes {
        wanted[index + 7] = value;
    }
    assert_eq!(values(&harness, id), wanted);
}

#[test]
fn a_drag_draws_the_velocity_curve() {
    for moves in [1, 30] {
        let (mut harness, id) = open(VELOCITY);
        let steps = depth(&harness);
        let (from, to) = (point(&harness, 0, 100.0), point(&harness, 8, 37.0));
        drag(&mut harness, from, to, moves, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1);
        let now = values(&harness, id);
        for n in 0..velocity::POINTS {
            let line = (99.0 - 63.0 * n as f32 / 8.0) / 126.0;
            let drawn = now[velocity::CURVE + n];
            assert!((drawn - line).abs() < 0.08, "{moves} {n}: {drawn} {line}");
        }
    }
    // The curve stays under the pointer in another range of the output, also upside down.
    let (mut harness, id) = open(VELOCITY);
    edit(
        &mut harness,
        id,
        &[(velocity::LOW, 100.0), (velocity::HIGH, 20.0)],
    );
    let place = point(&harness, 3, 60.0);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, velocity::CURVE + 3), 0.5);
    let place = point(&harness, 4, 5.0);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, velocity::CURVE + 4), 1.0);
}
