//! Window tests of the time shaper (phase 176): the patterns, the two drawn curves, the keys, and
//! the read position of now.

use sounder_dsp::effects::drawn_shape::LineKind;
use sounder_dsp::effects::time_shaper::{
    self, CurveParams, CurvePoint, DRAWN, GATE, GATE_WIDTH, MIX, PARAMS, PATTERN, PATTERNS,
    TIME_CURVE, VOLUME_CURVE, VOLUME_ON,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{Playback, ReadHead, TracePoint};
use sounder_model::DeviceKind;

use super::filter_panel::{dots, lines, report_point};
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

const CURVE: &str = "Time curve picture";

const FIXED: [&str; 21] = [
    CURVE,
    "Pattern: ",
    "Length: ",
    "Change: ",
    "Gate: ",
    "Time",
    "Volume",
    "Draw this",
    "Large",
    "Smooth",
    "Gate width",
    "Mix",
    "Corners",
    "Smooth line",
    "Steps",
    "Volume curve",
    "Grid 1/16",
    "Grid 1/8",
    "Grid free",
    "Repeats: ",
    "Gate width handle",
];

fn open() -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(DeviceKind::TimeShaper, CURVE, super::SIZE, track, |_| {})
}

/// Give a window with a drawn curve of two points on the line of now.
fn drawn() -> (Window, DeviceId) {
    let (mut harness, id) = open();
    click(&mut harness, "Draw this");
    assert_eq!(value(&harness, id, PATTERN), DRAWN as f32);
    assert_eq!(places(&harness, id, &TIME_CURVE), [(0.0, 0.0), (1.0, 0.0)]);
    (harness, id)
}

fn rect(h: &Window, name: &str) -> Rect {
    // A menu has its value in the name. The volume curve has its own repeats.
    let is_volume = name == "Repeats: " && labels_with(h, name).is_empty();
    let name = if is_volume { "Volume repeats: " } else { name };
    if name.ends_with(": ") {
        let labels = labels_with(h, name);
        return control(h, &labels[0]);
    }
    control(h, name)
}

fn points(h: &Window, id: DeviceId, curve: &CurveParams) -> Vec<CurvePoint> {
    time_shaper::points(curve, &values(h, id))
}

/// The times and the values of the points.
fn places(h: &Window, id: DeviceId, curve: &CurveParams) -> Vec<(f32, f32)> {
    let points = points(h, id, curve).into_iter();
    points.map(|point| (point.time, point.value)).collect()
}

/// Give a place in the curve: the time, and the way down from the top.
fn at(h: &Window, time: f32, down: f32) -> Pos2 {
    let area = control(h, CURVE);
    let (top, bottom) = (area.top() + 6.5, area.bottom() - 17.0);
    Pos2::new(
        area.left() + area.width() * time,
        top + (bottom - top) * down,
    )
}

fn double_click_at(h: &mut Window, at: Pos2) {
    super::space::double_click(h, at);
    frames(h, 2);
}

/// A pattern comes from the menu with clicks, and it becomes a drawn curve in one undo step.
#[test]
fn a_pattern_from_the_menu_becomes_an_own_curve() {
    let (mut harness, id) = open();
    let label = labels_with(&harness, "Pattern: ");
    click(&mut harness, &label[0]);
    click_exact(&mut harness, "Half-time");
    frames(&mut harness, 3);
    let half = PATTERNS.iter().position(|name| *name == "Half-time");
    assert_eq!(value(&harness, id, PATTERN), half.unwrap() as f32);
    // A fixed pattern has no points, and a double-click makes none.
    assert!(rects_of(&harness, "Point 1").is_empty());
    let (before, steps) = (values(&harness, id), depth(&harness));
    let free = at(&harness, 0.3, 0.7);
    double_click_at(&mut harness, free);
    assert_eq!(values(&harness, id), before);

    let shown = |h: &Window| {
        let lines = lines(h, control(h, CURVE));
        lines.into_iter().map(|(_, line)| line).next().unwrap()
    };
    let old = shown(&harness);
    click(&mut harness, "Draw this");
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(value(&harness, id, PATTERN), DRAWN as f32);
    assert_eq!(places(&harness, id, &TIME_CURVE), [(0.0, 0.0), (1.0, 0.5)]);
    let new = shown(&harness);
    assert!(old.iter().zip(&new).all(|(a, b)| a.distance(*b) < 0.1));
    // The drawn curve has the button off.
    click(&mut harness, "Draw this");
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);
}

