//! The tuner: the note, the reference pitch and the mute.

use sounder_dsp::effects::tools::REFERENCE;
use sounder_engine::ChannelTarget;

use super::*;

const PICTURE: &str = "Tuner picture";

/// Play a note as the engine sends it.
fn play_note(h: &mut Window, hz: f32) {
    for block in sine(hz, [0.4; 2], 24_000).chunks(1_600) {
        controller_mut(h).report_scope(block);
    }
    frames(h, 2);
}

#[test]
fn the_note_is_large_and_has_its_cents() {
    let (mut harness, id) = open(DeviceKind::Tuner);
    assert_eq!(controller(&harness).scope(), Some(id));
    assert!(is_painted(&harness, "Play one note"));
    play_note(&mut harness, 110.0);
    let note = painted(&harness, "A2")[0];
    assert!(note.height() > 40.0, "{note:?}");
    assert!(is_painted(&harness, "in tune"));
    assert!(is_painted(&harness, "110.0 Hz"));
    // 82 Hz is 9 cents under E2.
    play_note(&mut harness, 82.0);
    assert!(is_painted(&harness, "E2"));
    assert!(is_painted(&harness, "too low"));
    assert!(is_painted(&harness, "-9 ct"));
    // A higher reference makes the same note lower.
    let steps = depth(&harness);
    click(&mut harness, "442");
    assert_eq!(value(&harness, id, REFERENCE), 442.0);
    assert_eq!(depth(&harness), steps + 1);
    assert!(is_painted(&harness, "-16 ct"));
}

#[test]
fn the_wheel_the_menu_and_the_keys_change_the_reference() {
    let (mut harness, id) = open(DeviceKind::Tuner);
    let at = center(&harness, PICTURE);
    wheel(&mut harness, at);
    assert!(value(&harness, id, REFERENCE) > 440.0);
    menu(&mut harness, at, "A4 = 432 Hz");
    assert_eq!(value(&harness, id, REFERENCE), 432.0);
    hover(&mut harness, at);
    harness.key_press(Key::ArrowUp);
    frames(&mut harness, 2);
    assert_eq!(value(&harness, id, REFERENCE), 433.0);
}

/// The mute is no part of the project, and it ends when the tuner is not visible.
#[test]
fn the_mute_ends_with_the_panel() {
    let (mut harness, id) = open(DeviceKind::Tuner);
    let steps = depth(&harness);
    let muted = |h: &Window| controller(h).side_listening();
    click(&mut harness, "Mute");
    assert_eq!(muted(&harness), Some(id));
    frames(&mut harness, 5);
    assert_eq!(muted(&harness), Some(id));
    let at = center(&harness, PICTURE);
    hover(&mut harness, at);
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert_eq!(muted(&harness), None);
    harness.key_press(Key::Enter);
    frames(&mut harness, 2);
    assert_eq!(muted(&harness), Some(id));
    harness
        .state_mut()
        .devices
        .select_device(ChannelTarget::Master, id);
    frames(&mut harness, 4);
    assert_eq!(muted(&harness), None);
    assert_eq!(depth(&harness), steps);
}
