//! Window tests of the panels of the modulators (phase 180): the handles, the keys, the menus, the
//! large view and the grids. The pictures with a drawing are in `draw`, the movement of now in `now`.

use sounder_dsp::ParamInfo;
use sounder_dsp::modulator::{follower, lfo, random, steps};
use sounder_dsp::param::defaults;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

pub(super) mod draw;
mod now;

const LFO: &str = "LFO picture";
const TIMES: &str = "Follower time picture";
const LEVELS: &str = "Follower level picture";
const STEPS: &str = "Step picture";
const RANDOM: &str = "Random modulator picture";

/// A modulator with its parameters and the controls that keep their places.
struct Case {
    kind: DeviceKind,
    infos: &'static [ParamInfo],
    picture: &'static str,
    fixed: &'static [&'static str],
}

static CASES: [Case; 4] = [
    Case {
        kind: DeviceKind::Lfo,
        infos: &lfo::PARAMS,
        picture: LFO,
        fixed: &[
            "Unipolar", "Large", "Rate", "Phase", "Soften", "Delay", "Fade in", "Map",
        ],
    },
    Case {
        kind: DeviceKind::EnvelopeFollower,
        infos: &follower::PARAMS,
        picture: LEVELS,
        fixed: &[
            "Gain", "Floor", "Attack", "Release", "Low cut", "High cut", "Large", "Map",
        ],
    },
    Case {
        kind: DeviceKind::StepModulator,
        infos: &steps::PARAMS,
        picture: STEPS,
        fixed: &[
            "Left", "Right", "Reverse", "Random", "Large", "Rate", "Length", "Glide", "Swing",
            "Map",
        ],
    },
    Case {
        kind: DeviceKind::RandomModulator,
        infos: &random::PARAMS,
        picture: RANDOM,
        fixed: &[
            "Hold", "Glide", "By rate", "By notes", "Large", "Rate", "Chance", "Low", "High",
            "Soften", "Map",
        ],
    },
];

fn open(case: &Case) -> (Window, DeviceId) {
    let track = NewTrack::Midi(None);
    device_window(case.kind, case.picture, super::SIZE, track, |_| {})
}

/// The area of the values in a picture of `modulator_panel::room_of`.
fn room(h: &Window, picture: &str) -> Rect {
    let rect = control(h, picture);
    Rect::from_min_max(
        rect.min + Vec2::new(30.0, 18.0),
        rect.max - Vec2::new(19.0, 18.0),
    )
}

/// The place of a part of the width and of a value from -1 to 1 in a picture.
fn at(h: &Window, picture: &str, part: f32, value: f32) -> Pos2 {
    let area = room(h, picture);
    area.left_center() + area.size() * Vec2::new(part, -value / 2.0)
}

/// The wheel over a picture changes the value that its hint names, and only that one.
#[test]
fn the_wheel_changes_one_value() {
    let ways = [
        (0, LFO, lfo::SOFTEN),
        (1, LEVELS, follower::GAIN),
        (2, STEPS, steps::param_of(1)),
        (3, RANDOM, random::SOFTEN),
    ];
    for (case, picture, index) in ways {
        let (mut harness, id) = open(&CASES[case]);
        let before = values(&harness, id);
        // Over the second of 8 steps.
        let place = at(&harness, picture, 0.2, -0.5);
        wheel(&mut harness, place);
        let after = values(&harness, id);
        let changed: Vec<usize> = (0..after.len())
            .filter(|n| before[*n] != after[*n])
            .collect();
        assert_eq!(changed, [index], "{picture}");
    }
}

