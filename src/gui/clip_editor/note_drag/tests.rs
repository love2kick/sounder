use super::*;
use eframe::egui::{Rect, Vec2};

use crate::gui::clip_editor::note_grid::Rows;
use crate::gui::clip_editor::note_view::DEFAULT_ROW;
use crate::gui::clip_editor::test_access::note;
use crate::gui::envelope::TimeAxis;

#[test]
fn move_drag_changes_time_and_pitch_in_clip_range() {
    let drag = NoteDrag {
        kind: NoteDragKind::Move,
        origin: Place::default(),
        ticks: 480.0,
        pitch: -2,
        velocity: 0,
        copy: false,
    };
    let moved = moved_notes(
        &[note(0.0, 240.0, 60), note(3_700.0, 100.0, 1)],
        drag,
        3_840.0,
    );
    assert_eq!(moved[0], note(480.0, 240.0, 58));
    assert_eq!(moved[1].start, 3_839.0, "a note stays inside the clip");
    assert_eq!(moved[1].pitch, 0);
}

#[test]
fn length_drag_keeps_at_least_one_tick() {
    let drag = NoteDrag {
        kind: NoteDragKind::Length,
        origin: Place::default(),
        ticks: -500.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    assert_eq!(
        moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0)[0].length,
        1.0
    );
}

#[test]
fn start_drag_keeps_the_note_end() {
    let drag = NoteDrag {
        kind: NoteDragKind::Start,
        origin: Place::default(),
        ticks: 240.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], drag, 3_840.0);
    assert_eq!(moved[0], note(720.0, 240.0, 60));
    let far = NoteDrag {
        ticks: 2_000.0,
        ..drag
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], far, 3_840.0);
    assert_eq!(moved[0], note(959.0, 1.0, 60), "one tick stays");
    let early = NoteDrag {
        ticks: -2_000.0,
        ..drag
    };
    let moved = moved_notes(&[note(480.0, 480.0, 60)], early, 3_840.0);
    assert_eq!(moved[0], note(0.0, 960.0, 60), "the start stops at 0");
}

#[test]
fn shift_drag_keeps_one_axis() {
    let grid = Grid {
        rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 400.0)),
        axis: TimeAxis {
            left: 0.0,
            scroll: 0.0,
            points_per_tick: 0.1,
        },
        pitch_scroll: 600.0,
        rows: Rows::new(|_| true),
        row: DEFAULT_ROW,
    };
    let drag = NoteDrag {
        kind: NoteDragKind::Move,
        origin: Place {
            tick: 1000.0,
            y: 700.0,
        },
        ticks: 0.0,
        pitch: 0,
        velocity: 0,
        copy: false,
    };
    // 48 points right (480 ticks) and 30 points down (about 2 rows).
    let pointer = Pos2::new(148.0, 130.0);
    let free = drag_change(drag, pointer, &grid, Some(240.0), false);
    assert_eq!(free.ticks, 480.0);
    assert!(free.pitch < 0);
    let locked = drag_change(drag, pointer, &grid, Some(240.0), true);
    assert_eq!((locked.ticks, locked.pitch), (480.0, 0));
    let down = drag_change(drag, Pos2::new(110.0, 160.0), &grid, Some(240.0), true);
    assert_eq!(down.ticks, 0.0, "the larger move is vertical");
    assert!(down.pitch < 0);
}

#[test]
fn velocity_drag_changes_velocity_in_range() {
    let drag = NoteDrag {
        kind: NoteDragKind::Velocity,
        origin: Place::default(),
        ticks: 0.0,
        pitch: 0,
        velocity: 40,
        copy: false,
    };
    let moved = moved_notes(&[note(0.0, 240.0, 60)], drag, 3_840.0);
    assert_eq!(moved[0].velocity, 127);
    assert_eq!(moved[0].start, 0.0);
}
