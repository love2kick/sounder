//! Window tests of the chorus, the phaser and the auto pan (phase 174): the buttons, the
//! handles, the drawn shape, the keys, and the movement of now.

use sounder_dsp::effects::{auto_pan, ensemble, phaser};
use sounder_dsp::param::defaults;
use sounder_dsp::{Movement, ParamInfo};
use sounder_model::DeviceKind;

use super::filter_panel::{dots, lines, report};
use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values,
};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

mod shape;

const VOICES: &str = "Chorus voices picture";
const DELAYS: &str = "Chorus movement picture";
const NOTCHES: &str = "Phaser frequency picture";
const OCTAVES: &str = "Phaser movement picture";
const LEVEL: &str = "Auto pan level picture";

const SHAPES: [&str; 8] = [
    "Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Random", "Drawn",
];

/// A device with its parameters and the controls that keep their places.
struct Case {
    kind: DeviceKind,
    infos: &'static [ParamInfo],
    pictures: &'static [&'static str],
    fixed: &'static [&'static str],
    handles: &'static [&'static str],
}

const CASES: [Case; 3] = [
    Case {
        kind: DeviceKind::Chorus,
        infos: &ensemble::PARAMS,
        pictures: &[VOICES, DELAYS],
        fixed: &[
            "Chorus", "Ensemble", "Vibrato", "Auto", "1", "8", "Sine", "Triangle", "Large",
            "Delay", "Feedback", "Width", "Mix", "Amount", "Rate", "Spread",
        ],
        handles: &["Delay handle", "Amount handle", "Spread handle"],
    },
    Case {
        kind: DeviceKind::Phaser,
        infos: &phaser::PARAMS,
        pictures: &[NOTCHES, OCTAVES],
        fixed: &[
            "Phaser", "Flanger", "2", "12", "Large", "Center", "Feedback", "Mix", "Amount", "Rate",
            "Spread",
        ],
        handles: &["Center handle", "Amount handle", "Spread handle"],
    },
    Case {
        kind: DeviceKind::AutoPan,
        infos: &auto_pan::PARAMS,
        pictures: &[LEVEL],
        fixed: &[
            "Sine",
            "Random",
            "Drawn",
            "Large",
            "Amount",
            "Rate",
            "Phase",
            "Offset",
            "Soften",
            "Corners",
            "Smooth",
            "Steps",
            "Grid 16",
            "Grid 8",
            "Grid free",
        ],
        handles: &["Amount handle", "Phase handle", "Offset handle"],
    },
];

fn open(case: &Case) -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(case.kind, case.pictures[0], super::SIZE, track, |_| {})
}

fn chorus() -> (Window, DeviceId) {
    open(&CASES[0])
}

fn phaser_window() -> (Window, DeviceId) {
    open(&CASES[1])
}

fn pan() -> (Window, DeviceId) {
    open(&CASES[2])
}

/// The area of the cycle on the picture of the auto pan.
fn cycle(h: &Window) -> Rect {
    let rect = control(h, LEVEL);
    Rect::from_min_max(
        rect.min + Vec2::new(30.0, 18.0),
        rect.max - Vec2::new(19.0, 18.0),
    )
}

/// The place of a time and a level on the picture of the auto pan at the full amount.
fn at(h: &Window, time: f32, level: f32) -> Pos2 {
    let area = cycle(h);
    area.left_bottom() + area.size() * Vec2::new(time, -level)
}

fn points(h: &Window, id: DeviceId) -> Vec<[f32; 2]> {
    let values = values(h, id);
    auto_pan::DRAWING.points(|n| values[n])
}

