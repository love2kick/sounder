//! Window tests of phase 165: the distortion with its bands on the picture.

use sounder_dsp::effects::crossover::MIN_RATIO;
use sounder_dsp::effects::distortion::{
    BAND, COUNT, Kind, MIX, OUTPUT, SPLIT, STATE_BYPASS, STATE_MUTE, STATE_ON,
};
use sounder_engine::ChannelTarget;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

mod rate;

type Window = Harness<'static, SounderApp>;

/// The names of the pictures for the clicks.
const PICTURE: &str = "Distortion picture";
const CURVE: &str = "Transfer curve";

/// Open a window with a new distortion on a new track.
fn distortion_window(
    size: Vec2,
    kind: NewTrack,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    let mut harness = window_with(change);
    harness.set_size(size);
    let track = controller_mut(&mut harness).add_track(kind, None).unwrap();
    let target = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(DeviceKind::Distortion);
    let id = controller_mut(&mut harness)
        .insert_device(target, None, &choice)
        .unwrap();
    harness.state_mut().devices.select_device(target, id);
    wait_for(&mut harness, "the panel", |h| {
        !rects_of(h, PICTURE).is_empty()
    });
    frames(&mut harness, 4);
    (harness, id)
}

/// A window with the 2 bands of a new device.
fn standard() -> (Window, DeviceId) {
    distortion_window(SIZE, NewTrack::Midi(None), |_| {})
}

/// A window with 4 bands: splits at 150 Hz, 1 kHz and 5 kHz.
fn four_bands() -> (Window, DeviceId) {
    let (mut harness, id) = standard();
    let splits = [(COUNT, 3.0), (SPLIT + 1, 1_000.0), (SPLIT + 2, 5_000.0)];
    edit(&mut harness, id, &splits);
    (harness, id)
}

fn edit(harness: &mut Window, id: DeviceId, changes: &[(usize, f32)]) {
    controller_mut(harness)
        .edit_device(id, "Edit", changes)
        .unwrap();
    frames(harness, 2);
}

fn values(harness: &Window, id: DeviceId) -> Vec<f32> {
    let device = controller(harness).project().device(id);
    device.unwrap().params.clone()
}

fn value(harness: &Window, id: DeviceId, index: usize) -> f32 {
    values(harness, id)[index]
}

/// The number of bands that run.
fn bands(harness: &Window, id: DeviceId) -> usize {
    value(harness, id, COUNT) as usize + 1
}

/// The controls `label` in the device panel.
fn in_panel(harness: &Window, label: &str) -> Vec<Rect> {
    let panel = panel(harness);
    let mut found = rects_of(harness, label);
    found.retain(|rect| panel.contains(rect.center()));
    found
}

/// The control `label` in the device panel.
fn control(harness: &Window, label: &str) -> Rect {
    let found = in_panel(harness, label);
    assert_eq!(found.len(), 1, "{label}: {found:?}");
    found[0]
}

/// The highest control `label` in the device panel: the button of the page
/// "Drive" and not its knob.
fn top_control(harness: &Window, label: &str) -> Rect {
    let found = in_panel(harness, label);
    let top = found.into_iter().min_by(|a, b| a.top().total_cmp(&b.top()));
    top.unwrap_or_else(|| panic!("no {label}"))
}

fn handle(harness: &Window, number: usize) -> Pos2 {
    control(harness, &format!("Band {number} handle")).center()
}

fn split_line(harness: &Window, number: usize) -> Pos2 {
    control(harness, &format!("Split {number} line")).center()
}

/// The place of a frequency on the picture (20 Hz to 20 kHz), at `y` from 0 to 1.
fn place(harness: &Window, hz: f32, y: f32) -> Pos2 {
    let area = control(harness, PICTURE);
    let x = (hz / 20.0).ln() / 1_000.0_f32.ln();
    area.min + area.size() * Vec2::new(x, y)
}

