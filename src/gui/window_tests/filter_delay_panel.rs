//! Window tests of the filter delay (phase 175): the lines, the filter types, the handles, the
//! keys, and the levels of now.

use sounder_dsp::effects::filter_delay::{
    DRY, FEEDBACK, FREQUENCY, PAN, PARAMS, QUALITY, SYNC, TIME, TYPE, VOLUME, param,
};
use sounder_dsp::param::defaults;
use sounder_dsp::{BandLevel, TracePoint};
use sounder_model::DeviceKind;

use super::filter_panel::report_point;
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, click, control, depth, device_window, double_click, drag_by, edit, hover, live_bars,
    menu, undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

const LINES: &str = "Filter delay time picture";
const FILTER: &str = "Filter delay frequency picture";

const FIXED: [&str; 17] = [
    LINES, FILTER, "1", "2", "3", "Band", "Low", "High", "Notch", "Large", "Time", "Freq", "Q",
    "Feedback", "Pan", "Volume", "Dry",
];

const HANDLES: [&str; 6] = [
    "Line 1 handle",
    "Line 2 handle",
    "Line 3 handle",
    "Line feedback handle",
    "Line pan handle",
    "Line filter handle",
];

fn open() -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(DeviceKind::FilterDelay, LINES, super::SIZE, track, |_| {})
}

/// A point of the engine with a level in dB for each line.
fn point(levels: [f32; 3]) -> TracePoint {
    TracePoint {
        seconds: 0.03,
        level: -6.0,
        bands: levels.map(|level| BandLevel { level, change: 0.0 }),
        ..TracePoint::SILENCE
    }
}

/// The buttons set the type of the selected line only.
#[test]
fn the_types_belong_to_the_selected_line() {
    let (mut harness, id) = open();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    for (line, name) in ["1", "2", "3"].into_iter().enumerate() {
        let steps = depth(&harness);
        click(&mut harness, name);
        assert_eq!(depth(&harness), steps, "a selection is no change");
        let mut wanted = values(&harness, id);
        for (step, name) in [(3.0, "Notch"), (2.0, "High"), (1.0, "Low")] {
            let steps = depth(&harness);
            click(&mut harness, name);
            click(&mut harness, name);
            assert_eq!(depth(&harness), steps + 1, "{name}");
            wanted[param(line, TYPE)] = step;
            assert_eq!(values(&harness, id), wanted, "{name}");
        }
    }
}

/// Each handle changes its values in one undo step, slower with Shift, and a double-click
/// gives the defaults back.
#[test]
fn the_handles_change_the_values() {
    let first = |offset: usize| param(0, offset);
    for (name, by, changed) in [
        (
            "Line 1 handle",
            Vec2::new(25.0, 15.0),
            vec![first(TIME), first(VOLUME)],
        ),
        (
            "Line feedback handle",
            Vec2::new(0.0, -8.0),
            vec![first(FEEDBACK)],
        ),
        ("Line pan handle", Vec2::new(0.0, 20.0), vec![first(PAN)]),
        (
            "Line filter handle",
            Vec2::new(30.0, -15.0),
            vec![first(FREQUENCY), first(QUALITY)],
        ),
    ] {
        let (mut harness, id) = open();
        edit(&mut harness, id, &[(first(SYNC), 0.0)]);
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
        for index in &changed {
            let place = |values: &[f32]| PARAMS[*index].to_normalized(values[*index]);
            let part = (place(&near) - place(&start)) / (place(&far) - place(&start));
            assert!(part > 0.0 && part < 0.4, "{name} {index}: {part}");
        }
        double_click(&mut harness, name);
        for index in &changed {
            let default = PARAMS[*index].default;
            assert_eq!(value(&harness, id, *index), default, "{name}");
        }
    }
}

