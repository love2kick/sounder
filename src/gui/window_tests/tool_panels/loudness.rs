//! The loudness meter: the values, the history, the target and the new start.

use sounder_dsp::effects::tools::{HISTORY, PEAK_LIMIT, START_WITH_SONG, TARGET};

use super::*;

const PICTURE: &str = "Loudness picture";

fn loud(steps: u32, lufs: f32) -> Loudness {
    Loudness {
        momentary: lufs + 1.0,
        short_term: lufs,
        integrated: lufs,
        range: 5.5,
        true_peak: -0.5,
        steps,
    }
}

#[test]
fn the_values_the_history_and_a_new_start() {
    let (mut harness, id) = open(DeviceKind::Loudness);
    report_loudness(&mut harness, id, loud(40, -12.0));
    let shown = is_painted;
    for text in [
        "-12.0 LUFS",
        "+2.0 LU",
        "-11.0 LUFS",
        "5.5 LU",
        "-0.5 dBTP",
        "0:04",
    ] {
        assert!(shown(&harness, text), "{text}");
    }
    let count = |h: &Window| {
        let history = controller(h).loudness_history(id);
        history.map_or(0, |history| history.points(None).0.len())
    };
    assert_eq!(count(&harness), 40);
    let steps = depth(&harness);
    click(&mut harness, "Reset");
    assert_eq!(count(&harness), 0);
    assert!(!shown(&harness, "-12.0 LUFS"));
    // A new start is no change of the project.
    assert_eq!(depth(&harness), steps);
    report_loudness(&mut harness, id, loud(3, -20.0));
    assert_eq!(count(&harness), 3);
    let at = center(&harness, PICTURE);
    hover(&mut harness, at);
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert_eq!(count(&harness), 0);
}

#[test]
fn the_target_moves_with_its_handle_the_buttons_and_the_wheel() {
    let (mut harness, id) = open(DeviceKind::Loudness);
    let steps = depth(&harness);
    let by = Vec2::new(0.0, 15.0);
    drag_by(&mut harness, "Target handle", by, Modifiers::NONE);
    let target = value(&harness, id, TARGET);
    assert!(target < -16.0 && target > -29.0, "{target}");
    assert_eq!(depth(&harness), steps + 1);
    click(&mut harness, "-23");
    assert_eq!(value(&harness, id, TARGET), -23.0);
    let at = center(&harness, PICTURE);
    wheel(&mut harness, at);
    assert!(value(&harness, id, TARGET) > -23.0);
    menu(
        &mut harness,
        at,
        "Target -16 LUFS: podcasts and some streaming services",
    );
    assert_eq!(value(&harness, id, TARGET), -16.0);
    hover(&mut harness, at);
    for (key, index, wanted) in [
        (Key::ArrowUp, TARGET, -15.0),
        (Key::PageDown, PEAK_LIMIT, -1.5),
        (Key::ArrowRight, HISTORY, 1.0),
    ] {
        harness.key_press(key);
        frames(&mut harness, 2);
        assert_eq!(value(&harness, id, index), wanted);
    }
    click(&mut harness, "Start with song");
    assert_eq!(value(&harness, id, START_WITH_SONG), 1.0);
}