fn click(harness: &mut Window, label: &str) {
    let at = control(harness, label).center();
    click_at(harness, at, Modifiers::NONE);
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

/// Turn the wheel up by 50 points at `at` and wait for the end of the movement.
fn wheel(harness: &mut Window, at: Pos2) {
    hover(harness, at);
    harness.input_mut().events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: Vec2::new(0.0, 50.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
        source: egui::MouseWheelSource::Wheel,
    });
    frames(harness, 20);
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

fn undo(harness: &mut Window) {
    controller_mut(harness).undo().unwrap();
    frames(harness, 2);
}

#[test]
fn a_double_click_splits_a_band_in_one_undo_step() {
    let (mut harness, id) = standard();
    assert_eq!(bands(&harness, id), 2, "a new device has 2 bands");
    let before = values(&harness, id);
    let steps = depth(&harness);
    let at = place(&harness, 2_000.0, 0.6);
    double_click(&mut harness, at);
    assert_eq!(bands(&harness, id), 3);
    let split = value(&harness, id, SPLIT + 1);
    assert!((split / 2_000.0 - 1.0).abs() < 0.03, "{split} Hz");
    assert_eq!(value(&harness, id, SPLIT), before[SPLIT]);
    assert_eq!(depth(&harness), steps + 1);
    // The new band is the selected one: Delete removes it, not the device.
    edit(&mut harness, id, &[(BAND[2].drive, 33.0)]);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(bands(&harness, id), 2);
    assert_eq!(value(&harness, id, BAND[1].drive), before[BAND[1].drive]);
    undo(&mut harness);
    assert_eq!(value(&harness, id, BAND[2].drive), 33.0);
    assert_eq!(bands(&harness, id), 3);
    undo(&mut harness);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);
}

#[test]
fn a_split_of_a_low_band_moves_the_values_up() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(BAND[1].drive, 20.0)]);
    let at = place(&harness, 60.0, 0.6);
    double_click(&mut harness, at);
    assert_eq!(bands(&harness, id), 3);
    assert_eq!(value(&harness, id, BAND[2].drive), 20.0);
    let clean = Kind::Clean.value();
    assert_eq!(value(&harness, id, BAND[0].kind), clean);
    assert_eq!(value(&harness, id, BAND[1].kind), clean);
}

#[test]
fn the_fifth_band_and_the_last_band_give_a_text() {
    let (mut harness, id) = standard();
    for number in 3..=4 {
        click(&mut harness, &format!("Add band {number}"));
        frames(&mut harness, 2);
    }
    assert_eq!(bands(&harness, id), 4);
    let steps = depth(&harness);
    let at = place(&harness, 60.0, 0.6);
    double_click(&mut harness, at);
    assert_eq!(depth(&harness), steps);
    let text = "All 4 bands are in use. Remove a band first.";
    assert!(shows_text(&harness, text));
    hover(&mut harness, at);
    for _ in 0..5 {
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
    }
    assert_eq!(bands(&harness, id), 1, "the device and one band stay");
    let text = "The last band stays. Set its type to Clean, or remove the device.";
    assert!(shows_text(&harness, text));
}

#[test]
fn a_drag_of_a_handle_changes_the_level_in_one_undo_step_and_shift_is_fine() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    let from = handle(&harness, 2);
    let to = from + Vec2::new(15.0, 30.0);
    drag(&mut harness, from, to);
    let moved = handle(&harness, 2);
    assert!((moved.y - to.y).abs() < 1.0, "{moved:?}, {to:?}");
    assert!((moved.x - from.x).abs() < 0.1, "a handle moves up and down");
    let level = value(&harness, id, BAND[1].level);
    assert!(level < -5.0, "{level} dB");
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);

    let events = ui_driver::drag_events(from, to, Modifiers::SHIFT);
    play(&mut harness, events);
    frames(&mut harness, 2);
    let fine = value(&harness, id, BAND[1].level);
    assert!(fine < -0.1 && fine > level / 3.0, "{fine} dB");
}

