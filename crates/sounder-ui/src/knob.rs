//! A rotary knob for device parameters.
//!
//! The knob shows the parameter name above the dial and the value below it.
//! The arc fills from the left end, or from the top for a parameter with a
//! center (pan). A vertical drag turns the knob: up for more. The caller maps
//! the position from 0 to 1 to the parameter value, so a knob has the same
//! scale (linear or log) as any other control of the parameter.

use std::f32::consts::PI;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontId, Galley, Pos2, Response, Sense, Shape, Stroke, Ui, Vec2, vec2};

/// The size of one knob cell (name, dial and value) in points.
pub const KNOB_CELL: Vec2 = vec2(60.0, 64.0);

/// The vertical drag in points that moves a knob over its full range.
pub const DRAG_POINTS: f32 = 160.0;

/// The part of a normal drag that a fine drag (Shift) moves.
pub const FINE: f32 = 0.1;

/// The radius of the dial in points.
const RADIUS: f32 = 13.0;

/// The angle of the lowest position: down and to the left, in radians
/// (0 is to the right, the y axis goes down).
const START: f32 = 0.75 * PI;

/// The angle from the lowest to the highest position: three quarters of a turn.
const SWEEP: f32 = 1.5 * PI;

/// The text of a knob.
pub struct KnobText<'a> {
    /// The parameter name.
    pub name: &'a str,
    /// The value with its unit.
    pub value: &'a str,
    /// A short mark at the top right, for example `CC 74`, or empty.
    pub mark: &'a str,
}

/// Show a knob at `position` (0 to 1). Give the response for the clicks and the drags.
///
/// `centered` fills the arc from the middle, for a parameter with a center
/// (for example pan). A disabled `ui` paints the knob gray.
pub fn knob(ui: &mut Ui, position: f32, text: &KnobText<'_>, centered: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(KNOB_CELL, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    // The name for screen readers and for the window tools of agents.
    response.widget_info(|| {
        egui::WidgetInfo::slider(enabled, f64::from(position.clamp(0.0, 1.0)), text.name)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let visuals = ui.visuals();
    let text_color = if enabled {
        visuals.text_color()
    } else {
        visuals.weak_text_color()
    };
    let fill = if enabled {
        visuals.selection.bg_fill
    } else {
        visuals.widgets.inactive.bg_fill
    };
    let track = visuals.widgets.inactive.bg_fill;
    let painter = ui.painter_at(rect);

    let name = fitted(ui, text.name, 11.0, rect.width(), text_color);
    painter.galley(
        Pos2::new(rect.center().x - name.size().x / 2.0, rect.top()),
        name,
        text_color,
    );
    let center = Pos2::new(rect.center().x, rect.top() + 14.0 + RADIUS + 2.0);
    let stroke = Stroke::new(3.0, track);
    painter.add(arc(center, RADIUS, START, START + SWEEP, stroke));
    let position = position.clamp(0.0, 1.0);
    let from = if centered { 0.5 } else { 0.0 };
    let (low, high) = if position < from {
        (position, from)
    } else {
        (from, position)
    };
    painter.add(arc(
        center,
        RADIUS,
        angle(low),
        angle(high),
        Stroke::new(3.0, fill),
    ));
    let hand = angle(position);
    let pointer = Vec2::angled(hand);
    painter.line_segment(
        [center + pointer * 4.0, center + pointer * (RADIUS - 2.0)],
        Stroke::new(2.0, text_color),
    );
    if response.hovered() || response.dragged() {
        painter.circle_stroke(
            center,
            RADIUS + 3.0,
            Stroke::new(1.0, visuals.widgets.hovered.fg_stroke.color),
        );
    }

    let value = fitted(ui, text.value, 11.0, rect.width(), text_color);
    painter.galley(
        Pos2::new(
            rect.center().x - value.size().x / 2.0,
            rect.bottom() - value.size().y,
        ),
        value,
        text_color,
    );
    if !text.mark.is_empty() {
        painter.text(
            rect.right_top() + vec2(0.0, 12.0),
            Align2::RIGHT_TOP,
            text.mark,
            FontId::proportional(9.0),
            visuals.warn_fg_color,
        );
    }
    response
}

/// Paint the modulation range of a knob in `rect` (the rectangle of the
/// [`knob`] response): an arc outside the dial from `position` to `position +
/// amount`, in the color of the source. Each ring of the same knob goes
/// `ring` steps further out (from 0).
pub fn modulation_ring(
    ui: &Ui,
    rect: egui::Rect,
    position: f32,
    amount: f32,
    color: Color32,
    ring: usize,
) {
    let center = Pos2::new(rect.center().x, rect.top() + 14.0 + RADIUS + 2.0);
    let radius = RADIUS + 4.0 + 2.5 * ring as f32;
    let from = position.clamp(0.0, 1.0);
    let to = (position + amount).clamp(0.0, 1.0);
    ui.painter_at(rect).add(arc(
        center,
        radius,
        angle(from),
        angle(to),
        Stroke::new(2.0, color),
    ));
}

/// Paint the modulated value of a knob in `rect`: a dot on modulation ring
/// `ring` (see [`modulation_ring`]) at `position` (0 to 1), in the color of
/// the source.
pub fn modulation_dot(ui: &Ui, rect: egui::Rect, position: f32, color: Color32, ring: usize) {
    let center = Pos2::new(rect.center().x, rect.top() + 14.0 + RADIUS + 2.0);
    let radius = RADIUS + 4.0 + 2.5 * ring as f32;
    let point = center + Vec2::angled(angle(position)) * radius;
    ui.painter_at(rect).circle_filled(point, 2.5, color);
}

/// Give the change of the position (0 to 1) from the drag of this frame.
/// `fine` moves at [`FINE`] of the normal speed.
pub fn drag_delta(response: &Response, fine: bool) -> f32 {
    let speed = if fine { FINE } else { 1.0 };
    -response.drag_delta().y / DRAG_POINTS * speed
}

/// Give the angle of the hand for a position from 0 to 1.
fn angle(position: f32) -> f32 {
    START + SWEEP * position.clamp(0.0, 1.0)
}

/// Make an arc from angle `from` to angle `to` as a line.
fn arc(center: Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) -> Shape {
    // About one point for each 6 degrees: smooth at this size.
    let count = (((to - from).abs() / (PI / 30.0)).ceil() as usize).max(1);
    let points = (0..=count)
        .map(|n| center + Vec2::angled(from + (to - from) * n as f32 / count as f32) * radius)
        .collect();
    Shape::line(points, stroke)
}

/// Lay out one line of text that is cut with `…` at `width`.
fn fitted(ui: &Ui, text: &str, size: f32, width: f32, color: Color32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(size), color);
    job.wrap = TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_turns_three_quarters_from_down_left() {
        assert!((angle(0.0) - 0.75 * PI).abs() < 1e-6);
        assert!((angle(1.0) - 2.25 * PI).abs() < 1e-6);
        // The middle points straight up (the y axis goes down).
        let up = Vec2::angled(angle(0.5));
        assert!(up.x.abs() < 1e-5 && (up.y + 1.0).abs() < 1e-5);
        assert_eq!(angle(2.0), angle(1.0));
    }
}
