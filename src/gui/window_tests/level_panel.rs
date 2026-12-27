//! Window tests of phase 171: the gate, the limiter and the clipper with the
//! history of their levels.

use sounder_dsp::effects::{clipper, gate, limiter};
use sounder_dsp::param::defaults;
use sounder_engine::{GateState, TracePoint, device_params};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values,
};
use super::*;
use crate::controller::NewTrack;

/// The names of the pictures for the clicks.
const HISTORY: &str = "Level history picture";
const CURVE: &str = "Transfer curve picture";

/// The dB from the top of the history to the default threshold of a gate, and
/// to the default ceiling of the limiter and the clipper.
const GATE_LINE: f32 = 40.0;
const CUT_LINE: f32 = 12.3;

/// The dB over the width and over the height of the curve of the clipper.
const CURVE_SPAN: f32 = 60.0;

const KINDS: [DeviceKind; 3] = [DeviceKind::Gate, DeviceKind::Limiter, DeviceKind::Clipper];

fn window_of(kind: DeviceKind) -> (Window, DeviceId) {
    device_window(kind, HISTORY, super::SIZE, NewTrack::Midi(None), |_| {})
}

/// The controls of a panel without its knobs.
fn labels(kind: DeviceKind) -> &'static [&'static str] {
    match kind {
        DeviceKind::Gate => &[
            HISTORY,
            "Threshold line handle",
            "Closing line handle",
            "Range line handle",
            "Listen",
            "Set threshold",
            "Large",
        ],
        DeviceKind::Limiter => &[
            HISTORY,
            "Ceiling line handle",
            "True peak",
            "Reset loudness",
            "Large",
        ],
        _ => &[
            HISTORY,
            CURVE,
            "Ceiling line handle",
            "Ceiling handle",
            "Gain handle",
            "Knee handle",
            "2x",
            "4x",
            "Large",
        ],
    }
}

/// The labels of the knobs of a panel.
fn knobs(kind: DeviceKind) -> &'static [&'static str] {
    match kind {
        DeviceKind::Gate => &[
            "Threshold",
            "Return",
            "Range",
            "Attack",
            "Hold",
            "Release",
            "SC low cut",
            "SC high cut",
        ],
        DeviceKind::Limiter => &["Gain", "Ceiling", "Release", "Lookahead"],
        _ => &["Gain", "Ceiling", "Knee", "Mix"],
    }
}

/// The points of the history for one dB. The handle `name` is `below` dB under the top.
fn per_db(harness: &Window, name: &str, below: f32) -> f32 {
    (center(harness, name).y - control(harness, HISTORY).top()) / below
}

/// A place on the history without a handle.
fn free(harness: &Window) -> Pos2 {
    let area = control(harness, HISTORY);
    area.min + area.size() * Vec2::new(0.5, 0.3)
}

#[test]
fn a_drag_of_the_threshold_is_one_undo_step_and_shift_is_fine() {
    for (kind, name, index, below) in [
        (
            DeviceKind::Gate,
            "Threshold line handle",
            gate::THRESHOLD,
            GATE_LINE,
        ),
        (
            DeviceKind::Limiter,
            "Ceiling line handle",
            limiter::CEILING,
            CUT_LINE,
        ),
        (
            DeviceKind::Clipper,
            "Ceiling line handle",
            clipper::CEILING,
            CUT_LINE,
        ),
    ] {
        let (mut harness, id) = window_of(kind);
        let (before, steps) = (values(&harness, id), depth(&harness));
        let by = Vec2::new(0.0, 12.0 * per_db(&harness, name, below));
        drag_by(&mut harness, name, by, Modifiers::NONE);
        near(value(&harness, id, index), before[index] - 12.0, 0.02);
        assert_eq!(depth(&harness), steps + 1);
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);

        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let fine = before[index] - value(&harness, id, index);
        assert!(fine > 0.2 && fine < 4.0, "{kind:?}: {fine} dB");
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before);
        // Without a change there is no undo step.
        let steps = depth(&harness);
        double_click(&mut harness, name);
        assert_eq!(depth(&harness), steps);
    }
}