#[test]
fn each_step_has_a_button_with_one_undo_step() {
    let counts = ["Auto", "1", "2", "3", "4", "5", "6", "7", "8"];
    for (case, index, names) in [
        (0, ensemble::VOICES, &counts[..]),
        (0, ensemble::MODE, &["Chorus", "Ensemble", "Vibrato"]),
        (0, ensemble::SHAPE, &["Sine", "Triangle"]),
        (1, phaser::STAGES, &["2", "4", "6", "8", "12"]),
        (1, phaser::MODE, &["Phaser", "Flanger"]),
        (2, auto_pan::SHAPE, &SHAPES),
    ] {
        let case = &CASES[case];
        let (mut harness, id) = open(case);
        assert_eq!(values(&harness, id), defaults(case.infos));
        assert_eq!(names.len(), case.infos[index].steps.len());
        let first = value(&harness, id, index);
        for step in (0..names.len()).rev().chain([1]) {
            if step as f32 == first && value(&harness, id, index) == first {
                continue;
            }
            let steps = depth(&harness);
            click(&mut harness, names[step]);
            assert_eq!(value(&harness, id, index), step as f32, "{}", names[step]);
            // A click on the present step is no change.
            click(&mut harness, names[step]);
            assert_eq!(depth(&harness), steps + 1, "{}", names[step]);
        }
    }
}

/// The buttons without an effect are off and tell why.
#[test]
fn a_button_without_an_effect_tells_why() {
    for (case, first, name, index, reason) in [
        (
            0,
            Some("Vibrato"),
            "5",
            ensemble::VOICES,
            "The vibrato has one voice",
        ),
        (
            1,
            Some("Flanger"),
            "12",
            phaser::STAGES,
            "The flanger is a delay",
        ),
        (
            2,
            None,
            "Smooth",
            auto_pan::LINE,
            "Only a drawn shape has points",
        ),
        (
            2,
            None,
            "Grid 8",
            auto_pan::LINE,
            "Only a drawn shape has points",
        ),
    ] {
        let (mut harness, id) = open(&CASES[case]);
        if let Some(first) = first {
            click(&mut harness, first);
        }
        let (steps, before) = (depth(&harness), value(&harness, id, index));
        click(&mut harness, name);
        assert_eq!(value(&harness, id, index), before);
        assert_eq!(depth(&harness), steps);
        let place = center(&harness, name);
        hover(&mut harness, place);
        wait_for(&mut harness, reason, |h| shows_text(h, reason));
    }
}

/// Each handle changes its values in one undo step, slower with Shift, and a double-click
/// gives the defaults back.
#[test]
fn the_handles_change_the_values() {
    // The window, the handle, the picture, the way as parts of it, the values after it.
    type Way = (usize, &'static str, &'static str, Vec2, Vec<(usize, f32)>);
    let ways: [Way; 9] = [
        (
            0,
            "Amount handle",
            DELAYS,
            Vec2::new(0.0, -1.0 / 9.6),
            vec![(ensemble::AMOUNT, 0.75)],
        ),
        (
            0,
            "Spread handle",
            DELAYS,
            Vec2::new(0.125, 0.0),
            vec![(ensemble::SPREAD, 2.0)],
        ),
        (
            0,
            "Delay handle",
            VOICES,
            Vec2::new(10.0 / 36.0, -0.2),
            vec![(ensemble::DELAY, 0.022), (ensemble::MIX, 0.72)],
        ),
        (
            1,
            "Amount handle",
            OCTAVES,
            Vec2::new(0.0, 0.8 / 4.8),
            vec![(phaser::AMOUNT, 0.2)],
        ),
        (
            1,
            "Spread handle",
            OCTAVES,
            Vec2::new(0.125, 0.0),
            vec![(phaser::SPREAD, 135.0)],
        ),
        (
            1,
            "Center handle",
            NOTCHES,
            Vec2::new(-1.0 / 1_000.0_f32.log2(), 0.2),
            vec![(phaser::CENTER, 400.0), (phaser::FEEDBACK, 0.0)],
        ),
        (
            2,
            "Amount handle",
            LEVEL,
            Vec2::new(0.0, -0.2),
            vec![(auto_pan::AMOUNT, 0.74)],
        ),
        (
            2,
            "Phase handle",
            LEVEL,
            Vec2::new(-0.2, 0.0),
            vec![(auto_pan::PHASE, 102.0)],
        ),
        (
            2,
            "Offset handle",
            LEVEL,
            Vec2::new(0.2, 0.0),
            vec![(auto_pan::OFFSET, 78.0)],
        ),
    ];
    for (case, name, picture, by, wanted) in ways {
        let case = &CASES[case];
        let (mut harness, id) = open(case);
        let before = values(&harness, id);
        let by = by * control(&harness, picture).size();
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        for (index, to) in &wanted {
            let info = &case.infos[*index];
            let (now, to) = (value(&harness, id, *index), *to);
            let far = (info.to_normalized(now) - info.to_normalized(to)).abs();
            assert!(far < 0.05, "{picture} {name}: {now}, not {to}");
        }
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before, "{name}");
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        for (index, to) in &wanted {
            let info = &case.infos[*index];
            let place = |value: f32| info.to_normalized(value);
            let start = place(before[*index]);
            let part = (place(value(&harness, id, *index)) - start) / (place(*to) - start);
            assert!(part > 0.01 && part < 0.35, "{name}: {part}");
        }
        undo(&mut harness);
        assert_eq!(values(&harness, id), before, "{name}");
    }
}

