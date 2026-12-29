//! Window tests of the grain delay (phase 175): the buttons, the handles, the keys, and the
//! grains of now.

use sounder_dsp::effects::grain_delay::{
    FEEDBACK, FREQUENCY, GRAINS, MIX, PARAMS, PITCH, RANDOM_PITCH, REVERSE, SPRAY, SPREAD, SYNC,
    TIME,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{Grain, TRACE_GRAINS, TracePoint, Unit};
use sounder_model::DeviceKind;

use super::filter_panel::{dots, report_point};
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, click, control, depth, device_window, double_click, drag_by, edit, hover, menu, undo,
    value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

const FIELD: &str = "Grain time picture";
const SIDES: &str = "Grain stereo picture";

const FIXED: [&str; 15] = [
    FIELD,
    SIDES,
    "2 grains",
    "4 grains",
    "8 grains",
    "Large",
    "Time",
    "Spray",
    "Frequency",
    "Pitch",
    "Random",
    "Reverse",
    "Spread",
    "Feedback",
    "Mix",
];

const HANDLES: [&str; 4] = [
    "Time handle",
    "Spray handle",
    "Mix handle",
    "Feedback handle",
];

fn open() -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(DeviceKind::GrainDelay, FIELD, super::SIZE, track, |_| {})
}

/// A point of the engine with `count` grains.
fn point(count: usize) -> TracePoint {
    TracePoint {
        seconds: 0.03,
        level: -12.0,
        parts: sounder_dsp::SoundParts::Grains(std::array::from_fn(|n| {
            (n < count).then_some(Grain {
                delay: 0.25,
                length: 0.05,
                age: 0.5,
                speed: if n % 2 == 0 { 2.0 } else { -2.0 },
                pan: n as f32 / 8.0,
            })
        })),
        ..TracePoint::SILENCE
    }
}

/// The places of the dots in the grains of the picture of the time.
fn grains(h: &Window) -> Vec<Pos2> {
    let area = control(h, FIELD);
    let shapes = h.output().shapes.iter();
    let circles = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Circle(circle) if area.expand(1.0).contains_rect(clipped.clip_rect) => {
            (circle.radius == 2.0).then_some(circle.center)
        }
        _ => None,
    });
    circles.collect()
}

#[test]
fn each_number_of_grains_has_a_button_with_one_undo_step() {
    let (mut harness, id) = open();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    for (name, step) in [("8 grains", 2.0), ("4 grains", 1.0), ("2 grains", 0.0)] {
        let steps = depth(&harness);
        click(&mut harness, name);
        assert_eq!(value(&harness, id, GRAINS), step);
        click(&mut harness, name);
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
}

/// Each handle changes its values in one undo step, slower with Shift, and a double-click
/// gives the defaults back.
#[test]
fn the_handles_change_the_values() {
    for (name, by, changed) in [
        ("Time handle", Vec2::new(40.0, -20.0), &[TIME, PITCH][..]),
        (
            "Spray handle",
            Vec2::new(60.0, -20.0),
            &[SPRAY, RANDOM_PITCH],
        ),
        ("Mix handle", Vec2::new(-20.0, -15.0), &[MIX, SPREAD]),
        ("Feedback handle", Vec2::new(0.0, -10.0), &[FEEDBACK]),
    ] {
        let (mut harness, id) = open();
        edit(&mut harness, id, &[(SPREAD, 0.5)]);
        let start = values(&harness, id);
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        let far = values(&harness, id);
        for index in 0..PARAMS.len() {
            let is_changed = far[index] != start[index];
            assert_eq!(is_changed, changed.contains(&index), "{name} {index}");
        }
        undo(&mut harness);
        assert_eq!(values(&harness, id), start, "{name}");
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let near = values(&harness, id);
        for index in changed {
            let place = |values: &[f32]| PARAMS[*index].to_normalized(values[*index]);
            let part = (place(&near) - place(&start)) / (place(&far) - place(&start));
            // Shift also gives whole semitones, so a short way can change nothing.
            let least = if PARAMS[*index].unit == Unit::Semitones {
                0.0
            } else {
                f32::MIN_POSITIVE
            };
            assert!(part >= least && part < 0.4, "{name} {index}: {part}");
        }
        double_click(&mut harness, name);
        for index in changed {
            let default = PARAMS[*index].default;
            assert_eq!(value(&harness, id, *index), default, "{name}");
        }
    }
}

/// The handle of the time follows the pointer: seconds and semitones, or note values.
#[test]
fn the_time_handle_goes_to_the_place_of_the_pointer() {
    let (mut harness, id) = open();
    let size = control(&harness, FIELD).size();
    // The picture has 76 semitones.
    let by = Vec2::new(0.0, -12.0 / 76.0 * size.y);
    drag_by(&mut harness, "Time handle", by, Modifiers::NONE);
    // Only whole semitones. The frame of the picture is a little smaller than the picture.
    let pitch = value(&harness, id, PITCH);
    assert!(
        pitch.fract() == 0.0 && (pitch - 12.0).abs() <= 1.0,
        "{pitch}"
    );
    edit(&mut harness, id, &[(SYNC, 2.0)]);
    let time = value(&harness, id, TIME);
    let right = Vec2::new(0.15 * size.x, 0.0);
    drag_by(&mut harness, "Time handle", right, Modifiers::NONE);
    assert!(value(&harness, id, SYNC) > 2.0);
    assert_eq!(value(&harness, id, PITCH), pitch);
    assert_eq!(value(&harness, id, TIME), time);
}

#[test]
fn the_wheel_and_the_menu_change_the_values() {
    let (mut harness, id) = open();
    for name in [FIELD, SIDES] {
        let before = value(&harness, id, FEEDBACK);
        let area = control(&harness, name);
        let at = area.min + area.size() * Vec2::new(0.5, 0.9);
        wheel(&mut harness, at);
        assert_ne!(value(&harness, id, FEEDBACK), before, "{name}");
    }
    edit(
        &mut harness,
        id,
        &[
            (FEEDBACK, PARAMS[FEEDBACK].default),
            (TIME, 0.4),
            (PITCH, 5.0),
            (FREQUENCY, 9.0),
            (GRAINS, 2.0),
            (REVERSE, 0.5),
            (SPREAD, 0.7),
        ],
    );
    let area = control(&harness, FIELD);
    let at = area.min + area.size() * Vec2::new(0.9, 0.9);
    menu(&mut harness, at, "No random values");
    for index in [SPRAY, RANDOM_PITCH, REVERSE, SPREAD] {
        assert_eq!(value(&harness, id, index), 0.0);
    }
    menu(&mut harness, at, "Reset time and pitch");
    assert_eq!(value(&harness, id, TIME), PARAMS[TIME].default);
    menu(&mut harness, at, "Reset grains");
    assert_eq!(values(&harness, id), defaults(&PARAMS));
}

#[test]
fn the_keys_change_the_values() {
    let (mut harness, id) = open();
    let area = control(&harness, FIELD);
    hover(&mut harness, area.min + area.size() * Vec2::new(0.9, 0.9));
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    let (time, feedback) = (PARAMS[TIME].default, PARAMS[FEEDBACK].default);
    let semitone = (1.0_f32 / 12.0).exp2();
    for (key, keys, index, wanted) in [
        (Key::ArrowRight, none, TIME, time * semitone),
        (Key::ArrowUp, none, PITCH, 1.0),
        (Key::ArrowUp, shift, PITCH, 1.1),
        (Key::PageUp, none, FEEDBACK, feedback + 0.05),
        (Key::Enter, none, GRAINS, 1.0),
        (Key::Enter, none, GRAINS, 2.0),
        (Key::Enter, none, GRAINS, 0.0),
    ] {
        harness.key_press_modifiers(keys, key);
        frames(&mut harness, 3);
        let now = value(&harness, id, index);
        assert!((now - wanted).abs() < 1e-3, "{key:?}: {now}, not {wanted}");
    }
    // In sync the keys go through the note values and never to Off.
    edit(&mut harness, id, &[(SYNC, 2.0)]);
    for wanted in [1.0, 1.0] {
        press_key(&mut harness, Key::ArrowLeft, none);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, SYNC), wanted);
    }
}