/// A drag past the edges of the picture stops at the limits, and the handle
/// stays in the picture.
#[test]
fn drags_past_the_edges_stop_at_the_limits() {
    let (mut harness, id) = standard();
    let area = control(&harness, PICTURE);
    let level = BAND[1].level;
    for (y, limit) in [(area.top() - 60.0, 12.0), (area.bottom() + 60.0, -36.0)] {
        let from = handle(&harness, 2);
        drag(&mut harness, from, Pos2::new(from.x, y));
        assert_eq!(value(&harness, id, level), limit);
        assert!(area.contains(handle(&harness, 2)));
        frames(&mut harness, 40);
    }
    for (x, limit) in [(area.left() - 60.0, 40.0), (area.right() + 60.0, 16_000.0)] {
        let from = split_line(&harness, 1);
        drag(&mut harness, from, Pos2::new(x, from.y));
        let split = value(&harness, id, SPLIT);
        assert!((split / limit - 1.0).abs() < 1e-4, "{split} Hz");
        assert!(area.contains(split_line(&harness, 1)));
        frames(&mut harness, 40);
    }
}

#[test]
fn a_split_line_stops_at_its_neighbor() {
    let (mut harness, id) = four_bands();
    let (before, steps) = (values(&harness, id), depth(&harness));
    let from = split_line(&harness, 1);
    let to = place(&harness, 3_000.0, 0.5);
    drag(&mut harness, from, Pos2::new(to.x, from.y));
    let after = values(&harness, id);
    let ratio = after[SPLIT + 1] / after[SPLIT];
    assert!(
        ratio > MIN_RATIO - 1e-3 && ratio < MIN_RATIO + 0.01,
        "{ratio}"
    );
    assert_eq!(after[SPLIT + 1..=SPLIT + 2], before[SPLIT + 1..=SPLIT + 2]);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);
    controller_mut(&mut harness).redo().unwrap();
    // The line next to its neighbor takes the pointer again.
    frames(&mut harness, 40);
    let from = split_line(&harness, 1) - Vec2::new(4.0, 0.0);
    let to = place(&harness, 300.0, 0.5);
    drag(&mut harness, from, Pos2::new(to.x - 4.0, from.y));
    let split = value(&harness, id, SPLIT);
    assert!((split / 300.0 - 1.0).abs() < 0.05, "{split} Hz");
}