/// A person draws a time curve: points come with a double-click, go to the grid, stay between
/// their neighbors, and go away again.
#[test]
fn a_person_draws_a_time_curve() {
    let (mut harness, id) = drawn();
    let steps = depth(&harness);
    let place = at(&harness, 0.32, 0.45);
    double_click_at(&mut harness, place);
    assert_eq!(places(&harness, id, &TIME_CURVE)[1], (0.3125, 0.4375));
    assert_eq!(depth(&harness), steps + 1);
    // A drag past the last point stops there, in one undo step.
    let way = at(&harness, 0.55, 0.7) - at(&harness, 0.3125, 0.4375);
    drag_by(&mut harness, "Point 2", way, Modifiers::NONE);
    assert_eq!(places(&harness, id, &TIME_CURVE)[1], (0.5625, 0.6875));
    assert_eq!(depth(&harness), steps + 2);
    drag_by(&mut harness, "Point 1", 2.0 * way, Modifiers::NONE);
    assert_eq!(places(&harness, id, &TIME_CURVE)[0].0, 0.5);
    undo(&mut harness);
    drag_by(&mut harness, "Point 1", 4.0 * way, Modifiers::NONE);
    assert_eq!(places(&harness, id, &TIME_CURVE)[0].0, 0.5625);
    undo(&mut harness);

    // The other grid, no grid, and Shift.
    let step = at(&harness, 0.07, 0.0) - at(&harness, 0.0, 0.0);
    click(&mut harness, "Grid 1/8");
    drag_by(&mut harness, "Point 2", step, Modifiers::NONE);
    assert_eq!(places(&harness, id, &TIME_CURVE)[1].0, 0.625);
    click(&mut harness, "Grid free");
    drag_by(&mut harness, "Point 2", step, Modifiers::NONE);
    let time = places(&harness, id, &TIME_CURVE)[1].0;
    assert!((time - 0.695).abs() < 0.01, "{time}");
    click(&mut harness, "Grid 1/8");
    drag_by(&mut harness, "Point 2", step, Modifiers::SHIFT);
    let slow = places(&harness, id, &TIME_CURVE)[1].0;
    assert!(slow > time && slow < time + 0.03, "{time} {slow}");

    // Delete removes the point under the pointer, not the device.
    let place = center(&harness, "Point 2");
    hover(&mut harness, place);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(places(&harness, id, &TIME_CURVE), [(0.0, 0.0), (1.0, 0.0)]);
    // So does a double-click, but one point stays.
    double_click(&mut harness, "Point 1");
    double_click(&mut harness, "Point 1");
    assert_eq!(places(&harness, id, &TIME_CURVE), [(1.0, 0.0)]);
}

