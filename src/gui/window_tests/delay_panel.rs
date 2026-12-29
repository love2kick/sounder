//! Window tests of phase 167: the delay with the picture of its repeats.

use sounder_dsp::effects::echo::{
    CHARACTER, DIFFUSION, DRIVE, DUCKING, FEEDBACK, FREEZE, HIGH_CUT, LOW_CUT, MIX, MODULATION,
    PARAMS, PING_PONG, REVERSE, RIGHT_TIME, SYNC, TIME as FREE_TIME, TRIPLET, WIDTH,
};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover,
    live_bars, menu, near, undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

/// The names of the pictures for the clicks.
const TIME: &str = "Delay time picture";
const FILTER: &str = "Delay filter picture";
const NOTE: &str = "Delay note value";

/// The names of all handles.
const HANDLES: [&str; 5] = [
    "Time handle",
    "Right time handle",
    "Feedback handle",
    "Low cut handle",
    "High cut handle",
];

fn delay_window(
    size: Vec2,
    kind: NewTrack,
    change: impl FnOnce(&mut crate::settings::Settings),
) -> (Window, DeviceId) {
    device_window(DeviceKind::Delay, TIME, size, kind, change)
}

fn standard() -> (Window, DeviceId) {
    delay_window(super::SIZE, NewTrack::Midi(None), |_| {})
}

/// Give the points of the time picture for one second.
fn points_per_second(harness: &Window, seconds: f32) -> f32 {
    let at = center(harness, "Time handle").x;
    (at - control(harness, TIME).left()) / seconds
}

/// Drag a handle to the side by a part of a second.
fn drag_time(harness: &mut Window, label: &str, points: f32, keys: Modifiers) {
    drag_by(harness, label, Vec2::new(points, 0.0), keys);
}

#[test]
fn a_new_delay_is_the_old_one_and_a_drag_snaps_to_a_note_value_in_one_undo_step() {
    let (mut harness, id) = standard();
    let defaults: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
    assert_eq!(values(&harness, id), defaults);
    let steps = depth(&harness);
    // The start is 1/8 dotted: 375 ms at 120 BPM. 1/4 triplet is 333 ms.
    let second = points_per_second(&harness, 0.375);
    drag_time(&mut harness, "Time handle", -0.05 * second, Modifiers::NONE);
    let note = |h: &Window| [SYNC, TRIPLET].map(|index| value(h, id, index));
    assert_eq!(note(&harness), [4.0, 1.0]);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), defaults);
    drag_time(&mut harness, "Time handle", 0.12 * second, Modifiers::NONE);
    assert_eq!(note(&harness), [4.0, 0.0]);
    double_click(&mut harness, "Time handle");
    assert_eq!(note(&harness), [3.0, 0.0]);
    // Without a change there is no undo step.
    let steps = depth(&harness);
    double_click(&mut harness, "Time handle");
    assert_eq!(depth(&harness), steps);
}

#[test]
fn without_sync_the_handle_changes_the_time_and_shift_is_fine() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(SYNC, 0.0)]);
    let second = points_per_second(&harness, 0.25);
    drag_time(&mut harness, "Time handle", 0.1 * second, Modifiers::NONE);
    near(value(&harness, id, FREE_TIME), 0.35, 0.03);
    undo(&mut harness);
    let steps = depth(&harness);
    drag_time(&mut harness, "Time handle", 0.1 * second, Modifiers::SHIFT);
    let fine = value(&harness, id, FREE_TIME);
    assert!(fine > 0.2505 && fine < 0.29, "{fine} s");
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(value(&harness, id, SYNC), 0.0);
    double_click(&mut harness, "Time handle");
    assert_eq!(value(&harness, id, FREE_TIME), 0.25);
}

#[test]
fn the_handles_change_the_mix_the_right_time_and_the_feedback() {
    let (mut harness, id) = standard();
    drag_by(
        &mut harness,
        "Time handle",
        Vec2::new(0.0, -20.0),
        Modifiers::NONE,
    );
    near(value(&harness, id, MIX), 0.5, 0.05);
    assert_eq!(value(&harness, id, SYNC), 3.0);

    let second = points_per_second(&harness, 0.375);
    drag_time(
        &mut harness,
        "Right time handle",
        0.18 * second,
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, RIGHT_TIME), 1.5);
    drag_time(&mut harness, "Right time handle", -60.0, Modifiers::SHIFT);
    let free = value(&harness, id, RIGHT_TIME);
    assert!(free < 1.49 && free > 1.34, "{free}");
    double_click(&mut harness, "Right time handle");
    assert_eq!(value(&harness, id, RIGHT_TIME), 1.0);

    // The bar follows the pointer.
    let by = Vec2::new(0.0, -5.0);
    let from = drag_by(&mut harness, "Feedback handle", by, Modifiers::NONE);
    let to = center(&harness, "Feedback handle");
    assert!((to.y - from.y + 5.0).abs() < 1.0, "{from:?} {to:?}");
    assert!(value(&harness, id, FEEDBACK) > 0.45);
    let far = Vec2::new(0.0, 200.0);
    drag_by(&mut harness, "Feedback handle", far, Modifiers::NONE);
    assert_eq!(value(&harness, id, FEEDBACK), 0.0);
    double_click(&mut harness, "Feedback handle");
    assert_eq!(value(&harness, id, FEEDBACK), 0.35);
}

