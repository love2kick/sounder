//! Window tests of the saturator (phase 172): its curve, the points of the
//! free curve and the live level.

use sounder_core::level::db_to_gain;
use sounder_dsp::effects::saturator::{
    CURVE, DC_FILTER, DRIVE, FREE, INPUTS, MIX, OUTPUT, PARAMS, POINT, TONE_AFTER, TONE_BEFORE,
    Transfer,
};
use sounder_dsp::param::defaults;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, click, control, depth, device_window, double_click, drag_by, edit, hover, menu, near,
    undo, value, values,
};
use super::*;
use crate::controller::{DeviceChoice, NewTrack};

const SHAPE: &str = "Saturator curve picture";
const LEVELS: &str = "Transfer curve picture";
const CURVES: [&str; 8] = PARAMS[CURVE].steps.first_chunk().copied().unwrap();
const KNOBS: [&str; 5] = ["Drive", "Output", "Mix", "Tone before", "Tone after"];
const FIXED: [&str; 7] = [
    SHAPE,
    LEVELS,
    "Output handle",
    "Drive handle",
    "DC filter",
    "Mirror",
    "Large",
];

/// The dB over the width and over the height of the picture of the levels.
const SPAN: f32 = 60.0;

fn standard() -> (Window, DeviceId) {
    device_window(
        DeviceKind::Saturator,
        LEVELS,
        super::SIZE,
        NewTrack::Midi(None),
        |_| {},
    )
}

/// A place on the picture of the levels without a handle.
fn free(harness: &Window) -> Pos2 {
    let area = control(harness, LEVELS);
    area.min + area.size() * Vec2::new(0.3, 0.2)
}

/// The points of the picture of the curve for an output of 1.
fn full(harness: &Window) -> f32 {
    control(harness, SHAPE).height() / 2.0 - 4.0
}

fn report(harness: &mut Window, id: DeviceId, display: f32) {
    let status = sounder_engine::DeviceStatus {
        peak: 0.5,
        reduction: 0.0,
        load: 0.0,
        display,
        loudness: None,
    };
    controller_mut(harness).report_device(id, status);
    frames(harness, 1);
}

#[test]
fn each_curve_has_a_button_with_one_undo_step() {
    let (mut harness, id) = standard();
    assert_eq!(values(&harness, id), defaults(&PARAMS));
    for (step, name) in CURVES.into_iter().enumerate().rev() {
        let steps = depth(&harness);
        click(&mut harness, name);
        assert_eq!(value(&harness, id, CURVE), step as f32);
        // A click on the present curve is no change.
        click(&mut harness, name);
        assert_eq!(depth(&harness), steps + 1, "{name}");
    }
}

#[test]
fn the_handles_change_the_drive_and_the_output() {
    let (mut harness, id) = standard();
    let before = values(&harness, id);
    let area = control(&harness, LEVELS);
    for (name, index, by, to) in [
        (
            "Drive handle",
            DRIVE,
            Vec2::new(-12.0 * area.width() / SPAN, 0.0),
            before[DRIVE] + 12.0,
        ),
        (
            "Output handle",
            OUTPUT,
            Vec2::new(0.0, 9.0 * area.height() / SPAN),
            before[OUTPUT] - 9.0,
        ),
    ] {
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        near(value(&harness, id, index), to, 0.03);
        assert_eq!(depth(&harness), steps + 1);
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let fine = (value(&harness, id, index) - before[index]).abs();
        assert!(fine > 0.1 && fine < 4.0, "{name}: {fine} dB");
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before);
    }
}

