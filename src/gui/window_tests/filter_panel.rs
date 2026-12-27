//! Window tests of the filter and of the auto filter (phase 173): the types, the
//! handles, the keys, and the movement of the LFO and of the envelope.

use sounder_dsp::effects::auto_filter as auto;
use sounder_dsp::effects::filter::{CUTOFF, DRIVE, MIX, PARAMS, RESONANCE, SLOPE, TYPE};
use sounder_dsp::param::defaults;
use sounder_dsp::{Movement, TracePoint};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values,
};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

const CURVE: &str = "Filter frequency picture";
const MOVE: &str = "Filter movement picture";
const HANDLE: &str = "Filter handle";
const TYPES: [&str; 7] = ["Low", "High", "Band", "Notch", "Comb +", "Comb -", "Vowel"];
const FIXED: [&str; 8] = [
    CURVE,
    "12 dB",
    "24 dB",
    "Large",
    "Cutoff",
    "Resonance",
    "Drive",
    "Mix",
];
const AUTO_FIXED: [&str; 7] = [MOVE, "Amount", "Rate", "Phase", "Env", "Attack", "Release"];
const AUTO_HANDLES: [&str; 3] = ["LFO amount handle", "Phase handle", "Env amount handle"];

/// The octaves of the whole height of the picture of the movement.
const OCTAVES: f32 = 9.2;

fn filter() -> (Window, DeviceId) {
    device_window(
        DeviceKind::Filter,
        CURVE,
        super::SIZE,
        NewTrack::Midi(None),
        |_| {},
    )
}

fn auto_filter() -> (Window, DeviceId) {
    device_window(
        DeviceKind::AutoFilter,
        MOVE,
        super::SIZE,
        NewTrack::Midi(None),
        |_| {},
    )
}

/// A place on the picture of the frequencies without a handle.
fn free(harness: &Window) -> Pos2 {
    let area = control(harness, CURVE);
    area.min + area.size() * Vec2::new(0.2, 0.3)
}

/// The way of an octave in the picture of the frequencies.
fn octave(harness: &Window) -> Vec2 {
    Vec2::new(control(harness, CURVE).width() / 1000.0_f32.log2(), 0.0)
}

/// Report a point of the engine with the filter of now.
pub(super) fn report(harness: &mut Window, id: DeviceId, movement: Movement) {
    let point = TracePoint {
        seconds: 0.03,
        level: -12.0,
        movement,
        ..TracePoint::SILENCE
    };
    report_point(harness, id, point);
}

/// Report a point of the engine.
pub(super) fn report_point(harness: &mut Window, id: DeviceId, point: TracePoint) {
    controller_mut(harness).report_trace(id, &[point]);
    frames(harness, 1);
}

/// The lines of the picture in `area` with their widths and points.
pub(super) fn lines(h: &Window, area: Rect) -> Vec<(f32, Vec<Pos2>)> {
    let shapes = h.output().shapes.iter();
    let paths = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Path(path) if !path.closed && path.points.len() > 100 => {
            let is_in = area.expand(1.0).contains_rect(clipped.clip_rect);
            is_in.then(|| (path.stroke.width, path.points.clone()))
        }
        _ => None,
    });
    paths.collect()
}

/// The centers of the dots of now in `area`.
pub(super) fn dots(h: &Window, area: Rect) -> Vec<Pos2> {
    let shapes = h.output().shapes.iter();
    let circles = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Circle(circle) if area.expand(1.0).contains_rect(clipped.clip_rect) => {
            (circle.radius == 3.5).then_some(circle.center)
        }
        _ => None,
    });
    circles.collect()
}