/// The menu makes points from a fixed shape, and changes between pan and tremolo.
#[test]
fn the_menus_draw_and_reset() {
    let (mut harness, id) = pan();
    let corner = |h: &Window| at(h, 0.9, 0.95);
    click(&mut harness, "Square");
    let steps = depth(&harness);
    let place = corner(&harness);
    menu(&mut harness, place, "Draw this shape");
    assert_eq!(value(&harness, id, auto_pan::SHAPE), auto_pan::DRAWN);
    assert_eq!(value(&harness, id, auto_pan::LINE), 2.0);
    assert_eq!(points(&harness, id), [[0.0, 1.0], [0.5, 0.0]]);
    assert_eq!(depth(&harness), steps + 1);
    menu(&mut harness, place, "Tremolo");
    assert_eq!(value(&harness, id, auto_pan::PHASE), 0.0);
    menu(&mut harness, place, "Pan");
    assert_eq!(value(&harness, id, auto_pan::PHASE), 180.0);
    menu(&mut harness, place, "Reset drawn shape");
    assert_eq!(value(&harness, id, auto_pan::LINE), 0.0);
    menu(&mut harness, place, "Reset movement");
    assert_eq!(values(&harness, id), defaults(&auto_pan::PARAMS));

    for (case, changes, picture, items) in [
        (
            0,
            [
                (ensemble::DELAY, 0.02),
                (ensemble::RATE, 3.0),
                (ensemble::AMOUNT, 0.9),
            ],
            VOICES,
            ["No movement", "Reset movement", "Reset voices"],
        ),
        (
            1,
            [
                (phaser::CENTER, 2_000.0),
                (phaser::RATE, 3.0),
                (phaser::AMOUNT, 0.9),
            ],
            NOTCHES,
            ["No movement", "Reset movement", "Reset sound"],
        ),
    ] {
        let case = &CASES[case];
        let (mut harness, id) = open(case);
        edit(&mut harness, id, &changes);
        let area = control(&harness, picture);
        let place = area.min + area.size() * Vec2::new(0.9, 0.1);
        menu(&mut harness, place, items[0]);
        assert_eq!(value(&harness, id, changes[2].0), 0.0);
        menu(&mut harness, place, items[1]);
        assert_eq!(value(&harness, id, changes[0].0), changes[0].1);
        menu(&mut harness, place, items[2]);
        assert_eq!(values(&harness, id), defaults(case.infos));
    }
}

