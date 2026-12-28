use eframe::egui::Vec2;
use sounder_core::time::TimeSignature;
use sounder_model::Quantization;

use super::*;
use crate::gui::arrangement::snap::SnapGrid;

#[test]
fn follow_moves_view_to_play_head() {
    let mut view = TimeView {
        timeline: Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 100.0)),
        ..TimeView::default()
    };
    // 240 points are 10 quarter notes: 9600 ticks.
    view.follow_play_head(20_000.0);
    assert!(view.scroll <= 20_000.0 && view.scroll + 9_600.0 > 20_000.0);
    let before = view.scroll;
    view.follow_play_head(before + 1_000.0);
    assert_eq!(view.scroll, before);
}

#[test]
fn positions_convert_both_ways_and_snap() {
    let view = TimeView {
        timeline: Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(800.0, 400.0)),
        scroll: 960.0,
        ..TimeView::default()
    };
    // 24 points for a quarter note: tick 1920 is one quarter after the left edge.
    assert_eq!(view.x_of(1_920.0), 124.0);
    assert_eq!(view.tick_of(124.0), 1_920.0);
    let mut grid = SnapGrid::default();
    let four_four = TimeSignature::default();
    assert_eq!(grid.snapped(1_400.0, four_four), 960.0);
    grid.step = Quantization::Bar;
    assert_eq!(grid.snapped(2_000.0, four_four), 3_840.0);
    grid.step = Quantization::None;
    assert_eq!(grid.snapped(2_000.4, four_four), 2_000.0);
    assert_eq!(grid.snapped(-50.0, four_four), 0.0);
}
