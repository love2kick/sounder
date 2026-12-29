//! Window tests of phase 168: the convolution reverb with the picture of its impulse.

use sounder_dsp::effects::convolution::{
    DUCKING, FADE_IN, FADE_OUT, HIGH_CUT, HIGH_FREQ, HIGH_GAIN, LENGTH, LOW_CUT, LOW_FREQ,
    LOW_GAIN, PARAMS, PRE_DELAY, SPACE, START, STRETCH, WET,
};
use sounder_dsp::param::defaults;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

/// The names of the pictures for the clicks.
const TIME: &str = "Impulse picture";
const TONE: &str = "Impulse frequency picture";

/// The names of all handles.
const HANDLES: [&str; 9] = [
    "Start handle",
    "End handle",
    "Fade in handle",
    "Fade out handle",
    "Stretch handle",
    "Low shelf handle",
    "High shelf handle",
    "Low cut handle",
    "High cut handle",
];

/// The time axis as a factor of the impulse.
const MARGIN: f32 = 1.15;

fn window_of(
    size: Vec2,
    kind: NewTrack,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    let (mut harness, id) = device_window(DeviceKind::Convolution, TIME, size, kind, change);
    // The picture comes from the worker thread.
    wait_for(&mut harness, "the impulse", |h| {
        controller(h).impulse_picture(id).is_some()
    });
    frames(&mut harness, 2);
    (harness, id)
}

fn standard() -> (Window, DeviceId) {
    window_of(super::SIZE, NewTrack::Midi(None), |_| {})
}

/// The points for the whole impulse on the picture.
fn whole(harness: &Window) -> f32 {
    control(harness, TIME).width() / MARGIN
}

#[test]
fn a_space_button_changes_the_space_in_one_undo_step() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    click(&mut harness, "Plate");
    assert_eq!(value(&harness, id, SPACE), 1.0);
    click(&mut harness, "Room");
    assert_eq!(value(&harness, id, SPACE), 0.0);
    // A click on the present space is no change.
    click(&mut harness, "Room");
    assert_eq!(depth(&harness), steps + 2);
    undo(&mut harness);
    assert_eq!(value(&harness, id, SPACE), 1.0);
}

/// The button "✕" removes the impulse file. While a file is there, the spaces do nothing.
#[test]
fn an_impulse_file_turns_the_spaces_off_until_the_user_removes_it() {
    let (mut harness, id) = standard();
    let file = std::path::PathBuf::from("/no/such/folder/church.wav");
    controller_mut(&mut harness)
        .set_impulse(id, Some(file))
        .unwrap();
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "church.wav"));
    let before = values(&harness, id);
    click(&mut harness, "Room");
    assert_eq!(values(&harness, id), before);
    let button = control(&harness, "church.wav");
    let row = rects_of(&harness, "✕");
    let remove = row
        .iter()
        .find(|r| r.left() > button.right() && (r.center().y - button.center().y).abs() < 3.0);
    let at = remove.expect("the button").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    let device = controller(&harness).project().device(id).unwrap();
    assert!(device.impulse.is_none());
    assert!(shows_text(&harness, "Load impulse…"));
}

#[test]
fn a_drag_of_the_start_keeps_the_end_and_is_one_undo_step() {
    let (mut harness, id) = standard();
    let (steps, whole) = (depth(&harness), whole(&harness));
    drag_by(
        &mut harness,
        "Start handle",
        Vec2::new(0.25 * whole, 3.0),
        Modifiers::NONE,
    );
    near(value(&harness, id, START), 0.25, 0.05);
    // The end is the end of the impulse: the length stays at 100 %.
    assert_eq!(value(&harness, id, LENGTH), 1.0);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert!(
        values(&harness, id)
            .get(START)
            .is_none_or(|start| *start == 0.0)
    );

    drag_by(
        &mut harness,
        "End handle",
        Vec2::new(-0.5 * whole, 0.0),
        Modifiers::NONE,
    );
    near(value(&harness, id, LENGTH), 0.5, 0.05);
    let end = value(&harness, id, LENGTH);
    drag_by(
        &mut harness,
        "Start handle",
        Vec2::new(0.2 * whole, 0.0),
        Modifiers::NONE,
    );
    let (start, length) = (value(&harness, id, START), value(&harness, id, LENGTH));
    near(start, 0.2, 0.05);
    assert!(
        (start + length - end).abs() < 1e-4,
        "{start} + {length}, {end}"
    );
    // The start cannot go over the end.
    drag_by(
        &mut harness,
        "Start handle",
        Vec2::new(whole, 0.0),
        Modifiers::NONE,
    );
    assert!((value(&harness, id, LENGTH) - PARAMS[LENGTH].min).abs() < 1e-4);
    double_click(&mut harness, "End handle");
    assert_eq!(value(&harness, id, LENGTH), 1.0);
}