/// Each handle changes its value in one undo step, slower with Shift, and a double-click gives the
/// default back.
#[test]
fn the_handles_change_the_values() {
    // The window, the handle, its picture, the way as parts of it, the parameter.
    let ways = [
        (0, "Rate handle", LFO, Vec2::new(0.2, 0.0), lfo::RATE),
        (0, "Phase handle", LFO, Vec2::new(0.3, 0.0), lfo::PHASE),
        (
            1,
            "Attack handle",
            TIMES,
            Vec2::new(0.2, 0.0),
            follower::ATTACK,
        ),
        (
            1,
            "Release handle",
            TIMES,
            Vec2::new(-0.15, 0.0),
            follower::RELEASE,
        ),
        (
            1,
            "Floor handle",
            LEVELS,
            Vec2::new(0.0, -0.3),
            follower::FLOOR,
        ),
        (
            1,
            "Gain handle",
            LEVELS,
            Vec2::new(0.0, -0.2),
            follower::GAIN,
        ),
        (
            2,
            "Length handle",
            STEPS,
            Vec2::new(0.4, 0.0),
            steps::LENGTH,
        ),
        (2, "Rate handle", STEPS, Vec2::new(-0.2, 0.0), steps::SYNC),
        (3, "Rate handle", RANDOM, Vec2::new(-0.2, 0.0), random::RATE),
        (3, "Low handle", RANDOM, Vec2::new(0.0, -0.3), random::LOW),
        (3, "High handle", RANDOM, Vec2::new(0.0, 0.3), random::HIGH),
    ];
    for (case, name, picture, by, index) in ways {
        let case = &CASES[case];
        let info = &case.infos[index];
        let (mut harness, id) = open(case);
        let before = values(&harness, id);
        let by = by * control(&harness, picture).size();
        let steps = depth(&harness);
        let start = center(&harness, name);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        let way =
            info.to_normalized(value(&harness, id, index)) - info.to_normalized(before[index]);
        let up = if by.x == 0.0 { -by.y } else { by.x };
        assert!(way * up > 0.0 && way.abs() > 0.05, "{name}: {way}");
        // The handle stays under the pointer. The length and the note values have steps.
        let far = center(&harness, name) - start - by;
        let step = if case.kind == DeviceKind::StepModulator {
            16.0
        } else {
            4.0
        };
        let along = if by.x == 0.0 { far.y } else { far.x };
        assert!(along.abs() < step, "{name}: {far:?}");
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before, "{name}");
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let slow =
            info.to_normalized(value(&harness, id, index)) - info.to_normalized(before[index]);
        assert!((slow / way) < 0.35, "{name}: {slow} {way}");
    }
}

