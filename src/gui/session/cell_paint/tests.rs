use super::*;

const STATES: [SlotState; 6] = [
    SlotState::Empty,
    SlotState::Stopped,
    SlotState::Queued,
    SlotState::Playing,
    SlotState::Stopping,
    SlotState::Recording,
];

#[test]
fn the_launch_area_and_the_body_fill_the_cell() {
    let rect = Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(CELL_WIDTH, CELL_HEIGHT));
    let (launch, body) = cell_parts(rect);
    assert_eq!(launch.width(), LAUNCH_WIDTH);
    assert_eq!(launch.union(body), rect);
    assert!(text_area(body).max.y <= info_area(body).min.y);
    assert!(info_area(body).contains_rect(picture_area(body)));
    assert!(info_area(body).max.y <= body.max.y - PROGRESS_HEIGHT - 1.0);
}

#[test]
fn a_queued_cell_fills_up_to_its_start() {
    assert_eq!(wait_part(960.0, 3_840.0, 960.0), 0.0);
    assert_eq!(wait_part(960.0, 3_840.0, 2_400.0), 0.5);
    assert_eq!(wait_part(960.0, 3_840.0, 5_000.0), 1.0);
    assert_eq!(wait_part(0.0, 0.0, 0.0), 1.0, "a start with the play");
}

#[test]
fn each_state_has_its_own_mark_and_color() {
    let marks: std::collections::HashSet<_> = STATES.into_iter().map(state_mark).collect();
    assert_eq!(marks.len(), STATES.len());
    for visuals in [egui::Visuals::dark(), egui::Visuals::light()] {
        let palette = Palette::of(&visuals);
        let colors: std::collections::HashSet<_> =
            STATES.into_iter().map(|s| slot_fill(&palette, s)).collect();
        assert_eq!(colors.len(), STATES.len());
    }
}