/// The closing line stays the same distance under the threshold, and its drag
/// changes the distance.
#[test]
fn the_closing_line_and_the_range_follow_their_handles() {
    let (mut harness, id) = window_of(DeviceKind::Gate);
    let db = per_db(&harness, "Threshold line handle", GATE_LINE);
    let distance =
        |h: &Window| center(h, "Closing line handle").y - center(h, "Threshold line handle").y;
    assert!((distance(&harness) - 3.0 * db).abs() < 0.5);
    let by = Vec2::new(0.0, 7.0 * db);
    drag_by(&mut harness, "Closing line handle", by, Modifiers::NONE);
    near(value(&harness, id, gate::RETURN), 10.0, 0.03);
    drag_by(&mut harness, "Threshold line handle", -by, Modifiers::NONE);
    near(value(&harness, id, gate::RETURN), 10.0, 0.03);
    assert!((distance(&harness) - 10.0 * db).abs() < 0.8);
    // Over the threshold the hysteresis is 0.
    let by = Vec2::new(0.0, -40.0 * db);
    drag_by(&mut harness, "Closing line handle", by, Modifiers::NONE);
    assert_eq!(value(&harness, id, gate::RETURN), 0.0);

    edit(&mut harness, id, &[(gate::RANGE, -40.0)]);
    let by = Vec2::new(0.0, -20.0 * db);
    drag_by(&mut harness, "Range line handle", by, Modifiers::NONE);
    near(value(&harness, id, gate::RANGE), -20.0, 0.03);
    double_click(&mut harness, "Range line handle");
    assert_eq!(value(&harness, id, gate::RANGE), -80.0);
}

#[test]
fn the_handles_on_the_curve_change_the_clipper() {
    let (mut harness, id) = window_of(DeviceKind::Clipper);
    let start = values(&harness, id);
    let along = control(&harness, CURVE).width() / CURVE_SPAN;
    let up = control(&harness, CURVE).height() / CURVE_SPAN;
    // The gain goes up while a lower level reaches the ceiling.
    let by = Vec2::new(-12.0 * along, 0.0);
    drag_by(&mut harness, "Gain handle", by, Modifiers::NONE);
    near(value(&harness, id, clipper::GAIN), 12.0, 0.02);
    let by = Vec2::new(0.0, 6.0 * up);
    drag_by(&mut harness, "Ceiling handle", by, Modifiers::NONE);
    near(value(&harness, id, clipper::CEILING), -6.3, 0.02);
    // The bend starts 6 dB under the ceiling with a knee of 50 %.
    edit(&mut harness, id, &[(clipper::KNEE, 0.5)]);
    let gain = center(&harness, "Gain handle").x;
    let knee = center(&harness, "Knee handle").x;
    assert!((gain - knee - 6.02 * along).abs() < 1.0, "{gain} {knee}");
    let by = Vec2::new(-6.02 * along, 0.0);
    drag_by(&mut harness, "Knee handle", by, Modifiers::NONE);
    near(value(&harness, id, clipper::KNEE), 0.75, 0.02);
    // To the right of the ceiling the clip is hard.
    let by = Vec2::new(30.0 * along, 0.0);
    drag_by(&mut harness, "Knee handle", by, Modifiers::NONE);
    assert_eq!(value(&harness, id, clipper::KNEE), 0.0);
    for name in ["Gain handle", "Ceiling handle", "Knee handle"] {
        double_click(&mut harness, name);
    }
    assert_eq!(values(&harness, id), start);
}

#[test]
fn the_switches_change_the_latency_modes_in_one_undo_step() {
    let (mut harness, id) = window_of(DeviceKind::Limiter);
    let steps = depth(&harness);
    click(&mut harness, "True peak");
    assert_eq!(value(&harness, id, limiter::TRUE_PEAK), 1.0);
    click(&mut harness, "True peak");
    assert_eq!(value(&harness, id, limiter::TRUE_PEAK), 0.0);
    assert_eq!(depth(&harness), steps + 2);

    let (mut harness, id) = window_of(DeviceKind::Clipper);
    let steps = depth(&harness);
    click(&mut harness, "4x");
    // A click on the present mode is no change.
    click(&mut harness, "4x");
    assert_eq!(value(&harness, id, clipper::OVERSAMPLING), 1.0);
    assert_eq!(depth(&harness), steps + 1);
    click(&mut harness, "2x");
    assert_eq!(value(&harness, id, clipper::OVERSAMPLING), 0.0);
}

