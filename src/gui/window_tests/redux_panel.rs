//! Window tests of the redux (phase 172): the picture of its steps, the cuts
//! and the line at half of the rate.

use sounder_dsp::effects::redux::{
    BITS, CUT_AFTER, CUT_BEFORE, CUT_OFF, DITHER, JITTER, MIX, PARAMS, RATE,
};
use sounder_dsp::param::defaults;
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values,
};
use super::*;
use crate::controller::NewTrack;

const STEPS: &str = "Redux step picture";
const TONES: &str = "Redux frequency picture";
const HALF: &str = "Half rate line";
const KNOBS: [&str; 7] = [
    "Bits",
    "Rate",
    "Jitter",
    "Cut before",
    "Cut after",
    "Dither",
    "Mix",
];
const FIXED: [&str; 5] = [STEPS, TONES, "Cuts at half", "Cuts off", "Large"];
const HANDLES: [&str; 3] = ["Bits handle", "Cut before handle", "Cut after handle"];

fn standard() -> (Window, DeviceId) {
    device_window(
        DeviceKind::Redux,
        STEPS,
        super::SIZE,
        NewTrack::Midi(None),
        |_| {},
    )
}

/// The way of an octave in the picture of the frequencies.
fn octave(harness: &Window) -> Vec2 {
    let width = control(harness, TONES).width();
    Vec2::new(width / 1000.0_f32.log2(), 0.0)
}

/// A place on the picture of the steps without a handle.
fn free(harness: &Window) -> Pos2 {
    let area = control(harness, STEPS);
    area.min + area.size() * Vec2::new(0.4, 0.4)
}

#[test]
fn the_handles_change_the_bits_and_the_cuts() {
    let (mut harness, id) = standard();
    let before = values(&harness, id);
    assert_eq!(before, defaults(&PARAMS));
    let height = control(&harness, STEPS).height() - sounder_ui::handle::GRIP.y;
    let left = octave(&harness) * -2.0;
    for (name, index, by, to) in [
        (HANDLES[0], BITS, Vec2::new(0.0, height * 5.0 / 15.0), 3.0),
        (HANDLES[1], CUT_BEFORE, left, 5_000.0),
        (HANDLES[2], CUT_AFTER, left, 5_000.0),
    ] {
        let steps = depth(&harness);
        drag_by(&mut harness, name, by, Modifiers::NONE);
        near(value(&harness, id, index), to, 0.05);
        assert_eq!(depth(&harness), steps + 1);
        undo(&mut harness);
        assert_eq!(values(&harness, id), before);
        drag_by(&mut harness, name, by, Modifiers::SHIFT);
        let part = PARAMS[index].to_normalized(value(&harness, id, index));
        let fine = PARAMS[index].to_normalized(before[index]) - part;
        assert!(fine > 0.005 && fine < 0.12, "{name}: {fine}");
        double_click(&mut harness, name);
        assert_eq!(values(&harness, id), before);
    }
}

/// The line is at half of the rate. Its drag changes the rate, and the right
/// edge of the picture is the highest one.
#[test]
fn the_line_at_half_of_the_rate_changes_the_rate() {
    let (mut harness, id) = standard();
    let start = value(&harness, id, RATE);
    let (area, way) = (control(&harness, TONES), octave(&harness));
    let x = area.left() + way.x * (start / 2.0 / 20.0).log2();
    // The line has a grip area on both sides.
    assert!((center(&harness, HALF).x - x).abs() < 1.0);
    let steps = depth(&harness);
    drag_by(&mut harness, HALF, way * -1.0, Modifiers::NONE);
    near(value(&harness, id, RATE), start / 2.0, 0.03);
    assert_eq!(depth(&harness), steps + 1);
    drag_by(&mut harness, HALF, way * 6.0, Modifiers::NONE);
    assert_eq!(value(&harness, id, RATE), 48_000.0);
    double_click(&mut harness, HALF);
    assert_eq!(value(&harness, id, RATE), start);
}

