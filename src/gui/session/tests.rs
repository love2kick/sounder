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
fn hints_name_what_is_missing_and_tracks_get_free_rows() {
    let mut project = Project::default();
    assert!(
        empty_hint(&project)
            .unwrap()
            .starts_with("No tracks or scenes")
    );
    assert_eq!(no_scenes_hint(&project), None);
    assert_eq!(row_count(&project), 0);
    project.add_track("Drums");
    assert_eq!(empty_hint(&project), None);
    assert!(no_scenes_hint(&project).unwrap().starts_with("No scenes"));
    assert_eq!(row_count(&project), MIN_ROWS);
    project.add_scene("1");
    assert_eq!(no_scenes_hint(&project), None);
    assert_eq!(project.scenes().len(), 1, "free rows are no scenes");
}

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

#[test]
fn slot_at_finds_the_cell() {
    let mut ui = SessionUi::default();
    let rect = Rect::from_min_size(egui::pos2(10.0, 10.0), vec2(100.0, 20.0));
    ui.slot_rects.push((rect, TrackId(3), 1));
    assert_eq!(ui.slot_at(egui::pos2(50.0, 20.0)), Some((TrackId(3), 1)));
    assert_eq!(ui.slot_at(egui::pos2(5.0, 5.0)), None);
}

#[test]
fn follow_time_round_trips_bars_and_beats() {
    let three_four = TimeSignature::new(3, 4).unwrap();
    let ticks = follow_ticks(2, 1, three_four);
    assert_eq!(ticks, 2.0 * 2_880.0 + 960.0);
    assert_eq!(bars_and_beats(ticks, three_four), (2, 1));
    assert_eq!(bars_and_beats(3_840.0, TimeSignature::default()), (1, 0));
}