#[test]
fn the_keys_change_the_values() {
    let sixth = (1.0_f32 / 6.0).exp2();
    let semitone = (1.0_f32 / 12.0).exp2();
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    for (case, picture, keys) in [
        (
            0,
            VOICES,
            vec![
                (Key::ArrowRight, none, ensemble::DELAY, 0.012_5),
                (Key::ArrowUp, shift, ensemble::AMOUNT, 0.505),
                (Key::PageUp, none, ensemble::RATE, 0.8 * sixth),
                (Key::Enter, none, ensemble::MODE, 1.0),
                (Key::Enter, none, ensemble::MODE, 2.0),
                (Key::Enter, none, ensemble::MODE, 0.0),
            ],
        ),
        (
            1,
            NOTCHES,
            vec![
                (Key::ArrowRight, none, phaser::CENTER, 800.0 * semitone),
                (Key::ArrowDown, none, phaser::FEEDBACK, 0.45),
                (Key::PageDown, none, phaser::RATE, 0.5 / sixth),
                (Key::Enter, none, phaser::MODE, 1.0),
            ],
        ),
        (
            2,
            LEVEL,
            vec![
                (Key::ArrowLeft, none, auto_pan::PHASE, 175.0),
                (Key::ArrowDown, none, auto_pan::AMOUNT, 0.95),
                (Key::PageUp, none, auto_pan::RATE, 2.0 * sixth),
                (Key::Enter, none, auto_pan::PHASE, 0.0),
                (Key::Enter, none, auto_pan::PHASE, 180.0),
            ],
        ),
    ] {
        let (mut harness, id) = open(&CASES[case]);
        let area = control(&harness, picture);
        hover(&mut harness, area.min + area.size() * Vec2::new(0.9, 0.2));
        for (key, modifiers, index, wanted) in keys {
            harness.key_press_modifiers(modifiers, key);
            frames(&mut harness, 3);
            let now = value(&harness, id, index);
            assert!(
                (now - wanted).abs() < 1e-3 * wanted.max(1.0),
                "{key:?}: {now}"
            );
        }
    }
    // In sync the keys go through the note values and never to Free.
    let (mut harness, id) = pan();
    edit(&mut harness, id, &[(auto_pan::SYNC, 2.0)]);
    let place = at(&harness, 0.9, 0.9);
    hover(&mut harness, place);
    for (key, wanted) in [
        (Key::PageUp, 3.0),
        (Key::PageDown, 2.0),
        (Key::PageDown, 1.0),
    ] {
        press_key(&mut harness, key, none);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, auto_pan::SYNC), wanted);
    }
    press_key(&mut harness, Key::PageDown, none);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, auto_pan::SYNC), 1.0);
}

/// The dots and the lines are where the engine tells that the LFO is.
#[test]
fn the_pictures_show_the_movement_of_now() {
    // The auto pan: a dot for each side at the place in the cycle.
    let (mut harness, id) = pan();
    assert_eq!(dots(&harness, control(&harness, LEVEL)), []);
    let now = Movement {
        lfo: [1.0, -0.5],
        phase: 0.25,
        ..Movement::NONE
    };
    report(&mut harness, id, now);
    let shown = dots(&harness, control(&harness, LEVEL));
    assert_eq!(shown.len(), 2);
    for (dot, level) in shown.iter().zip([0.25, 1.0]) {
        assert!(dot.distance(at(&harness, 0.25, level)) < 0.6, "{dot:?}");
    }

    // The phaser: two thin curves with their own notches, and the dots in octaves.
    let (mut harness, id) = phaser_window();
    let area = control(&harness, NOTCHES);
    let thin = |h: &Window| -> usize {
        let lines = lines(h, area);
        lines.iter().filter(|(width, _)| *width == 1.0).count()
    };
    let still = thin(&harness);
    let now = Movement {
        cutoff: [1_600.0, 400.0],
        lfo: [0.5, -0.5],
        phase: 0.6,
        ..Movement::NONE
    };
    report(&mut harness, id, now);
    assert_eq!(thin(&harness), still + 2);
    assert_eq!(dots(&harness, control(&harness, OCTAVES)).len(), 2);

    // The chorus: a line and a dot for each voice, and the dots are on the lines.
    let (mut harness, id) = chorus();
    edit(
        &mut harness,
        id,
        &[(ensemble::VOICES, 3.0), (ensemble::MODE, 1.0)],
    );
    let area = control(&harness, DELAYS);
    let now = Movement {
        phase: 0.4,
        fast_phase: 0.7,
        ..Movement::NONE
    };
    report(&mut harness, id, now);
    let (cycles, shown) = (lines(&harness, area), dots(&harness, area));
    assert_eq!((cycles.len(), shown.len()), (6, 6));
    for ((_, line), dot) in cycles.iter().zip(&shown) {
        let nearest = line
            .iter()
            .map(|p| p.distance(*dot))
            .fold(f32::MAX, f32::min);
        assert!(nearest < 1.5, "{nearest}");
    }
}