#[test]
fn the_menu_of_a_split_line_removes_it() {
    let (mut harness, id) = four_bands();
    edit(
        &mut harness,
        id,
        &[(BAND[0].drive, 5.0), (BAND[2].drive, 7.0)],
    );
    let at = split_line(&harness, 2) + Vec2::new(0.0, 20.0);
    right_click(&mut harness, at);
    let near = |a: &Rect| a.center().distance(at);
    let rects = rects_of(&harness, "Remove");
    let menu = rects.iter().min_by(|a, b| near(a).total_cmp(&near(b)));
    let menu = menu.unwrap().center();
    click_at(&mut harness, menu, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(bands(&harness, id), 3);
    assert_eq!(value(&harness, id, SPLIT), 150.0);
    assert_eq!(value(&harness, id, SPLIT + 1), 5_000.0);
    assert_eq!(value(&harness, id, BAND[0].drive), 5.0);
    assert_ne!(value(&harness, id, BAND[2].drive), 7.0);
}

#[test]
fn the_wheel_and_a_drag_with_alt_change_only_the_drive() {
    let (mut harness, id) = standard();
    let before = values(&harness, id);
    let drive = BAND[1].drive;
    let at = handle(&harness, 2);
    wheel(&mut harness, at);
    let first = value(&harness, id, drive);
    assert!((first - before[drive] - 1.0).abs() < 0.05, "{first} dB");
    // Also on the area of the band, away from the handle.
    let area = place(&harness, 8_000.0, 0.15);
    wheel(&mut harness, area);
    let second = value(&harness, id, drive);
    assert!((second - first - 1.0).abs() < 0.05, "{second} dB");
    let events = ui_driver::drag_events(at, at + Vec2::new(30.0, 40.0), Modifiers::ALT);
    play(&mut harness, events);
    frames(&mut harness, 1);
    assert!(value(&harness, id, drive) < second - 5.0);
    // A clean band has no drive.
    let clean = place(&harness, 50.0, 0.15);
    wheel(&mut harness, clean);
    for (index, (a, b)) in before.iter().zip(values(&harness, id)).enumerate() {
        assert!(index == drive || *a == b, "parameter {index}");
    }
}

#[test]
fn a_double_click_on_a_handle_gives_0_db() {
    let (mut harness, id) = standard();
    let from = handle(&harness, 2);
    drag(&mut harness, from, from + Vec2::new(0.0, 25.0));
    assert_ne!(value(&harness, id, BAND[1].level), 0.0);
    let at = handle(&harness, 2);
    frames(&mut harness, 40);
    double_click(&mut harness, at);
    assert_eq!(value(&harness, id, BAND[1].level), 0.0);
    assert_eq!(bands(&harness, id), 2, "no new band");
}

#[test]
fn the_menu_of_a_band_changes_it() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    let at = handle(&harness, 2);
    let mut choose = |text: &str| {
        right_click(&mut harness, at);
        click_exact(&mut harness, text);
        frames(&mut harness, 2);
        values(&harness, id)
    };
    assert_eq!(choose("Crush")[BAND[1].kind], Kind::Crush.value());
    let first = choose("Copy this band to all bands");
    assert_eq!(first[BAND[0].kind], Kind::Crush.value());
    let split = choose("Split here");
    assert_eq!(split[COUNT], 2.0);
    assert_eq!(depth(&harness), steps + 3);
    // The menu of the picture splits at the pointer.
    let at = place(&harness, 60.0, 0.6);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Split here");
    frames(&mut harness, 2);
    let split = value(&harness, id, SPLIT);
    assert!((split / 60.0 - 1.0).abs() < 0.03, "{split} Hz");
    let at = place(&harness, 95.0, 0.6);
    right_click(&mut harness, at);
    click_exact(&mut harness, "Remove band");
    frames(&mut harness, 2);
    assert_eq!(bands(&harness, id), 3);
}

#[test]
fn drags_and_the_wheel_on_the_transfer_curve_change_the_curve() {
    let (mut harness, id) = standard();
    let before = values(&harness, id);
    let place = &BAND[1];
    let steps = depth(&harness);
    let at = control(&harness, CURVE).center();
    drag(&mut harness, at, at + Vec2::new(20.0, -20.0));
    // The first points of a drag tell it from a click.
    let change = value(&harness, id, place.drive) - before[place.drive];
    assert!((4.0..=5.0).contains(&change), "{change} dB");
    let bias = value(&harness, id, place.bias);
    assert!((0.16..=0.2).contains(&bias), "{bias}");
    assert_eq!(depth(&harness), steps + 1);
    wheel(&mut harness, at);
    let shape = value(&harness, id, place.shape);
    assert!((shape - 0.05).abs() < 0.01, "{shape}");
    frames(&mut harness, 40);
    double_click(&mut harness, at);
    assert_eq!(values(&harness, id), before);
    // The curve of a clean band stays.
    click(&mut harness, "Band 1");
    frames(&mut harness, 40);
    drag(&mut harness, at, at + Vec2::new(20.0, -20.0));
    assert_eq!(values(&harness, id), before);
}

#[test]
fn the_keys_change_the_band_only_while_the_pointer_is_on_the_panel() {
    let (mut harness, id) = standard();
    let at = place(&harness, 60.0, 0.6);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    press_key(&mut harness, Key::PageDown, Modifiers::SHIFT);
    let level = value(&harness, id, BAND[1].level);
    assert!((level + 0.6).abs() < 1e-4, "{level} dB");
    let drive = value(&harness, id, BAND[1].drive);
    assert!((drive - 12.9).abs() < 1e-4, "{drive} dB");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, BAND[1].state), STATE_BYPASS);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, BAND[1].state), STATE_ON);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(value(&harness, id, BAND[0].level), 0.5);
    // Without the pointer on the panel, Delete removes the device.
    let away = panel(&harness).left_top() + Vec2::new(200.0, -80.0);
    hover(&mut harness, away);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert!(controller(&harness).project().device(id).is_none());
}

