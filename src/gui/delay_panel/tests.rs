use super::note::Note;
use super::repeats::{brightness, hz_text};
use super::*;

#[test]
fn the_note_values_have_an_order_and_names() {
    let names: Vec<String> = Note::all().into_iter().map(Note::name).collect();
    let wanted = [
        "1/16 triplet",
        "1/16",
        "1/8 triplet",
        "1/8",
        "1/4 triplet",
        "1/8 dotted",
        "1/4",
        "1/2 triplet",
        "1/4 dotted",
        "1/2",
        "1 bar triplet",
        "1 bar",
    ];
    assert_eq!(names, wanted);
    for (n, note) in Note::all().into_iter().enumerate() {
        assert_eq!(Note::nearest(note.beats() * 1.04), n);
    }
    // A dotted triplet is the straight note.
    assert_eq!(Note::nearest(echo::note_beats(3, true)), 3);
}

#[test]
fn a_dull_repeat_is_weak() {
    assert_eq!([400.0, 20_000.0].map(brightness), [0.35, 1.0]);
    assert_eq!([150.0, 5_700.0].map(hz_text), ["150 Hz", "5.7 kHz"]);
}