/// The values of a menu, a switch or a button are one undo step each.
#[test]
fn the_buttons_and_the_menus_are_one_undo_step() {
    for (case, picture, name, changes) in [
        (0, None, "Unipolar", vec![(lfo::POLARITY, 1.0)]),
        (3, None, "Glide", vec![(random::SMOOTH, 1.0)]),
        (3, None, "By notes", vec![(random::NEW_VALUE, 1.0)]),
        (
            3,
            Some(RANDOM),
            "Only up",
            vec![(random::LOW, 0.0), (random::HIGH, 1.0)],
        ),
        (
            3,
            Some(RANDOM),
            "Only down",
            vec![(random::LOW, -1.0), (random::HIGH, 0.0)],
        ),
    ] {
        let (mut harness, id) = open(&CASES[case]);
        let mut wanted = values(&harness, id);
        for (index, value) in changes {
            wanted[index] = value;
        }
        let steps = depth(&harness);
        match picture {
            Some(picture) => {
                let place = at(&harness, picture, 0.5, 0.1);
                menu(&mut harness, place, name);
            }
            None => click(&mut harness, name),
        }
        assert_eq!(values(&harness, id), wanted, "{name}");
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
    // The resets of all panels together give all defaults back.
    for (case, items) in CASES.iter().zip([
        &["Reset movement", "Reset drawn shape", "Reset retrigger"][..],
        &["Reset times", "Reset level", "Reset cuts"],
        &["Reset steps", "Reset movement"],
        &["Reset movement"],
    ]) {
        let (mut harness, id) = open(case);
        let other: Vec<(usize, f32)> = (case.infos.iter().enumerate())
            .map(|(index, info)| {
                let is_low = info.to_normalized(info.default) < 0.5;
                (index, if is_low { info.max } else { info.min })
            })
            .collect();
        edit(&mut harness, id, &other);
        for item in items {
            let place = control(&harness, case.picture).center() + Vec2::new(5.0, 9.0);
            menu(&mut harness, place, item);
        }
        assert_eq!(
            values(&harness, id),
            defaults(case.infos),
            "{:?}",
            case.kind
        );
    }
}

#[test]
fn the_keys_change_the_values() {
    let sixth = (1.0_f32 / 6.0).exp2();
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    for (case, keys) in [
        (
            0,
            vec![
                (Key::ArrowRight, none, lfo::PHASE, 5.0),
                (Key::ArrowRight, shift, lfo::PHASE, 5.5),
                (Key::ArrowUp, none, lfo::SOFTEN, 0.005),
                (Key::PageUp, none, lfo::RATE, sixth),
                (Key::Enter, none, lfo::SHAPE, 7.0),
            ],
        ),
        (
            1,
            vec![
                (Key::ArrowRight, none, follower::ATTACK, 0.005 * sixth),
                (Key::ArrowUp, none, follower::GAIN, 1.0),
                (Key::ArrowDown, shift, follower::GAIN, 0.9),
                (Key::PageDown, none, follower::RELEASE, 0.15 / sixth),
            ],
        ),
        (
            2,
            vec![
                // The pointer is on step 1, and the pattern has the values 1, 0.5, 0 …
                (Key::ArrowDown, none, steps::FIRST, 0.95),
                (Key::ArrowUp, shift, steps::FIRST, 0.955),
                (Key::ArrowRight, none, steps::FIRST + 1, 0.955),
                (Key::ArrowLeft, none, steps::FIRST, 0.955),
                (Key::PageUp, none, steps::SYNC, 9.0),
            ],
        ),
        (
            3,
            vec![
                (Key::ArrowLeft, none, random::CHANCE, 0.95),
                (Key::ArrowUp, none, random::SOFTEN, 0.005),
                (Key::PageDown, none, random::RATE, 2.0 / sixth),
                (Key::Enter, none, random::SMOOTH, 1.0),
                (Key::Enter, none, random::SMOOTH, 0.0),
            ],
        ),
    ] {
        let case = &CASES[case];
        let (mut harness, id) = open(case);
        let place = at(&harness, case.picture, 0.05, -0.8);
        hover(&mut harness, place);
        for (key, modifiers, index, wanted) in keys {
            press_key(&mut harness, key, modifiers);
            frames(&mut harness, 3);
            let now = value(&harness, id, index);
            let far = (now - wanted).abs();
            assert!(far < 1e-3 * wanted.max(0.1), "{key:?}: {now}, not {wanted}");
        }
        assert!(controller(&harness).project().device(id).is_some());
    }
}

/// The large view edits the same device. The LFO and the step modulator show their output there.
#[test]
fn the_large_view_shows_the_same_device_and_its_output() {
    for case in &CASES {
        let (mut harness, id) = open(case);
        click(&mut harness, "Large");
        wait_for(&mut harness, "the large view", |h| {
            rects_of(h, case.picture).len() == 2
        });
        frames(&mut harness, 3);
        let output = rects_of(&harness, "Modulator output picture").len();
        let has_output = matches!(case.kind, DeviceKind::Lfo | DeviceKind::StepModulator);
        assert_eq!(output, usize::from(has_output), "{:?}", case.kind);
        let areas = rects_of(&harness, case.picture);
        let widest = areas.iter().map(Rect::width).fold(0.0, f32::max);
        assert!(widest > 450.0, "{widest}");
        // The first knob of the window.
        let label = case
            .fixed
            .iter()
            .find(|name| ["Rate", "Gain"].contains(name));
        let label = *label.unwrap();
        let place = panel(&harness);
        let knobs = rects_of(&harness, label);
        let knob = knobs.iter().find(|rect| !place.contains(rect.center()));
        let at = knob.unwrap().center();
        let before = values(&harness, id);
        play(
            &mut harness,
            ui_driver::drag_events(at, at - Vec2::new(0.0, 30.0), Modifiers::NONE),
        );
        frames(&mut harness, 2);
        assert_ne!(
            case.kind != DeviceKind::StepModulator,
            values(&harness, id) == before,
            "{:?}: the rate of the steps is off in sync",
            case.kind
        );
    }
}

/// No control moves while the values change. The panels fit into the device area of a small window,
/// also with a larger interface, and paint in each theme.
#[test]
fn the_controls_keep_their_places_in_each_theme() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ] {
        for case in &CASES {
            let size = Vec2::new(1100.0, 700.0);
            let track = NewTrack::Audio;
            let (mut harness, id) = device_window(case.kind, case.picture, size, track, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            let area = panel(&harness);
            let places = |h: &Window| -> Vec<Rect> {
                let names = case.fixed.iter().chain([&case.picture]);
                names.map(|name| control(h, name)).collect()
            };
            let start = places(&harness);
            for (n, a) in start.iter().enumerate() {
                assert!(
                    area.contains_rect(*a),
                    "{zoom} {:?}: {a} in {area}",
                    case.kind
                );
                let mut others = start[n + 1..].iter();
                let is_free = others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0)));
                assert!(is_free, "{:?} {a}", case.kind);
            }
            assert!(start[start.len() - 1].height() >= 79.0);
            for end in [0.0, 1.0] {
                let infos = case.infos.iter().enumerate();
                let ends: Vec<(usize, f32)> = infos
                    .map(|(index, info)| (index, info.from_normalized(end)))
                    .collect();
                edit(&mut harness, id, &ends);
                assert_eq!(places(&harness), start, "{:?}", case.kind);
                assert_eq!(overlaps(&texts_in(&harness, area)), [], "{theme:?}");
            }
        }
    }
}