#[test]
fn the_buttons_change_the_state_and_remove_the_band() {
    let (mut harness, id) = standard();
    let state = BAND[1].state;
    click(&mut harness, "Mute");
    assert_eq!(value(&harness, id, state), STATE_MUTE);
    click(&mut harness, "On");
    assert_eq!(value(&harness, id, state), STATE_ON);
    click(&mut harness, "On");
    assert_eq!(value(&harness, id, state), STATE_BYPASS);
    click(&mut harness, "Bypass");
    assert_eq!(value(&harness, id, state), STATE_ON);
    click(&mut harness, "Remove");
    assert_eq!(bands(&harness, id), 1);
}

/// The band that sounds alone in the window.
fn solo(harness: &Window) -> Option<(DeviceId, usize)> {
    controller(harness).band_solo()
}

/// Tell if a box in the color of the solo is at `at`.
fn has_solo_color(harness: &Window, at: Pos2) -> bool {
    let color = crate::gui::track_controls::SOLO_COLOR;
    let mut shapes = harness.output().shapes.iter();
    shapes.any(|clipped| match &clipped.shape {
        egui::Shape::Rect(shape) => shape.fill == color && shape.rect.contains(at),
        _ => false,
    })
}

/// A click on Solo turns it on, and a second click turns it off. Another band takes it.
#[test]
fn solo_is_a_switch_that_shows_on_its_band() {
    let (mut harness, id) = standard();
    let start = depth(&harness);
    let chip = control(&harness, "Band 2").center();
    let grip = handle(&harness, 2) + Vec2::new(5.0, 0.0);
    assert!(!has_solo_color(&harness, chip) && !has_solo_color(&harness, grip));
    click(&mut harness, "Solo");
    frames(&mut harness, 5);
    assert_eq!(solo(&harness), Some((id, 1)), "it stays after the click");
    assert_eq!(depth(&harness), start, "a solo is no edit");
    assert!(has_solo_color(&harness, chip) && has_solo_color(&harness, grip));
    // The text "Solo" in the picture does not cover the handle, at each level and width.
    for (split, level) in [
        (150.0, 0.0),
        (150.0, 12.0),
        (16_000.0, 12.0),
        (150.0, -36.0),
    ] {
        edit(&mut harness, id, &[(SPLIT, split), (BAND[1].level, level)]);
        let handle = Rect::from_center_size(handle(&harness, 2), Vec2::splat(6.0));
        let picture = control(&harness, PICTURE);
        let texts: Vec<Rect> = (harness.output().shapes.iter())
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Solo" => {
                    Some(text.visual_bounding_rect())
                }
                _ => None,
            })
            .filter(|rect| picture.contains(rect.center()))
            .collect();
        assert_eq!(texts.len(), 1, "{split} {level}");
        assert!(
            picture.expand(1.0).contains_rect(texts[0]),
            "{split} {level}"
        );
        assert!(!texts[0].intersects(handle), "{split} {level}: {texts:?}");
    }
    edit(&mut harness, id, &[(SPLIT, 150.0), (BAND[1].level, 0.0)]);
    let (before, steps) = (values(&harness, id), depth(&harness));
    // The other band shows no solo, and a click on Solo moves it there.
    click(&mut harness, "Band 1");
    let first = control(&harness, "Band 1").center();
    assert!(!has_solo_color(&harness, first) && has_solo_color(&harness, chip));
    click(&mut harness, "Solo");
    assert_eq!(solo(&harness), Some((id, 0)));
    click(&mut harness, "Solo");
    assert_eq!(solo(&harness), None);
    // The menu of the band has it too.
    for expected in [Some((id, 1)), None] {
        let at = handle(&harness, 2);
        right_click(&mut harness, at);
        let near = |a: &Rect| a.center().distance(at);
        let rects = rects_of(&harness, "Solo");
        let item = rects.iter().min_by(|a, b| near(a).total_cmp(&near(b)));
        let item = item.unwrap().center();
        click_at(&mut harness, item, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(solo(&harness), expected);
    }
    assert_eq!((values(&harness, id), depth(&harness)), (before, steps));
}