/// The engine sends the points only while a panel shows them.
#[test]
fn only_a_shown_panel_asks_for_the_movement() {
    for case in &CASES {
        let (mut harness, id) = open(case);
        frames(&mut harness, 3);
        assert!(controller(&harness).level_history(id).is_some());
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(controller(&harness).level_history(id).is_none());
    }
}

/// The large view edits the same device.
#[test]
fn the_large_view_shows_the_same_device() {
    for case in &CASES {
        let (mut harness, id) = open(case);
        let (picture, handle) = (case.pictures[0], case.handles[1]);
        click(&mut harness, "Large");
        wait_for(&mut harness, "the large view", |h| {
            rects_of(h, picture).len() == 2
        });
        frames(&mut harness, 3);
        let areas = rects_of(&harness, picture);
        let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
        let large = *areas.iter().max_by(wider).unwrap();
        assert!(large.width() > 480.0 && large.height() > 200.0, "{large:?}");
        let before = values(&harness, id);
        let handles = rects_of(&harness, handle);
        // The handle in the window is the one that is not in the device panel.
        let panel = panel(&harness);
        let from = handles.iter().find(|r| !panel.contains(r.center()));
        let from = from.unwrap().center();
        drag(&mut harness, from, from + Vec2::new(-60.0, 40.0));
        assert_ne!(values(&harness, id), before, "{handle}");
        controller_mut(&mut harness).remove_device(id).unwrap();
        frames(&mut harness, 3);
        assert!(rects_of(&harness, picture).is_empty());
    }
}

/// No control moves while the values and the movement change, and none covers another one.
#[test]
fn the_controls_keep_their_places() {
    for case in &CASES {
        let (mut harness, id) = open(case);
        let places = |h: &Window| -> Vec<Rect> {
            let names = case.fixed.iter().chain(case.pictures);
            names.map(|name| control(h, name)).collect()
        };
        let before = places(&harness);
        for (n, a) in before.iter().enumerate() {
            let mut others = before[n + 1..].iter();
            assert!(
                others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0))),
                "{:?} {a:?}",
                case.kind
            );
        }
        for is_max in [false, true] {
            let ends = (case.infos.iter()).map(|i| if is_max { i.max } else { i.min });
            let changes: Vec<_> = ends.enumerate().collect();
            edit(&mut harness, id, &changes);
            let now = Movement {
                cutoff: [20_000.0, 20.0],
                lfo: [1.0, -1.0],
                phase: 1.0,
                fast_phase: 1.0,
                envelope: 1.0,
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
        for case in &CASES {
            let size = Vec2::new(1100.0, 700.0);
            let picture = case.pictures[0];
            let (mut harness, id) = device_window(case.kind, picture, size, NewTrack::Audio, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            if case.kind == DeviceKind::AutoPan {
                edit(&mut harness, id, &[(auto_pan::SHAPE, auto_pan::DRAWN)]);
            }
            let panel = panel(&harness);
            for label in case.fixed.iter().chain(case.pictures).chain(case.handles) {
                let rect = control(&harness, label);
                assert!(
                    panel.contains_rect(rect),
                    "{zoom} {label}: {rect:?} in {panel:?}"
                );
            }
            assert!(control(&harness, picture).height() >= 79.0);
            assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
        }
    }
}

/// The time of the panels. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_lfo_panels() {
    for (case, changes) in CASES.iter().zip([
        vec![(ensemble::MODE, 1.0), (ensemble::VOICES, 8.0)],
        vec![(phaser::STAGES, 4.0)],
        vec![
            (auto_pan::SHAPE, auto_pan::DRAWN),
            (auto_pan::LINE, 1.0),
            (auto_pan::POINT_COUNT, 16.0),
        ],
    ]) {
        let (mut harness, id) = open(case);
        edit(&mut harness, id, &changes);
        let now = Movement {
            cutoff: [4_000.0, 250.0],
            ..Movement::NONE
        };
        report(&mut harness, id, now);
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_device(id).unwrap();
        let without = mean_ui_ms(&mut harness);
        println!("{:?}: {:.2} ms of {with:.2} ms", case.kind, with - without);
        assert!(with - without < 1.0);
    }
}
