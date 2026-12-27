//! Window tests of phase 169: the compressor and the glue compressor with the
//! transfer curve and the history of the levels.

use sounder_dsp::effects::{compressor, glue};
use sounder_engine::{TracePoint, device_params};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values,
};
use super::*;
use crate::controller::NewTrack;

/// The names of the pictures for the clicks.
const CURVE: &str = "Transfer curve picture";
const HISTORY: &str = "Level history picture";

/// The names of all handles.
const HANDLES: [&str; 4] = [
    "Threshold handle",
    "Ratio handle",
    "Knee handle",
    "Threshold line handle",
];

/// The levels in dB over the width and over the height of the transfer curve.
const INPUT_SPAN: f32 = 78.0;
const OUTPUT_SPAN: f32 = 84.0;

fn window_of(kind: DeviceKind) -> (Window, DeviceId) {
    device_window(kind, CURVE, super::SIZE, NewTrack::Midi(None), |_| {})
}

fn standard() -> (Window, DeviceId) {
    window_of(DeviceKind::Compressor)
}

/// The points of the transfer curve for one dB of the input and of the output.
fn per_db(harness: &Window) -> Vec2 {
    let size = control(harness, CURVE).size();
    size / Vec2::new(INPUT_SPAN, OUTPUT_SPAN)
}

/// The points of the history for one dB: the line of the threshold is at -18 dB.
fn history_db(harness: &Window) -> f32 {
    let line = center(harness, "Threshold line handle").y;
    (line - control(harness, HISTORY).top()) / 18.0
}

/// A place on a picture without a handle.
fn free(harness: &Window, picture: &str) -> Pos2 {
    let area = control(harness, picture);
    area.min + area.size() * Vec2::new(0.4, 0.15)
}

#[test]
fn a_drag_of_the_threshold_is_one_undo_step_and_shift_is_fine() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    let by = Vec2::new(-12.0 * per_db(&harness).x, 0.0);
    drag_by(&mut harness, "Threshold handle", by, Modifiers::NONE);
    let coarse = value(&harness, id, compressor::THRESHOLD);
    near(coarse, -30.0, 0.02);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);

    drag_by(&mut harness, "Threshold handle", by, Modifiers::SHIFT);
    let fine = value(&harness, id, compressor::THRESHOLD);
    assert!(fine < -18.2 && fine > -22.0, "{fine} dB");
    double_click(&mut harness, "Threshold handle");
    assert_eq!(value(&harness, id, compressor::THRESHOLD), -18.0);
    // Without a change there is no undo step.
    let steps = depth(&harness);
    double_click(&mut harness, "Threshold handle");
    assert_eq!(depth(&harness), steps);
}

#[test]
fn the_ratio_and_the_knee_follow_their_handles() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let by = Vec2::new(0.0, -10.0);
    let from = drag_by(&mut harness, "Ratio handle", by, Modifiers::NONE);
    let ratio = value(&harness, id, compressor::RATIO);
    assert!(ratio < 3.0 && ratio > 1.1, "{ratio}");
    let handle = center(&harness, "Ratio handle");
    assert!((handle - from - by).length() < 1.5, "{handle:?} {from:?}");
    // Under the threshold the ratio is the highest one, over the line 1:1 it is 1.
    for (to, wanted) in [(200.0, 20.0), (-300.0, 1.0)] {
        let by = Vec2::new(0.0, to);
        drag_by(&mut harness, "Ratio handle", by, Modifiers::NONE);
        assert_eq!(value(&harness, id, compressor::RATIO), wanted);
    }
    double_click(&mut harness, "Ratio handle");
    assert_eq!(values(&harness, id), start);

    // The handle is at the half knee.
    let by = Vec2::new(2.0 * per_db(&harness).x, 0.0);
    drag_by(&mut harness, "Knee handle", by, Modifiers::NONE);
    let knee = value(&harness, id, compressor::KNEE);
    near(knee, start[compressor::KNEE] + 4.0, 0.03);
    double_click(&mut harness, "Knee handle");
    assert_eq!(values(&harness, id), start);
}

/// The ratio of the glue compressor has steps: the handle takes the nearest one.
#[test]
fn the_glue_compressor_has_the_same_panel_with_its_steps() {
    let (mut harness, id) = window_of(DeviceKind::Glue);
    let start = values(&harness, id);
    for (by, wanted) in [(200.0, 2.0), (-300.0, 0.0)] {
        let by = Vec2::new(0.0, by);
        drag_by(&mut harness, "Ratio handle", by, Modifiers::NONE);
        assert_eq!(value(&harness, id, glue::RATIO), wanted);
    }
    double_click(&mut harness, "Ratio handle");
    let by = Vec2::new(-3.0 * per_db(&harness).x, 0.0);
    drag_by(&mut harness, "Threshold handle", by, Modifiers::NONE);
    near(
        value(&harness, id, glue::THRESHOLD),
        start[glue::THRESHOLD] - 3.0,
        0.03,
    );
    double_click(&mut harness, "Threshold handle");
    assert_eq!(values(&harness, id), start);
    let steps = depth(&harness);
    for (label, index, wanted) in [
        ("RMS", glue::DETECTOR, 1.0),
        ("Soft clip", glue::SOFT_CLIP, 1.0 - start[glue::SOFT_CLIP]),
    ] {
        click(&mut harness, label);
        assert_eq!(value(&harness, id, index), wanted, "{label}");
    }
    assert_eq!(depth(&harness), steps + 2);
}