/// The status bar tells the solo in each view, and a click there ends it. An
/// end of the band or of the device ends the solo.
#[test]
fn a_solo_cannot_stay_without_a_sign() {
    let (mut harness, id) = standard();
    let text = "Solo: band 2 of Distortion";
    click(&mut harness, "Solo");
    frames(&mut harness, 2);
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 3);
    let status = rects_of(&harness, text)[0].center();
    click_at(&mut harness, status, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(solo(&harness), None);
    assert!(rects_of(&harness, text).is_empty());

    harness.state_mut().view = View::Session;
    wait_for(&mut harness, "the panel", |h| {
        !rects_of(h, PICTURE).is_empty()
    });
    click(&mut harness, "Solo");
    click(&mut harness, "Remove");
    assert_eq!(solo(&harness), None);
    undo(&mut harness);
    click(&mut harness, "Band 1");
    click(&mut harness, "Solo");
    assert_eq!(solo(&harness), Some((id, 0)));
    controller_mut(&mut harness)
        .set_device_bypass(id, true)
        .unwrap();
    wait_for(&mut harness, "the end of the solo", |h| {
        solo(h).is_none() && rects_of(h, "Solo: band 1 of Distortion").is_empty()
    });
}

/// The page has the gate, the dynamics, the feedback and the width of the
/// selected band. Only the page changes: all other controls stay in place.
#[test]
fn the_page_dynamics_changes_the_selected_band() {
    let (mut harness, id) = standard();
    let labels = [
        PICTURE, CURVE, "Drive", "Dynamics", "Level", "Solo", "Large", "Output", "Mix all",
    ];
    // The page has a control with the name of its button.
    let places = |h: &Window| labels.map(|label| top_control(h, label));
    let before = places(&harness);
    assert!(in_panel(&harness, "Gate").is_empty());
    let steps = depth(&harness);
    let tab = top_control(&harness, "Dynamics").center();
    click_at(&mut harness, tab, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(places(&harness), before);
    assert!(in_panel(&harness, "Type").is_empty() && in_panel(&harness, "Bias").is_empty());
    assert_eq!(depth(&harness), steps, "a page is no edit");
    for (label, index) in [
        ("Gate", BAND[1].gate),
        ("Feedback", BAND[1].feedback),
        ("Amount", BAND[1].gate_amount),
        ("Release", BAND[1].gate_release),
        ("Freq", BAND[1].feedback_freq),
        ("Spread", BAND[1].spread),
        ("Width", BAND[1].width),
        ("Dynamics", BAND[1].dynamics),
    ] {
        let old = value(&harness, id, index);
        let steps = depth(&harness);
        let rects = in_panel(&harness, label);
        // Under the button of the page.
        let knob = rects.iter().max_by(|a, b| a.top().total_cmp(&b.top()));
        let at = knob.unwrap().center();
        let down = if label == "Amount" { 40.0 } else { -40.0 };
        drag(&mut harness, at, at + Vec2::new(0.0, down));
        assert_ne!(value(&harness, id, index), old, "{label}");
        assert_eq!(depth(&harness), steps + 1, "{label}");
        assert_eq!(places(&harness), before, "{label}");
    }
    // The page stays for another band, and its values are the ones of the band.
    click(&mut harness, "Band 1");
    assert_eq!(in_panel(&harness, "Gate").len(), 1);
    assert_eq!(value(&harness, id, BAND[0].gate), -80.0);
    let tab = top_control(&harness, "Drive").center();
    click_at(&mut harness, tab, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(in_panel(&harness, "Type").len(), 1);
    assert_eq!(places(&harness), before);
}

/// The live level is the thick part of the transfer curve: +12 dB after a
/// drive of 18 dB is an input of -6 dB, the inner half of the curve.
#[test]
fn the_level_shows_on_the_transfer_curve() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(BAND[1].drive, 18.0)]);
    let curve = control(&harness, CURVE);
    let thick = |h: &Window| -> Option<Rect> {
        let mut shapes = h.output().shapes.iter();
        shapes.find_map(|clipped| match &clipped.shape {
            egui::Shape::Path(path) if path.stroke.width == 3.5 => {
                Some(Rect::from_points(&path.points))
            }
            _ => None,
        })
    };
    assert_eq!(thick(&harness), None);
    let report = |h: &mut Window, display: f32| {
        let status = sounder_engine::DeviceStatus {
            peak: 0.5,
            reduction: 0.0,
            load: 0.0,
            display,
            loudness: None,
        };
        controller_mut(h).report_device(id, status);
        frames(h, 1);
        thick(h)
    };
    let part = report(&mut harness, 12.0).unwrap();
    assert!(
        (part.width() / curve.width() - 0.5).abs() < 0.02,
        "{part:?}"
    );
    assert!((part.center().x - curve.center().x).abs() < 1.0);
    assert_eq!(report(&mut harness, f32::NAN), None);
}

