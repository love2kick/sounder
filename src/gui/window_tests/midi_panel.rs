//! Window tests of the panels of the MIDI effects (phase 179): the handles, the keys, the buttons,
//! the menus, the large view and the grids. The values that a person draws are in `draw`, the notes
//! of the engine in `now`.

use sounder_dsp::ParamInfo;
use sounder_dsp::param::defaults;
use sounder_engine::midi_effects::{arp, chord, length, random, scale, velocity};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;

mod draw;
mod now;
mod old;

/// A MIDI effect with its parameters, its picture and the controls that keep their places.
struct Case {
    kind: DeviceKind,
    infos: &'static [ParamInfo],
    picture: &'static str,
    fixed: &'static [&'static str],
}

const ARP: usize = 0;
const CHORD: usize = 1;
const SCALE: usize = 2;
const LENGTH: usize = 3;
const VELOCITY: usize = 4;
const RANDOM: usize = 5;

static CASES: [Case; 6] = [
    Case {
        kind: DeviceKind::Arpeggiator,
        infos: &arp::PARAMS,
        picture: "Step picture",
        fixed: &[
            "Hold",
            "Transpose",
            "Tie",
            "Large",
            "Octaves",
            "Gate",
            "Swing",
            "Steps",
        ],
    },
    Case {
        kind: DeviceKind::Chord,
        infos: &chord::PARAMS,
        picture: "Chord picture",
        fixed: &["1", "5", "Large", "Shift", "Velocity", "Strum"],
    },
    Case {
        kind: DeviceKind::Scale,
        infos: &scale::PARAMS,
        picture: "Scale picture",
        fixed: &["Own", "Large", "Shift"],
    },
    Case {
        kind: DeviceKind::NoteLength,
        infos: &length::PARAMS,
        picture: "Length picture",
        fixed: &["Note", "End with key", "Large", "Gate"],
    },
    Case {
        kind: DeviceKind::Velocity,
        infos: &velocity::PARAMS,
        picture: "Velocity picture",
        fixed: &[
            "Softer", "Louder", "Contrast", "Line", "Large", "Out low", "Out high", "Random",
        ],
    },
    Case {
        kind: DeviceKind::Random,
        infos: &random::PARAMS,
        picture: "Random picture",
        fixed: &[
            "Up", "Down", "Both", "Large", "Chance", "Range", "Interval", "Late",
        ],
    },
];

const NOTES: &str = "Notes picture";

fn open(case: usize) -> (Window, DeviceId) {
    let case = &CASES[case];
    let track = NewTrack::Midi(None);
    device_window(case.kind, case.picture, super::SIZE, track, |_| {})
}

/// The place of a part of the width and of the height of a picture.
fn at(h: &Window, case: usize, x: f32, y: f32) -> Pos2 {
    let rect = control(h, CASES[case].picture);
    rect.min + rect.size() * Vec2::new(x, y)
}

/// The place of a step in the lower part of the arpeggiator with 8 columns, from the bottom (0)
/// to the top (1).
fn step(h: &Window, n: usize, part: f32) -> Pos2 {
    let rect = control(h, CASES[ARP].picture);
    let inner = Rect::from_min_max(
        rect.min + Vec2::new(6.5, 15.0),
        rect.max - Vec2::new(6.5, 3.0),
    );
    let top = inner.top() + (inner.height() * 0.55).round() + 2.0;
    let x = inner.left() + inner.width() * (n as f32 + 0.5) / 8.0;
    Pos2::new(x, inner.bottom() - (inner.bottom() - top) * part)
}

/// The place of a key of the scale.
fn key(h: &Window, n: usize) -> Pos2 {
    at(h, SCALE, (n as f32 + 0.5) / 12.0, 0.35)
}

/// The place of a point of the velocity curve at a velocity.
fn point(h: &Window, n: usize, velocity: f32) -> Pos2 {
    let rect = control(h, CASES[VELOCITY].picture);
    let room = Rect::from_min_max(
        rect.min + Vec2::new(19.0, 6.0),
        rect.max - Vec2::new(19.0, 6.0),
    );
    let part = (velocity - 1.0) / 126.0;
    room.left_bottom() + room.size() * Vec2::new(n as f32 / 8.0, -part)
}