/// The points show only with the curve "Free". A drag moves both sides, or
/// one side without the mirror.
#[test]
fn a_person_draws_the_free_curve() {
    let (mut harness, id) = standard();
    let name = |n: usize| PARAMS[POINT + n].name;
    assert!(rects_of(&harness, name(5)).is_empty());
    click(&mut harness, "Free");
    let start = values(&harness, id);
    let steps = depth(&harness);
    let by = Vec2::new(0.0, -0.3 * full(&harness));
    // The input 50 % and the input -50 %.
    drag_by(&mut harness, name(5), by, Modifiers::NONE);
    near(value(&harness, id, POINT + 5), 0.8, 0.03);
    assert_eq!(
        value(&harness, id, POINT + 2),
        -value(&harness, id, POINT + 5)
    );
    assert_eq!(depth(&harness), steps + 1);
    double_click(&mut harness, name(5));
    assert_eq!(values(&harness, id), start);

    let steps = depth(&harness);
    click(&mut harness, "Mirror");
    // The mirror is a state of the window.
    assert_eq!(depth(&harness), steps);
    drag_by(&mut harness, name(5), by, Modifiers::NONE);
    near(value(&harness, id, POINT + 5), 0.8, 0.03);
    assert_eq!(value(&harness, id, POINT + 2), start[POINT + 2]);
    // The point can go to the other side, but not out of the range.
    drag_by(&mut harness, name(5), by * -20.0, Modifiers::NONE);
    assert_eq!(value(&harness, id, POINT + 5), -1.0);
    // Shift is fine.
    let before = value(&harness, id, POINT + 1);
    drag_by(&mut harness, name(1), by, Modifiers::SHIFT);
    let fine = value(&harness, id, POINT + 1) - before;
    assert!(fine > 0.005 && fine < 0.15, "{fine}");
    let at = free(&harness);
    menu(&mut harness, at, "Reset the free curve");
    assert_eq!(values(&harness, id), start);
}

/// "Draw this curve" starts the free curve with the shape of the other one.
#[test]
fn the_menu_copies_a_curve_and_resets_values() {
    let (mut harness, id) = standard();
    click(&mut harness, "Fold");
    let changes = [(DRIVE, 20.0), (TONE_BEFORE, 7.0), (MIX, 0.4)];
    edit(&mut harness, id, &changes);
    let fold = Transfer::new(&values(&harness, id));
    let steps = depth(&harness);
    let at = free(&harness);
    menu(&mut harness, at, "Draw this curve");
    assert_eq!(value(&harness, id, CURVE), FREE);
    assert_eq!(depth(&harness), steps + 1);
    let drawn = Transfer::new(&values(&harness, id));
    for input in INPUTS {
        assert!((drawn.shape(input) - fold.shape(input)).abs() < 1e-3);
    }
    menu(&mut harness, at, "Tone after takes Tone before back");
    assert_eq!(value(&harness, id, TONE_AFTER), -7.0);
    menu(&mut harness, at, "Reset levels");
    let start = defaults(&PARAMS);
    for index in [DRIVE, OUTPUT, MIX] {
        assert_eq!(value(&harness, id, index), start[index]);
    }
    assert_eq!(value(&harness, id, TONE_BEFORE), 7.0);
}

#[test]
fn the_keys_and_the_switch_change_the_values() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let at = free(&harness);
    hover(&mut harness, at);
    for (key, modifiers, index, wanted) in [
        (Key::ArrowUp, Modifiers::NONE, OUTPUT, start[OUTPUT] + 1.0),
        (
            Key::ArrowDown,
            Modifiers::SHIFT,
            OUTPUT,
            start[OUTPUT] + 0.9,
        ),
        (Key::PageUp, Modifiers::NONE, DRIVE, start[DRIVE] + 1.0),
        (Key::ArrowRight, Modifiers::NONE, CURVE, start[CURVE] + 1.0),
        (Key::Enter, Modifiers::NONE, DC_FILTER, 1.0),
        (Key::Enter, Modifiers::NONE, DC_FILTER, 0.0),
    ] {
        harness.key_press_modifiers(modifiers, key);
        frames(&mut harness, 3);
        assert!(
            (value(&harness, id, index) - wanted).abs() < 1e-3,
            "{key:?}"
        );
    }
    let steps = depth(&harness);
    click(&mut harness, "DC filter");
    assert_eq!(value(&harness, id, DC_FILTER), 1.0);
    assert_eq!(depth(&harness), steps + 1);
}

