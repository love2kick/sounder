//! Window tests of beat repeat (phase 176): the buttons, the handles, the keys, and what plays
//! now.

use sounder_dsp::effects::beat_repeat::{
    CHANCE, DECAY, FILTER, FREQUENCY, GATE, GRID, HOLD, INTERVAL, MODE, OFFSET, PARAMS,
    PITCH_DECAY, QUALITY, TRIPLET, VARIATION, VOLUME,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{Playback, RepeatState, RunningRepeat, TracePoint};
use sounder_model::DeviceKind;

use super::filter_panel::{dots, report_point};
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

const TIME: &str = "Beat repeat time picture";
const RAIL: &str = "Beat repeat chance picture";
const FILTERS: &str = "Beat repeat filter picture";

const FIXED: [&str; 25] = [
    TIME,
    RAIL,
    FILTERS,
    "Triplet",
    "Hold",
    "Mix",
    "Insert",
    "Gate",
    "Off",
    "Band",
    "Low",
    "High",
    "Notch",
    "Large",
    "Offset",
    "Gate knob",
    "Chance",
    "Variation",
    "Decay",
    "Pitch",
    "Volume",
    "Freq",
    "Q",
    "Interval: ",
    "Grid: ",
];

const HANDLES: [&str; 8] = [
    "Repeat offset handle",
    "Repeat gate handle",
    "Repeat length handle",
    "Repeat pitch handle",
    "Repeat decay handle",
    "Repeat volume handle",
    "Repeat chance handle",
    "Repeat filter handle",
];

fn open() -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(DeviceKind::BeatRepeat, TIME, super::SIZE, track, |_| {})
}

/// Give the place of a control. The knob and the button "Gate" have the same name: the button is
/// higher. The menus have their value in the name.
fn place(h: &Window, name: &str) -> Rect {
    if name.ends_with(": ") {
        let label = labels_with(h, name);
        return control(h, &label[0]);
    }
    if name.starts_with("Gate") {
        let mut found = rects_of(h, "Gate");
        let panel = panel(h);
        found.retain(|rect| panel.contains(rect.center()));
        found.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(found.len(), 2, "{found:?}");
        return found[usize::from(name != "Gate")];
    }
    control(h, name)
}

/// A point of the engine.
fn point(place: f32, draw: f32, running: Option<[f32; 3]>) -> TracePoint {
    TracePoint {
        seconds: 0.03,
        level: -12.0,
        playback: Playback::Repeat(RepeatState {
            place,
            draw: Some(draw),
            running: running.map(|[grid, gate, elapsed]| RunningRepeat {
                grid,
                gate,
                elapsed,
            }),
        }),
        ..TracePoint::SILENCE
    }
}

/// The number of filled boxes of repeats in the picture of the time.
fn boxes(h: &Window) -> usize {
    let area = control(h, TIME);
    let shapes = h.output().shapes.iter();
    let boxes = shapes.filter(|clipped| match &clipped.shape {
        egui::Shape::Rect(shape) => {
            area.expand(1.0).contains_rect(clipped.clip_rect)
                && shape.fill != egui::Color32::TRANSPARENT
                && shape.corner_radius == egui::CornerRadius::ZERO
                && shape.rect.width() < area.width() / 2.0
        }
        _ => false,
    });
    boxes.count()
}

