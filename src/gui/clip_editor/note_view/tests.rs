use super::*;
use sounder_engine::TrackId;

/// Phase 140: "Follow" does not turn the page of a clip that is in view.
#[test]
fn follow_keeps_a_clip_that_is_in_view() {
    let mut state = ClipEditorUi {
        zoom: 100.0,
        ..ClipEditorUi::default()
    };
    let length = 15_360.0; // 16 quarter notes: 1600 points.
    follow_play(&mut state, length - 10.0, length, 1600.0);
    assert_eq!(state.scroll, 0.0);
    // In a narrow view the page turns, and the loop start turns it back.
    follow_play(&mut state, 7_600.0, length, 800.0);
    assert!(state.scroll > 0.0);
    follow_play(&mut state, 10.0, length, 800.0);
    assert_eq!(state.scroll, 0.0);
}

#[test]
fn row_zoom_keeps_the_pitch_under_the_pointer() {
    let mut state = ClipEditorUi {
        pitch_scroll: 600.0,
        ..ClipEditorUi::default()
    };
    // The pointer is 100 points under the top: row (600 + 100) / 12.
    let place = (600.0 + 100.0) / state.row;
    state.set_row(24.0, 100.0, 128, 300.0);
    assert_eq!(state.row, 24.0);
    assert!(((state.pitch_scroll + 100.0) / state.row - place).abs() < 1e-3);
    state.set_row(100.0, 0.0, 128, 300.0);
    assert_eq!(state.row, MAX_ROW);
    state.set_row(1.0, 0.0, 128, 300.0);
    assert_eq!(state.row, MIN_ROW);
}

#[test]
fn views_are_kept_for_each_clip() {
    let mut state = ClipEditorUi::default();
    let first = ClipRef::Slot(TrackId(1), 0);
    state.zoom = 33.0;
    state.scroll = 960.0;
    state.remember_view(first);
    state.zoom = 80.0;
    assert!(state.restore_view(first));
    assert_eq!((state.zoom, state.scroll), (33.0, 960.0));
    for scene in 1..=MAX_VIEWS {
        state.remember_view(ClipRef::Slot(TrackId(1), scene));
    }
    assert_eq!(state.views.len(), MAX_VIEWS);
    assert!(!state.restore_view(first), "the oldest view goes away");
}
