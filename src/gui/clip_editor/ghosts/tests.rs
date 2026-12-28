use super::*;
use crate::gui::clip_editor::test_access::note;

#[test]
fn ghost_notes_keep_their_timeline_places() {
    let clip = |notes: Vec<Note>, start: f64, length: f64, offset: f64| MidiArrangementClip {
        clip: std::sync::Arc::new(MidiClip::new(notes, 1_920.0, true)),
        start,
        length,
        offset,
    };
    // This clip starts at tick 3840 and shows its content from 0.
    let this = clip(Vec::new(), 3_840.0, 3_840.0, 0.0);
    // The other clip loops 1920 ticks of content from tick 0 for 3 bars.
    let other = clip(vec![note(160.0, 100.0, 60)], 0.0, 11_520.0, 0.0);
    let mut ghosts = Vec::new();
    place_ghosts(&this, &other, 1_920.0, &mut ghosts);
    // Repeats at 3840 + 160 = 4000: content tick 160 of this clip.
    assert_eq!(ghosts, [note(160.0, 100.0, 60)]);
}
