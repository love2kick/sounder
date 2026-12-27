//! The spectrum analyzer: the views, the pointer, the hold, the freeze, the kept curve and the
//! choice of the device that has the samples.

use sounder_dsp::effects::tools::{AVERAGE, HOLD, RANGE, TILT, VIEW};
use sounder_engine::ChannelTarget;

use super::super::filter_panel::lines;
use super::*;
use crate::controller::DeviceChoice;

const CURVE: &str = "Spectrum picture";
const LINES: &str = "Spectrogram picture";

fn add(h: &mut Window, near: DeviceId, kind: DeviceKind) -> DeviceId {
    let project = controller(h).project();
    let channel = project.device_channel(near).unwrap();
    let choice = DeviceChoice::Builtin(kind);
    let id = controller_mut(h).insert_device(channel, None, &choice);
    frames(h, 4);
    id.unwrap()
}

/// The place of a frequency on a picture.
fn place(h: &Window, name: &str, hz: f32) -> Pos2 {
    let area = control(h, name);
    let part = (hz / 20.0).ln() / 1_000.0_f32.ln();
    Pos2::new(area.left() + area.width() * part, area.center().y)
}

/// The texts of the window that start with `start`.
fn starts(h: &Window, start: &str) -> Vec<String> {
    let window = Rect::from_min_size(Pos2::ZERO, super::super::SIZE);
    let texts = texts_in(h, window).into_iter().map(|(text, _)| text);
    texts.filter(|text| text.starts_with(start)).collect()
}

#[test]
fn the_curve_the_pointer_and_the_strongest_frequency_show_the_sound() {
    let (mut harness, id) = open(DeviceKind::Spectrum);
    assert_eq!(controller(&harness).scope(), Some(id));
    play_sound(&mut harness, &sine(1_500.0, [0.5; 2], 48_000));
    let area = control(&harness, CURVE);
    let curve = lines(&harness, area).remove(0).1;
    let top = curve.iter().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    let at = place(&harness, CURVE, 1_500.0);
    assert!((top.x - at.x).abs() < 3.0, "{top:?} {at:?}");
    // -6 dB in a range of 90 dB.
    let wanted = area.top() + area.height() * 6.0 / 90.0;
    assert!((top.y - wanted).abs() < 2.0, "{top:?} {wanted}");
    let strongest = starts(&harness, "1.50 kHz");
    assert_eq!(strongest.len(), 1, "{strongest:?}");
    assert!(strongest[0].starts_with("1.50 kHz  F#6 +23 ct  -6."));
    // The text at the pointer has the frequency of its place.
    let at = place(&harness, CURVE, 440.0);
    hover(&mut harness, at);
    let shown = [starts(&harness, "43"), starts(&harness, "44")].concat();
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        shown[0].contains(" A4 ") && shown[0].ends_with(" dB"),
        "{shown:?}"
    );
}

/// The three views. The spectrogram has the frequencies at the places of the curve.
#[test]
fn the_views_show_the_curve_the_spectrogram_or_both() {
    let (mut harness, id) = open(DeviceKind::Spectrum);
    assert!(rects_of(&harness, LINES).is_empty());
    edit(&mut harness, id, &[(VIEW, 2.0)]);
    let (curve, picture) = (control(&harness, CURVE), control(&harness, LINES));
    assert_eq!(curve.x_range(), picture.x_range());
    assert!(picture.top() >= curve.bottom());
    play_sound(&mut harness, &sine(1_000.0, [0.5; 2], 48_000 * 10));
    // The level under the pointer is the one of its time.
    let at = place(&harness, LINES, 1_000.0);
    hover(&mut harness, at);
    let shown = [starts(&harness, "1.0"), starts(&harness, "99")].concat();
    assert!(shown.iter().any(|text| text.contains("dB")), "{shown:?}");
    edit(&mut harness, id, &[(VIEW, 1.0)]);
    assert!(rects_of(&harness, CURVE).is_empty());
    assert!(control(&harness, LINES).height() > picture.height() * 1.8);
}