#[test]
fn the_line_of_the_history_moves_the_threshold() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    let by = Vec2::new(0.0, 12.0 * history_db(&harness));
    drag_by(&mut harness, "Threshold line handle", by, Modifiers::NONE);
    near(value(&harness, id, compressor::THRESHOLD), -30.0, 0.02);
    assert_eq!(depth(&harness), steps + 1);
    double_click(&mut harness, "Threshold line handle");
    assert_eq!(value(&harness, id, compressor::THRESHOLD), -18.0);
}

#[test]
fn the_switches_change_the_detector_and_the_release() {
    let (mut harness, id) = standard();
    let steps = depth(&harness);
    click(&mut harness, "RMS");
    assert_eq!(value(&harness, id, compressor::DETECTOR), 1.0);
    // A click on the present detector is no change.
    click(&mut harness, "RMS");
    click(&mut harness, "Auto release");
    assert_eq!(value(&harness, id, compressor::AUTO_RELEASE), 1.0);
    assert_eq!(depth(&harness), steps + 2);
    click(&mut harness, "Peak");
    click(&mut harness, "Auto release");
    let expected = sounder_dsp::param::defaults(device_params(DeviceKind::Compressor));
    assert_eq!(values(&harness, id), expected);
}

/// Listen is no edit. The status bar shows it, also when the panel is out of view.
#[test]
fn listen_is_a_switch_that_the_status_bar_can_end() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    let listens = |h: &Window| controller(h).side_listening() == Some(id);
    click(&mut harness, "Listen");
    assert!(listens(&harness));
    let label = controller(&harness).device_label(id);
    let status = format!("Listen: side-chain of {label}");
    let at = rects_of(&harness, &status)[0].center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!listens(&harness));
    assert!(rects_of(&harness, &status).is_empty());

    let at = free(&harness, CURVE);
    hover(&mut harness, at);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert!(listens(&harness));
    assert_eq!(values(&harness, id), before);
    assert_eq!(depth(&harness), steps);
    // A bypassed device has nothing to hear.
    controller_mut(&mut harness)
        .set_device_bypass(id, true)
        .unwrap();
    wait_for(&mut harness, "the end", |h| !listens(h));
    click(&mut harness, "Listen");
    assert!(!listens(&harness));
}

#[test]
fn the_keys_change_the_threshold_the_ratio_and_the_makeup() {
    let (mut harness, id) = standard();
    let at = free(&harness, CURVE);
    hover(&mut harness, at);
    for (key, modifiers, index, wanted) in [
        (
            Key::ArrowLeft,
            Modifiers::NONE,
            compressor::THRESHOLD,
            -19.0,
        ),
        (
            Key::ArrowRight,
            Modifiers::SHIFT,
            compressor::THRESHOLD,
            -18.9,
        ),
        (Key::ArrowUp, Modifiers::NONE, compressor::RATIO, 4.4),
        (Key::ArrowDown, Modifiers::SHIFT, compressor::RATIO, 4.356),
        (Key::PageUp, Modifiers::NONE, compressor::MAKEUP, 1.0),
        (Key::PageDown, Modifiers::SHIFT, compressor::MAKEUP, 0.9),
    ] {
        harness.key_press_modifiers(modifiers, key);
        frames(&mut harness, 3);
        near(value(&harness, id, index), wanted, 1e-3);
    }
}

#[test]
fn the_menu_resets_the_curve_or_the_filter() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let changes = [
        (compressor::THRESHOLD, -40.0),
        (compressor::KNEE, 0.0),
        (compressor::LOW_CUT, 150.0),
        (compressor::HIGH_CUT, 5e3),
        (compressor::MIX, 0.6),
    ];
    edit(&mut harness, id, &changes);
    let steps = depth(&harness);
    let at = free(&harness, CURVE);
    menu(&mut harness, at, "Reset curve");
    assert_eq!(value(&harness, id, compressor::THRESHOLD), -18.0);
    assert_eq!(value(&harness, id, compressor::LOW_CUT), 150.0);
    let at = free(&harness, HISTORY);
    menu(&mut harness, at, "Side-chain filter off");
    let mut expected = start;
    expected[compressor::MIX] = 0.6;
    assert_eq!(values(&harness, id), expected);
    assert_eq!(depth(&harness), steps + 2);
}

/// Give points of a level and of a gain reduction for `seconds`.
fn sound(seconds: f32, level: f32, reduction: f32) -> Vec<TracePoint> {
    let point = TracePoint {
        seconds: 0.005,
        level,
        reduction,
        ..TracePoint::SILENCE
    };
    vec![point; (seconds / 0.005) as usize]
}