#[test]
fn each_button_is_one_undo_step() {
    let (mut harness, id) = open();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    for (name, index, wanted) in [
        ("Triplet", TRIPLET, 1.0),
        ("Triplet", TRIPLET, 0.0),
        ("Hold", HOLD, 1.0),
        ("Hold", HOLD, 0.0),
        ("Insert", MODE, 1.0),
        ("Mix", MODE, 0.0),
        ("Band", FILTER, 1.0),
        ("Notch", FILTER, 4.0),
        ("Off", FILTER, 0.0),
    ] {
        let steps = depth(&harness);
        click(&mut harness, name);
        assert_eq!(value(&harness, id, index), wanted, "{name}");
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
}

/// Each handle changes its values in one undo step, and a double-click gives the defaults back.
#[test]
fn the_handles_change_the_values() {
    let field = {
        let (harness, _) = open();
        control(&harness, TIME).width()
    };
    // The picture has the 4 quarter notes of the interval.
    let sixteenth = field / 16.0;
    for (name, by, changed) in [
        (
            "Repeat offset handle",
            Vec2::new(-3.0 * sixteenth, 0.0),
            &[(OFFSET, 5.0)][..],
        ),
        (
            "Repeat gate handle",
            Vec2::new(2.0 * sixteenth, 0.0),
            &[(GATE, 6.0)],
        ),
        (
            "Repeat length handle",
            Vec2::new(1.1 * sixteenth, 0.0),
            &[(GRID, 2.0)],
        ),
        (
            "Repeat pitch handle",
            Vec2::new(0.0, 14.0),
            &[(PITCH_DECAY, f32::NAN)],
        ),
        (
            "Repeat decay handle",
            Vec2::new(0.0, 14.0),
            &[(DECAY, f32::NAN)],
        ),
        (
            "Repeat volume handle",
            Vec2::new(0.0, 14.0),
            &[(VOLUME, f32::NAN)],
        ),
        (
            "Repeat chance handle",
            Vec2::new(0.0, 25.0),
            &[(CHANCE, f32::NAN)],
        ),
        (
            "Repeat filter handle",
            Vec2::new(30.0, -14.0),
            &[(FREQUENCY, f32::NAN), (QUALITY, f32::NAN)],
        ),
    ] {
        let (mut harness, id) = open();
        let start = values(&harness, id);
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        let now = values(&harness, id);
        for index in 0..PARAMS.len() {
            let change = changed.iter().find(|(n, _)| *n == index);
            assert_eq!(
                now[index] != start[index],
                change.is_some(),
                "{name} {index}"
            );
            if let Some((_, wanted)) = change.filter(|(_, wanted)| wanted.is_finite()) {
                assert_eq!(now[index], *wanted, "{name}");
            }
        }
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), start, "{name}");
        undo(&mut harness);
        assert_eq!(values(&harness, id), now, "{name}");
    }
}

/// The handles stay at their values: the level of the first repeat, and an offset that is longer
/// than the interval.
#[test]
fn the_handles_follow_the_values() {
    let (mut harness, id) = open();
    drag_by(
        &mut harness,
        "Repeat volume handle",
        Vec2::new(0.0, 20.0),
        Modifiers::NONE,
    );
    let volume = value(&harness, id, VOLUME);
    assert!(volume < -3.0);
    let [v, d] = ["Repeat volume handle", "Repeat decay handle"].map(|n| center(&harness, n).y);
    assert!((v - d).abs() < 1.0, "{v} {d}");
    // Shift is ten times slower or more.
    drag_by(
        &mut harness,
        "Repeat volume handle",
        Vec2::new(0.0, 20.0),
        Modifiers::SHIFT,
    );
    let fine = value(&harness, id, VOLUME) - volume;
    assert!(fine < 0.0 && fine > 0.4 * volume, "{fine} {volume}");

    // An interval of a quarter note, and the offset of the third one: 1/16 later.
    edit(
        &mut harness,
        id,
        &[(INTERVAL, 0.0), (OFFSET, 9.0), (GATE, 2.0)],
    );
    let step = control(&harness, TIME).width() / 4.0;
    drag_by(
        &mut harness,
        "Repeat offset handle",
        Vec2::new(step, 0.0),
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, OFFSET), 10.0);
}