/// With Ping-pong the second repeat is on the right side: the handle "F" is
/// under the line, and "R" is at the end of both times.
#[test]
fn ping_pong_moves_the_handles_to_the_second_repeat() {
    let (mut harness, id) = standard();
    click(&mut harness, "Ping-pong");
    assert_eq!(value(&harness, id, PING_PONG), 1.0);
    let middle = control(&harness, TIME).center().y;
    let [feedback, right] = ["Feedback handle", "Right time handle"].map(|l| center(&harness, l));
    assert!(feedback.y > middle && right.y > feedback.y + 13.0);
    assert!((feedback.x - right.x).abs() < 1.0);
    let by = Vec2::new(0.0, -6.0);
    drag_by(&mut harness, "Feedback handle", by, Modifiers::NONE);
    assert!(value(&harness, id, FEEDBACK) < 0.3);
    let second = points_per_second(&harness, 0.375);
    drag_time(
        &mut harness,
        "Right time handle",
        -0.17 * second,
        Modifiers::NONE,
    );
    assert_eq!(value(&harness, id, RIGHT_TIME), 0.5);
}

#[test]
fn the_wheel_changes_the_feedback() {
    let (mut harness, id) = standard();
    let area = control(&harness, TIME);
    let free = area.min + area.size() * Vec2::new(0.7, 0.2);
    for (n, at) in [free, center(&harness, "Time handle")]
        .into_iter()
        .enumerate()
    {
        wheel(&mut harness, at);
        near(value(&harness, id, FEEDBACK), 0.37 + 0.02 * n as f32, 0.01);
    }
    // The wheel over the filter does nothing.
    let at = control(&harness, FILTER).center();
    let before = values(&harness, id);
    wheel(&mut harness, at);
    assert_eq!(values(&harness, id), before);
}

#[test]
fn the_handles_of_the_filter_change_the_cuts() {
    let (mut harness, id) = standard();
    for (label, index, by, end) in [
        ("Low cut handle", LOW_CUT, 25.0, 20.0),
        ("High cut handle", HIGH_CUT, -25.0, 20_000.0),
    ] {
        let start = value(&harness, id, index);
        drag_time(&mut harness, label, by, Modifiers::NONE);
        let moved = (value(&harness, id, index) / start).log2();
        assert!(moved.abs() > 1.0 && moved.abs() < 2.5, "{label}: {moved}");
        assert_eq!(moved > 0.0, by > 0.0);
        drag_time(&mut harness, label, -8.0 * by, Modifiers::NONE);
        assert_eq!(value(&harness, id, index), end);
        double_click(&mut harness, label);
        assert_eq!(value(&harness, id, index), start);
    }
}

/// The time axis stays during a drag and fits again after it.
#[test]
fn the_time_axis_does_not_move_during_a_drag() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(SYNC, 0.0)]);
    let from = center(&harness, "Time handle");
    let press = |pressed: bool, at: Pos2| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    hover(&mut harness, from);
    harness.input_mut().events.push(press(true, from));
    frames(&mut harness, 1);
    let mut at = from;
    for _ in 0..8 {
        at.x += 10.0;
        harness.input_mut().events.push(Event::PointerMoved(at));
        frames(&mut harness, 2);
        let handle = center(&harness, "Time handle");
        // A mark can hold the handle for a short way.
        assert!((handle.x - at.x).abs() < 8.0, "{handle:?}, {at:?}");
    }
    harness.input_mut().events.push(press(false, at));
    frames(&mut harness, 3);
    let fit = center(&harness, "Time handle");
    assert!((fit.x - from.x).abs() < 3.0, "{fit:?}, {from:?}");
}