/// Listen of the gate is no edit, and the status bar can end it.
#[test]
fn the_gate_lets_the_user_listen_to_its_side_chain() {
    let (mut harness, id) = window_of(DeviceKind::Gate);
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
    let at = free(&harness);
    hover(&mut harness, at);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert!(listens(&harness));
    assert_eq!(values(&harness, id), before);
    assert_eq!(depth(&harness), steps);
}

#[test]
fn the_keys_change_the_levels() {
    for (kind, steps) in [
        (
            DeviceKind::Gate,
            &[
                (Key::ArrowUp, Modifiers::NONE, gate::THRESHOLD, -39.0),
                (Key::ArrowDown, Modifiers::SHIFT, gate::THRESHOLD, -39.1),
                (Key::ArrowRight, Modifiers::NONE, gate::RETURN, 4.0),
                (Key::PageUp, Modifiers::NONE, gate::RANGE, -79.0),
            ][..],
        ),
        (
            DeviceKind::Limiter,
            &[
                (Key::ArrowDown, Modifiers::NONE, limiter::CEILING, -1.3),
                (Key::PageUp, Modifiers::NONE, limiter::GAIN, 1.0),
                (Key::PageDown, Modifiers::SHIFT, limiter::GAIN, 0.9),
            ],
        ),
        (
            DeviceKind::Clipper,
            &[
                (Key::ArrowDown, Modifiers::NONE, clipper::CEILING, -1.3),
                (Key::ArrowRight, Modifiers::NONE, clipper::KNEE, 0.25),
                (Key::ArrowLeft, Modifiers::SHIFT, clipper::KNEE, 0.245),
                (Key::PageUp, Modifiers::NONE, clipper::GAIN, 1.0),
            ],
        ),
    ] {
        let (mut harness, id) = window_of(kind);
        let at = free(&harness);
        hover(&mut harness, at);
        for (key, modifiers, index, wanted) in steps {
            harness.key_press_modifiers(*modifiers, *key);
            frames(&mut harness, 3);
            near(value(&harness, id, *index), *wanted, 1e-3);
        }
        // Left and Right have no function on a limiter.
        let before = values(&harness, id);
        if kind == DeviceKind::Limiter {
            press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
            assert_eq!(values(&harness, id), before);
        }
    }
}

/// The button, the menu and Enter start the loudness of a limiter again.
#[test]
fn the_loudness_of_a_limiter_starts_again() {
    let (mut harness, id) = window_of(DeviceKind::Limiter);
    let steps = depth(&harness);
    let command = format!("ResetLoudness(Some({id:?}))");
    let count = |h: &mut Window| {
        let sent = &mut controller_mut(h).sent;
        let count = sent.iter().filter(|text| **text == command).count();
        sent.clear();
        count
    };
    count(&mut harness);
    click(&mut harness, "Reset loudness");
    assert_eq!(count(&mut harness), 1);
    let at = free(&harness);
    menu(&mut harness, at, "Reset loudness");
    assert_eq!(count(&mut harness), 1);
    hover(&mut harness, at);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(count(&mut harness), 1);
    assert_eq!(depth(&harness), steps);
}

#[test]
fn the_menu_resets_the_levels_or_the_filter() {
    let (mut harness, id) = window_of(DeviceKind::Gate);
    let start = values(&harness, id);
    let changes = [
        (gate::THRESHOLD, -20.0),
        (gate::RETURN, 9.0),
        (gate::HOLD, 0.1),
        (gate::LOW_CUT, 150.0),
        (gate::HIGH_CUT, 5e3),
    ];
    edit(&mut harness, id, &changes);
    let steps = depth(&harness);
    let at = free(&harness);
    menu(&mut harness, at, "Reset levels");
    assert_eq!(value(&harness, id, gate::THRESHOLD), -40.0);
    assert_eq!(value(&harness, id, gate::LOW_CUT), 150.0);
    menu(&mut harness, at, "Side-chain filter off");
    let mut expected = start;
    expected[gate::HOLD] = 0.1;
    assert_eq!(values(&harness, id), expected);
    assert_eq!(depth(&harness), steps + 2);
}

/// Give equal points for `seconds`.
fn sound(seconds: f32, point: TracePoint) -> Vec<TracePoint> {
    let point = TracePoint {
        seconds: 0.005,
        ..point
    };
    vec![point; (seconds / 0.005) as usize]
}