/// Give the lines in a picture whose highest y position is `top`.
fn has_line_at(harness: &Window, area: Rect, top: f32) -> bool {
    let mut shapes = harness.output().shapes.iter();
    shapes.any(|clipped| match &clipped.shape {
        egui::Shape::Path(path) if area.contains_rect(clipped.clip_rect.shrink(1.0)) => {
            let high = path
                .points
                .iter()
                .map(|p| p.y)
                .fold(f32::INFINITY, f32::min);
            path.points.len() > 20 && (high - top).abs() < 1.0
        }
        _ => false,
    })
}

/// Tell if the dot of the level is at `at`.
fn has_dot(harness: &Window, at: Pos2) -> bool {
    let mut shapes = harness.output().shapes.iter();
    shapes.any(|clipped| {
        matches!(&clipped.shape, egui::Shape::Circle(dot) if dot.center.distance(at) < 1.0)
    })
}

/// The engine sends the history only for a visible picture, and the pictures
/// show its values.
#[test]
fn the_pictures_show_the_levels_of_the_engine() {
    let (mut harness, id) = standard();
    assert!(controller(&harness).is_tracing(&[id]));
    controller_mut(&mut harness).report_trace(id, &sound(2.0, -6.0, -9.0));
    frames(&mut harness, 1);
    let area = control(&harness, HISTORY);
    let db = history_db(&harness);
    // The highest point of the level is at -6 dB. The line of the reduction ends at -9 dB.
    for wanted in [6.0, 9.0] {
        assert!(
            has_line_at(&harness, area, area.top() + wanted * db),
            "{wanted} dB"
        );
    }
    // 4:1 over -18 dB: -6 dB gives -15 dB.
    let curve = control(&harness, CURVE);
    let at = Pos2::new(
        curve.left() + curve.width() * 60.0 / INPUT_SPAN,
        curve.bottom() - curve.height() * 57.0 / OUTPUT_SPAN,
    );
    assert!(has_dot(&harness, at), "no dot at {at:?}");

    // Without the panel the engine sends nothing.
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).is_tracing(&[]));
}

/// The large view edits the same device, with all knobs in one row.
#[test]
fn the_large_view_shows_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, CURVE).len() == 2
    });
    frames(&mut harness, 3);
    let areas = rects_of(&harness, CURVE);
    let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *areas.iter().max_by(wider).unwrap();
    assert!(large.width() > 340.0 && large.height() > 250.0, "{large:?}");
    let handles = rects_of(&harness, "Threshold handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    let by = Vec2::new(-12.0 * large.width() / INPUT_SPAN, 0.0);
    drag(&mut harness, from, from + by);
    near(value(&harness, id, compressor::THRESHOLD), -30.0, 0.02);
    let below = |label: &str| {
        let rects = rects_of(&harness, label);
        let mut found = (rects.iter())
            .filter(|r| r.top() >= large.bottom() && r.bottom() < large.bottom() + 90.0);
        *found.next().unwrap_or_else(|| panic!("no {label}"))
    };
    assert_eq!(below("Threshold").top(), below("SC high cut").top());
    // Two pictures of one device are one history.
    assert!(controller(&harness).is_tracing(&[id]));
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, CURVE).is_empty());
}

/// No control moves while the values and the levels change.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [
        CURVE,
        HISTORY,
        "Peak",
        "Auto release",
        "Listen",
        "Large",
        "Threshold",
        "Lookahead",
        "Makeup",
        "SC high cut",
    ];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    let changes = [
        (compressor::THRESHOLD, -60.0),
        (compressor::RATIO, 20.0),
        (compressor::RELEASE, 1.234),
        (compressor::HIGH_CUT, 12_345.0),
        (compressor::DETECTOR, 1.0),
    ];
    edit(&mut harness, id, &changes);
    controller_mut(&mut harness).report_trace(id, &sound(1.0, 3.0, -40.0));
    click(&mut harness, "Listen");
    assert_eq!(places(&harness), before);
}

/// The panel works on an audio track, fits into the device area of a small
/// window, also with large text, and paints in each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    let zooms = [
        (1.0, Theme::Dark, DeviceKind::Compressor),
        (1.0, Theme::HighContrast, DeviceKind::Glue),
        (1.25, Theme::Light, DeviceKind::Compressor),
        (1.25, Theme::Dark, DeviceKind::Glue),
    ];
    for (zoom, theme, kind) in zooms {
        let size = Vec2::new(1100.0, 700.0);
        let (harness, _) = device_window(kind, CURVE, size, NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        let labels = [
            CURVE,
            HISTORY,
            "Peak",
            "RMS",
            "Listen",
            "Large",
            "Threshold",
            "Release",
            "Mix",
            "SC low cut",
            "SC high cut",
        ];
        for label in labels.into_iter().chain(HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, CURVE).height() >= 79.0);
        assert!(control(&harness, "Listen").right() < control(&harness, "Large").left());
    }
}

/// The time of the panel with a full history. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_compressor_panel() {
    let (mut harness, id) = standard();
    controller_mut(&mut harness).report_trace(id, &sound(6.0, -6.0, -9.0));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("panel: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