#[test]
fn each_type_and_slope_has_a_button_with_one_undo_step() {
    let (mut harness, id) = filter();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    assert_eq!(TYPES.len(), PARAMS[TYPE].steps.len());
    for (step, name) in TYPES.into_iter().enumerate().rev() {
        let steps = depth(&harness);
        click(&mut harness, name);
        assert_eq!(value(&harness, id, TYPE), step as f32);
        // A click on the present type is no change.
        click(&mut harness, name);
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
    let steps = depth(&harness);
    click(&mut harness, "24 dB");
    assert_eq!(value(&harness, id, SLOPE), 1.0);
    click(&mut harness, "24 dB");
    assert_eq!(depth(&harness), steps + 1);
    click(&mut harness, "12 dB");
    assert_eq!(value(&harness, id, SLOPE), 0.0);
}

/// A comb and a vowel have no slope: the buttons do nothing and tell why.
#[test]
fn a_comb_has_no_slope() {
    let (mut harness, id) = filter();
    click(&mut harness, "Comb +");
    let steps = depth(&harness);
    click(&mut harness, "24 dB");
    assert_eq!(value(&harness, id, SLOPE), 0.0);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(depth(&harness), steps);
    let at = center(&harness, "24 dB");
    hover(&mut harness, at);
    wait_for(&mut harness, "the reason", |h| {
        shows_text(h, "The combs and the vowels have no slope")
    });
}

/// The handle changes the cutoff and the resonance, on both devices.
#[test]
fn the_handle_changes_the_cutoff_and_the_resonance() {
    for (window, places) in [
        (filter as fn() -> _, [CUTOFF, RESONANCE]),
        (auto_filter, [auto::CUTOFF, auto::RESONANCE]),
    ] {
        let (mut harness, id) = window();
        let before = values(&harness, id);
        let height = control(&harness, CURVE).height() * 0.76;
        let by = octave(&harness) * -1.0 - Vec2::new(0.0, height * 0.5);
        let steps = depth(&harness);
        drag_by(&mut harness, HANDLE, by, Modifiers::NONE);
        let now = places.map(|index| value(&harness, id, index));
        near(now[0], before[places[0]] / 2.0, 0.04);
        assert!((now[1] - before[places[1]] - 0.5).abs() < 0.04, "{now:?}");
        assert_eq!(depth(&harness), steps + 1);
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);
        drag_by(&mut harness, HANDLE, by, Modifiers::SHIFT);
        let moved = (before[places[0]] / value(&harness, id, places[0])).log2();
        assert!(moved > 0.01 && moved < 0.3, "{moved}");
        // A drag along one axis keeps the other value.
        double_click(&mut harness, HANDLE);
        assert_eq!(values(&harness, id), before);
        let along = octave(&harness);
        drag_by(&mut harness, HANDLE, along, Modifiers::NONE);
        assert_eq!(value(&harness, id, places[1]), before[places[1]]);
    }
}

/// The handles of the movement: amount, phase and envelope, each in one undo step.
#[test]
fn the_handles_change_the_movement() {
    let (mut harness, id) = auto_filter();
    let before = values(&harness, id);
    let area = control(&harness, MOVE);
    let octave = area.height() / OCTAVES;
    for (name, index, by, to) in [
        (
            AUTO_HANDLES[0],
            auto::LFO_AMOUNT,
            Vec2::new(0.0, -2.5 * octave),
            before[auto::LFO_AMOUNT] + 2.5,
        ),
        (
            AUTO_HANDLES[1],
            auto::PHASE,
            Vec2::new(area.width() / 4.0, 0.0),
            before[auto::PHASE] + 90.0,
        ),
        (
            AUTO_HANDLES[2],
            auto::ENV_AMOUNT,
            Vec2::new(0.0, 2.0 * octave),
            before[auto::ENV_AMOUNT] - 2.0,
        ),
    ] {
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        let now = value(&harness, id, index);
        assert!((now - to).abs() < 0.05 * to.abs().max(1.0), "{name}: {now}");
        assert_eq!(depth(&harness), steps + 1);
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before);
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let part = (value(&harness, id, index) - before[index]) / (to - before[index]);
        assert!(part > 0.01 && part < 0.3, "{name}: {part}");
        undo(&mut harness);
    }
}

#[test]
fn the_keys_change_the_filter() {
    let (mut harness, id) = filter();
    let start = values(&harness, id);
    let at = free(&harness);
    hover(&mut harness, at);
    let semitone = (1.0_f32 / 12.0).exp2();
    for (key, modifiers, index, wanted) in [
        (
            Key::ArrowRight,
            Modifiers::NONE,
            CUTOFF,
            start[CUTOFF] * semitone,
        ),
        (Key::ArrowLeft, Modifiers::NONE, CUTOFF, start[CUTOFF]),
        (
            Key::ArrowUp,
            Modifiers::NONE,
            RESONANCE,
            start[RESONANCE] + 0.05,
        ),
        (
            Key::ArrowDown,
            Modifiers::SHIFT,
            RESONANCE,
            start[RESONANCE] + 0.045,
        ),
        (Key::PageUp, Modifiers::NONE, DRIVE, 1.0),
        (Key::PageUp, Modifiers::SHIFT, DRIVE, 1.1),
        (Key::Enter, Modifiers::NONE, SLOPE, 1.0),
        (Key::Enter, Modifiers::NONE, SLOPE, 0.0),
    ] {
        harness.key_press_modifiers(modifiers, key);
        frames(&mut harness, 3);
        let now = value(&harness, id, index);
        assert!((now - wanted).abs() < 1e-3 * wanted.max(1.0), "{key:?}");
    }
}

