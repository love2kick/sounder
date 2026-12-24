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
    assert!((ratio - MIN_RATIO).abs() < 1e-3, "{ratio}");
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

#[test]
fn solo_works_only_while_the_button_is_down() {
    let (mut harness, id) = standard();
    let at = control(&harness, "Solo").center();
    let steps = depth(&harness);
    let mut events = ui_driver::click_events(at, PointerButton::Primary, Modifiers::NONE, 1);
    let is_release = |e: &Event| matches!(e, Event::PointerButton { pressed: false, .. });
    let release = events.iter().position(|list| list.iter().any(is_release));
    let release = events.split_off(release.unwrap());
    play(&mut harness, events);
    wait_for(&mut harness, "the solo", |h| {
        controller(h).distortion_solo() == Some((id, 1))
    });
    play(&mut harness, release);
    wait_for(&mut harness, "all bands", |h| {
        controller(h).distortion_solo().is_none()
    });
    assert_eq!(depth(&harness), steps);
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
        let at = control(h, name).center();
        hover(h, at);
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

/// No control moves when a band is selected, changes its type or goes away.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [PICTURE, CURVE, "Solo", "Remove", "Mute", "Large", "Output"];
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
        let (harness, _) = distortion_window(Vec2::new(1100.0, 700.0), NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in [PICTURE, CURVE, "Remove", "Solo", "Large", "Drive", "Output"] {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, PICTURE).height() >= 79.0);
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