/// The wheel over a picture changes one value.
#[test]
fn the_wheel_changes_one_value() {
    for (case, index) in [
        (ARP, arp::velocity_param(1)),
        (CHORD, chord::velocity_param(0)),
        (SCALE, scale::SHIFT),
        (LENGTH, length::GATE),
        (VELOCITY, velocity::CURVE + 6),
        (RANDOM, random::CHANCE),
    ] {
        let (mut harness, id) = open(case);
        if case == ARP {
            // The value of the start is the most.
            edit(&mut harness, id, &[(index, 0.5)]);
        }
        let before = values(&harness, id);
        let place = match case {
            ARP => step(&harness, 1, 0.8),
            VELOCITY => point(&harness, 6, 20.0),
            _ => at(&harness, case, 0.7, 0.45),
        };
        wheel(&mut harness, place);
        let after = values(&harness, id);
        let changed = |n: &usize| before[*n] != after[*n];
        let changed: Vec<usize> = (0..after.len()).filter(changed).collect();
        assert_eq!(changed, [index], "{:?}", CASES[case].kind);
    }
}

/// Each handle changes its value in one undo step, slower with Shift, and a double-click gives the
/// default back.
#[test]
fn the_handles_change_the_values() {
    let (right, up) = (Vec2::new(0.25, 0.0), Vec2::new(0.0, -0.35));
    for (case, name, by, index, way) in [
        (ARP, "Steps handle", right, arp::LENGTH, 1.0),
        (ARP, "Gate handle", right * 0.15, arp::GATE, 1.0),
        (CHORD, "Voice 1 handle", right, chord::shift_param(0), 1.0),
        (CHORD, "Voice 2 handle", -right, chord::shift_param(1), -1.0),
        (CHORD, "Voice 1 handle", up, chord::velocity_param(0), 1.0),
        (CHORD, "Voice 1 handle", -up, chord::velocity_param(0), -1.0),
        (SCALE, "Root handle", right, scale::ROOT, 1.0),
        (LENGTH, "Length handle", -right, length::GATE, -1.0),
        (VELOCITY, "Low handle", up, velocity::LOW, 1.0),
        (VELOCITY, "High handle", -up, velocity::HIGH, -1.0),
        (RANDOM, "Chance handle", up, random::CHANCE, 1.0),
        (RANDOM, "Range handle", -right * 0.5, random::RANGE, -1.0),
    ] {
        let info = &CASES[case].infos[index];
        let (mut harness, id) = open(case);
        let before = values(&harness, id);
        let by = by * control(&harness, CASES[case].picture).size();
        let steps = depth(&harness);
        let start = center(&harness, name);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        assert_eq!(depth(&harness), steps + 1, "{name}");
        let after = values(&harness, id);
        let part = |values: &[f32]| info.to_normalized(values[index]);
        let moved = part(&after) - part(&before);
        assert!(moved * way > 0.05, "{name}: {moved}");
        let changed = (0..after.len()).filter(|n| before[*n] != after[*n]);
        assert_eq!(changed.collect::<Vec<_>>(), [index], "{name}");
        // The handle stays under the pointer: the largest step is one of 12 keys.
        let far = center(&harness, name) - start - by;
        let far = if by.x == 0.0 { far.y } else { far.x };
        assert!(far.abs() < 13.0, "{name}: {far:?}");
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before, "{name}");
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let slow = part(&values(&harness, id)) - part(&before);
        // The way to the start of the drag has no fine steps, and the way of the gate is short.
        let most = if name == "Gate handle" { 0.5 } else { 0.35 };
        assert!(slow / moved < most, "{name}: {slow} {moved}");
    }
}