/// A control without an effect tells the reason.
#[test]
fn controls_without_an_effect_tell_the_reason() {
    let (mut harness, id) = standard();
    let tells = |h: &mut Window, name: &str, reason: &str| {
        // The page "Drive" has a control with its name under its button.
        let rects = in_panel(h, name);
        let lowest = rects.iter().max_by(|a, b| a.top().total_cmp(&b.top()));
        hover(h, lowest.unwrap().center());
        wait_for(h, reason, |h| shows_text(h, reason));
    };
    tells(
        &mut harness,
        "Cutoff",
        "The filter is off. Select a filter.",
    );
    click(&mut harness, "Band 1");
    tells(&mut harness, "Drive", "Clean has no drive. Select a type.");
    edit(&mut harness, id, &[(BAND[0].state, STATE_BYPASS)]);
    tells(&mut harness, "Level", "This band is bypassed. Click On.");
    edit(&mut harness, id, &[(BAND[0].state, STATE_MUTE)]);
    tells(&mut harness, "Level", "This band is muted. Click On.");
    edit(&mut harness, id, &[(BAND[0].state, STATE_ON)]);
    let at = control(&harness, "Level").center();
    hover(&mut harness, at);
    wait_for(&mut harness, "no reason", |h| {
        !shows_text(h, "This band is muted. Click On.")
    });
}

/// "Go to the knob" of an automation lane opens the band and the page of the knob.
#[test]
fn a_look_for_a_knob_opens_its_band_and_page() {
    let (mut harness, id) = standard();
    let channel = controller(&harness).project().device_channel(id).unwrap();
    for (index, label) in [(BAND[0].feedback, "Feedback"), (BAND[1].bias, "Bias")] {
        let target = sounder_model::AutomationTarget::Device(id, index);
        crate::gui::knob_link::go(&harness.ctx, channel, target, egui::Color32::RED);
        wait_for(&mut harness, label, |h| in_panel(h, label).len() == 1);
        let at = control(&harness, label).center();
        drag(&mut harness, at, at + Vec2::new(0.0, -30.0));
        let value = value(&harness, id, index);
        assert!(value > 0.0, "{label}: {value}");
    }
}

/// The controls of the gate and of the feedback tell when they have no effect.
#[test]
fn the_page_dynamics_tells_what_is_off() {
    let (mut harness, id) = standard();
    click(&mut harness, "Dynamics");
    frames(&mut harness, 2);
    let gate = "The gate is off. Turn \"Gate\" up from -80 dB.";
    let feedback = "The feedback is off. Turn \"Feedback\" up.";
    let cases = [
        ("Amount", gate),
        ("Release", gate),
        ("Freq", feedback),
        ("Spread", feedback),
    ];
    for (name, reason) in cases {
        let at = control(&harness, name).center();
        hover(&mut harness, at);
        wait_for(&mut harness, reason, |h| shows_text(h, reason));
    }
    edit(
        &mut harness,
        id,
        &[(BAND[1].gate, -40.0), (BAND[1].feedback, 0.5)],
    );
    for (name, reason) in cases {
        let at = control(&harness, name).center();
        hover(&mut harness, at);
        wait_for(&mut harness, "no reason", |h| !shows_text(h, reason));
    }
    // A clean band has these functions too.
    edit(&mut harness, id, &[(BAND[1].kind, Kind::Clean.value())]);
    let at = control(&harness, "Gate").center();
    hover(&mut harness, at);
    frames(&mut harness, 5);
    assert!(!shows_text(&harness, "Clean has no drive. Select a type."));
}