#[test]
fn the_menu_resets_the_values() {
    let (mut harness, id) = auto_filter();
    let start = values(&harness, id);
    let changes = [
        (auto::CUTOFF, 300.0),
        (auto::DRIVE, 9.0),
        (auto::SLOPE, 1.0),
        (auto::LFO_AMOUNT, 3.0),
        (auto::ENV_AMOUNT, -2.0),
        (auto::PHASE, 90.0),
        (auto::MIX, 0.5),
    ];
    edit(&mut harness, id, &changes);
    let at = free(&harness);
    let steps = depth(&harness);
    menu(&mut harness, at, "No movement");
    assert_eq!(value(&harness, id, auto::LFO_AMOUNT), 0.0);
    assert_eq!(value(&harness, id, auto::ENV_AMOUNT), 0.0);
    assert_eq!(value(&harness, id, auto::PHASE), 90.0);
    assert_eq!(depth(&harness), steps + 1);
    menu(&mut harness, at, "Reset movement");
    assert_eq!(value(&harness, id, auto::CUTOFF), 300.0);
    menu(&mut harness, at, "Reset filter");
    let mut expected = start;
    expected[auto::MIX] = 0.5;
    assert_eq!(values(&harness, id), expected);
}

/// The dots and the thin curves are where the engine tells that the filter is, and they go away
/// when no new point comes.
#[test]
fn the_pictures_show_the_filter_of_now() {
    let (mut harness, id) = auto_filter();
    let changes = [
        (auto::LFO_AMOUNT, 2.0),
        (auto::ENV_AMOUNT, 4.0),
        (auto::PHASE, 180.0),
    ];
    edit(&mut harness, id, &changes);
    let (curve, movement) = (control(&harness, CURVE), control(&harness, MOVE));
    let thin = |h: &Window| -> usize {
        let lines = lines(h, curve);
        lines.iter().filter(|(width, _)| *width == 1.0).count()
    };
    let still = thin(&harness);
    assert_eq!(dots(&harness, movement), []);
    let now = Movement {
        cutoff: [4_000.0, 250.0],
        lfo: [1.0, -1.0],
        phase: 0.25,
        envelope: 0.5,
        ..Movement::NONE
    };
    report(&mut harness, id, now);
    assert_eq!(thin(&harness), still + 2);
    let shown = dots(&harness, movement);
    assert_eq!(shown.len(), 2);
    let octave = movement.height() / OCTAVES;
    for (dot, octaves) in shown.iter().zip([-2.0, 2.0]) {
        assert!((dot.x - movement.left() - movement.width() / 4.0).abs() < 0.5);
        assert!((movement.center().y - dot.y - octaves * octave).abs() < 0.5);
    }
    // The two lines of the cycle mirror each other at a phase of 180 degrees.
    let cycles = lines(&harness, movement);
    assert_eq!(cycles.len(), 2);
    for (a, b) in cycles[0].1.iter().zip(&cycles[1].1) {
        assert!((a.y + b.y - 2.0 * movement.center().y).abs() < 0.2);
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
    frames(&mut harness, 2);
    assert_eq!((thin(&harness), dots(&harness, movement).len()), (still, 0));
}

/// The engine sends the points only while a panel shows them.
#[test]
fn only_a_shown_panel_asks_for_the_movement() {
    let (mut harness, id) = auto_filter();
    frames(&mut harness, 3);
    assert!(controller(&harness).level_history(id).is_some());
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).level_history(id).is_none());
}

/// In an old song with a modulated type the three new types tell why they are off.
#[test]
fn a_device_with_the_old_range_has_four_types() {
    for (window, index) in [(filter as fn() -> _, TYPE), (auto_filter, auto::TYPE)] {
        let (mut harness, id) = window();
        // The filter and the LFO have room next to each other.
        harness.set_size(Vec2::new(2_200.0, 860.0));
        let is_old = {
            let c = controller_mut(&mut harness);
            let channel = c.project().device_channel(id).unwrap();
            let lfo = DeviceChoice::Builtin(DeviceKind::Lfo);
            let lfo = c.insert_device(channel, None, &lfo).unwrap();
            let target = sounder_model::AutomationTarget::Device(id, index);
            c.set_modulation(lfo, target, Some(0.2)).unwrap();
            let folder = sounder_test_dir::TestDir::new("old_filter");
            let file = folder.join("Song.sounder");
            c.save_project(Some(file.clone())).unwrap();
            let text = std::fs::read_to_string(&file).unwrap();
            let version = sounder_model::project_file::FORMAT_VERSION;
            let old = text.replacen(&format!("version: {version}"), "version: 43", 1);
            assert_ne!(text, old);
            std::fs::write(&file, old).unwrap();
            c.open_project(&file).unwrap();
            c.project().device(id).unwrap().old_ranges
        };
        assert!(is_old);
        frames(&mut harness, 4);
        click(&mut harness, "Notch");
        assert_eq!(value(&harness, id, index), 3.0);
        let steps = depth(&harness);
        click(&mut harness, "Vowel");
        assert_eq!(value(&harness, id, index), 3.0);
        assert_eq!(depth(&harness), steps);
        let at = center(&harness, "Vowel");
        hover(&mut harness, at);
        wait_for(&mut harness, "the reason", |h| {
            shows_text(h, "In this song of an older version")
        });
    }
}

