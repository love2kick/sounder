use eframe::egui::Modifiers;
use sounder_core::midi::Scale;

use super::*;

fn key(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// Press and release `keys` one after the other and give the pitches.
fn play(keyboard: &mut ComputerKeyboard, keys: &[Key]) -> Vec<u8> {
    let events: Vec<Event> = keys
        .iter()
        .flat_map(|k| [key(*k, true), key(*k, false)])
        .collect();
    let notes = keyboard.handle(&events).into_iter();
    notes
        .filter_map(|note| match note {
            KeyNote::On(pitch, _) => Some(pitch),
            KeyNote::Off(_) => None,
        })
        .collect()
}

fn in_scale(root: u8, scale: Scale) -> ComputerKeyboard {
    ComputerKeyboard {
        scale: Some(ProjectScale { root, scale }),
        ..ComputerKeyboard::default()
    }
}

/// B-4: A to L play A minor from A, and Q to P the same one octave higher.
#[test]
fn the_keys_play_the_notes_of_the_scale() {
    let mut keyboard = in_scale(9, Scale::Minor);
    let row = play(&mut keyboard, &SCALE_ROW);
    let names: Vec<&str> = row
        .iter()
        .map(|p| sounder_core::midi::NOTE_NAMES[usize::from(p % 12)])
        .collect();
    assert_eq!(names, ["A", "B", "C", "D", "E", "F", "G", "A", "B"]);
    assert_eq!(row[0], 57);
    assert_eq!(keyboard.lowest_note(), 57);
    let upper = play(&mut keyboard, &UPPER_SCALE_ROW);
    let higher: Vec<u8> = row.iter().map(|p| p + 12).collect();
    assert_eq!((&upper[..9], upper[9]), (&higher[..], 84));

    // A scale of five notes has the same rule.
    let mut keyboard = in_scale(0, Scale::MajorPentatonic);
    let row = play(&mut keyboard, &SCALE_ROW);
    assert_eq!(row, [48, 50, 52, 55, 57, 60, 62, 64, 67]);
    assert_eq!(play(&mut keyboard, &[Key::Q, Key::X, Key::A]), [60, 60]);
}

/// The strip of the device panel has room for all keys in each scale.
#[test]
fn the_octaves_hold_all_keys() {
    assert_eq!(ComputerKeyboard::default().octaves(), 2);
    for scale in Scale::ALL {
        for root in 0..12 {
            let mut keyboard = in_scale(root, scale);
            let end = 48 + keyboard.octaves() * 12;
            let keys = [SCALE_ROW.as_slice(), &UPPER_SCALE_ROW].concat();
            let top = play(&mut keyboard, &keys).into_iter().max().unwrap();
            assert!(
                (end - 12..end).contains(&i32::from(top)),
                "{scale:?} {root}"
            );
        }
    }
}

/// Only the notes of the MIDI range play.
#[test]
fn the_highest_octave_plays_no_wrong_note() {
    let mut keyboard = in_scale(11, Scale::Major);
    play(&mut keyboard, &[Key::X; 10]);
    assert_eq!(
        play(&mut keyboard, &[Key::A, Key::L, Key::Q, Key::P]),
        [119]
    );
    assert!(keyboard.held_notes().is_empty());
}

/// B-4: a key that is down ends its own note after each change.
#[test]
fn a_held_key_ends_its_own_note_after_a_change() {
    let minor = ProjectScale {
        root: 9,
        scale: Scale::Minor,
    };
    for (before, after) in [(None, Some(minor)), (Some(minor), None)] {
        let mut keyboard = ComputerKeyboard {
            scale: before,
            ..ComputerKeyboard::default()
        };
        let on = keyboard.handle(&[key(Key::S, true)]);
        let [KeyNote::On(pitch, _)] = on[..] else {
            panic!("{on:?}");
        };
        keyboard.scale = after;
        keyboard.handle(&[key(Key::X, true)]);
        let off = keyboard.handle(&[key(Key::S, false)]);
        assert_eq!(off, [KeyNote::Off(pitch)]);
    }
}

/// K and Q have the same note in a scale of seven notes.
#[test]
fn two_keys_with_one_note_end_it_one_time() {
    let mut keyboard = in_scale(0, Scale::Major);
    let notes = keyboard.handle(&[key(Key::K, true), key(Key::Q, true)]);
    let on = KeyNote::On(60, 100);
    assert_eq!(notes, [on, KeyNote::Off(60), on]);
    assert_eq!(keyboard.handle(&[key(Key::K, false)]), []);
    assert_eq!(keyboard.handle(&[key(Key::Q, false)]), [KeyNote::Off(60)]);
    keyboard.handle(&[key(Key::K, true), key(Key::Q, true)]);
    assert_eq!(keyboard.release_all(), [KeyNote::Off(60)]);
}

/// R is a note only in a scale: the Session records with it else.
#[test]
fn the_keyboard_tells_which_keys_are_notes() {
    let mut keyboard = ComputerKeyboard::default();
    assert!(keyboard.plays(Key::W) && !keyboard.plays(Key::R));
    keyboard.scale = in_scale(0, Scale::Major).scale;
    assert!(keyboard.plays(Key::W) && keyboard.plays(Key::R));
    keyboard.enabled = false;
    assert!(!keyboard.plays(Key::R));
}

#[test]
fn keys_play_notes_from_c3() {
    let mut keyboard = ComputerKeyboard::default();
    let notes = keyboard.handle(&[key(Key::A, true), key(Key::W, true), key(Key::K, true)]);
    assert_eq!(
        notes,
        [
            KeyNote::On(48, 100),
            KeyNote::On(49, 100),
            KeyNote::On(60, 100)
        ]
    );
    assert_eq!(keyboard.handle(&[key(Key::A, false)]), [KeyNote::Off(48)]);
}

#[test]
fn octave_change_keeps_note_off_of_held_key() {
    let mut keyboard = ComputerKeyboard::default();
    keyboard.handle(&[key(Key::A, true)]);
    keyboard.handle(&[key(Key::X, true)]);
    assert_eq!(keyboard.octave(), 4);
    assert_eq!(keyboard.handle(&[key(Key::A, false)]), [KeyNote::Off(48)]);
    assert_eq!(
        keyboard.handle(&[key(Key::A, true)]),
        [KeyNote::On(60, 100)]
    );
}

#[test]
fn repeats_and_shortcuts_do_not_play() {
    let mut keyboard = ComputerKeyboard::default();
    let repeat = Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: Modifiers::NONE,
    };
    let ctrl = Event::Key {
        key: Key::S,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    };
    assert!(keyboard.handle(&[repeat, ctrl]).is_empty());
}

#[test]
fn velocity_and_octave_have_limits() {
    let mut keyboard = ComputerKeyboard::default();
    for _ in 0..20 {
        keyboard.handle(&[key(Key::V, true), key(Key::Z, true)]);
    }
    assert_eq!(keyboard.velocity(), 127);
    assert_eq!(keyboard.octave(), -1);
    assert_eq!(keyboard.handle(&[key(Key::A, true)]), [KeyNote::On(0, 127)]);
}

#[test]
fn release_all_ends_held_notes() {
    let mut keyboard = ComputerKeyboard::default();
    keyboard.handle(&[key(Key::A, true), key(Key::D, true)]);
    let mut notes = keyboard.release_all();
    notes.sort_by_key(|n| match n {
        KeyNote::On(p, _) | KeyNote::Off(p) => *p,
    });
    assert_eq!(notes, [KeyNote::Off(48), KeyNote::Off(52)]);
    assert!(keyboard.release_all().is_empty());
}