/// A handle of another line selects it. In sync it goes from note value to note value.
#[test]
fn a_drag_selects_the_line_and_keeps_to_the_notes() {
    let (mut harness, id) = open();
    let start = values(&harness, id);
    let size = control(&harness, LINES).size();
    let by = Vec2::new(0.25 * size.x, 0.0);
    drag_by(&mut harness, "Line 3 handle", by, Modifiers::NONE);
    let (sync, time) = (param(2, SYNC), param(2, TIME));
    assert!(value(&harness, id, sync) > start[sync]);
    assert_eq!(value(&harness, id, time), start[time]);
    click(&mut harness, "Low");
    assert_eq!(value(&harness, id, param(2, TYPE)), 1.0);
    // Line 2 is off at the centre line: up is louder, and down to the line is off again.
    let volume = param(1, VOLUME);
    assert_eq!(value(&harness, id, volume), PARAMS[volume].min);
    let up = Vec2::new(0.0, -0.3 * size.y);
    drag_by(&mut harness, "Line 2 handle", up, Modifiers::NONE);
    assert!(value(&harness, id, volume) > -30.0);
    drag_by(&mut harness, "Line 2 handle", -1.2 * up, Modifiers::NONE);
    assert_eq!(value(&harness, id, volume), PARAMS[volume].min);
}

/// The handle of the feedback goes to a later repeat if the handle of another line is there.
#[test]
fn the_feedback_handle_keeps_away_from_the_lines() {
    let (mut harness, id) = open();
    // Line 1 has 1/8, line 2 has 1/4: the second repeat of line 1.
    edit(&mut harness, id, &[(param(1, VOLUME), -6.0)]);
    let places = HANDLES.map(|name| control(&harness, name));
    for line in &places[..3] {
        assert!(!places[3].intersects(line.shrink(2.0)), "{places:?}");
    }
    let before = values(&harness, id);
    let up = Vec2::new(0.0, -8.0);
    drag_by(&mut harness, "Line feedback handle", up, Modifiers::NONE);
    let feedback = param(0, FEEDBACK);
    for (index, value) in values(&harness, id).into_iter().enumerate() {
        assert_eq!(value > before[index], index == feedback, "{index}");
    }
}

#[test]
fn the_wheel_and_the_menu_change_the_selected_line() {
    let (mut harness, id) = open();
    click(&mut harness, "3");
    for name in [LINES, FILTER] {
        let before = value(&harness, id, param(2, FEEDBACK));
        let area = control(&harness, name);
        let at = area.min + area.size() * Vec2::new(0.6, 0.05);
        wheel(&mut harness, at);
        assert_ne!(value(&harness, id, param(2, FEEDBACK)), before, "{name}");
    }
    edit(
        &mut harness,
        id,
        &[(param(2, TYPE), 2.0), (param(2, QUALITY), 4.0)],
    );
    let area = control(&harness, FILTER);
    let at = area.min + area.size() * Vec2::new(0.1, 0.1);
    menu(&mut harness, at, "Reset filter");
    assert_eq!(value(&harness, id, param(2, TYPE)), 0.0);
    menu(&mut harness, at, "Turn line off");
    assert_eq!(value(&harness, id, param(2, VOLUME)), -60.0);
    menu(&mut harness, at, "Reset line");
    assert_eq!(values(&harness, id), defaults(&PARAMS));
}

#[test]
fn the_keys_change_the_selected_line() {
    let (mut harness, id) = open();
    let area = control(&harness, FILTER);
    hover(&mut harness, area.min + area.size() * Vec2::new(0.1, 0.1));
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    let start = defaults(&PARAMS);
    for line in 0..3 {
        let [sync, volume, feedback] = [SYNC, VOLUME, FEEDBACK].map(|offset| param(line, offset));
        for (key, keys, index, wanted) in [
            (Key::ArrowRight, none, sync, start[sync] + 1.0),
            (Key::ArrowUp, none, volume, start[volume] + 1.0),
            (Key::ArrowDown, shift, volume, start[volume] + 0.9),
            (Key::PageDown, none, feedback, start[feedback] - 0.05),
        ] {
            harness.key_press_modifiers(keys, key);
            frames(&mut harness, 3);
            let now = value(&harness, id, index);
            assert!((now - wanted).abs() < 1e-3, "{key:?}: {now}, not {wanted}");
        }
        let before = values(&harness, id);
        press_key(&mut harness, Key::Enter, none);
        frames(&mut harness, 2);
        assert_eq!(values(&harness, id), before);
    }
    // After the last line the first one comes again.
    edit(&mut harness, id, &[(param(0, SYNC), 0.0)]);
    press_key(&mut harness, Key::ArrowLeft, none);
    frames(&mut harness, 2);
    assert!(value(&harness, id, param(0, TIME)) < start[param(0, TIME)]);
}

