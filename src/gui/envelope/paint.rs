//! The texts of a lane: the value scale, the value labels and the help of an empty lane.

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Ui, Vec2};

use crate::controller::ValueScale;

/// The size of the texts of the value scale and the value labels.
const LABEL_SIZE: f32 = 9.5;

/// Give the value texts of the scale: top, middle and bottom.
pub fn scale_texts(scale: ValueScale) -> [String; 3] {
    [1.0, 0.5, 0.0].map(|position| scale.format(scale.value_at(position)))
}

/// Tell in the middle of a lane without a curve how to add points. The text
/// stands on the free side of the line at the height `line`.
pub(super) fn start_help(ui: &Ui, painter: &egui::Painter, area: Rect, line: f32, draw: bool) {
    let text = if draw {
        "Drag to draw points."
    } else {
        "Double-click to add a point. Drag a point to move it."
    };
    let font = crate::gui::label_font(ui.style());
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        font,
        ui.visuals().widgets.inactive.text_color(),
    );
    // Both ends of the lane keep room for the value scale.
    if galley.size().x + 100.0 > area.width() {
        return;
    }
    let half = galley.size().y / 2.0 + 1.0;
    let center = area.center().y;
    let y = if (line - center).abs() > half {
        center
    } else if line > center {
        line - half - 1.0
    } else {
        line + half + 1.0
    };
    let place = Rect::from_center_size(Pos2::new(area.center().x, y), galley.size());
    if area.contains_rect(place) {
        painter.galley(place.min, galley, Color32::PLACEHOLDER);
    }
}

/// Draw the values of the top, the middle and the bottom of the lane at its left edge.
pub(super) fn draw_scale(
    painter: &egui::Painter,
    area: Rect,
    rect: Rect,
    scale: ValueScale,
    color: Color32,
) {
    if rect.height() < 3.0 * (LABEL_SIZE + 2.0) {
        return;
    }
    let font = FontId::proportional(LABEL_SIZE);
    let [top, middle, bottom] = scale_texts(scale);
    let x = area.left() + 3.0;
    painter.text(
        Pos2::new(x, rect.top() + 1.0),
        Align2::LEFT_TOP,
        top,
        font.clone(),
        color,
    );
    painter.text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        middle,
        font.clone(),
        color,
    );
    painter.text(
        Pos2::new(x, rect.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        bottom,
        font,
        color,
    );
}

/// Draw a value label with a background next to `at`, inside `area`.
pub(super) fn value_label(painter: &egui::Painter, area: Rect, at: Pos2, text: &str) {
    let font = FontId::proportional(LABEL_SIZE + 1.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let size = galley.size() + Vec2::new(8.0, 4.0);
    // Right of the place and above it. Near the right or the top edge, on the other side.
    let mut min = at + Vec2::new(8.0, -size.y - 4.0);
    if min.x + size.x > area.right() {
        min.x = at.x - 8.0 - size.x;
    }
    if min.y < area.top() {
        min.y = at.y + 4.0;
    }
    let mut frame = Rect::from_min_size(min, size);
    frame = frame.translate(Vec2::new(
        (area.left() - frame.left()).max(0.0),
        (area.bottom() - frame.bottom()).min(0.0),
    ));
    painter.rect_filled(frame, 3.0, Color32::from_black_alpha(200));
    painter.galley(frame.min + Vec2::new(4.0, 2.0), galley, Color32::WHITE);
}