#[test]
fn a_drag_with_shift_is_fine() {
    let (mut harness, id) = standard();
    let by = Vec2::new(-0.5 * whole(&harness), 0.0);
    drag_by(&mut harness, "End handle", by, Modifiers::SHIFT);
    let length = value(&harness, id, LENGTH);
    assert!(length > 0.9 && length < 0.98, "{length}");
}

#[test]
fn the_fades_and_the_stretch_follow_their_handles() {
    let (mut harness, id) = standard();
    let whole = whole(&harness);
    let by = Vec2::new(0.3 * whole, 0.0);
    drag_by(&mut harness, "Fade in handle", by, Modifiers::NONE);
    near(value(&harness, id, FADE_IN), 0.3, 0.05);
    drag_by(&mut harness, "Fade out handle", -by, Modifiers::NONE);
    near(value(&harness, id, FADE_OUT), 0.3, 0.05);
    let by = Vec2::new(-0.4 * whole, 0.0);
    drag_by(&mut harness, "Stretch handle", by, Modifiers::NONE);
    near(value(&harness, id, STRETCH), 0.6, 0.05);
    // The other values are parts of the impulse: they stay.
    near(value(&harness, id, FADE_OUT), 0.3, 0.05);
    for (label, index) in [
        ("Fade in handle", FADE_IN),
        ("Fade out handle", FADE_OUT),
        ("Stretch handle", STRETCH),
    ] {
        double_click(&mut harness, label);
        assert_eq!(value(&harness, id, index), PARAMS[index].default);
    }
}

/// The picture follows the values, and the wheel changes only the stretch.
#[test]
fn the_picture_follows_the_wheel() {
    let (mut harness, id) = standard();
    let area = control(&harness, TIME);
    wheel(&mut harness, area.min + area.size() * Vec2::new(0.4, 0.3));
    let stretch = value(&harness, id, STRETCH);
    near(stretch, 1.05, 0.003);
    let mut expected = defaults(&PARAMS);
    expected[STRETCH] = stretch;
    assert_eq!(values(&harness, id), expected);
    wait_for(&mut harness, "the new impulse", |h| {
        let picture = controller(h).impulse_picture(id).unwrap();
        (picture.seconds / picture.source_seconds - stretch).abs() < 1e-4
    });
}

/// The time axis stays during a drag: the handle follows the pointer. After
/// the release the axis fits again.
#[test]
fn the_time_axis_does_not_move_during_a_drag() {
    let (mut harness, _) = standard();
    let from = center(&harness, "Stretch handle");
    let press = |pressed: bool, at: Pos2| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    hover(&mut harness, from);
    harness.input_mut().events.push(press(true, from));
    frames(&mut harness, 1);
    for step in 1..=8 {
        let at = from - Vec2::new(12.0 * step as f32, 0.0);
        harness.input_mut().events.push(Event::PointerMoved(at));
        frames(&mut harness, 2);
        let handle = center(&harness, "Stretch handle");
        // A step of the stretch (0.05 x) is some points long.
        assert!((handle.x - at.x).abs() < 45.0, "{handle:?}, {at:?}");
    }
    let at = from - Vec2::new(96.0, 0.0);
    harness.input_mut().events.push(press(false, at));
    frames(&mut harness, 3);
    let fit = center(&harness, "Stretch handle");
    assert!((fit.x - from.x).abs() < 2.0, "{fit:?}, {from:?}");
}

#[test]
fn the_handles_of_the_frequency_picture_change_their_values() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    drag_by(
        &mut harness,
        "Low shelf handle",
        Vec2::new(12.0, 20.0),
        Modifiers::NONE,
    );
    let (hz, gain) = (value(&harness, id, LOW_FREQ), value(&harness, id, LOW_GAIN));
    assert!(hz > 300.0 && hz < 600.0, "{hz} Hz");
    assert!(gain < -3.0 && gain > -15.0, "{gain} dB");
    assert_eq!(depth(&harness), steps + 1);
    drag_by(
        &mut harness,
        "High shelf handle",
        Vec2::new(-10.0, -200.0),
        Modifiers::NONE,
    );
    assert!(value(&harness, id, HIGH_FREQ) < 4_000.0);
    assert_eq!(value(&harness, id, HIGH_GAIN), 12.0);
    double_click(&mut harness, "High shelf handle");
    assert_eq!(value(&harness, id, HIGH_GAIN), 0.0);

    drag_by(
        &mut harness,
        "Low cut handle",
        Vec2::new(40.0, 0.0),
        Modifiers::NONE,
    );
    let hz = value(&harness, id, LOW_CUT);
    assert!(hz > 60.0 && hz < 200.0, "{hz} Hz");
    drag_by(
        &mut harness,
        "Low cut handle",
        Vec2::new(-300.0, 0.0),
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, LOW_CUT), 20.0);
    drag_by(
        &mut harness,
        "High cut handle",
        Vec2::new(-30.0, 0.0),
        Modifiers::NONE,
    );
    let hz = value(&harness, id, HIGH_CUT);
    assert!(hz > 3_000.0 && hz < 12_000.0, "{hz} Hz");
}