/// The live level is the thick part of the curve and the dot on the levels.
#[test]
fn the_level_shows_on_both_pictures() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(DRIVE, 12.0)]);
    let shape = control(&harness, SHAPE);
    let levels = control(&harness, LEVELS);
    let thick = |h: &Window| -> Option<Rect> {
        let mut shapes = h.output().shapes.iter();
        shapes.find_map(|clipped| match &clipped.shape {
            egui::Shape::Path(path) if path.stroke.width == 3.5 => {
                Some(Rect::from_points(&path.points))
            }
            _ => None,
        })
    };
    let dot = |h: &Window| -> Option<Pos2> {
        let mut shapes = h.output().shapes.iter();
        shapes.find_map(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) if levels.expand(1.0).contains(circle.center) => {
                Some(circle.center)
            }
            _ => None,
        })
    };
    // -18 dB before a drive of 12 dB is half of the width.
    report(&mut harness, id, -18.0);
    let part = thick(&harness).unwrap();
    let wanted = db_to_gain(-6.0);
    assert!(
        (part.width() / shape.width() - wanted).abs() < 0.02,
        "{part:?}"
    );
    let at = dot(&harness).unwrap();
    let x = levels.left() + levels.width() * 30.0 / SPAN;
    assert!((at.x - x).abs() < 0.5, "{at:?}");
    report(&mut harness, id, f32::NAN);
    assert_eq!((thick(&harness), dot(&harness)), (None, None));
}

/// In an old song with a modulated curve the four new curves tell why they are off.
#[test]
fn a_device_with_the_old_range_has_four_curves() {
    let (mut harness, id) = standard();
    let is_old = {
        let c = controller_mut(&mut harness);
        let channel = c.project().device_channel(id).unwrap();
        let lfo = DeviceChoice::Builtin(DeviceKind::Lfo);
        let lfo = c.insert_device(channel, None, &lfo).unwrap();
        let target = sounder_model::AutomationTarget::Device(id, CURVE);
        c.set_modulation(lfo, target, Some(0.2)).unwrap();
        let folder = sounder_test_dir::TestDir::new("old_saturator");
        let file = folder.join("Song.sounder");
        c.save_project(Some(file.clone())).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let old = text.replacen(
            &format!("version: {}", sounder_model::project_file::FORMAT_VERSION),
            "version: 42",
            1,
        );
        assert_ne!(text, old);
        std::fs::write(&file, old).unwrap();
        c.open_project(&file).unwrap();
        c.project().device(id).unwrap().old_ranges
    };
    assert!(is_old);
    frames(&mut harness, 4);
    click(&mut harness, "Fold");
    assert_eq!(value(&harness, id, CURVE), 3.0);
    let steps = depth(&harness);
    click(&mut harness, "Tube");
    assert_eq!(value(&harness, id, CURVE), 3.0);
    assert_eq!(depth(&harness), steps);
    let at = control(&harness, "Tube").center();
    hover(&mut harness, at);
    wait_for(&mut harness, "the reason", |h| {
        shows_text(h, "In this song of an older version")
    });
}

/// The large view edits the same device.
#[test]
fn the_large_view_shows_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, LEVELS).len() == 2
    });
    frames(&mut harness, 3);
    let areas = rects_of(&harness, LEVELS);
    let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *areas.iter().max_by(wider).unwrap();
    assert!(large.width() > 400.0 && large.height() > 200.0, "{large:?}");
    let handles = rects_of(&harness, "Output handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    let start = value(&harness, id, OUTPUT);
    drag(&mut harness, from, from + Vec2::new(0.0, 40.0));
    assert!(value(&harness, id, OUTPUT) < start - 3.0);
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, LEVELS).is_empty());
}

/// No control moves while the values and the level change.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let places = |h: &Window| -> Vec<Rect> {
        let fixed = FIXED.iter().filter(|name| !name.ends_with("handle"));
        let names = fixed.chain(&KNOBS).chain(&CURVES);
        names.map(|name| control(h, name)).collect()
    };
    let before = places(&harness);
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
        report(&mut harness, id, 3.0);
        assert_eq!(places(&harness), before);
    }
}

/// The panel works on an audio track, fits into the device area of a small
/// window, also with large text, and paints in each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    for (zoom, theme) in [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
    ] {
        let size = Vec2::new(1100.0, 700.0);
        let kind = DeviceKind::Saturator;
        let (mut harness, id) = device_window(kind, LEVELS, size, NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        edit(&mut harness, id, &[(CURVE, FREE)]);
        let panel = panel(&harness);
        let points = PARAMS[POINT..].iter().map(|info| &info.name);
        for label in FIXED.iter().chain(&KNOBS).chain(&CURVES).chain(points) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, LEVELS).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_saturator_panel() {
    let (mut harness, id) = standard();
    edit(&mut harness, id, &[(CURVE, FREE)]);
    report(&mut harness, id, -6.0);
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Saturator: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