/// The large view edits the same device.
#[test]
fn the_large_view_shows_the_same_device() {
    for (window, index) in [(filter as fn() -> _, CUTOFF), (auto_filter, auto::CUTOFF)] {
        let (mut harness, id) = window();
        click(&mut harness, "Large");
        wait_for(&mut harness, "the large view", |h| {
            rects_of(h, CURVE).len() == 2
        });
        frames(&mut harness, 3);
        assert_eq!(controller(&harness).scope(), Some(id));
        let areas = rects_of(&harness, CURVE);
        let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
        let large = *areas.iter().max_by(wider).unwrap();
        assert!(large.width() > 480.0 && large.height() > 200.0, "{large:?}");
        let handles = rects_of(&harness, HANDLE);
        let from = handles.iter().find(|r| large.contains(r.center()));
        let from = from.unwrap().center();
        let start = value(&harness, id, index);
        drag(&mut harness, from, from + Vec2::new(-80.0, 0.0));
        assert!(value(&harness, id, index) < 0.8 * start);
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(rects_of(&harness, CURVE).is_empty());
    }
}

/// No control moves while the values and the movement change.
#[test]
fn the_controls_keep_their_places() {
    for (window, fixed) in [
        (filter as fn() -> _, FIXED.to_vec()),
        (auto_filter, [&FIXED[..], &AUTO_FIXED].concat()),
    ] {
        let (mut harness, id) = window();
        let places = |h: &Window| -> Vec<Rect> {
            let names = fixed.iter().chain(&TYPES);
            names.map(|name| control(h, name)).collect()
        };
        let before = places(&harness);
        // The types have one width, and no control covers another one.
        for name in TYPES {
            assert_eq!(control(&harness, name).width(), 61.0, "{name}");
        }
        for (n, a) in before.iter().enumerate() {
            let mut others = before[n + 1..].iter();
            assert!(
                others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0))),
                "{a:?}"
            );
        }
        let kind = controller(&harness).project().device(id).unwrap().kind;
        for is_max in [false, true] {
            let infos = sounder_engine::device_params(kind).iter();
            let ends = infos.map(|i| if is_max { i.max } else { i.min });
            let changes: Vec<_> = ends.enumerate().collect();
            edit(&mut harness, id, &changes);
            let now = Movement {
                cutoff: [20_000.0, 20.0],
                lfo: [1.0, -1.0],
                phase: 1.0,
                envelope: 1.0,
                ..Movement::NONE
            };
            report(&mut harness, id, now);
            assert_eq!(places(&harness), before);
        }
    }
}

/// The panels work on an audio track, fit into the device area of a small
/// window, also with large text, and paint in each theme.
#[test]
fn the_panels_fit_a_small_window_in_each_theme() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ] {
        for kind in [DeviceKind::Filter, DeviceKind::AutoFilter] {
            let size = Vec2::new(1100.0, 700.0);
            let (mut harness, id) = device_window(kind, CURVE, size, NewTrack::Audio, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            edit(&mut harness, id, &[(TYPE, 6.0)]);
            let panel = panel(&harness);
            let mut labels = [&FIXED[..], &TYPES, &[HANDLE]].concat();
            if kind == DeviceKind::AutoFilter {
                labels.extend(AUTO_FIXED.iter().chain(&AUTO_HANDLES));
            }
            for label in labels {
                let rect = control(&harness, label);
                assert!(
                    panel.contains_rect(rect),
                    "{zoom} {label}: {rect:?} in {panel:?}"
                );
            }
            assert!(control(&harness, CURVE).height() >= 79.0);
            assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
        }
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_filter_panels() {
    for (name, window) in [
        ("Filter", filter as fn() -> _),
        ("Auto filter", auto_filter),
    ] {
        let (mut harness, id) = window();
        edit(&mut harness, id, &[(TYPE, 6.0), (MIX, 0.7)]);
        let now = Movement {
            cutoff: [4_000.0, 250.0],
            ..Movement::NONE
        };
        report(&mut harness, id, now);
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_device(id).unwrap();
        let without = mean_ui_ms(&mut harness);
        println!("{name}: {:.2} ms of {with:.2} ms", with - without);
        assert!(with - without < 1.0);
    }
}
