//! The utility: the switches, the handles, the keys and the pictures.

use sounder_dsp::effects::utility::{
    BASS_FREQ, BASS_MONO, CHANNELS, DC_FILTER, GAIN, INVERT_LEFT, INVERT_RIGHT, PAN, WIDTH,
};
use sounder_dsp::{SoundParts, StereoParts, TracePoint, stereo_band_hz};

use super::super::filter_panel::report_point;
use super::*;

const BANDS: &str = "Correlation picture";

/// A point of the engine with the powers of both sides and the sound itself.
fn point(left: f32, right: f32) -> TracePoint {
    let mut parts = StereoParts::SILENCE;
    parts.total.add(left, right);
    parts.bands[5].add(left, right);
    parts.points.push(left, right);
    TracePoint {
        seconds: 1.0,
        level: 0.0,
        parts: SoundParts::Stereo(parts),
        ..TracePoint::SILENCE
    }
}

#[test]
fn each_switch_is_one_undo_step() {
    let (mut harness, id) = open(DeviceKind::Utility);
    for (name, index) in [
        ("Inv L", INVERT_LEFT),
        ("Inv R", INVERT_RIGHT),
        ("Bass mono", BASS_MONO),
        ("DC", DC_FILTER),
    ] {
        for wanted in [1.0, 0.0] {
            let steps = depth(&harness);
            click(&mut harness, name);
            assert_eq!(value(&harness, id, index), wanted, "{name}");
            assert_eq!(depth(&harness), steps + 1, "{name}");
        }
    }
}

#[test]
fn the_handles_move_the_width_the_pan_and_the_bass_frequency() {
    let (mut harness, id) = open(DeviceKind::Utility);
    let area = control(&harness, "Stereo picture");
    let steps = depth(&harness);
    // To the middle: mono.
    let from = center(&harness, "Width handle");
    let to_middle = Vec2::new(area.center().x - from.x, 0.0);
    drag_by(&mut harness, "Width handle", to_middle, Modifiers::NONE);
    assert!(value(&harness, id, WIDTH) < 0.03);
    assert_eq!(depth(&harness), steps + 1);
    let right = Vec2::new(500.0, 0.0);
    drag_by(&mut harness, "Pan handle", right, Modifiers::NONE);
    assert_eq!(value(&harness, id, PAN), 1.0);
    undo(&mut harness);
    assert_eq!(value(&harness, id, PAN), 0.0);
    // Shift moves in fine steps.
    let by = Vec2::new(20.0, 0.0);
    drag_by(&mut harness, "Pan handle", by, Modifiers::SHIFT);
    let fine = value(&harness, id, PAN);
    assert!(fine > 0.0 && fine < 0.1, "{fine}");
    drag_by(&mut harness, "Bass mono handle", by, Modifiers::NONE);
    assert!(value(&harness, id, BASS_FREQ) > 150.0);
}

#[test]
fn the_wheel_the_menu_and_the_keys_change_the_values() {
    let (mut harness, id) = open(DeviceKind::Utility);
    let at = center(&harness, BANDS);
    wheel(&mut harness, at);
    assert!(value(&harness, id, GAIN) > 0.5);
    menu(&mut harness, at, "Bass mono under 120 Hz");
    assert_eq!(value(&harness, id, BASS_MONO), 1.0);
    menu(&mut harness, at, "Hear in mono");
    assert_eq!(value(&harness, id, CHANNELS), 4.0);
    hover(&mut harness, at);
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, CHANNELS), 0.0);
    menu(&mut harness, at, "Reset utility");
    assert_eq!(
        values(&harness, id),
        defaults(device_params(DeviceKind::Utility))
    );
    hover(&mut harness, at);
    for (key, index, wanted) in [
        (Key::ArrowLeft, PAN, -0.05),
        (Key::ArrowUp, WIDTH, 1.05),
        (Key::PageDown, GAIN, -1.0),
    ] {
        harness.key_press(key);
        frames(&mut harness, 2);
        near(value(&harness, id, index), wanted, 1e-4);
    }
    // Away from the panel the keys do nothing.
    hover(&mut harness, Pos2::new(5.0, 5.0));
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, CHANNELS), 0.0);
}

/// The number and the bar of a band follow the sound. The engine sends it only while the panel is
/// visible.
#[test]
fn the_pictures_show_the_correlation() {
    let (mut harness, id) = open(DeviceKind::Utility);
    assert!(controller(&harness).is_tracing(&[id]));
    // It does not take the samples of the scope.
    assert_eq!(controller(&harness).scope(), None);
    let area = control(&harness, BANDS);
    let bar = |h: &Window| {
        let x = area.left() + area.width() * (stereo_band_hz(5) / 20.0).ln() / 1_000.0_f32.ln();
        let shapes = h.output().shapes.iter();
        let mut bars = shapes.filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(shape) => {
                let is_bar = shape.rect.width() < area.width() * 0.2
                    && shape.rect.x_range().contains(x)
                    && area.contains_rect(shape.rect);
                is_bar.then_some(shape.rect)
            }
            _ => None,
        });
        bars.next()
    };
    assert_eq!(bar(&harness), None);
    report_point(&mut harness, id, point(0.5, 0.5));
    assert!(is_painted(&harness, "+1.00"));
    let up = bar(&harness).unwrap();
    assert!(up.bottom() < area.center().y + 2.0 && up.height() > 20.0);
    report_point(&mut harness, id, point(0.5, -0.5));
    assert!(is_painted(&harness, "-1.00"));
    let down = bar(&harness).unwrap();
    assert!(down.top() > area.center().y - 2.0 && down.height() > 20.0);
}