#[test]
fn the_menu_resets_the_impulse_or_the_tone() {
    let (mut harness, id) = standard();
    let changes = [
        (START, 0.2),
        (STRETCH, 1.4),
        (LOW_GAIN, -6.0),
        (HIGH_CUT, 5e3),
        (WET, 0.6),
    ];
    edit(&mut harness, id, &changes);
    let (area, steps) = (control(&harness, TIME), depth(&harness));
    let at = area.min + area.size() * Vec2::new(0.4, 0.3);
    menu(&mut harness, at, "Whole impulse");
    let mut expected = defaults(&PARAMS);
    (expected[LOW_GAIN], expected[HIGH_CUT], expected[WET]) = (-6.0, 5e3, 0.6);
    assert_eq!(values(&harness, id), expected);
    let area = control(&harness, TONE);
    let at = area.min + area.size() * Vec2::new(0.5, 0.6);
    menu(&mut harness, at, "Flat tone");
    (expected[LOW_GAIN], expected[HIGH_CUT]) = (0.0, 2e4);
    assert_eq!(values(&harness, id), expected);
    assert_eq!(depth(&harness), steps + 2);
}

#[test]
fn the_keys_change_the_length_the_wet_level_and_the_pre_delay() {
    let (mut harness, id) = standard();
    let area = control(&harness, TIME);
    hover(&mut harness, area.min + area.size() * Vec2::new(0.4, 0.3));
    for (key, modifiers, index, wanted) in [
        (Key::ArrowLeft, Modifiers::NONE, LENGTH, 0.98),
        (Key::ArrowLeft, Modifiers::SHIFT, LENGTH, 0.978),
        (Key::ArrowUp, Modifiers::NONE, WET, 0.35),
        (Key::ArrowDown, Modifiers::SHIFT, WET, 0.34),
        (Key::PageUp, Modifiers::NONE, PRE_DELAY, 5.0),
        (Key::PageDown, Modifiers::SHIFT, PRE_DELAY, 4.0),
    ] {
        harness.key_press_modifiers(modifiers, key);
        frames(&mut harness, 3);
        near(value(&harness, id, index), wanted, 1e-3);
    }
}

/// The large view edits the same device, with all knobs in one row.
#[test]
fn the_large_view_shows_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, TIME).len() == 2
    });
    frames(&mut harness, 3);
    let areas = rects_of(&harness, TIME);
    let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *areas.iter().max_by(wider).unwrap();
    assert!(large.width() > 500.0 && large.height() > 250.0, "{large:?}");
    let handles = rects_of(&harness, "End handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    let by = Vec2::new(-0.5 * large.width() / MARGIN, 0.0);
    drag(&mut harness, from, from + by);
    near(value(&harness, id, LENGTH), 0.5, 0.05);
    let below = |label: &str| {
        let rects = rects_of(&harness, label);
        let mut found = (rects.iter())
            .filter(|r| r.top() >= large.bottom() && r.bottom() < large.bottom() + 90.0);
        *found.next().unwrap_or_else(|| panic!("no {label}"))
    };
    assert_eq!(below("Start").top(), below("Ducking").top());
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, TIME).is_empty());
}

/// No control moves while the values and the impulse file change.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [
        TIME, TONE, "Room", "Hall", "Large", "Start", "Wet", "Low gain", "Ducking",
    ];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    let changes = [
        (START, 0.333),
        (STRETCH, 0.5),
        (LOW_GAIN, -23.5),
        (HIGH_CUT, 12_345.0),
        (DUCKING, 1.0),
        (PRE_DELAY, 250.0),
    ];
    edit(&mut harness, id, &changes);
    assert_eq!(places(&harness), before);
    let long = "a very long name of an impulse file from a large concert hall.wav";
    controller_mut(&mut harness)
        .set_impulse(id, Some(long.into()))
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(places(&harness), before);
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
        let (harness, _) = window_of(Vec2::new(1100.0, 700.0), NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        let labels = [
            TIME,
            TONE,
            "Plate",
            "Load impulse…",
            "Large",
            "Stretch",
            "Wet",
            "Ducking",
        ];
        for label in labels.into_iter().chain(HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, TIME).height() >= 79.0);
        let file = control(&harness, "Load impulse…");
        assert!(file.right() < control(&harness, "Large").left());
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_convolution_panel() {
    let (mut harness, id) = standard();
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("panel: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