/// A voice that is off waits at the left edge. A drag over the keyboard turns it on, and a drag to
/// the edge turns it off. A voice never stands on the played note.
#[test]
fn a_voice_goes_on_and_off_with_a_drag() {
    let (mut harness, id) = open(CHORD);
    let shift = |h: &Window, voice| value(h, id, chord::shift_param(voice));
    assert_eq!(shift(&harness, 2), 0.0);
    let width = control(&harness, CASES[CHORD].picture).width();
    let by = Vec2::new(width * 0.8, 0.0);
    drag_by(&mut harness, "Voice 3 handle", by, Modifiers::NONE);
    assert!(shift(&harness, 2) > 8.0, "{}", shift(&harness, 2));
    // The knobs show the voice.
    edit(&mut harness, id, &[(chord::velocity_param(2), 0.5)]);
    drag_by(
        &mut harness,
        "Shift",
        Vec2::new(0.0, -20.0),
        Modifiers::NONE,
    );
    assert!(shift(&harness, 2) > 12.0);
    drag_by(
        &mut harness,
        "Voice 3 handle",
        Vec2::new(-width, 0.0),
        Modifiers::NONE,
    );
    assert_eq!(shift(&harness, 2), 0.0);
    // The first voice goes to the played note: it stops next to it.
    let middle = center(&harness, "Voice 1 handle").x;
    let key = (width - 25.0) / 49.0;
    for by in [-4.2, -4.0, -3.8] {
        let (mut harness, id) = open(CHORD);
        assert_eq!(center(&harness, "Voice 1 handle").x, middle);
        let by = Vec2::new(by * key, 0.0);
        drag_by(&mut harness, "Voice 1 handle", by, Modifiers::NONE);
        let shift = value(&harness, id, chord::shift_param(0));
        assert_eq!(shift.abs(), 1.0, "{by}");
    }
}

/// The buttons and the menus are one undo step each, and the resets give all defaults back.
#[test]
fn the_buttons_and_the_menus_are_one_undo_step() {
    let voices = |shifts: &[f32]| {
        let shift = |n: usize| shifts.get(n).copied().unwrap_or(0.0);
        (0..chord::VOICES)
            .map(|n| (chord::shift_param(n), shift(n)))
            .collect::<Vec<_>>()
    };
    for (case, is_menu, name, changes) in [
        (ARP, false, "Hold", vec![(arp::HOLD, 1.0)]),
        (ARP, true, "Double", vec![(arp::LENGTH, 16.0)]),
        (
            CHORD,
            true,
            "Lowest voice up an octave",
            voices(&[16.0, 7.0]),
        ),
        (
            CHORD,
            true,
            "Highest voice down an octave",
            voices(&[4.0, -5.0]),
        ),
        (SCALE, false, "Own", vec![(scale::KEYS, 1.0)]),
        (SCALE, true, "Edit as own keys", vec![(scale::KEYS, 1.0)]),
        (LENGTH, false, "Time", vec![(length::UNIT, 1.0)]),
        (LENGTH, false, "End with key", vec![(length::KEY_UP, 1.0)]),
        (
            VELOCITY,
            true,
            "Upside down",
            (0..velocity::POINTS)
                .map(|n| (velocity::CURVE + n, 1.0 - n as f32 / 8.0))
                .collect(),
        ),
        (RANDOM, false, "Up", vec![(random::DIRECTION, 0.0)]),
        (
            RANDOM,
            true,
            "Octaves",
            vec![(random::INTERVAL, 12.0), (random::RANGE, 24.0)],
        ),
    ] {
        let (mut harness, id) = open(case);
        let mut wanted = values(&harness, id);
        for (index, value) in changes {
            wanted[index] = value;
        }
        let steps = depth(&harness);
        if is_menu {
            let place = free_place(&harness, case);
            menu(&mut harness, place, name);
        } else {
            // The button is over the picture, a knob with the same name under it.
            let buttons = rects_of(&harness, name);
            let first = buttons.iter().min_by(|a, b| a.top().total_cmp(&b.top()));
            let place = first.unwrap().center();
            click_at(&mut harness, place, Modifiers::NONE);
            frames(&mut harness, 2);
        }
        assert_eq!(values(&harness, id), wanted, "{name}");
        assert_eq!(depth(&harness), steps + 1, "{name}");
        undo(&mut harness);
        assert_eq!(values(&harness, id), defaults(CASES[case].infos), "{name}");
    }
}

