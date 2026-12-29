//! Window tests of phase 170: the multiband compressor with the bands on a
//! picture and the history of the selected band.

use sounder_dsp::effects::multiband::{
    self, AMOUNT, BAND, BANDS, HIGH_SPLIT, LOW_SPLIT, OUTPUT, UP_FLOOR,
};
use sounder_engine::{BandLevel, TracePoint};
use sounder_model::DeviceKind;

use super::pad_editor::panel;
use super::reverb_panel::{
    Window, center, click, control, depth, device_window, double_click, drag_by, edit, hover, menu,
    near, undo, value, values, wheel,
};
use super::*;
use crate::controller::NewTrack;
use crate::gui::theme::Palette;

/// The names of the pictures for the clicks.
const BANDS_PICTURE: &str = "Bands picture";
const HISTORY: &str = "Band history picture";

/// The names of all handles and lines.
const HANDLES: [&str; 8] = [
    "Low split line",
    "High split line",
    "Low threshold handle",
    "Low up threshold handle",
    "Mid threshold handle",
    "Mid up threshold handle",
    "High threshold handle",
    "High up threshold handle",
];

fn standard() -> (Window, DeviceId) {
    device_window(
        DeviceKind::Multiband,
        BANDS_PICTURE,
        super::SIZE,
        NewTrack::Midi(None),
        |_| {},
    )
}

/// The points of the picture for one dB.
fn per_db(harness: &Window) -> f32 {
    control(harness, BANDS_PICTURE).height() / 90.0
}

/// A place in the picture at a frequency, without a handle.
fn place(harness: &Window, hz: f32) -> Pos2 {
    let area = control(harness, BANDS_PICTURE);
    let part = (hz / 20.0).ln() / 1_000.0_f32.ln();
    Pos2::new(
        area.left() + area.width() * part,
        area.top() + 0.9 * area.height(),
    )
}

#[test]
fn a_drag_of_a_threshold_is_one_undo_step_and_shift_is_fine() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    let index = BAND[1].threshold;
    let by = Vec2::new(0.0, 12.0 * per_db(&harness));
    drag_by(&mut harness, "Mid threshold handle", by, Modifiers::NONE);
    near(value(&harness, id, index), -36.0, 0.02);
    assert_eq!(depth(&harness), steps + 1);
    undo(&mut harness);
    assert_eq!(values(&harness, id), before);

    drag_by(&mut harness, "Mid threshold handle", by, Modifiers::SHIFT);
    let fine = value(&harness, id, index);
    assert!(fine < -24.2 && fine > -31.0, "{fine} dB");
    double_click(&mut harness, "Mid threshold handle");
    assert_eq!(values(&harness, id), before);
    // Without a change there is no undo step.
    let steps = depth(&harness);
    double_click(&mut harness, "Mid threshold handle");
    assert_eq!(depth(&harness), steps);
}

/// The handle "U" stays at or under "T", as the engine does.
#[test]
fn the_up_threshold_has_its_handle_under_the_threshold() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    for (band, name) in [
        "Low up threshold handle",
        "Mid up threshold handle",
        "High up threshold handle",
    ]
    .into_iter()
    .enumerate()
    {
        let index = BAND[band].up_threshold;
        let by = Vec2::new(0.0, 10.0 * per_db(&harness));
        drag_by(&mut harness, name, by, Modifiers::NONE);
        near(value(&harness, id, index), -50.0, 0.02);
        let far = Vec2::new(0.0, -60.0 * per_db(&harness));
        drag_by(&mut harness, name, far, Modifiers::NONE);
        assert_eq!(value(&harness, id, index), -24.0);
        double_click(&mut harness, name);
    }
    assert_eq!(values(&harness, id), start);
    // A lower threshold takes the other handle with it, and its value stays.
    edit(&mut harness, id, &[(BAND[0].threshold, -55.0)]);
    let [down, up] =
        ["Low threshold handle", "Low up threshold handle"].map(|name| center(&harness, name));
    assert!((down.y - up.y).abs() < 1.0, "{down:?} {up:?}");
    assert!(up.x - down.x >= 13.0, "the handles cover each other");
    assert_eq!(value(&harness, id, BAND[0].up_threshold), -40.0);
}