/// A click on an automation lane or on a modulator shows the line of the knob.
#[test]
fn a_link_to_a_knob_selects_its_line() {
    let (mut harness, id) = open();
    let channel = controller(&harness).project().device_channel(id).unwrap();
    let target = AutomationTarget::Device(id, param(2, FREQUENCY));
    crate::gui::knob_link::go(&harness.ctx, channel, target, egui::Color32::RED);
    frames(&mut harness, 3);
    click(&mut harness, "High");
    assert_eq!(value(&harness, id, param(2, TYPE)), 2.0);
}

/// The bars at the left edge have the level of each line on its side.
#[test]
fn the_picture_shows_the_level_of_each_line() {
    let (mut harness, id) = open();
    let area = control(&harness, LINES);
    report_point(&mut harness, id, point([-6.0, -120.0, -20.0]));
    let bars = live_bars(&harness, area);
    let [first, third] = bars[..] else {
        panic!("{bars:?}");
    };
    // Line 2 is silent. Line 1 is left (up), line 3 is right (down) and quieter.
    assert!((first.bottom() - third.top()).abs() < 0.1);
    assert!((first.bottom() - area.center().y).abs() < 20.0);
    assert!(first.height() > third.height() && third.height() > 10.0);
}

/// The engine sends the points only while a panel shows them.
#[test]
fn only_a_shown_panel_asks_for_the_levels() {
    let (mut harness, id) = open();
    assert!(controller(&harness).level_history(id).is_some());
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).level_history(id).is_none());
}

/// The large view has the same device and the same selected line.
#[test]
fn the_large_view_edits_the_same_line() {
    let (mut harness, id) = open();
    click(&mut harness, "3");
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, FILTER).len() == 2
    });
    frames(&mut harness, 3);
    let panel = panel(&harness);
    let handles = rects_of(&harness, "Line filter handle");
    let from = handles.iter().find(|r| !panel.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from + Vec2::new(-60.0, -30.0));
    let [hz, quality] = [FREQUENCY, QUALITY].map(|offset| param(2, offset));
    assert!(value(&harness, id, hz) < PARAMS[hz].default);
    assert!(value(&harness, id, quality) > PARAMS[quality].default);
}

/// No control moves while the values, the levels and the selected line change, and none covers
/// another one.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = open();
    let places = |h: &Window| FIXED.map(|name| control(h, name));
    let before = places(&harness);
    for (n, a) in before.iter().enumerate() {
        let mut others = before[n + 1..].iter();
        assert!(others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0))));
    }
    for (is_max, line) in [(false, "2"), (true, "3")] {
        click(&mut harness, line);
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        report_point(&mut harness, id, point([6.0; 3]));
        assert_eq!(places(&harness), before);
    }
    assert_eq!(value(&harness, id, DRY), 1.0);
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
        let (harness, _) = device_window(DeviceKind::FilterDelay, LINES, size, track, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED.iter().chain(&HANDLES) {
            let rect = control(&harness, label);
            assert!(panel.contains_rect(rect), "{zoom} {label}: {rect:?}");
        }
        assert!(control(&harness, LINES).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_filter_delay_panel() {
    let (mut harness, id) = open();
    let changes: Vec<_> = (0..3)
        .flat_map(|line| [(param(line, FEEDBACK), 0.95), (param(line, VOLUME), 0.0)])
        .collect();
    edit(&mut harness, id, &changes);
    report_point(&mut harness, id, point([-6.0; 3]));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Filter delay: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