/// A place of a picture without a handle.
fn free_place(h: &Window, case: usize) -> Pos2 {
    match case {
        ARP => step(h, 5, 0.3),
        SCALE => at(h, SCALE, 0.52, 0.55),
        _ => at(h, case, 0.4, 0.5),
    }
}

#[test]
fn the_resets_give_the_defaults_back() {
    for (case, items, kept) in [
        (
            ARP,
            &["Reset steps"][..],
            arp::velocity_param(0)..arp::PARAMS.len(),
        ),
        (CHORD, &["Reset velocities", "Reset chord"], 0..chord::STRUM),
        (SCALE, &["Reset scale"], 0..scale::PARAMS.len()),
        (LENGTH, &["Reset length"], 0..length::PARAMS.len()),
        (
            VELOCITY,
            &["Reset range", "Line"],
            0..velocity::PARAMS.len(),
        ),
        (RANDOM, &["Reset random"], 0..random::PARAMS.len()),
    ] {
        let (mut harness, id) = open(case);
        let infos = CASES[case].infos;
        let other = |index: usize| {
            let info = &infos[index];
            let is_low = info.to_normalized(info.default) < 0.5;
            (index, if is_low { info.max } else { info.min })
        };
        edit(
            &mut harness,
            id,
            &kept.clone().map(other).collect::<Vec<_>>(),
        );
        for item in items {
            let place = free_place(&harness, case);
            menu(&mut harness, place, item);
        }
        let now = values(&harness, id);
        assert_eq!(now, defaults(infos), "{:?}", CASES[case].kind);
    }
}

/// A click on a key makes an own scale from the present one, and the root moves it.
#[test]
fn a_click_on_a_key_makes_an_own_scale() {
    let (mut harness, id) = open(SCALE);
    // D minor: D E F G A A# C.
    edit(&mut harness, id, &[(scale::ROOT, 2.0), (scale::SCALE, 1.0)]);
    let steps = depth(&harness);
    let place = key(&harness, 3);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(depth(&harness), steps + 1);
    let now = values(&harness, id);
    assert_eq!(now[scale::KEYS], 1.0);
    let map = scale::KeyMap::of(&now);
    let keys: Vec<i32> = (0..12).filter(|key| map.contains(*key)).collect();
    assert_eq!(keys, [0, 2, 3, 4, 5, 7, 9, 10]);
    let place = key(&harness, 3);
    click_at(&mut harness, place, Modifiers::NONE);
    frames(&mut harness, 2);
    let map = scale::KeyMap::of(&values(&harness, id));
    assert_eq!(map.mask(), sounder_core::midi::Scale::ALL[1].mask());
}

/// Each chord of the list sets the voices and shows its name.
#[test]
fn a_chord_from_the_list_has_its_name() {
    let (mut harness, id) = open(CHORD);
    click(&mut harness, "Major");
    let window = harness.ctx.content_rect();
    let left = rects_of(&harness, "Minor 9")[0].left();
    for (name, _) in chord::CHORDS {
        let items = rects_of(&harness, name);
        let item = items.iter().find(|item| item.left() == left);
        assert!(
            item.is_some_and(|item| window.contains_rect(*item)),
            "{name}"
        );
    }
    let item = rects_of(&harness, "Minor 9")[0].center();
    click_at(&mut harness, item, Modifiers::NONE);
    frames(&mut harness, 2);
    let shifts = (0..chord::VOICES).map(|n| value(&harness, id, chord::shift_param(n)));
    assert_eq!(shifts.collect::<Vec<_>>(), [3.0, 7.0, 10.0, 14.0, 0.0]);
    assert_eq!(rects_of(&harness, "Minor 9").len(), 1);
    edit(&mut harness, id, &[(chord::shift_param(0), 1.0)]);
    assert_eq!(rects_of(&harness, "Own chord").len(), 1);
}