#[test]
fn freeze_hold_and_the_kept_curve_work() {
    let (mut harness, id) = open(DeviceKind::Spectrum);
    play_sound(&mut harness, &sine(1_000.0, [0.5; 2], 48_000));
    let steps = depth(&harness);
    click(&mut harness, "Freeze");
    let count = |h: &Window| controller(h).analyzer(id).unwrap().line_count();
    let before = count(&harness);
    play_sound(&mut harness, &sine(100.0, [0.5; 2], 48_000));
    assert_eq!(count(&harness), before);
    assert!(is_painted(&harness, "Frozen"));
    let at = center(&harness, CURVE);
    hover(&mut harness, at);
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert!(!is_painted(&harness, "Frozen"));
    menu(&mut harness, at, "Keep this curve");
    assert!(controller(&harness).kept_curve().is_some());
    assert_eq!(starts(&harness, "Kept: ").len(), 1);
    // The picture is no part of the project.
    assert_eq!(depth(&harness), steps);
    let area = control(&harness, CURVE);
    let count = lines(&harness, area).len();
    click(&mut harness, "Hold");
    assert_eq!(value(&harness, id, HOLD), 1.0);
    hover(&mut harness, Pos2::new(5.0, 5.0));
    assert_eq!(lines(&harness, area).len(), count + 1);
    play_sound(&mut harness, &vec![[0.0; 2]; 144_000]);
    let held = |h: &Window| {
        let analyzer = controller(h).analyzer(id).unwrap();
        analyzer.held()[0].level_at(1_000.0, 1.05)
    };
    assert!(held(&harness) > -7.0);
    menu(&mut harness, at, "Clear hold");
    assert!(held(&harness) < -90.0);
    menu(&mut harness, at, "Forget the kept curve");
    assert!(controller(&harness).kept_curve().is_none());
}

#[test]
fn the_tilt_handle_the_wheel_and_the_keys_change_the_picture() {
    let (mut harness, id) = open(DeviceKind::Spectrum);
    let steps = depth(&harness);
    let up = Vec2::new(0.0, -20.0);
    drag_by(&mut harness, "Tilt handle", up, Modifiers::NONE);
    let tilt = value(&harness, id, TILT);
    assert!(tilt > 1.0 && tilt < 5.0, "{tilt}");
    assert_eq!(depth(&harness), steps + 1);
    let at = center(&harness, CURVE);
    wheel(&mut harness, at);
    assert!(value(&harness, id, RANGE) > 90.0);
    menu(&mut harness, at, "Reset spectrum");
    hover(&mut harness, at);
    for (key, index, wanted) in [
        (Key::ArrowRight, TILT, 0.5),
        (Key::ArrowDown, RANGE, 85.0),
        (Key::PageUp, AVERAGE, 1.0),
    ] {
        harness.key_press(key);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, index), wanted);
    }
}

/// The samples go to a visible analyzer. A click chooses between two of them.
#[test]
fn only_a_visible_analyzer_has_the_samples() {
    let (mut harness, id) = open(DeviceKind::Spectrum);
    let eq = add(&mut harness, id, DeviceKind::Eq);
    let scope = |h: &Window| controller(h).scope();
    assert_eq!(scope(&harness), Some(id));
    // The device is off: the EQ has the samples.
    controller_mut(&mut harness)
        .set_device_bypass(id, true)
        .unwrap();
    frames(&mut harness, 3);
    assert_eq!(scope(&harness), Some(eq));
    controller_mut(&mut harness)
        .set_device_bypass(id, false)
        .unwrap();
    controller_mut(&mut harness).remove_device(eq).unwrap();
    frames(&mut harness, 3);
    let tuner = add(&mut harness, id, DeviceKind::Tuner);
    let now = scope(&harness).unwrap();
    let (picture, other) = if now == id {
        ("Tuner picture", tuner)
    } else {
        (CURVE, id)
    };
    assert_eq!(starts(&harness, "Click to use this ").len(), 1);
    click(&mut harness, picture);
    assert_eq!(scope(&harness), Some(other));
    // Another channel: the panels are gone, and the engine sends nothing.
    harness
        .state_mut()
        .devices
        .select_device(ChannelTarget::Master, id);
    frames(&mut harness, 4);
    assert!(rects_of(&harness, CURVE).is_empty());
    assert_eq!(scope(&harness), None);
}
