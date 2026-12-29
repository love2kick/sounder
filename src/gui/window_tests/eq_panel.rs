//! Window tests of phase 164: the EQ with its points on the picture.

use sounder_dsp::effects::eq::{self, POINT, POINTS, PointType};
use sounder_engine::ChannelTarget;
use sounder_model::{AutomationOwner, AutomationTarget, DeviceKind};

use super::pad_editor::panel;
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

type Window = Harness<'static, SounderApp>;

/// The name of the picture for the clicks.
const PICTURE: &str = "EQ picture";

/// Open a window with a new EQ on a new track.
fn eq_window(
    size: Vec2,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    let mut harness = window_with(change);
    harness.set_size(size);
    let track = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(None), None)
        .unwrap();
    let target = ChannelTarget::Track(track);
    let id = controller_mut(&mut harness)
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    harness.state_mut().devices.select_device(target, id);
    frames(&mut harness, 4);
    (harness, id)
}

fn standard() -> (Window, DeviceId) {
    eq_window(SIZE, |_| {})
}

fn value(harness: &Window, id: DeviceId, index: usize) -> f32 {
    controller(harness).project().device(id).unwrap().params[index]
}

/// The points that the EQ has, from 0.
fn points(harness: &Window, id: DeviceId) -> Vec<usize> {
    (0..POINTS)
        .filter(|n| value(harness, id, POINT[*n].state) != eq::STATE_NONE)
        .collect()
}

/// The control `label` in the device panel.
fn control(harness: &Window, label: &str) -> Rect {
    let panel = panel(harness);
    let found: Vec<Rect> = rects_of(harness, label)
        .into_iter()
        .filter(|rect| panel.contains(rect.center()))
        .collect();
    assert_eq!(found.len(), 1, "{label}: {found:?}");
    found[0]
}

fn handle(harness: &Window, number: usize) -> Pos2 {
    control(harness, &format!("Point {number} handle")).center()
}

/// A free place of the picture, above the curve and away from the handles.
fn free_place(harness: &Window) -> Pos2 {
    let area = control(harness, PICTURE);
    pos_at(area, 0.4, 0.2)
}

fn pos_at(area: Rect, x: f32, y: f32) -> Pos2 {
    area.min + area.size() * Vec2::new(x, y)
}

fn double_click(harness: &mut Window, at: Pos2) {
    super::space::double_click(harness, at);
    frames(harness, 2);
}

fn right_click(harness: &mut Window, at: Pos2) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 2);
}