/// The buttons of the lines change the selected point, or all points. The menu of a point too.
#[test]
fn each_part_has_its_line() {
    use LineKind::{Corners, Smooth, Steps};
    let (mut harness, id) = drawn();
    let place = at(&harness, 0.5, 0.5);
    double_click_at(&mut harness, place);
    let lines = |h: &Window| -> Vec<LineKind> {
        let points = points(h, id, &TIME_CURVE).into_iter();
        points.map(|point| point.line).collect()
    };
    click(&mut harness, "Smooth line");
    assert_eq!(lines(&harness), [Smooth; 3]);
    click(&mut harness, "Point 2");
    let steps = depth(&harness);
    click(&mut harness, "Steps");
    assert_eq!(lines(&harness), [Smooth, Steps, Smooth]);
    assert_eq!(depth(&harness), steps + 1);
    // A click on the picture selects nothing: all lines change.
    let free = at(&harness, 0.2, 0.8);
    click_at(&mut harness, free, Modifiers::NONE);
    frames(&mut harness, 2);
    click(&mut harness, "Corners");
    assert_eq!(lines(&harness), [Corners; 3]);
    let place = center(&harness, "Point 2");
    menu(&mut harness, place, "Smooth line");
    assert_eq!(lines(&harness), [Corners, Smooth, Corners]);
    // A new point takes the line before it.
    let place = at(&harness, 0.75, 0.75);
    double_click_at(&mut harness, place);
    assert_eq!(lines(&harness), [Corners, Smooth, Smooth, Corners]);
}

/// The volume curve has its own points in its first run, on a grid of levels.
#[test]
fn a_person_draws_a_volume_curve() {
    let (mut harness, id) = open();
    click(&mut harness, "Volume");
    click(&mut harness, "Volume curve");
    assert_eq!(value(&harness, id, VOLUME_ON), 1.0);
    // Four runs: the first one has a quarter of the width.
    let far = center(&harness, "Point 2").distance(at(&harness, 0.125, 0.0));
    assert!(far < 1.0, "{far}");
    let steps = depth(&harness);
    let down = at(&harness, 0.0, 0.48) - at(&harness, 0.0, 0.0);
    drag_by(&mut harness, "Point 2", down, Modifiers::NONE);
    let places = |h: &Window| places(h, id, &VOLUME_CURVE);
    assert_eq!(places(&harness), [(0.0, 0.0), (0.5, 0.5), (1.0, 1.0)]);
    assert_eq!(depth(&harness), steps + 1);
    // Only the first run takes a point.
    let other = at(&harness, 0.6, 0.3);
    double_click_at(&mut harness, other);
    assert_eq!(places(&harness).len(), 3);
    let first = at(&harness, 0.19, 0.25);
    double_click_at(&mut harness, first);
    assert_eq!(places(&harness)[2], (0.75, 0.75));
    // The time curve did not change.
    let index = 0..VOLUME_ON;
    assert!(
        index
            .into_iter()
            .all(|n| value(&harness, id, n) == PARAMS[n].default)
    );
    let free = at(&harness, 0.6, 0.8);
    menu(&mut harness, free, "Reset volume curve");
    menu(&mut harness, free, "Reset pattern");
    assert_eq!(values(&harness, id), defaults(&PARAMS));
}

/// The points go up to 16.
#[test]
fn a_curve_stops_at_sixteen_points() {
    let (mut harness, id) = drawn();
    click(&mut harness, "Grid free");
    for n in 0..18 {
        let down = 0.3 + 0.4 * (n % 2) as f32;
        let place = at(&harness, 0.05 + n as f32 * 0.05, down);
        double_click_at(&mut harness, place);
    }
    let times: Vec<f32> = (places(&harness, id, &TIME_CURVE).iter())
        .map(|place| place.0)
        .collect();
    assert_eq!(times.len(), 16);
    assert!(times.is_sorted());
}