#[test]
fn the_wheel_the_menu_and_the_keys_change_the_values() {
    let (mut harness, id) = open();
    edit(&mut harness, id, &[(CHANCE, 0.5)]);
    for name in [TIME, RAIL, FILTERS] {
        let before = value(&harness, id, CHANCE);
        let area = control(&harness, name);
        let at = area.min + area.size() * Vec2::new(0.4, 0.1);
        wheel(&mut harness, at);
        assert!(value(&harness, id, CHANCE) > before, "{name}");
    }
    let mut all: Vec<(usize, f32)> = (0..PARAMS.len()).map(|n| (n, PARAMS[n].min)).collect();
    all[MODE].1 = PARAMS[MODE].default;
    all[HOLD].1 = 0.0;
    edit(&mut harness, id, &all);
    let area = control(&harness, TIME);
    let at = area.min + area.size() * Vec2::new(0.9, 0.5);
    for (name, index) in [
        ("Reset timing", GATE),
        ("Reset chance", CHANCE),
        ("Reset level and pitch", VOLUME),
        ("Reset filter", FREQUENCY),
    ] {
        assert_ne!(value(&harness, id, index), PARAMS[index].default);
        menu(&mut harness, at, name);
        assert_eq!(value(&harness, id, index), PARAMS[index].default, "{name}");
    }
    assert_eq!(values(&harness, id), defaults(&PARAMS));

    hover(&mut harness, at);
    for (key, keys, index, wanted) in [
        (Key::ArrowRight, Modifiers::NONE, GRID, 0.0),
        (Key::ArrowLeft, Modifiers::NONE, GRID, 1.0),
        (Key::ArrowUp, Modifiers::NONE, GATE, 5.0),
        (Key::PageDown, Modifiers::NONE, CHANCE, 0.95),
        (Key::PageDown, Modifiers::SHIFT, CHANCE, 0.94),
        (Key::Enter, Modifiers::NONE, HOLD, 1.0),
        (Key::Enter, Modifiers::NONE, HOLD, 0.0),
    ] {
        harness.key_press_modifiers(keys, key);
        frames(&mut harness, 3);
        let now = value(&harness, id, index);
        assert!((now - wanted).abs() < 1e-3, "{key:?}: {now}, not {wanted}");
    }
}

/// The picture shows the plan, the repeats of now, and what the chance did.
#[test]
fn the_picture_shows_what_plays() {
    let (mut harness, id) = open();
    // Three repeats after the recorded part.
    assert_eq!(boxes(&harness), 3);
    report_point(&mut harness, id, point(2.6, 0.2, Some([0.25, 1.0, 0.6])));
    assert_eq!(boxes(&harness), 6);
    assert!(!shows_text(&harness, "Variation 1/"));
    let rail = control(&harness, RAIL);
    let low = dots(&harness, rail)[0];
    // Half the length: seven repeats over the plan.
    report_point(&mut harness, id, point(2.6, 0.6, Some([0.125, 1.0, 0.6])));
    assert_eq!(boxes(&harness), 3 + 7);
    assert!(shows_text(&harness, "Variation 1/32"));
    assert!(dots(&harness, rail)[0].y < low.y);
    edit(&mut harness, id, &[(CHANCE, 0.3)]);
    report_point(&mut harness, id, point(3.0, 0.6, None));
    assert!(shows_text(&harness, "No repeats this time"));
    report_point(
        &mut harness,
        id,
        point(1.0, 0.6, Some([0.25, f32::INFINITY, 40.0])),
    );
    assert!(shows_text(&harness, "Hold 1/16"));
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = open();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, TIME).len() == 2
    });
    frames(&mut harness, 3);
    let panel = panel(&harness);
    let handles = rects_of(&harness, "Repeat chance handle");
    let from = handles.iter().find(|r| !panel.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from + Vec2::new(0.0, 60.0));
    assert!(value(&harness, id, CHANCE) < 0.9);
}

/// No control moves while the values and the state change, and none covers another one.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = open();
    let places = |h: &Window| FIXED.map(|name| place(h, name));
    let before = places(&harness);
    for (n, a) in before.iter().enumerate() {
        for (m, b) in before.iter().enumerate().skip(n + 1) {
            let is_over = a.shrink(1.0).intersects(b.shrink(1.0));
            assert!(!is_over, "{} {}", FIXED[n], FIXED[m]);
        }
    }
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        report_point(&mut harness, id, point(0.5, 0.0, Some([0.0833, 4.0, 3.0])));
        assert_eq!(places(&harness), before);
    }
    assert_eq!(value(&harness, id, VARIATION), 1.0);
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
        let (harness, _) = device_window(DeviceKind::BeatRepeat, TIME, size, track, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED.iter().chain(&HANDLES) {
            let rect = place(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
        assert!(control(&harness, RAIL).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_repeat_panel() {
    let (mut harness, id) = open();
    edit(
        &mut harness,
        id,
        &[(GRID, 0.0), (TRIPLET, 1.0), (GATE, 16.0), (FILTER, 1.0)],
    );
    report_point(&mut harness, id, point(1.0, 0.1, Some([0.0833, 4.0, 1.0])));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Beat repeat: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
