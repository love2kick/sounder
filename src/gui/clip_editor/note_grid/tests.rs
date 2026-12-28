use super::*;
use eframe::egui::Vec2;
use sounder_core::midi::Scale;

use crate::gui::clip_editor::note_view::DEFAULT_ROW;

#[test]
fn grid_maps_pitches_to_rows() {
    let grid = Grid {
        rect: Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(400.0, 300.0)),
        axis: TimeAxis {
            left: 0.0,
            scroll: 0.0,
            points_per_tick: 0.1,
        },
        pitch_scroll: 600.0,
        rows: Rows::new(|_| true),
        row: DEFAULT_ROW,
    };
    let y = grid.y_of(60).unwrap();
    assert_eq!(grid.pitch_at(y + 1.0), 60);
    assert_eq!(grid.pitch_at(y + DEFAULT_ROW - 1.0), 60);
    assert_eq!(grid.pitch_at(y - 1.0), 61);
    assert!(is_black(61) && !is_black(60));
}

#[test]
fn folded_rows_hide_other_pitches() {
    let rows = Rows::new(|p| Scale::MajorPentatonic.contains(0, p) && (60..72).contains(&p));
    assert_eq!(rows.pitches, [69, 67, 64, 62, 60]);
    assert_eq!(rows.index[64], Some(2));
    assert_eq!(rows.index[65], None);
    assert_eq!(rows.nearest(65), 2, "the nearest visible row is E (64)");
    let all = Rows::new(|_| false);
    assert_eq!(all.pitches.len(), 128, "an empty fold shows all rows");
}