#[test]
fn the_gate_the_wheel_and_the_keys_change_the_values() {
    let (mut harness, id) = open();
    edit(&mut harness, id, &[(GATE, 1.0), (MIX, 0.5)]);
    // A gate step of 1/4 is a quarter of the picture.
    let right = Vec2::new(control(&harness, CURVE).width() / 16.0, 0.0);
    let steps = depth(&harness);
    drag_by(&mut harness, "Gate width handle", right, Modifiers::NONE);
    let width = value(&harness, id, GATE_WIDTH);
    assert!((width - 0.75).abs() < 0.01, "{width}");
    assert_eq!(depth(&harness), steps + 1);
    double_click(&mut harness, "Gate width handle");
    assert_eq!(value(&harness, id, GATE_WIDTH), PARAMS[GATE_WIDTH].default);
    let free = at(&harness, 0.6, 0.6);
    wheel(&mut harness, free);
    let mix = value(&harness, id, MIX);
    assert!(mix > 0.5);
    for (key, keys, index, wanted) in [
        (Key::ArrowRight, Modifiers::NONE, PATTERN, 1.0),
        (Key::ArrowUp, Modifiers::NONE, MIX, mix + 0.05),
        (Key::ArrowUp, Modifiers::SHIFT, MIX, mix + 0.055),
        (Key::PageUp, Modifiers::NONE, GATE_WIDTH, 0.55),
    ] {
        harness.key_press_modifiers(keys, key);
        frames(&mut harness, 3);
        let now = value(&harness, id, index);
        assert!((now - wanted).abs() < 1e-3, "{key:?}: {now}, not {wanted}");
    }
    assert!(rects_of(&harness, "Point 1").is_empty());
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(rects_of(&harness, "Point 1").len(), 1);
}

/// The picture has the place in the pattern and the read position of now.
#[test]
fn the_pictures_show_the_read_position() {
    let (mut harness, id) = open();
    edit(&mut harness, id, &[(PATTERN, 3.0)]);
    assert_eq!(dots(&harness, control(&harness, CURVE)), []);
    let head = ReadHead {
        place: 0.5,
        back: 0.25,
    };
    let point = TracePoint {
        seconds: 0.03,
        level: -12.0,
        playback: Playback::Read(head),
        ..TracePoint::SILENCE
    };
    report_point(&mut harness, id, point);
    let dots = dots(&harness, control(&harness, CURVE));
    assert_eq!(dots.len(), 1);
    assert!(dots[0].distance(at(&harness, 0.5, 0.25)) < 1.0);
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = drawn();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, CURVE).len() == 2
    });
    frames(&mut harness, 3);
    let panel = panel(&harness);
    let handles = rects_of(&harness, "Point 2");
    let from = handles.iter().find(|r| !panel.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from + Vec2::new(-90.0, 60.0));
    let (time, back) = places(&harness, id, &TIME_CURVE)[1];
    assert!(time < 1.0 && back > 0.0, "{time} {back}");
}

/// No control moves while the values change, and none covers another one.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = open();
    // The handle of the gate moves with its value.
    let fixed = &FIXED[..FIXED.len() - 1];
    let places = |h: &Window| -> Vec<Rect> { fixed.iter().map(|name| rect(h, name)).collect() };
    let before = places(&harness);
    for (n, a) in before.iter().enumerate() {
        for (m, b) in before.iter().enumerate().skip(n + 1) {
            let is_over = a.shrink(1.0).intersects(b.shrink(1.0));
            assert!(!is_over, "{} {}", fixed[n], fixed[m]);
        }
    }
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        assert_eq!(places(&harness), before);
        click(&mut harness, "Volume");
        assert_eq!(places(&harness), before);
        click(&mut harness, "Time");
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
        let (harness, _) = device_window(DeviceKind::TimeShaper, CURVE, size, track, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED {
            let rect = rect(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
        assert!(control(&harness, CURVE).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_shaper_panel() {
    let (mut harness, id) = open();
    edit(
        &mut harness,
        id,
        &[(PATTERN, DRAWN as f32), (VOLUME_ON, 1.0)],
    );
    let level = |n: usize| TracePoint {
        seconds: 0.03,
        level: -(n as f32 % 20.0),
        playback: Playback::Read(ReadHead {
            place: 0.5,
            back: 0.25,
        }),
        ..TracePoint::SILENCE
    };
    let history: Vec<TracePoint> = (0..400).map(level).collect();
    controller_mut(&mut harness).report_trace(id, &history);
    frames(&mut harness, 1);
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Time shaper: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
