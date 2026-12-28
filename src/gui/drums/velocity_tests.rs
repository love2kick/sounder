use eframe::egui::{Pos2, Rect};

use super::pads::{pad_velocity, press_or_release};
use super::*;

#[test]
fn the_press_height_gives_the_velocity() {
    let rect = Rect::from_min_size(Pos2::new(0.0, 100.0), Vec2::new(60.0, 50.0));
    assert_eq!(pad_velocity(rect, 100.0, false), 127);
    assert_eq!(pad_velocity(rect, 150.0, false), 1);
    assert_eq!(pad_velocity(rect, 125.0, false), 64);
    assert_eq!(pad_velocity(rect, 150.0, true), 127);
}

/// The name row of the step view and the pads share this helper: a click
/// gives a press and then a release (D85).
#[test]
fn a_click_gives_a_press_and_then_a_release() {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::cell::RefCell;
    let log = RefCell::new(Vec::new());
    let held = RefCell::new(None::<usize>);
    let mut harness = Harness::new_ui(|ui| {
        let response = ui.add(egui::Button::new("1 Kick").sense(egui::Sense::click()));
        if let Some(press) = press_or_release(ui, &response, 0, &mut held.borrow_mut()) {
            log.borrow_mut().push(press);
        }
    });
    harness.run();
    let pos = harness.get_by_label("1 Kick").rect().center();
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    harness
        .input_mut()
        .events
        .extend([egui::Event::PointerMoved(pos), button(true)]);
    harness.run();
    harness.input_mut().events.push(button(false));
    harness.run();
    assert_eq!(*log.borrow(), [true, false]);
}