/// The highest y positions of the lines of a level in a picture.
fn lines_in(harness: &Window, area: Rect) -> Vec<f32> {
    let shapes = harness.output().shapes.iter();
    let paths = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Path(path) if area.contains_rect(clipped.clip_rect.shrink(1.0)) => Some(path),
        _ => None,
    });
    let long = paths.filter(|path| path.points.len() > 20);
    long.map(|path| {
        path.points
            .iter()
            .map(|p| p.y)
            .fold(f32::INFINITY, f32::min)
    })
    .collect()
}

/// The limiter and the clipper show the level before the cut and the output.
/// Without the panel the engine sends nothing.
#[test]
fn the_history_shows_the_peaks_that_are_cut() {
    for kind in [DeviceKind::Limiter, DeviceKind::Clipper] {
        let (mut harness, id) = window_of(kind);
        assert!(controller(&harness).is_tracing(&[id]));
        let point = TracePoint {
            level: 6.0,
            output: -3.0,
            reduction: -9.0,
            ..TracePoint::SILENCE
        };
        controller_mut(&mut harness).report_trace(id, &sound(2.0, point));
        frames(&mut harness, 1);
        let area = control(&harness, HISTORY);
        let db = per_db(&harness, "Ceiling line handle", CUT_LINE);
        let lines = lines_in(&harness, area);
        // The top is +12 dB.
        for wanted in [6.0, 15.0] {
            let y = area.top() + wanted * db;
            assert!(lines.iter().any(|top| (top - y).abs() < 1.5), "{lines:?}");
        }
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(controller(&harness).is_tracing(&[]));
    }
}

/// The lamp and the strip show the state of the gate.
#[test]
fn the_gate_shows_when_it_is_open() {
    let (mut harness, id) = window_of(DeviceKind::Gate);
    let strips = |h: &Window| {
        let area = control(h, HISTORY);
        let shapes = h.output().shapes.iter();
        let rects = shapes.filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) => Some(shape.rect),
            _ => None,
        });
        let strip = |r: &Rect| {
            area.contains_rect(r.shrink(0.5))
                && r.height() < 6.0
                && r.bottom() > area.bottom() - 16.0
        };
        rects.filter(strip).map(|r| r.width()).collect::<Vec<_>>()
    };
    assert!(shows_text(&harness, "Closed"));
    assert!(strips(&harness).is_empty());
    let width = control(&harness, HISTORY).width();
    for (state, name) in [
        (GateState::Open, "Open"),
        (GateState::Hold, "Holds"),
        (GateState::Closed, "Closed"),
    ] {
        let point = TracePoint {
            level: -20.0,
            gate: state,
            ..TracePoint::SILENCE
        };
        controller_mut(&mut harness).report_trace(id, &sound(1.0, point));
        frames(&mut harness, 1);
        assert!(shows_text(&harness, name), "{name}");
    }
    // One second open and one second of hold, each a fifth of the width.
    let strips = strips(&harness);
    assert_eq!(strips.len(), 2, "{strips:?}");
    assert!(strips.iter().all(|w| (w - width / 5.0).abs() < 3.0));
}

/// The line over the picture tells why the gate stays closed, and one click on "Set threshold"
/// opens it in one undo step.
#[test]
fn the_gate_tells_why_it_is_closed_and_sets_its_threshold() {
    let (mut harness, id) = window_of(DeviceKind::Gate);
    assert!(shows_text(&harness, "Play the song: here you see"));
    let before = values(&harness, id);
    // The detector heard nothing: the button does nothing.
    click(&mut harness, "Set threshold");
    assert_eq!(values(&harness, id), before);

    let changes = [(gate::THRESHOLD, -20.0), (gate::HIGH_CUT, 200.0)];
    edit(&mut harness, id, &changes);
    let steps = depth(&harness);
    let point = TracePoint {
        level: -31.2,
        output: -6.0,
        ..TracePoint::SILENCE
    };
    controller_mut(&mut harness).report_trace(id, &sound(1.0, point));
    frames(&mut harness, 1);
    let closed = "Closed: only -31.2 dB under 200 Hz. The gate opens at -20.0 dB.";
    assert!(shows_text(&harness, closed));
    click(&mut harness, "Set threshold");
    assert_eq!(value(&harness, id, gate::THRESHOLD), -39.0);
    assert_eq!(depth(&harness), steps + 1);
    let open = TracePoint {
        gate: GateState::Open,
        ..point
    };
    controller_mut(&mut harness).report_trace(id, &sound(1.0, open));
    frames(&mut harness, 1);
    let hears = "It hears up to -31.2 dB under 200 Hz. The gate opens at -39.0 dB.";
    assert!(shows_text(&harness, hears));
    undo(&mut harness);
    assert_eq!(value(&harness, id, gate::THRESHOLD), -20.0);
}

