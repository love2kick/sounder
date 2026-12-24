//! The handles on the graphs of the devices: the box with a character, the
//! text next to it, and the movement that a drag or the wheel gives.
//!
//! All graphs use these parts, so a handle looks and moves the same way: Shift
//! gives fine steps, and the handle comes to the pointer at the start of a drag.

use std::sync::Arc;

use egui::{
    Align2, FontId, Galley, Painter, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use crate::knob::FINE;

/// The size of the box of a handle in points.
pub const GRIP: Vec2 = vec2(13.0, 13.0);

/// The look of the box of a handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    /// Tells if the box has the accent color: the handle is selected or the
    /// pointer has it.
    pub filled: bool,
    /// Tells if the thing that the handle moves is off: the box is weak.
    pub off: bool,
    /// The width of the edge in points.
    pub edge: f32,
}

/// Paint the box of a handle with a character in it.
pub fn grip(ui: &Ui, painter: &Painter, rect: Rect, text: &str, font: FontId, look: Grip) {
    let visuals = ui.visuals();
    let accent = if look.off {
        visuals.weak_text_color()
    } else {
        visuals.selection.stroke.color
    };
    let (fill, ink) = if look.filled {
        (accent, visuals.panel_fill)
    } else if look.off {
        (visuals.panel_fill, accent)
    } else {
        (visuals.panel_fill, visuals.text_color())
    };
    let edge = Stroke::new(look.edge, accent);
    painter.rect(rect, 3.0, fill, edge, StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, ink);
}

/// Give the movement of the pointer from the press to the start of the drag,
/// without the movement of this frame. A drag starts after some points: the
/// handle comes to the pointer.
pub fn drag_lead(ui: &Ui, response: &Response) -> Vec2 {
    let origin = ui.input(|i| i.pointer.press_origin());
    (response.interact_pointer_pos().zip(origin)).map_or(Vec2::ZERO, |(now, origin)| {
        now - origin - response.drag_delta()
    })
}

/// Give the movement of a handle in this frame of its drag: the one of the
/// pointer, or a part of it ([`FINE`]) with Shift.
pub fn drag_step(ui: &Ui, response: &Response) -> Vec2 {
    let fine = ui.input(|i| i.modifiers.shift);
    response.drag_delta() * if fine { FINE } else { 1.0 }
}

/// The ID of the place of a handle during its drag in the egui memory.
fn place_id(response: &Response) -> egui::Id {
    response.id.with("drag place")
}

/// Give the new place of a handle at `at` that the user drags, or `None` if
/// the pointer does not move. The place has no limits: a handle that waits at
/// the edge of its picture moves again when the pointer comes back to it.
pub fn drag_place(ui: &Ui, response: &Response, at: Pos2) -> Option<Pos2> {
    let id = place_id(response);
    let stored = ui.data(|d| d.get_temp::<Pos2>(id));
    let starts = response.drag_started();
    let from = (stored.filter(|_| !starts)).unwrap_or_else(|| at + drag_lead(ui, response));
    let step = drag_step(ui, response);
    let place = from + step;
    ui.data_mut(|d| d.insert_temp(id, place));
    (starts || step != Vec2::ZERO).then_some(place)
}

/// Set the place of a dragged handle that stays at `at`, for example while
/// the drag changes another value.
pub fn keep_place(ui: &Ui, response: &Response, at: Pos2) {
    ui.data_mut(|d| d.insert_temp(place_id(response), at));
}

/// Take the movement of the mouse wheel over `response` in points, up is more
/// than 0. Shift gives fine steps. The panel around it does not scroll.
pub fn take_wheel(ui: &Ui, response: &Response) -> f32 {
    if !response.hovered() {
        return 0.0;
    }
    ui.input_mut(|input| {
        // Some systems turn the wheel with Shift into a movement to the side.
        let delta = std::mem::take(&mut input.smooth_scroll_delta);
        let fine = if input.modifiers.shift { FINE } else { 1.0 };
        (delta.x + delta.y) * fine
    })
}

/// A text with a frame next to a handle: the name and the value.
pub struct Tag(Arc<Galley>);

impl Tag {
    /// Lay out the text.
    pub fn new(ui: &Ui, text: String, font: FontId) -> Self {
        Self(
            ui.painter()
                .layout_no_wrap(text, font, ui.visuals().text_color()),
        )
    }

    /// Give the size of the frame in points.
    pub fn size(&self) -> Vec2 {
        self.0.size() + vec2(8.0, 4.0)
    }

    /// Paint the tag with its top left corner at `at`, moved to the side if
    /// it does not fit into `room`.
    pub fn paint(self, ui: &Ui, painter: &Painter, room: Rect, at: Pos2) {
        let size = self.size();
        let x = at.x.min(room.right() - size.x).max(room.left());
        let rect = Rect::from_min_size(pos2(x, at.y), size);
        let visuals = ui.visuals();
        let edge = Stroke::new(1.0, visuals.selection.stroke.color);
        painter.rect(rect, 3.0, visuals.panel_fill, edge, StrokeKind::Inside);
        painter.galley(rect.min + vec2(4.0, 2.0), self.0, visuals.text_color());
    }
}
