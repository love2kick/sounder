use eframe::egui::vec2;

use super::*;

#[test]
fn slot_at_finds_the_cell() {
    let mut ui = SessionUi::default();
    let rect = Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(100.0, 20.0));
    ui.slot_rects.push((rect, TrackId(3), 1));
    assert_eq!(ui.slot_at(egui::pos2(50.0, 20.0)), Some((TrackId(3), 1)));
    assert_eq!(ui.slot_at(egui::pos2(5.0, 5.0)), None);
}
