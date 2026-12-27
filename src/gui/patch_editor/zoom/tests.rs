//! Tests of the camera of the patch graph.

use eframe::egui::{Rect, pos2, vec2};

use super::*;

fn near(a: Pos2, b: Pos2) -> bool {
    a.distance(b) < 0.01
}

/// A graph place goes to the screen and back, and the zoom keeps the place at
/// the pointer, also at the limits.
#[test]
fn the_zoom_keeps_the_place_under_the_pointer() {
    let corner = pos2(100.0, 50.0);
    let mut camera = Camera {
        pan: vec2(-30.0, 12.0),
        zoom: 1.0,
    };
    let pointer = pos2(340.0, 210.0);
    let under = camera.to_graph(corner, pointer);
    for factor in [1.3, 0.2, 7.0, 0.001, 50.0] {
        camera.zoom_by(factor, pointer - corner);
        assert!((MIN_ZOOM..=MAX_ZOOM).contains(&camera.zoom()), "{camera:?}");
        assert!(near(camera.to_graph(corner, pointer), under), "{camera:?}");
        assert!(near(camera.to_screen(corner, under), pointer), "{camera:?}");
    }
}

/// "Fit" shows all modules and does not enlarge a small patch. "Zoom to the
/// selection" enlarges it, and without a selection it shows all modules.
#[test]
fn fit_shows_the_whole_area() {
    let size = vec2(500.0, 200.0);
    let small = Rect::from_min_size(pos2(900.0, -300.0), vec2(136.0, 50.0));
    let large = Rect::from_min_size(pos2(-200.0, 40.0), vec2(2400.0, 700.0));
    let shown = |camera: Camera, area: Rect| {
        let min = camera.to_screen(Pos2::ZERO, area.min);
        let max = camera.to_screen(Pos2::ZERO, area.max);
        Rect::from_min_size(Pos2::ZERO, size).contains_rect(Rect::from_min_max(min, max))
    };
    let mut camera = Camera::default();
    let middle = size * 0.5;
    camera.apply(Request::Fit, size, middle, (Some(large), Some(small)));
    assert!(shown(camera, large) && camera.zoom() < 0.3, "{camera:?}");
    camera.apply(Request::Selection, size, middle, (Some(large), Some(small)));
    assert!(shown(camera, small) && camera.zoom() > 1.0, "{camera:?}");
    camera.apply(Request::Selection, size, middle, (Some(large), None));
    assert!(shown(camera, large), "{camera:?}");
    camera.apply(Request::Fit, size, middle, (Some(small), None));
    assert_eq!(camera.zoom(), 1.0);
    camera.apply(Request::In, size, middle, (None, None));
    assert_eq!(camera.zoom(), KEY_FACTOR);
    camera.apply(Request::Full, size, middle, (None, None));
    assert!((camera.zoom() - 1.0).abs() < 1e-6 && shown(camera, small));
    camera.apply(Request::Fit, size, middle, (None, None));
    assert_eq!(camera, Camera::default());
}

/// A text that nobody can read goes away, and the lines stay apart.
#[test]
fn small_texts_go_and_the_grid_stays_apart() {
    let mut camera = Camera::default();
    assert_eq!(camera.text_size(10.0), Some(10.0));
    assert_eq!(camera.grid(40.0), 40.0);
    camera.zoom_by(0.5, Vec2::ZERO);
    assert_eq!(camera.text_size(10.0), None);
    camera.zoom_by(0.01, Vec2::ZERO);
    assert!((20.0..40.0).contains(&camera.grid(40.0)), "{camera:?}");
    assert_eq!(chars_in(126.0, 11.0), 22);
    assert_eq!(chars_in(0.0, 11.0), 1);
}