/// Move the pointer to `at` without a click.
fn hover(harness: &mut Window, at: Pos2) {
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(harness, 3);
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

#[test]
fn a_double_click_adds_a_point_under_the_pointer_in_one_undo_step() {
    let (mut harness, id) = standard();
    assert_eq!(
        points(&harness, id),
        [0, 1, 2, 3, 4],
        "a new EQ has 5 points"
    );
    let (at, steps) = (free_place(&harness), depth(&harness));
    double_click(&mut harness, at);
    assert_eq!(points(&harness, id), [0, 1, 2, 3, 4, 5]);
    assert!(handle(&harness, 6).distance(at) < 1.0);
    let gain = value(&harness, id, POINT[5].gain);
    assert!(
        (9.0..=12.0).contains(&gain),
        "{gain} dB at a fifth of ±18 dB"
    );
    assert_eq!(value(&harness, id, POINT[5].kind), PointType::Bell.value());
    assert_eq!(depth(&harness), steps + 1);
    // The new point is the selected one: Delete removes it, not the device.
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(points(&harness, id), [0, 1, 2, 3, 4]);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(points(&harness, id).len(), 6);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(points(&harness, id).len(), 5);
}

#[test]
fn the_ninth_point_gives_a_text_and_no_change() {
    let (mut harness, id) = standard();
    for number in 6..=8 {
        let chip = control(&harness, &format!("Add point {number}")).center();
        click_at(&mut harness, chip, Modifiers::NONE);
    }
    assert_eq!(points(&harness, id).len(), POINTS);
    let steps = depth(&harness);
    let at = free_place(&harness);
    double_click(&mut harness, at);
    assert_eq!(depth(&harness), steps);
    assert!(shows_text(
        &harness,
        "All 8 points are in use. Remove a point first."
    ));
}

#[test]
fn a_drag_moves_frequency_and_gain_in_one_undo_step_and_shift_is_fine() {
    let (mut harness, id) = standard();
    let from = handle(&harness, 3);
    let to = from + Vec2::new(60.0, -30.0);
    let steps = depth(&harness);
    drag(&mut harness, from, to);
    // The values have steps.
    assert!(handle(&harness, 3).distance(to) < 4.0);
    let (freq, gain) = (POINT[2].freq, POINT[2].gain);
    assert!(value(&harness, id, freq) > 1_500.0);
    assert!(value(&harness, id, gain) > 2.0);
    assert_eq!(depth(&harness), steps + 1);
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 1);
    assert_eq!(value(&harness, id, freq), 1_000.0);
    assert_eq!(value(&harness, id, gain), 0.0);

    let events = ui_driver::drag_events(from, to, Modifiers::SHIFT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    let moved = handle(&harness, 3) - from;
    assert!(moved.x > 1.0 && moved.x < 20.0, "{moved:?}");
}

#[test]
fn the_wheel_and_a_drag_with_alt_change_only_the_quality() {
    let (mut harness, id) = standard();
    let at = handle(&harness, 3);
    hover(&mut harness, at);
    let before = controller(&harness)
        .project()
        .device(id)
        .unwrap()
        .params
        .clone();
    harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 50.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    frames(&mut harness, 20);
    let q = value(&harness, id, POINT[2].q);
    assert!(
        (q / 2.0_f32.sqrt() - 1.0).abs() < 0.05,
        "half an octave: {q}"
    );
    let events = ui_driver::drag_events(at, at + Vec2::new(30.0, 50.0), Modifiers::ALT);
    play(&mut harness, events);
    frames(&mut harness, 1);
    assert!(value(&harness, id, POINT[2].q) < q);
    let after = &controller(&harness).project().device(id).unwrap().params;
    for (index, (a, b)) in before.iter().zip(after).enumerate() {
        assert!(index == POINT[2].q || a == b, "parameter {index}");
    }
}

#[test]
fn a_double_click_on_a_handle_gives_the_default() {
    let (mut harness, id) = standard();
    let from = handle(&harness, 3);
    drag(&mut harness, from, from - Vec2::new(0.0, 40.0));
    assert_ne!(value(&harness, id, POINT[2].gain), 0.0);
    let at = handle(&harness, 3);
    frames(&mut harness, 40);
    double_click(&mut harness, at);
    assert_eq!(value(&harness, id, POINT[2].gain), 0.0);
    assert_eq!(points(&harness, id).len(), 5, "no new point");
}

#[test]
fn the_menu_of_a_handle_sets_the_type_and_removes_the_point() {
    let (mut harness, id) = standard();
    let at = handle(&harness, 1);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Low cut 24 dB/octave");
    frames(&mut harness, 2);
    let kind = value(&harness, id, POINT[0].kind);
    assert_eq!(kind, PointType::LowCut24.value());
    // A vertical drag of a cut changes Q and not the gain.
    let from = handle(&harness, 1);
    drag(&mut harness, from, from - Vec2::new(0.0, 25.0));
    assert!(value(&harness, id, POINT[0].q) > 1.0);
    assert_eq!(value(&harness, id, POINT[0].gain), 0.0);
    let at = handle(&harness, 1);
    assert!((at.y - (from.y - 25.0)).abs() < 1.0);
    right_click(&mut harness, at);
    let rects = rects_of(&harness, "Remove");
    let menu = rects
        .iter()
        .min_by(|a, b| a.center().distance(at).total_cmp(&b.center().distance(at)));
    let menu = menu.unwrap().center();
    click_at(&mut harness, menu, Modifiers::NONE);
    assert_eq!(points(&harness, id), [1, 2, 3, 4]);
}

#[test]
fn the_menu_of_the_picture_adds_and_sets_the_points() {
    let (mut harness, id) = standard();
    let at = free_place(&harness);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Add a point here");
    frames(&mut harness, 2);
    assert!(handle(&harness, 6).distance(at) < 1.0);
    let at = pos_at(control(&harness, PICTURE), 0.7, 0.2);
    right_click(&mut harness, at);
    let steps = depth(&harness);
    click_exact(&mut harness, "Set 3 points");
    frames(&mut harness, 2);
    assert_eq!(points(&harness, id), [0, 1, 2]);
    assert_eq!(depth(&harness), steps + 1);
    right_click(&mut harness, at);
    click_exact(&mut harness, "New EQs start with 3 points");
    frames(&mut harness, 2);
    assert_eq!(harness.state().settings.saved().eq_start_points, 3);
    let target = ChannelTarget::Master;
    let choice = DeviceChoice::Builtin(DeviceKind::Eq);
    let new = controller_mut(&mut harness)
        .insert_device(target, None, &choice)
        .unwrap();
    assert_eq!(points(&harness, new), [0, 1, 2]);
}

#[test]
fn the_keys_move_the_point_only_while_the_pointer_is_on_the_panel() {
    let (mut harness, id) = standard();
    let at = handle(&harness, 3);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    let [freq, gain, q] = [POINT[2].freq, POINT[2].gain, POINT[2].q];
    assert!((value(&harness, id, freq) - 1_059.46).abs() < 0.1);
    assert_eq!(value(&harness, id, gain), 0.5);
    assert!((value(&harness, id, q) - 2.0_f32.powf(1.0 / 6.0)).abs() < 1e-3);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    assert!((value(&harness, id, gain) - 0.4).abs() < 1e-5);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, POINT[2].state), eq::STATE_OFF);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, POINT[2].state), eq::STATE_ON);
    // Without the pointer on the panel, Delete removes the device.
    let away = panel(&harness).left_top() + Vec2::new(200.0, -80.0);
    hover(&mut harness, away);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert!(controller(&harness).project().device(id).is_none());
}

