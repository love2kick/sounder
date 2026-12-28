use super::*;
use crate::gui::clip_editor::test_access::note;

#[test]
fn a_painted_row_has_a_note_on_each_step() {
    let taken = note(960.0, 480.0, 60);
    let midi = MidiClip::new(vec![taken, note(0.0, 3840.0, 61)], 3840.0, true);
    let mut painted = vec![note(240.0, 480.0, 60)];
    paint_to(&mut painted, &midi, 240.0, 300.0);
    assert_eq!(
        painted,
        [note(240.0, 480.0, 60)],
        "the pointer is in its step"
    );
    // One jump of the pointer to the right, one to the left over the clip start.
    paint_to(&mut painted, &midi, 240.0, 1500.0);
    paint_to(&mut painted, &midi, 240.0, -50.0);
    let mut starts: Vec<f64> = painted.iter().map(|n| n.start).collect();
    starts.sort_by(f64::total_cmp);
    assert_eq!(starts, [0.0, 240.0, 480.0, 720.0, 1440.0]);
    assert!(painted.iter().all(|n| n.length == 240.0));
    paint_to(&mut painted, &midi, 240.0, 99_999.0);
    assert!(painted.iter().all(|n| n.start < 3840.0));
    assert_eq!(painted.len(), 14);
}