#[test]
fn a_crossover_follows_its_line_in_its_range() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let octave = control(&harness, BANDS_PICTURE).width() / 1_000.0_f32.log2();
    for (name, index, limits) in [
        ("Low split line", LOW_SPLIT, (60.0, 1_000.0)),
        ("High split line", HIGH_SPLIT, (1_000.0, 12_000.0)),
    ] {
        let steps = depth(&harness);
        // A line is free under the handles.
        let line = control(&harness, name);
        let from = Pos2::new(line.center().x, line.top() + 6.0);
        drag(&mut harness, from, from + Vec2::new(octave, 0.0));
        near(value(&harness, id, index), 2.0 * start[index], 0.03);
        assert_eq!(depth(&harness), steps + 1);
        for (to, wanted) in [(-600.0, limits.0), (600.0, limits.1)] {
            let from = Pos2::new(center(&harness, name).x, line.top() + 6.0);
            drag(&mut harness, from, from + Vec2::new(to, 0.0));
            assert_eq!(value(&harness, id, index), wanted);
        }
        let at = Pos2::new(center(&harness, name).x, line.top() + 6.0);
        super::space::double_click(&mut harness, at);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, index), start[index]);
    }
    assert_eq!(values(&harness, id), start);
}

/// The wheel turns the ratio of a handle and the gain of a band.
#[test]
fn the_wheel_changes_a_ratio_or_the_gain() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let at = center(&harness, "High up threshold handle");
    wheel(&mut harness, at);
    let ratio = value(&harness, id, BAND[2].up_ratio);
    assert!((1.1..1.3).contains(&ratio), "{ratio}");
    let at = center(&harness, "Low threshold handle");
    wheel(&mut harness, at);
    let ratio = value(&harness, id, BAND[0].ratio);
    assert!(ratio > 3.3 && ratio < 3.8, "{ratio}");
    let at = place(&harness, 700.0);
    wheel(&mut harness, at);
    near(value(&harness, id, BAND[1].gain), 0.5, 0.01);
    let changed = [BAND[2].up_ratio, BAND[0].ratio, BAND[1].gain];
    for (index, now) in values(&harness, id).into_iter().enumerate() {
        assert_eq!(now != start[index], changed.contains(&index), "{index}");
    }
}

/// A click in a band or on its button shows its knobs, and they edit its values.
#[test]
fn a_band_is_selected_in_the_picture_or_with_its_button() {
    let (mut harness, id) = standard();
    for band in [2, 0, 1] {
        let at = place(&harness, [60.0, 700.0, 8_000.0][band]);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
        hover(&mut harness, at);
        press_key(&mut harness, Key::PageUp, Modifiers::NONE);
        assert_eq!(value(&harness, id, BAND[band].gain), 1.0, "{band}");
    }
    for (band, name) in multiband::BAND_NAMES.into_iter().enumerate() {
        click(&mut harness, name);
        let at = center(&harness, name);
        hover(&mut harness, at);
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(value(&harness, id, BAND[band].threshold), -25.0, "{band}");
    }
}

#[test]
fn the_keys_change_the_band_only_while_the_pointer_is_on_the_panel() {
    let (mut harness, id) = standard();
    let at = place(&harness, 60.0);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowUp, Modifiers::SHIFT);
    press_key(&mut harness, Key::PageDown, Modifiers::NONE);
    press_key(&mut harness, Key::PageUp, Modifiers::SHIFT);
    near(value(&harness, id, BAND[1].threshold), -22.9, 1e-3);
    near(value(&harness, id, BAND[1].gain), -0.9, 1e-3);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(controller(&harness).band_solo(), Some((id, 1)));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert_eq!(controller(&harness).band_solo(), None);
    let before = values(&harness, id);
    hover(&mut harness, Pos2::new(600.0, 200.0));
    press_key(&mut harness, Key::PageUp, Modifiers::NONE);
    assert_eq!(values(&harness, id), before);
}

/// The solo is no edit. The status bar shows it with the name of the band and can end it.
#[test]
fn solo_is_a_switch_that_the_status_bar_can_end() {
    let (mut harness, id) = standard();
    let (before, steps) = (values(&harness, id), depth(&harness));
    click(&mut harness, "High");
    click(&mut harness, "Solo");
    assert_eq!(controller(&harness).band_solo(), Some((id, 2)));
    let status = format!(
        "Solo: band High of {}",
        controller(&harness).device_label(id)
    );
    let at = rects_of(&harness, &status)[0].center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).band_solo(), None);
    assert!(rects_of(&harness, &status).is_empty());
    assert_eq!((values(&harness, id), depth(&harness)), (before, steps));
    // The menu of a band has it too.
    let at = place(&harness, 60.0);
    menu(&mut harness, at, "Solo");
    assert!(controller(&harness).band_solo().is_some());
    // A bypassed device has nothing to hear.
    controller_mut(&mut harness)
        .set_device_bypass(id, true)
        .unwrap();
    wait_for(&mut harness, "the end", |h| {
        controller(h).band_solo().is_none()
    });
    click(&mut harness, "Solo");
    assert_eq!(controller(&harness).band_solo(), None);
}