/// The large view edits the same device.
#[test]
fn the_large_view_shows_the_same_device() {
    for kind in KINDS {
        let (mut harness, id) = window_of(kind);
        click(&mut harness, "Large");
        wait_for(&mut harness, "the large view", |h| {
            rects_of(h, HISTORY).len() == 2
        });
        frames(&mut harness, 3);
        let areas = rects_of(&harness, HISTORY);
        let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
        let large = *areas.iter().max_by(wider).unwrap();
        assert!(large.width() > 500.0 && large.height() > 200.0, "{large:?}");
        let name = labels(kind)
            .iter()
            .find(|name| name.ends_with("line handle"));
        let handles = rects_of(&harness, name.unwrap());
        let from = handles.iter().find(|r| large.contains(r.center()));
        let from = from.unwrap().center();
        let before = values(&harness, id);
        drag(&mut harness, from, from + Vec2::new(0.0, 40.0));
        assert_ne!(values(&harness, id), before);
        // Two pictures of one device are one history.
        assert!(controller(&harness).is_tracing(&[id]));
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(rects_of(&harness, HISTORY).is_empty());
    }
}

/// No control moves while the values and the levels change.
#[test]
fn the_controls_keep_their_places() {
    for kind in KINDS {
        let (mut harness, id) = window_of(kind);
        let fixed = |name: &&&str| !name.ends_with("handle");
        let names: Vec<&str> = (labels(kind).iter().filter(fixed))
            .chain(knobs(kind))
            .copied()
            .collect();
        let places =
            |h: &Window| -> Vec<Rect> { names.iter().map(|name| control(h, name)).collect() };
        let before = places(&harness);
        let infos = device_params(kind);
        for is_max in [false, true] {
            let ends = infos.iter().map(|i| if is_max { i.max } else { i.min });
            let changes: Vec<_> = ends.enumerate().collect();
            edit(&mut harness, id, &changes);
            let point = TracePoint {
                level: 3.0,
                output: -20.0,
                reduction: -23.0,
                gate: GateState::Hold,
                ..TracePoint::SILENCE
            };
            controller_mut(&mut harness).report_trace(id, &sound(1.0, point));
            frames(&mut harness, 2);
            assert_eq!(places(&harness), before, "{kind:?}");
        }
    }
}

/// The panels work on an audio track, fit into the device area of a small
/// window, also with large text, and paint in each theme.
#[test]
fn the_panels_fit_a_small_window_in_each_theme() {
    let looks = [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ];
    for kind in KINDS {
        for (zoom, theme) in looks {
            let size = Vec2::new(1100.0, 700.0);
            let (harness, id) = device_window(kind, HISTORY, size, NewTrack::Audio, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            assert_eq!(values(&harness, id), defaults(device_params(kind)));
            let panel = panel(&harness);
            for label in labels(kind).iter().chain(knobs(kind)) {
                let rect = control(&harness, label);
                assert!(
                    panel.contains_rect(rect),
                    "{kind:?} {zoom} {label}: {rect:?} in {panel:?}"
                );
            }
            assert!(control(&harness, HISTORY).height() >= 79.0);
            assert_eq!(
                overlaps(&texts_in(&harness, panel)),
                [],
                "{kind:?} {theme:?}"
            );
            if kind == DeviceKind::Limiter {
                for name in ["Momentary", "Short-term", "Integrated"] {
                    assert!(shows_text(&harness, name), "{name}");
                }
            }
        }
    }
}

/// The time of the panels with a full history. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_level_panels() {
    for kind in KINDS {
        let (mut harness, id) = window_of(kind);
        let point = TracePoint {
            level: 6.0,
            output: -3.0,
            reduction: -9.0,
            ..TracePoint::SILENCE
        };
        controller_mut(&mut harness).report_trace(id, &sound(6.0, point));
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_device(id).unwrap();
        let without = mean_ui_ms(&mut harness);
        println!("{kind:?}: {:.2} ms of {with:.2} ms", with - without);
        assert!(with - without < 1.0);
    }
}