#[test]
fn the_buttons_and_the_menu_of_the_notes_set_their_values() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    let buttons = [
        ("Digital", CHARACTER, 1.0),
        ("Tape", CHARACTER, 0.0),
        ("3", TRIPLET, 1.0),
        ("Ping-pong", PING_PONG, 1.0),
        ("Reverse", REVERSE, 1.0),
        ("Reverse", REVERSE, 0.0),
    ];
    for (n, (label, index, wanted)) in buttons.into_iter().enumerate() {
        click(&mut harness, label);
        assert_eq!(value(&harness, id, index), wanted, "{label}");
        assert_eq!(depth(&harness), steps + n + 1, "{label}");
    }
    let steps = depth(&harness);
    for (label, wanted) in [("1/4", [4.0, 0.0]), ("1/8 triplet", [2.0, 1.0])] {
        click(&mut harness, NOTE);
        wait_for(&mut harness, label, |h| !rects_of(h, label).is_empty());
        let item = rects_of(&harness, label)[0].center();
        click_at(&mut harness, item, Modifiers::NONE);
        frames(&mut harness, 3);
        assert_eq!([SYNC, TRIPLET].map(|i| value(&harness, id, i)), wanted);
    }
    assert_eq!(depth(&harness), steps + 2);
}

#[test]
fn the_menu_of_the_pictures_has_the_notes_the_switches_and_the_link() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(RIGHT_TIME, 1.5)]);
    let area = control(&harness, TIME);
    let free = area.min + area.size() * Vec2::new(0.7, 0.2);
    let filter = control(&harness, FILTER).center();
    let handle = center(&harness, "Time handle");
    let steps = depth(&harness);
    for (n, (at, label, index, wanted)) in [
        (free, "Link the right time", RIGHT_TIME, 1.0),
        (filter, "1/2", SYNC, 6.0),
        (handle, "Sync off", SYNC, 0.0),
        (free, "Digital", CHARACTER, 1.0),
        (free, "Reverse", REVERSE, 1.0),
        (filter, "Freeze", FREEZE, 1.0),
    ]
    .into_iter()
    .enumerate()
    {
        menu(&mut harness, at, label);
        assert_eq!(value(&harness, id, index), wanted, "{label}");
        assert_eq!(depth(&harness), steps + n + 1, "{label}");
    }
}

#[test]
fn controls_without_an_effect_tell_the_reason() {
    let (mut harness, id) = standard();
    let tells = |h: &mut Window, label: &str, reason: &str| {
        let at = center(h, label);
        hover(h, at);
        wait_for(h, reason, |h| shows_text(h, reason));
    };
    tells(&mut harness, "Time", "Sync sets the time. Set Sync to Off.");
    tells(&mut harness, "Mod rate", "Modulation is 0.");
    edit(&mut harness, id, &[(SYNC, 0.0), (FREE_TIME, 0.02)]);
    tells(&mut harness, "3", "Triplet needs Sync.");
    tells(&mut harness, "Diffusion", "The time is under 40 ms.");
    click(&mut harness, "Reverse");
    let reason = "Reverse has no modulation and no diffusion.";
    tells(&mut harness, "Modulation", reason);
    click(&mut harness, "Freeze");
    assert!(shows_text(&harness, "Frozen"));
    let reason = "Freeze holds the loop. Turn Freeze off.";
    for label in ["Feedback", "Drive", "Reverse", NOTE, "Feedback handle"] {
        tells(&mut harness, label, reason);
        let away = control(&harness, FILTER).center();
        hover(&mut harness, away);
        wait_for(&mut harness, "no reason", |h| !shows_text(h, reason));
    }
    // The handles, the buttons and the wheel do nothing. The mix is free.
    let before = values(&harness, id);
    for label in HANDLES {
        let by = Vec2::new(20.0, -10.0);
        drag_by(&mut harness, label, by, Modifiers::NONE);
        double_click(&mut harness, label);
    }
    click(&mut harness, "Digital");
    let at = center(&harness, "Time handle");
    wheel(&mut harness, at);
    assert_eq!(values(&harness, id), before);
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    near(value(&harness, id, MIX), 0.35, 1e-4);
}

#[test]
fn the_keys_work_only_while_the_pointer_is_on_the_panel() {
    let (mut harness, id) = standard();
    let at = control(&harness, TIME).center();
    hover(&mut harness, at);
    let note = |h: &Window| [SYNC, TRIPLET].map(|index| value(h, id, index));
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(note(&harness), [4.0, 0.0]);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(note(&harness), [6.0, 1.0]);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(note(&harness), [4.0, 0.0]);
    edit(&mut harness, id, &[(SYNC, 0.0)]);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::SHIFT);
    near(
        value(&harness, id, FREE_TIME),
        0.25 * 2.0_f32.powf(0.9 / 12.0),
        1e-3,
    );
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    near(value(&harness, id, MIX), 0.34, 1e-4);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    press_key(&mut harness, Key::PageDown, Modifiers::SHIFT);
    near(value(&harness, id, FEEDBACK), 0.39, 1e-4);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, FREEZE), 1.0);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    near(value(&harness, id, FEEDBACK), 0.39, 1e-4);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(value(&harness, id, FREEZE), 0.0);

    let after = values(&harness, id);
    hover(&mut harness, Pos2::new(300.0, 200.0));
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    assert_eq!(values(&harness, id), after);
}

