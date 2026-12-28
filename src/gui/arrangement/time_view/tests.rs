use eframe::egui::Vec2;
use sounder_core::time::TimeSignature;
use sounder_model::Quantization;

use super::*;
#[test]
fn positions_convert_both_ways_and_snap() {
    let mut state = ArrangementUi {
        timeline: Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(800.0, 400.0)),
        ..ArrangementUi::default()
    };
    state.scroll = 960.0;
    // 24 points for a quarter note: tick 1920 is one quarter after the left edge.
    assert_eq!(state.x_of(1_920.0), 124.0);
    assert_eq!(state.tick_of(124.0), 1_920.0);
    let four_four = TimeSignature::default();
    assert_eq!(state.snapped(1_400.0, four_four), 960.0);
    state.snap = Quantization::Bar;
    assert_eq!(state.snapped(2_000.0, four_four), 3_840.0);
    state.snap = Quantization::None;
    assert_eq!(state.snapped(2_000.4, four_four), 2_000.0);
    assert_eq!(state.snapped(-50.0, four_four), 0.0);
}

#[test]
fn follow_moves_view_to_play_head() {
    let mut state = ArrangementUi {
        timeline: Rect::from_min_size(Pos2::ZERO, Vec2::new(240.0, 100.0)),
        ..ArrangementUi::default()
    };
    // 240 points are 10 quarter notes: 9600 ticks.
    follow_play_head(&mut state, 20_000.0);
    assert!(state.scroll <= 20_000.0 && state.scroll + 9_600.0 > 20_000.0);
    let before = state.scroll;
    follow_play_head(&mut state, before + 1_000.0);
    assert_eq!(state.scroll, before);
}