/// Delete on the last point and one time more keeps the device, and the
/// automation of a removed point stays. The next new point does not take a
/// place with automation.
#[test]
fn removed_points_keep_the_device_and_the_automation() {
    let (mut harness, id) = standard();
    let target = AutomationTarget::Device(id, POINT[2].gain);
    let channel = controller(&harness).project().device_channel(id).unwrap();
    controller_mut(&mut harness)
        .add_automation_lane(AutomationOwner::of_channel(channel), target)
        .unwrap();
    frames(&mut harness, 2);
    for number in 1..=POINTS {
        let chip = rects_of(&harness, &format!("Point {number}"));
        let Some(chip) = chip.first() else { continue };
        click_at(&mut harness, chip.center(), Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
    }
    assert!(points(&harness, id).is_empty());
    let has_lane = |h: &Window| {
        let project = controller(h).project();
        project.all_lanes().any(|lane| lane.target == target)
    };
    assert!(has_lane(&harness));
    for _ in 0..3 {
        let at = free_place(&harness) + Vec2::new(30.0 * points(&harness, id).len() as f32, 0.0);
        double_click(&mut harness, at);
        frames(&mut harness, 40);
    }
    assert_eq!(points(&harness, id), [0, 1, 3]);
}

#[test]
fn listen_works_only_while_the_button_is_down() {
    let (mut harness, id) = standard();
    let at = control(&harness, "Listen").center();
    let steps = depth(&harness);
    let mut events = ui_driver::click_events(at, PointerButton::Primary, Modifiers::NONE, 1);
    let release = events
        .iter()
        .position(|list| {
            (list.iter()).any(|e| matches!(e, Event::PointerButton { pressed: false, .. }))
        })
        .unwrap();
    let release = events.split_off(release);
    play(&mut harness, events);
    frames(&mut harness, 5);
    assert_eq!(controller(&harness).eq_listening(), Some((id, 0)));
    play(&mut harness, release);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).eq_listening(), None);
    assert_eq!(depth(&harness), steps);
}

/// No control moves when a point is selected, changes its type or goes away.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [PICTURE, "Listen", "Remove", "Large"];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    let edit = |h: &mut Window, changes: &[(usize, f32)]| {
        controller_mut(h).edit_device(id, "Edit", changes).unwrap();
        frames(h, 2);
    };
    for kind in PointType::ALL {
        edit(&mut harness, &[(POINT[0].kind, kind.value())]);
        assert_eq!(places(&harness), before, "{}", kind.name());
    }
    edit(
        &mut harness,
        &[(POINT[0].freq, 20_000.0), (POINT[0].gain, -18.0)],
    );
    assert_eq!(places(&harness), before);
    let none: Vec<_> = POINT.iter().map(|p| (p.state, eq::STATE_NONE)).collect();
    edit(&mut harness, &none);
    assert_eq!(places(&harness), before);
}

#[test]
fn the_large_view_has_the_same_points_and_closes_with_the_device() {
    let (mut harness, id) = standard();
    click_exact(&mut harness, "Large");
    frames(&mut harness, 3);
    let pictures = rects_of(&harness, PICTURE);
    assert_eq!(pictures.len(), 2);
    let large = *pictures
        .iter()
        .max_by(|a, b| a.width().total_cmp(&b.width()))
        .unwrap();
    assert!(large.width() > 800.0 && large.height() > 250.0, "{large:?}");
    double_click(&mut harness, pos_at(large, 0.4, 0.2));
    assert_eq!(points(&harness, id).len(), 6);
    // The spectrum follows the open window, also when the panel shows no EQ.
    assert_eq!(controller(&harness).scope(), Some(id));
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    frames(&mut harness, 3);
    assert_eq!(rects_of(&harness, PICTURE).len(), 1);
    assert_eq!(controller(&harness).scope(), Some(id));
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, PICTURE).is_empty());
}

/// The panel fits into the device area of a small window, also with large text.
#[test]
fn the_panel_fits_a_small_window() {
    for zoom in [1.0, 1.25] {
        let (harness, _) = eq_window(Vec2::new(1100.0, 700.0), |s| s.zoom = zoom);
        let panel = panel(&harness);
        for label in [PICTURE, "Remove", "Listen", "Large"] {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, PICTURE).height() >= 100.0);
    }
}