#[test]
fn the_buttons_and_the_menu_set_the_cuts() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let steps = depth(&harness);
    let cuts = |h: &Window| [CUT_BEFORE, CUT_AFTER].map(|index| value(h, id, index));
    click(&mut harness, "Cuts at half");
    assert_eq!(cuts(&harness), [start[RATE] / 2.0; 2]);
    // The cuts are there: no second step.
    click(&mut harness, "Cuts at half");
    assert_eq!(depth(&harness), steps + 1);
    click(&mut harness, "Cuts off");
    assert_eq!(cuts(&harness), [CUT_OFF; 2]);
    let changes = [(BITS, 3.0), (JITTER, 0.5), (DITHER, 0.7), (MIX, 0.6)];
    edit(&mut harness, id, &changes);
    let at = free(&harness);
    menu(&mut harness, at, "Cuts at half");
    menu(&mut harness, at, "Reset steps");
    assert_eq!(cuts(&harness), [start[RATE] / 2.0; 2]);
    menu(&mut harness, at, "Cuts off");
    let mut expected = start;
    expected[MIX] = 0.6;
    assert_eq!(values(&harness, id), expected);
}

#[test]
fn the_keys_change_the_steps() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let at = free(&harness);
    hover(&mut harness, at);
    let semitone = (1.0_f32 / 12.0).exp2();
    for (key, modifiers, index, wanted) in [
        (Key::ArrowDown, Modifiers::NONE, BITS, 7.0),
        (Key::ArrowUp, Modifiers::SHIFT, BITS, 7.1),
        (
            Key::ArrowRight,
            Modifiers::NONE,
            RATE,
            start[RATE] * semitone,
        ),
        (Key::ArrowLeft, Modifiers::NONE, RATE, start[RATE]),
        (Key::PageUp, Modifiers::NONE, DITHER, 0.1),
        (Key::PageUp, Modifiers::SHIFT, DITHER, 0.11),
    ] {
        harness.key_press_modifiers(modifiers, key);
        frames(&mut harness, 3);
        near(value(&harness, id, index), wanted, 1e-3);
    }
    // Enter has no function here.
    let before = values(&harness, id);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(values(&harness, id), before);
}

/// The picture has the steps of the device: 2 bits have 5 heights.
#[test]
fn the_picture_shows_the_steps_of_the_device() {
    let (mut harness, id) = standard();
    let heights = |h: &Window| {
        let area = control(h, STEPS);
        let shapes = h.output().shapes.iter();
        let mut lines = shapes.filter_map(|clipped| match &clipped.shape {
            egui::Shape::Path(path) if area.contains_rect(clipped.clip_rect.shrink(1.0)) => {
                (path.points.len() == 240).then_some(&path.points)
            }
            _ => None,
        });
        // The weak line is the input, the other one the output.
        let line = lines.next_back().unwrap();
        let mut heights: Vec<i32> = line.iter().map(|p| p.y.round() as i32).collect();
        heights.sort_unstable();
        heights.dedup();
        heights.len()
    };
    edit(&mut harness, id, &[(BITS, 2.0), (RATE, 48_000.0)]);
    assert_eq!(heights(&harness), 5);
    edit(&mut harness, id, &[(BITS, 16.0)]);
    assert!(heights(&harness) > 20);
}

/// The large view edits the same device and has the spectrum.
#[test]
fn the_large_view_shows_the_same_device() {
    let (mut harness, id) = standard();
    click(&mut harness, "Large");
    wait_for(&mut harness, "the large view", |h| {
        rects_of(h, STEPS).len() == 2
    });
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).scope(), Some(id));
    let areas = rects_of(&harness, STEPS);
    let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *areas.iter().max_by(wider).unwrap();
    assert!(large.width() > 350.0 && large.height() > 200.0, "{large:?}");
    let handles = rects_of(&harness, "Bits handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    drag(&mut harness, from, from + Vec2::new(0.0, 60.0));
    assert!(value(&harness, id, BITS) < 7.0);
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, STEPS).is_empty());
}

/// No control moves while the values change.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let places = |h: &Window| -> Vec<Rect> {
        let names = FIXED.iter().chain(&KNOBS);
        names.map(|name| control(h, name)).collect()
    };
    let before = places(&harness);
    for is_max in [false, true] {
        let ends = PARAMS.iter().map(|i| if is_max { i.max } else { i.min });
        let changes: Vec<_> = ends.enumerate().collect();
        edit(&mut harness, id, &changes);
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
        let kind = DeviceKind::Redux;
        let (harness, _) = device_window(kind, STEPS, size, NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        let panel = panel(&harness);
        for label in FIXED.iter().chain(&KNOBS).chain(&HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, STEPS).height() >= 79.0);
        assert_eq!(overlaps(&texts_in(&harness, panel)), [], "{theme:?}");
    }
}

/// The time of the panel. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_redux_panel() {
    let (mut harness, id) = standard();
    let changes = [(CUT_BEFORE, 5_000.0), (CUT_AFTER, 5_000.0), (DITHER, 1.0)];
    edit(&mut harness, id, &changes);
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("Redux: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
