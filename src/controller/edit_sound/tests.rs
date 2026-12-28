//! Tests of the sound of an edit.

use sounder_engine::{InstrumentKind, TrackId};

use crate::controller::{Controller, InstrumentChoice, NewTrack, offline_controller};

/// Make a controller with a drum track.
fn drums() -> (Controller, TrackId) {
    let mut c = offline_controller();
    let kind = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let track = c.add_track(NewTrack::Midi(Some(kind)), None).unwrap();
    c.sent.clear();
    (c, track)
}

/// Give the notes that the controller sent, and forget them.
fn notes(c: &mut Controller) -> Vec<String> {
    let mut sent = std::mem::take(&mut c.sent);
    sent.retain(|s| s.starts_with("TrackNote") || s.starts_with("PadNote"));
    sent
}

/// Edit a step and a note, and give the number of the sent notes.
fn edit(c: &mut Controller, track: TrackId) -> usize {
    c.hear_step(track, 0, 100);
    c.hear_edited_note(track, 60, 100);
    c.hear_edited_note(track, 60, 0);
    notes(c).len()
}

#[test]
fn an_edit_sounds_only_while_the_transport_is_stopped() {
    let (mut c, track) = drums();
    assert_eq!(edit(&mut c, track), 4);
    c.set_playing_for_tests(true);
    assert_eq!(edit(&mut c, track), 0);
    c.preview_pad(track, 0, 100);
    c.preview_note(track, 60, 100);
    assert_eq!(notes(&mut c).len(), 2, "a pad and a key are no edits");
    c.set_playing_for_tests(false);
    assert_eq!(edit(&mut c, track), 4);
}

#[test]
fn a_count_in_and_a_play_that_waits_count_as_running() {
    let (mut c, track) = drums();
    c.record.count_in_beats = 3;
    assert_eq!(edit(&mut c, track), 0);
    c.record.count_in_beats = 0;
    assert_eq!(edit(&mut c, track), 4);
    c.wait_for_output();
    c.play();
    assert_eq!(edit(&mut c, track), 0);
}

#[test]
fn a_play_during_a_press_ends_the_note_and_starts_no_other() {
    let (mut c, track) = drums();
    c.hear_edited_note(track, 60, 100);
    c.set_playing_for_tests(true);
    c.hear_edited_note(track, 60, 0);
    assert_eq!(notes(&mut c).len(), 2, "the held note ends");
    c.hear_edited_note(track, 62, 100);
    // The end of a silent note would cut the note of the song.
    c.set_playing_for_tests(false);
    c.hear_edited_note(track, 62, 0);
    assert!(notes(&mut c).is_empty());
}