/// The pictures have a mark for each grain that the engine tells, and none in silence.
#[test]
fn the_pictures_show_the_grains_of_now() {
    let (mut harness, id) = open();
    assert_eq!(grains(&harness), []);
    report_point(&mut harness, id, point(3));
    let shown = grains(&harness);
    let sides = dots(&harness, control(&harness, SIDES));
    assert_eq!((shown.len(), sides.len()), (3, 3));
    // Pitch +12 is over the middle, and a wider pan is more to the right.
    assert!(shown[0].y < control(&harness, FIELD).center().y);
    assert!(sides[0].x < sides[1].x && sides[1].x < sides[2].x);
    let silence = TracePoint {
        level: -120.0,
        ..point(3)
    };
    report_point(&mut harness, id, silence);
    assert_eq!(grains(&harness), []);
}

/// The engine sends the points only while a panel shows them.
#[test]
fn only_a_shown_panel_asks_for_the_grains() {
    let (mut harness, id) = open();
    assert!(controller(&harness).level_history(id).is_some());
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).level_history(id).is_none());
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = open();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, FIELD).len() == 2
    });
    frames(&mut harness, 3);
    let panel = panel(&harness);
    let handles = rects_of(&harness, "Time handle");
    let from = handles.iter().find(|r| !panel.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from + Vec2::new(60.0, -30.0));
    assert!(value(&harness, id, TIME) > PARAMS[TIME].default);
    assert!(value(&harness, id, PITCH) > 0.0);
}

/// No control moves while the values and the grains change, and none covers another one.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = open();
    let places = |h: &Window| FIXED.map(|name| control(h, name));
    let before = places(&harness);
    for (n, a) in before.iter().enumerate() {
        let mut others = before[n + 1..].iter();
        assert!(others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0))));
    }
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        report_point(&mut harness, id, point(TRACE_GRAINS));
        assert_eq!(places(&harness), before);
    }
}

/// The panel fits into the device area of a small window, also with large text, and paints in
/// each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ] {
        let size = Vec2::new(1100.0, 700.0);
        let track = NewTrack::Audio;
        let (harness, _) = device_window(DeviceKind::GrainDelay, FIELD, size, track, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED.iter().chain(&HANDLES) {
            let rect = control(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
        assert!(control(&harness, FIELD).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_grain_panel() {
    let (mut harness, id) = open();
    edit(&mut harness, id, &[(FEEDBACK, 0.95), (SPRAY, 0.3)]);
    report_point(&mut harness, id, point(TRACE_GRAINS));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Grain delay: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
