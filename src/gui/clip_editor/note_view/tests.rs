use super::*;
use sounder_engine::TrackId;

/// Phase 140: "Follow" does not turn the page of a clip that is in view.
#[test]
fn follow_keeps_a_clip_that_is_in_view() {
    let mut view = NoteView {
        zoom: 100.0,
        ..NoteView::default()
    };
    let length = 15_360.0; // 16 quarter notes: 1600 points.
    view.follow_play(length - 10.0, length, 1600.0);
    assert_eq!(view.scroll, 0.0);
    // In a narrow view the page turns, and the loop start turns it back.
    view.follow_play(7_600.0, length, 800.0);
    assert!(view.scroll > 0.0);
    view.follow_play(10.0, length, 800.0);
    assert_eq!(view.scroll, 0.0);
}

#[test]
fn row_zoom_keeps_the_pitch_under_the_pointer() {
    let mut view = NoteView {
        pitch_scroll: 600.0,
        ..NoteView::default()
    };
    // The pointer is 100 points under the top: row (600 + 100) / 12.
    let place = (600.0 + 100.0) / view.row;
    view.set_row(24.0, 100.0, 128, 300.0);
    assert_eq!(view.row, 24.0);
    assert!(((view.pitch_scroll + 100.0) / view.row - place).abs() < 1e-3);
    view.set_row(100.0, 0.0, 128, 300.0);
    assert_eq!(view.row, MAX_ROW);
    view.set_row(1.0, 0.0, 128, 300.0);
    assert_eq!(view.row, MIN_ROW);
}

#[test]
fn views_are_kept_for_each_clip() {
    let mut view = NoteView::default();
    let first = ClipRef::Slot(TrackId(1), 0);
    view.zoom = 33.0;
    view.scroll = 960.0;
    view.remember(first);
    view.zoom = 80.0;
    assert!(view.restore(first));
    assert_eq!((view.zoom, view.scroll), (33.0, 960.0));
    for scene in 1..=MAX_VIEWS {
        view.remember(ClipRef::Slot(TrackId(1), scene));
    }
    assert_eq!(view.kept.len(), MAX_VIEWS);
    assert!(!view.restore(first), "the oldest view goes away");
}
