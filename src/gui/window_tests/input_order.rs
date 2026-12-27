//! Window tests of the order in which the parts of the window get a key.

use super::*;
use crate::controller::LearnTarget;

/// A waiting key mapping and a mapped key come before the shortcuts and the piano.
#[test]
fn a_mapped_key_runs_no_shortcut_and_plays_no_note() {
    let (mut harness, tracks) = midi_window();
    harness.state_mut().keyboard.enabled = true;
    let info = harness.state().settings.saved().show_info;
    let muted = |h: &Harness<'static, SounderApp>, track| {
        let track = controller(h).project().track(track).unwrap();
        track.channel.mute
    };
    // F2 shows the info view, A plays a note.
    for (key, name, track) in [(Key::F2, "F2", tracks[0]), (Key::A, "A", tracks[1])] {
        let target = LearnTarget::Mute(ChannelTarget::Track(track));
        controller_mut(&mut harness).start_key_learn(target);
        for mutes in [false, true] {
            harness.input_mut().events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            frames(&mut harness, 2);
            assert_eq!(controller(&harness).mapped_key(target), Some(name));
            assert_eq!(muted(&harness, track), mutes, "{name}");
            assert!(harness.state().keyboard.held_notes().is_empty(), "{name}");
            assert_eq!(harness.state().settings.saved().show_info, info);
            harness.input_mut().events.push(Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            frames(&mut harness, 1);
        }
        controller_mut(&mut harness).forget_key(target);
    }
    // Without a mapping, the keys go to the shortcuts.
    press_key(&mut harness, Key::F2, Modifiers::NONE);
    assert_ne!(harness.state().settings.saved().show_info, info);
}

/// Escape ends the wait for a key and is never a mapped key.
#[test]
fn escape_ends_the_wait_for_a_key() {
    let (mut harness, _) = midi_window();
    controller_mut(&mut harness).start_key_learn(LearnTarget::SceneDown);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert_eq!(controller(&harness).key_learn_waiting(), None);
    assert!(controller(&harness).key_mappings().is_empty());
}