/// No control moves when a band is selected, changes its type or goes away.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [
        PICTURE, CURVE, "Solo", "Remove", "Mute", "Large", "2x", "4x", "Output",
    ];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    for kind in Kind::ALL {
        edit(&mut harness, id, &[(BAND[1].kind, kind.value())]);
        assert_eq!(places(&harness), before, "{}", kind.name());
    }
    for state in [STATE_BYPASS, STATE_MUTE, STATE_ON] {
        edit(&mut harness, id, &[(BAND[1].state, state)]);
        assert_eq!(places(&harness), before);
    }
    let long = [
        (BAND[1].drive, 48.0),
        (BAND[1].level, -36.0),
        (BAND[1].bias, -1.0),
        (BAND[1].cutoff, 20_000.0),
        (OUTPUT, -24.0),
        (MIX, 0.0),
    ];
    edit(&mut harness, id, &long);
    assert_eq!(places(&harness), before);
    for count in [3.0, 0.0] {
        edit(&mut harness, id, &[(COUNT, count)]);
        assert_eq!(places(&harness), before, "{count}");
    }
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    frames(&mut harness, 3);
    let pictures = rects_of(&harness, PICTURE);
    assert_eq!(pictures.len(), 2);
    let widest = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *pictures.iter().max_by(widest).unwrap();
    assert!(large.width() > 600.0 && large.height() > 250.0, "{large:?}");
    double_click(&mut harness, large.min + large.size() * Vec2::new(0.8, 0.2));
    assert_eq!(bands(&harness, id), 3);
    assert_eq!(controller(&harness).scope(), Some(id));
    // The large view shows both pages in one row. The panel shows one.
    let gates = rects_of(&harness, "Amount");
    assert_eq!(gates.len(), 1);
    let types = rects_of(&harness, "Type");
    assert_eq!(types.len(), 2);
    let row = types.iter().any(|t| (t.top() - gates[0].top()).abs() < 1.0);
    assert!(row, "{types:?} {gates:?}");
    // The last control of the row stays under the transfer curve.
    let in_row = |r: &&Rect| (r.top() - gates[0].top()).abs() < 1.0;
    let widths = rects_of(&harness, "Width");
    let width = widths.iter().find(in_row).unwrap();
    let curves = rects_of(&harness, CURVE);
    let end = curves.iter().map(|r| r.right()).fold(0.0, f32::max);
    assert!(
        width.left() > gates[0].right() && width.right() <= end + 1.0,
        "{width:?} {end}"
    );
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, PICTURE).is_empty());
}

/// The panel works on an audio track, fits into the device area of a small
/// window, also with large text, and paints in each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    let zooms = [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ];
    for (zoom, theme) in zooms {
        let (mut harness, _) = distortion_window(Vec2::new(1100.0, 700.0), NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in [
            PICTURE, CURVE, "Remove", "Solo", "Large", "2x", "4x", "Dynamics", "Output",
        ] {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, PICTURE).height() >= 79.0);
        click(&mut harness, "Dynamics");
        frames(&mut harness, 2);
        for label in [
            "Gate", "Amount", "Release", "Feedback", "Freq", "Spread", "Width",
        ] {
            let rect = control(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_distortion_panel() {
    let (mut harness, id) = four_bands();
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!(
        "panel with 4 bands: {:.2} ms of {with:.2} ms",
        with - without
    );
    assert!(with - without < 1.0);
}
