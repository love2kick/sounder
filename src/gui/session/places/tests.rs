use eframe::egui::{pos2, vec2};

use super::*;

#[test]
fn a_point_between_two_slots_has_a_nearest_slot() {
    let mut places = Places::default();
    assert_eq!(places.nearest_slot(pos2(0.0, 0.0)), None);
    for row in 0..2 {
        let at = pos2(10.0, 10.0 + 30.0 * row as f32);
        places.add_slot(
            Rect::from_min_size(at, vec2(100.0, 20.0)),
            (TrackId(3), row),
        );
    }
    let point = pos2(50.0, 36.0);
    assert_eq!(places.slot_at(point), None);
    assert_eq!(places.nearest_slot(point), Some((TrackId(3), 1)));
    places.start_frame();
    assert_eq!(places.nearest_slot(point), None);
}

#[test]
fn the_grid_scrolls_to_a_place_one_time() {
    let mut reveal = Reveal::default();
    let cell = (TrackId(3), 2);
    reveal.show_slot(Some(cell));
    reveal.show_track(TrackId(1));
    assert!(reveal.has_row(2) && !reveal.has_row(1));
    assert!(!reveal.take_slot((TrackId(3), 1)) && reveal.take_slot(cell));
    assert!(!reveal.take_slot(cell) && !reveal.has_row(2));
    assert!(!reveal.take_track(TrackId(2)) && reveal.take_track(TrackId(1)));
    assert!(!reveal.take_track(TrackId(1)));
}

#[test]
fn a_jump_to_a_place_that_does_not_show_does_not_wait() {
    let mut reveal = Reveal::default();
    reveal.show_slot(Some((TrackId(3), 2)));
    reveal.show_track(TrackId(3));
    reveal.forget_hidden(&[TrackId(1), TrackId(3)], 3);
    assert!(reveal.has_row(2));
    reveal.forget_hidden(&[TrackId(1), TrackId(3)], 2);
    assert!(!reveal.has_row(2));
    reveal.show_slot(Some((TrackId(3), 0)));
    reveal.forget_hidden(&[TrackId(1)], 3);
    assert!(!reveal.has_row(0) && !reveal.take_track(TrackId(3)));
}
