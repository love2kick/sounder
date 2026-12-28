use super::*;

#[test]
fn step_chord_waits_for_all_keys_up() {
    let mut state = ClipEditorUi::default();
    let on = |pitch| MidiEvent::NoteOn {
        pitch,
        velocity: 90,
    };
    let off = MidiEvent::note_off;
    hold_step_notes(&mut state, &[on(60), on(64)]);
    hold_step_notes(&mut state, &[off(60)]);
    assert_eq!(state.step_held, [64], "one key is still down");
    hold_step_notes(&mut state, &[on(67), off(64), off(67)]);
    assert!(state.step_held.is_empty());
    assert_eq!(state.step_chord, [(60, 90), (64, 90), (67, 90)]);
}

#[test]
fn step_keys_add_rests_and_go_back() {
    let clip = ClipRef::Slot(TrackId(1), 0);
    let midi = MidiClip::new(
        vec![
            Note::new(0.0, 240.0, 60, 100),
            Note::new(240.0, 240.0, 62, 100),
        ],
        3_840.0,
        true,
    );
    let mut state = ClipEditorUi::default();
    let mut actions = Vec::new();
    state.insert = 480.0;
    let rest = StepKeys {
        rest: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, &midi, 240.0, rest, &mut actions);
    assert_eq!(state.insert, 720.0, "a rest");
    let left = StepKeys {
        left: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, &midi, 240.0, left, &mut actions);
    assert_eq!(state.insert, 480.0, "back without a removal");
    assert!(actions.is_empty());
    let back = StepKeys {
        back: true,
        ..StepKeys::default()
    };
    step_keys(&mut state, clip, &midi, 240.0, back, &mut actions);
    assert_eq!(state.insert, 240.0);
    let [Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))] = actions.as_slice() else {
        panic!("one note edit");
    };
    assert_eq!(notes.len(), 1, "the note of the last step goes away");
}
