use super::*;
use crate::gui::clip_editor::test_access::note;

#[test]
fn line_drag_sets_values_along_the_line() {
    let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(400.0, 127.0));
    let axis = TimeAxis {
        left: 0.0,
        scroll: 0.0,
        points_per_tick: 0.1,
    };
    let notes = [
        note(0.0, 10.0, 60),
        note(1_000.0, 10.0, 60),
        note(2_000.0, 10.0, 60),
        note(3_000.0, 10.0, 60),
    ];
    // From x 0 at value 27 up to x 200 at value 127: a crescendo.
    let from = Pos2::new(0.0, 100.0);
    let to = Pos2::new(200.0, 0.0);
    let (targets, changed) = line_notes(
        &notes,
        &[],
        false,
        &axis,
        (from, to),
        lane,
        NoteValue::Velocity,
    );
    assert_eq!(targets.len(), 3, "the note at x 300 is not under the line");
    let velocities: Vec<u8> = changed.iter().map(|n| n.velocity).collect();
    assert_eq!(velocities, [27, 77, 127]);
    // With the selection only, one note changes.
    let (targets, changed) = line_notes(
        &notes,
        &notes[1..2],
        true,
        &axis,
        (from, to),
        lane,
        NoteValue::Chance,
    );
    assert_eq!(targets, [notes[1]]);
    assert_eq!(changed[0].chance, 61, "chance goes up to 100");
}
