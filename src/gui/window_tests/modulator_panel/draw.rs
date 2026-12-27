//! Window tests of the values that a person draws: the steps, and the shape of the LFO.

use super::*;
use sounder_dsp::effects::drawn_points::DRAWN;
use sounder_model::AutomationTarget;

fn step_values(h: &Window, id: DeviceId, count: usize) -> Vec<f32> {
    let values = values(h, id);
    (0..count).map(|n| values[steps::param_of(n)]).collect()
}

/// The place of a step of a picture with `count` steps, at a value.
fn step(h: &Window, n: usize, count: usize, value: f32) -> Pos2 {
    at(h, STEPS, (n as f32 + 0.5) / count as f32, value)
}

/// Drag from one place to another one in `moves` movements.
pub(in crate::gui::window_tests) fn drag(
    h: &mut Window,
    from: Pos2,
    to: Pos2,
    moves: usize,
    keys: Modifiers,
) {
    let button = |pressed, pos| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: keys,
    };
    h.input_mut().events.push(Event::ModifiersChanged(keys));
    hover(h, from);
    h.input_mut().events.push(button(true, from));
    frames(h, 1);
    for n in 1..=moves {
        let place = from + (to - from) * (n as f32 / moves as f32);
        h.input_mut().events.push(Event::PointerMoved(place));
        frames(h, 1);
    }
    h.input_mut().events.push(button(false, to));
    frames(h, 1);
    let none = Event::ModifiersChanged(Modifiers::NONE);
    h.input_mut().events.push(none);
    frames(h, 2);
}

/// One drag draws all steps on its way, also a fast one, in one undo step.
#[test]
fn a_drag_draws_the_steps_in_one_undo_step() {
    for moves in [1, 3, 40] {
        let (mut harness, id) = open(&CASES[2]);
        let before = values(&harness, id);
        let start = depth(&harness);
        let from = step(&harness, 0, 8, -1.0);
        let to = step(&harness, 7, 8, 0.75);
        drag(&mut harness, from, to, moves, Modifiers::NONE);
        let drawn = step_values(&harness, id, 9);
        for (n, value) in drawn[..8].iter().enumerate() {
            let line = -1.0 + 0.25 * n as f32;
            // A slow drag leaves a step at its edge.
            assert!((value - line).abs() < 0.2, "{moves} {n}: {value}");
            assert!((value * 20.0 - (value * 20.0).round()).abs() < 1e-4);
        }
        assert_eq!(drawn[8], 1.0, "a step out of the picture");
        assert_eq!(depth(&harness), start + 1, "{moves}");
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);
    }
}

/// A click sets one step, Shift gives values between the lines of 5 %, a double-click gives the
/// value of the start, and two clicks are two undo steps.
#[test]
fn a_click_sets_one_step() {
    let (mut harness, id) = open(&CASES[2]);
    let start = depth(&harness);
    let place = step(&harness, 2, 8, 0.52);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, steps::FIRST + 2), 0.5);
    let place = step(&harness, 3, 8, 0.77);
    drag(&mut harness, place, place, 1, Modifiers::SHIFT);
    let fine = value(&harness, id, steps::FIRST + 3);
    assert!((fine - 0.77).abs() < 0.021, "{fine}");
    assert_eq!(depth(&harness), start + 2);
    super::super::space::double_click(&mut harness, place);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, steps::FIRST + 3), -0.5);
    // The numbers at the left edge take no value.
    let before = values(&harness, id);
    let place = control(&harness, STEPS).left_center() + Vec2::new(8.0, 20.0);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(values(&harness, id), before);
}

/// The picture has 8, 16 or 32 steps, and the swing moves the edges.
#[test]
fn the_picture_has_all_steps_that_play() {
    let (mut harness, id) = open(&CASES[2]);
    for (length, count, last) in [(8.0, 8, 7), (12.0, 16, 11), (32.0, 32, 31)] {
        edit(&mut harness, id, &[(steps::LENGTH, length)]);
        let place = step(&harness, last, count, -0.75);
        click_at(&mut harness, place, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, steps::param_of(last)), -0.75);
    }
    // Step 2 starts half a step later: its old start is a part of step 1.
    edit(
        &mut harness,
        id,
        &[(steps::SWING, 0.5), (steps::LENGTH, 8.0)],
    );
    let place = at(&harness, STEPS, 1.3 / 8.0, 0.25);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, steps::FIRST), 0.25);
}

