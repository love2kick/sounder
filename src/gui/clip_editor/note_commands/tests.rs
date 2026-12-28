use super::*;
use sounder_engine::TrackId;

use crate::gui::clip_editor::test_access::note;

#[test]
fn replace_notes_swaps_selected_notes() {
    let all = [note(0.0, 10.0, 60), note(10.0, 10.0, 62)];
    let result = replace_notes(&all, &all[1..], &[note(20.0, 10.0, 64)]);
    assert_eq!(result, [note(0.0, 10.0, 60), note(20.0, 10.0, 64)]);
}

#[test]
fn paste_after_the_clip_end_makes_no_edit() {
    // D39: an empty paste made an undo step that changed nothing.
    let midi = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 10.0, 62)],
        insert: 2_000.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    assert!(actions.is_empty(), "{actions:?}");
    state.selection = vec![note(900.0, 50.0, 60)];
    duplicate_selection(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        TimeSignature::default(),
        &mut actions,
    );
    assert!(actions.is_empty(), "{actions:?}");
}

#[test]
fn a_pasted_note_over_the_end_is_selected_as_stored() {
    // D42: the selection kept the long note, the clip stored a short one.
    let midi = MidiClip::new(Vec::new(), 1_000.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 200.0, 62)],
        insert: 900.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    let Some(Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))) = actions.pop() else {
        panic!("no paste");
    };
    let stored = midi.with_notes(notes);
    assert_eq!(stored.notes(), state.selection);
    // Delete finds the note.
    delete_selection(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &stored,
        &mut actions,
    );
    let Some(Action::MidiClip(MidiClipAction::SetNotes(_, notes, _))) = actions.pop() else {
        panic!("no delete");
    };
    assert!(notes.is_empty());
}

#[test]
fn paste_moves_the_insert_position() {
    // D42: a second paste put the notes on top of the first ones.
    let midi = MidiClip::new(Vec::new(), 3_840.0, true);
    let mut state = ClipEditorUi {
        clipboard: vec![note(0.0, 240.0, 60), note(480.0, 240.0, 62)],
        insert: 960.0,
        ..Default::default()
    };
    let mut actions = Vec::new();
    paste(
        &mut state,
        ClipRef::Slot(TrackId(1), 0),
        &midi,
        &mut actions,
    );
    assert_eq!(state.insert, 960.0 + 720.0);
}