#[test]
fn the_menu_copies_or_resets_a_band_in_one_undo_step() {
    let (mut harness, id) = standard();
    let start = values(&harness, id);
    let changes: Vec<(usize, f32)> = BAND[0]
        .all()
        .into_iter()
        .zip([-33.0, 5.0, 2.0, 0.5, 2.0, -45.0, 3.0])
        .collect();
    edit(&mut harness, id, &changes);
    let steps = depth(&harness);
    let at = place(&harness, 60.0);
    menu(&mut harness, at, "Copy this band to all bands");
    let now = values(&harness, id);
    for band in BAND {
        let copied = band.all().map(|index| now[index]);
        assert_eq!(copied, [-33.0, 5.0, 2.0, 0.5, 2.0, -45.0, 3.0]);
    }
    assert_eq!(depth(&harness), steps + 1);
    for (n, hz) in [60.0, 700.0, 8_000.0].into_iter().enumerate() {
        let at = place(&harness, hz);
        menu(&mut harness, at, "Reset band");
        assert_eq!(depth(&harness), steps + 2 + n);
    }
    assert_eq!(values(&harness, id), start);
}

/// Give points in which the bands have a level and a gain change.
fn sound(seconds: f32, bands: [(f32, f32); BANDS]) -> Vec<TracePoint> {
    let bands = bands.map(|(level, change)| BandLevel { level, change });
    let point = TracePoint {
        seconds: 0.005,
        level: -6.0,
        bands,
        ..TracePoint::SILENCE
    };
    vec![point; (seconds / 0.005) as usize]
}

/// Give the narrow bars of a color in the picture, from left to right.
fn bars(harness: &Window, color: egui::Color32) -> Vec<Rect> {
    let area = control(harness, BANDS_PICTURE);
    let mut found: Vec<Rect> = (harness.output().shapes.iter())
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) if shape.fill == color && shape.rect.width() < 5.0 => {
                Some(shape.rect)
            }
            _ => None,
        })
        .filter(|rect| area.contains(rect.center()))
        .collect();
    found.sort_by(|a, b| a.left().total_cmp(&b.left()));
    found
}

/// The engine sends the levels only for a visible picture. The bars show the
/// level of each band and the way to the level after the gain change.
#[test]
fn the_picture_shows_the_level_and_the_gain_change_of_each_band() {
    let (mut harness, id) = standard();
    assert!(controller(&harness).is_tracing(&[id]));
    let levels = [(-12.0, -8.0), (-50.0, 9.0), (-60.0, 0.0)];
    controller_mut(&mut harness).report_trace(id, &sound(2.0, levels));
    frames(&mut harness, 1);
    let area = control(&harness, BANDS_PICTURE);
    let y = |db: f32| area.top() - db * area.height() / 90.0;
    let palette = Palette::of_ctx(&harness.ctx);
    let accent = harness.ctx.global_style().visuals.selection.stroke.color;
    let level = bars(&harness, accent);
    assert_eq!(level.len(), 3, "{level:?}");
    for (bar, (db, _)) in level.iter().zip(levels) {
        assert!((bar.top() - y(db)).abs() < 1.0, "{bar:?} at {db} dB");
        assert!((bar.bottom() - area.bottom()).abs() < 1.0);
    }
    let down = bars(&harness, palette.warning)[0];
    assert!((down.top() - y(-12.0)).abs() < 1.0 && (down.bottom() - y(-20.0)).abs() < 1.0);
    let up = bars(&harness, palette.ok)[0];
    assert!((up.top() - y(-41.0)).abs() < 1.0 && (up.bottom() - y(-50.0)).abs() < 1.0);
    let has_text = |h: &Window, wanted: &str| {
        let mut shapes = h.output().shapes.iter();
        shapes.any(|clipped| {
            matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.text() == wanted)
        })
    };
    for text in ["-8.0", "+9.0", "+0.0"] {
        assert!(has_text(&harness, text), "no {text}");
    }
    // The history has the change of the selected band from the middle: 9 dB up.
    click(&mut harness, "Mid");
    let history = control(&harness, HISTORY);
    let mut shapes = harness.output().shapes.iter();
    let height = shapes.find_map(|clipped| match &clipped.shape {
        egui::Shape::Path(path)
            if path.points.len() > 20
                && path.stroke.width == 2.0
                && history.contains(path.points[path.points.len() - 1]) =>
        {
            Some(path.points[path.points.len() - 2].y - history.top())
        }
        _ => None,
    });
    // The row of the times is under the scale.
    let middle = height.unwrap() / (history.height() * 36.0 / 90.0);
    assert!(middle > 0.8 && middle < 1.0, "{middle}");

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
        rects_of(h, BANDS_PICTURE).len() == 2
    });
    frames(&mut harness, 3);
    let areas = rects_of(&harness, BANDS_PICTURE);
    let wider = |a: &&Rect, b: &&Rect| a.width().total_cmp(&b.width());
    let large = *areas.iter().max_by(wider).unwrap();
    assert!(large.width() > 500.0 && large.height() > 250.0, "{large:?}");
    let handles = rects_of(&harness, "Low threshold handle");
    let from = handles.iter().find(|r| large.contains(r.center()));
    let from = from.unwrap().center();
    drag(
        &mut harness,
        from,
        from + Vec2::new(0.0, 10.0 * large.height() / 90.0),
    );
    near(value(&harness, id, BAND[0].threshold), -34.0, 0.02);
    let below = |label: &str| {
        let rects = rects_of(&harness, label);
        let mut found = (rects.iter())
            .filter(|r| r.top() >= large.bottom() && r.bottom() < large.bottom() + 90.0);
        *found.next().unwrap_or_else(|| panic!("no {label}"))
    };
    assert_eq!(below("Threshold").top(), below("Output").top());
    assert!(controller(&harness).is_tracing(&[id]));
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(rects_of(&harness, BANDS_PICTURE).is_empty());
}

