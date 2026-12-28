use super::*;

use sounder_model::MidiClip;

use crate::gui::actions::MidiClipAction;
use crate::gui::clip_editor::test_access::open_clip;

#[test]
fn step_chord_waits_for_all_keys_up() {
    let mut steps = StepInput::default();
    let on = |pitch| MidiEvent::NoteOn {
        pitch,
        velocity: 90,
    };
    let off = MidiEvent::note_off;
    steps.hold(&[on(60), on(64)]);
    steps.hold(&[off(60)]);
    assert_eq!(steps.held, [64], "one key is still down");
    steps.hold(&[on(67), off(64), off(67)]);
    assert!(steps.held.is_empty());
    assert_eq!(steps.chord, [(60, 90), (64, 90), (67, 90)]);
}

#[test]
fn step_keys_add_rests_and_go_back() {
    let midi = MidiClip::new(
        vec![
            Note::new(0.0, 240.0, 60, 100),
            Note::new(240.0, 240.0, 62, 100),
        ],
        3_840.0,
        true,
    );
    let clip = open_clip(&midi);
    let mut state = ClipEditorUi::default();
    let mut actions = Vec::new();
    state.insert = 480.0;
    let rest = StepKeys {
        rest: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, rest, &mut actions);
    assert_eq!(state.insert, 720.0, "a rest");
    let left = StepKeys {
        left: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, left, &mut actions);
    assert_eq!(state.insert, 480.0, "back without a removal");
    assert!(actions.is_empty());
    let back = StepKeys {
        back: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, back, &mut actions);
    assert_eq!(state.insert, 240.0);
    let [Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))] = actions.as_slice() else {
        panic!("one note edit");
    };
    assert_eq!(notes.len(), 1, "the note of the last step goes away");
}