#[test]
fn the_keys_change_the_values() {
    use Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, PageDown, PageUp};
    let (none, shift) = (Modifiers::NONE, Modifiers::SHIFT);
    for (case, keys) in [
        (
            ARP,
            vec![
                (ArrowDown, none, arp::velocity_param(0), 0.95),
                (ArrowDown, shift, arp::velocity_param(0), 0.94),
                (ArrowRight, none, arp::velocity_param(1), 0.94),
                (ArrowLeft, none, arp::velocity_param(0), 0.94),
                (PageUp, none, arp::RATE, 0.0),
            ],
        ),
        (
            CHORD,
            vec![
                (ArrowLeft, none, chord::shift_param(0), 3.0),
                (ArrowUp, none, chord::velocity_param(0), 1.05),
                (PageUp, none, chord::velocity_param(0), 1.05),
                (ArrowRight, none, chord::shift_param(1), 8.0),
            ],
        ),
        (
            SCALE,
            vec![
                (ArrowRight, none, scale::ROOT, 1.0),
                (ArrowDown, none, scale::SHIFT, -1.0),
                (PageDown, none, scale::SCALE, 1.0),
            ],
        ),
        (
            LENGTH,
            vec![
                (PageUp, none, length::LENGTH, 3.0),
                (ArrowLeft, none, length::GATE, 0.9025),
            ],
        ),
        (
            VELOCITY,
            vec![
                (ArrowUp, none, velocity::CURVE, 0.05),
                (PageUp, none, velocity::RANDOM, 1.0),
                (
                    ArrowLeft,
                    none,
                    velocity::CURVE + 4,
                    0.5_f32.powf(1.0 / 1.3),
                ),
            ],
        ),
        (
            RANDOM,
            vec![
                (ArrowUp, none, random::CHANCE, 0.55),
                (ArrowDown, shift, random::CHANCE, 0.54),
                (ArrowLeft, none, random::RANGE, 11.0),
                (PageUp, none, random::INTERVAL, 2.0),
            ],
        ),
    ] {
        let (mut harness, id) = open(case);
        let place = match case {
            ARP => step(&harness, 0, 0.6),
            VELOCITY => point(&harness, 0, 90.0),
            _ => free_place(&harness, case),
        };
        hover(&mut harness, place);
        for (key, modifiers, index, wanted) in keys {
            press_key(&mut harness, key, modifiers);
            frames(&mut harness, 3);
            let now = value(&harness, id, index);
            let kind = CASES[case].kind;
            assert!(
                (now - wanted).abs() < 1e-3,
                "{kind:?} {key:?}: {now} {wanted}"
            );
        }
        // The keys of the panel do not delete the device or move the view.
        assert!(controller(&harness).project().device(id).is_some());
    }
}

#[test]
fn the_large_view_shows_the_same_device() {
    for (case, Case { picture, .. }) in CASES.iter().enumerate() {
        let (mut harness, id) = open(case);
        click(&mut harness, "Large");
        wait_for(&mut harness, "the large view", |h| {
            rects_of(h, picture).len() == 2 && rects_of(h, NOTES).len() == 2
        });
        frames(&mut harness, 3);
        let areas = rects_of(&harness, picture);
        let widest = areas.iter().map(Rect::width).fold(0.0, f32::max);
        assert!(widest > 450.0, "{widest}");
        assert!(controller(&harness).project().device(id).is_some());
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
            let track = NewTrack::Midi(None);
            let (mut harness, id) = device_window(case.kind, case.picture, size, track, |s| {
                s.zoom = zoom;
                s.theme = theme;
            });
            let area = panel(&harness);
            let places = |h: &Window| -> Vec<Rect> {
                let names = case.fixed.iter().chain([&case.picture, &NOTES]);
                names.map(|name| control(h, name)).collect()
            };
            let start = places(&harness);
            for (n, a) in start.iter().enumerate() {
                let kind = case.kind;
                assert!(area.contains_rect(*a), "{zoom} {kind:?}: {a} in {area}");
                let mut others = start[n + 1..].iter();
                let is_free = others.all(|b| !a.shrink(1.0).intersects(b.shrink(1.0)));
                assert!(is_free, "{zoom} {kind:?} {n} {a}");
            }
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