/// The buttons and the menu change the steps that play, each in one undo step.
#[test]
fn the_buttons_change_the_pattern() {
    let (mut harness, id) = open(&CASES[2]);
    edit(&mut harness, id, &[(steps::LENGTH, 4.0)]);
    let first = [1.0, 0.5, 0.0, -0.5];
    for (name, wanted) in [
        ("Left", [0.5, 0.0, -0.5, 1.0]),
        ("Right", [-0.5, 1.0, 0.5, 0.0]),
        ("Reverse", [-0.5, 0.0, 0.5, 1.0]),
        ("Invert", [-1.0, -0.5, 0.0, 0.5]),
    ] {
        let start = depth(&harness);
        if name == "Invert" {
            let place = control(&harness, STEPS).center();
            menu(&mut harness, place, name);
        } else {
            click(&mut harness, name);
        }
        assert_eq!(step_values(&harness, id, 4), wanted, "{name}");
        assert_eq!(depth(&harness), start + 1);
        undo(&mut harness);
        assert_eq!(step_values(&harness, id, 4), first);
    }
    click(&mut harness, "Random");
    let random = step_values(&harness, id, 5);
    assert_ne!(random[..4], first);
    assert!(random.iter().all(|value| value.abs() <= 1.0) && random[4] == -1.0);
    undo(&mut harness);
    let place = control(&harness, STEPS).center();
    menu(&mut harness, place, "Double");
    assert_eq!(value(&harness, id, steps::LENGTH), 8.0);
    assert_eq!(step_values(&harness, id, 8), [first, first].concat());
    menu(&mut harness, place, "Set to 0");
    assert_eq!(
        step_values(&harness, id, 9)[..],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0]
    );
}

/// A present shape is the start of a drawing. Its points move, come and go, and all of it goes into
/// a preset, a copy and an automation as any other value.
#[test]
fn a_person_draws_the_shape_of_the_lfo() {
    let (mut harness, id) = open(&CASES[0]);
    edit(&mut harness, id, &[(lfo::SHAPE, 1.0)]);
    let points = |h: &Window| {
        let values = values(h, id);
        lfo::DRAWING.points(|n| values[n])
    };
    let free = at(&harness, LFO, 0.4, -0.6);
    let start = depth(&harness);
    menu(&mut harness, free, "Draw this shape");
    assert_eq!(value(&harness, id, lfo::SHAPE), DRAWN);
    assert_eq!(depth(&harness), start + 1);
    let count = points(&harness).len();
    super::super::space::double_click(&mut harness, free);
    frames(&mut harness, 2);
    assert_eq!(
        points(&harness)[count..],
        [[0.375, 0.25]],
        "on the grid of 16"
    );
    let name = format!("Point {}", count + 1);
    let way = Vec2::new(room(&harness, LFO).width() / 8.0, 0.0);
    drag_by(&mut harness, &name, way, Modifiers::NONE);
    assert_eq!(points(&harness)[count], [0.5, 0.25]);
    assert_eq!(depth(&harness), start + 3);
    // The unipolar output has the same picture.
    let place = center(&harness, &name);
    click(&mut harness, "Unipolar");
    assert_eq!(center(&harness, &name), place);
    // The line and the grid are in the menu.
    menu(&mut harness, free, "Steps");
    assert_eq!(value(&harness, id, lfo::LINE), 2.0);
    menu(&mut harness, free, "Grid free");
    drag_by(&mut harness, &name, way / 3.0, Modifiers::NONE);
    let time = points(&harness)[count][0];
    assert!((time - 0.5417).abs() < 0.01, "{time}");
    hover(&mut harness, free);
    let place = center(&harness, &name);
    hover(&mut harness, place);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(points(&harness).len(), count);

    let c = controller_mut(&mut harness);
    let copy = c.duplicate_device(id).unwrap();
    let project = c.project();
    assert_eq!(
        project.device(copy).unwrap().params,
        project.device(id).unwrap().params
    );
    // A modulator can move a point, as each value.
    let target = AutomationTarget::Device(id, lfo::FIRST_POINT + 1);
    c.set_modulation(copy, target, Some(0.3)).unwrap();
}