/// The pointer on a bar tells the numbers of the repeat, and the bars at the
/// edges show the reports of the engine.
#[test]
fn a_bar_tells_its_numbers_and_the_live_bars_show_the_levels() {
    let (mut harness, id) = standard();
    let area = control(&harness, TIME);
    // The third repeat, on the lane of the right side.
    let x = area.left() + 3.0 * (center(&harness, "Time handle").x - area.left());
    hover(&mut harness, Pos2::new(x, area.center().y + 3.0));
    wait_for(&mut harness, "the repeat", |h| {
        shows_text(h, "Repeat 3: 1.125 s, -29.0 dB, both sides")
    });

    assert!(live_bars(&harness, area).is_empty());
    let status = sounder_engine::DeviceStatus {
        peak: 0.5,
        reduction: -15.0,
        load: 0.0,
        display: -20.0,
        loudness: None,
    };
    controller_mut(&mut harness).report_device(id, status);
    frames(&mut harness, 1);
    let [level, ducking] = live_bars(&harness, area)[..] else {
        panic!("two bars")
    };
    assert_eq!([level.left(), ducking.right()], [area.left(), area.right()]);
    assert!(level.height() > 2.0 * ducking.height());
}

#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [
        TIME,
        FILTER,
        NOTE,
        "3",
        "Tape",
        "Ping-pong",
        "Reverse",
        "Freeze",
        "Large",
        "Mix",
        "Diffusion",
    ];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    let long = [
        (SYNC, 7.0),
        (TRIPLET, 1.0),
        (RIGHT_TIME, 1.333),
        (FEEDBACK, 0.95),
        (WIDTH, 0.0),
        (DRIVE, 1.0),
        (MODULATION, 1.0),
        (DIFFUSION, 1.0),
        (DUCKING, 1.0),
    ];
    edit(&mut harness, id, &long);
    assert_eq!(places(&harness), before);
    for switch in [CHARACTER, PING_PONG, REVERSE, FREEZE] {
        edit(&mut harness, id, &[(switch, 1.0)]);
        assert_eq!(places(&harness), before);
    }
}

#[test]
fn the_large_view_edits_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    frames(&mut harness, 3);
    let pictures = rects_of(&harness, TIME);
    assert_eq!(pictures.len(), 2);
    let widest = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *pictures.iter().max_by(widest).unwrap();
    assert!(large.width() > 500.0 && large.height() > 250.0, "{large:?}");
    // A delay has no spectrum: a scope would keep the chain awake.
    assert_eq!(controller(&harness).scope(), None);
    // All knobs are in one row under the pictures.
    let below = |label: &str| {
        let rects = rects_of(&harness, label);
        let knob = rects
            .into_iter()
            .find(|r| r.top() >= large.bottom() && r.bottom() < large.bottom() + 90.0);
        knob.unwrap_or_else(|| panic!("no {label}"))
    };
    let filters = rects_of(&harness, FILTER);
    let end = filters.iter().map(|r| r.right()).fold(0.0, f32::max);
    assert_eq!(below("Time").top(), below("Diffusion").top());
    assert!(below("Diffusion").right() <= end + 1.0);

    let handles = rects_of(&harness, "Time handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    // From 1/8 dotted to 1/8.
    let by = (from.x - large.left()) / 3.0;
    drag(&mut harness, from, from - Vec2::new(by, 0.0));
    assert_eq!(value(&harness, id, SYNC), 2.0);
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, TIME).is_empty());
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
        let (harness, _) = delay_window(Vec2::new(1100.0, 700.0), NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        let labels = [
            TIME,
            FILTER,
            NOTE,
            "3",
            "Digital",
            "Freeze",
            "Large",
            "Mix",
            "Diffusion",
        ];
        for label in labels.into_iter().chain(HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, TIME).height() >= 79.0);
        assert!(control(&harness, "Freeze").right() < control(&harness, "Large").left());
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_delay_panel() {
    let (mut harness, id) = standard();
    let long = [(FEEDBACK, 0.95), (DRIVE, 0.5), (DIFFUSION, 1.0)];
    edit(&mut harness, id, &long);
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("panel: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