/// No control moves while the values, the levels and the band change.
#[test]
fn the_controls_keep_their_places() {
    let (mut harness, id) = standard();
    let labels = [
        BANDS_PICTURE,
        HISTORY,
        "Low",
        "High",
        "Solo",
        "Large",
        "Threshold",
        "Up ratio",
        "Gain",
        "Low split",
        "Attack all",
        "Output",
    ];
    let places = |h: &Window| labels.map(|label| control(h, label));
    let before = places(&harness);
    let changes = [
        (BAND[2].threshold, -60.0),
        (BAND[2].up_ratio, 20.0),
        (BAND[2].release, 10.0),
        (HIGH_SPLIT, 12_000.0),
        (UP_FLOOR, -30.0),
        (AMOUNT, 0.0),
        (OUTPUT, -24.0),
    ];
    edit(&mut harness, id, &changes);
    let levels = [(3.0, -40.0), (-12.0, 12.3), (-89.0, 0.0)];
    controller_mut(&mut harness).report_trace(id, &sound(1.0, levels));
    click(&mut harness, "High");
    click(&mut harness, "Solo");
    assert_eq!(places(&harness), before);
}

/// The panel works on an audio track, fits into the device area of a small
/// window, also with large text, and paints in each theme.
#[test]
fn the_panel_fits_a_small_window_in_each_theme() {
    let looks = [
        (1.0, Theme::Dark),
        (1.0, Theme::HighContrast),
        (1.25, Theme::Light),
        (1.25, Theme::HighContrast),
    ];
    for (zoom, theme) in looks {
        let size = Vec2::new(1100.0, 700.0);
        let kind = DeviceKind::Multiband;
        let (mut harness, id) = device_window(kind, BANDS_PICTURE, size, NewTrack::Audio, |s| {
            s.zoom = zoom;
            s.theme = theme;
        });
        // The narrowest outer bands.
        edit(
            &mut harness,
            id,
            &[(LOW_SPLIT, 60.0), (HIGH_SPLIT, 12_000.0)],
        );
        let panel = panel(&harness);
        let labels = [
            BANDS_PICTURE,
            HISTORY,
            "Low",
            "Solo",
            "Large",
            "Threshold",
            "Gain",
            "Low split",
            "Amount",
            "Output",
        ];
        for label in labels.into_iter().chain(HANDLES) {
            let rect = control(&harness, label);
            assert!(
                panel.contains_rect(rect),
                "{zoom} {label}: {rect:?} in {panel:?}"
            );
        }
        assert!(control(&harness, BANDS_PICTURE).height() >= 79.0);
        assert!(control(&harness, "Solo").right() < control(&harness, "Large").left());
    }
}

/// The time of the panel with a full history. It is ignored: the time depends on the computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_multiband_panel() {
    let (mut harness, id) = standard();
    let levels = [(-12.0, -8.0), (-50.0, 9.0), (-60.0, 0.0)];
    controller_mut(&mut harness).report_trace(id, &sound(6.0, levels));
    let with = mean_ui_ms(&mut harness);
    controller_mut(&mut harness).remove_device(id).unwrap();
    let without = mean_ui_ms(&mut harness);
    println!("panel: {:.2} ms of {with:.2} ms", with - without);
    assert!(with - without < 1.0);
}
