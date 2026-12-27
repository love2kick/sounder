//! The picture of the sound that the time shaper has: the level of the last one or two bars, now
//! at the top. The vertical axis is the axis of the time curve next to it.

use eframe::egui::{Mesh, Rect, Sense, Stroke, Ui, Vec2, pos2};
use sounder_dsp::TracePoint;

use super::Panel;
use crate::gui::info::Hint;
use crate::gui::lfo_picture;

/// The level at the left edge in dB. 0 dB is at the right edge.
const FLOOR_DB: f32 = -48.0;

/// Give the loudest level in dB in each of `rows` rows of a picture with `seconds` seconds. The
/// newest points come first and go to the first row.
fn rows<'a>(points: impl Iterator<Item = &'a TracePoint>, seconds: f32, rows: usize) -> Vec<f32> {
    let mut levels = vec![f32::NEG_INFINITY; rows];
    let mut ago = 0.0;
    for point in points {
        let first = (ago / seconds * rows as f32) as usize;
        if first >= rows {
            break;
        }
        ago += point.seconds;
        let last = ((ago / seconds * rows as f32) as usize).clamp(first, rows - 1);
        for level in &mut levels[first..=last] {
            *level = level.max(point.level);
        }
    }
    levels
}

impl Panel<'_> {
    /// Show the level of the sound that the curve can read, and the place that it reads now.
    pub(super) fn sound_picture(&self, ui: &mut Ui, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.hint(
            "The level of the input over the last one or two bars. The top is now, the bottom is \
             the full pattern length back in time, as in the curve on the right. Line: the place \
             that plays now.",
        );
        if !ui.is_rect_visible(rect) {
            return;
        }
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let controller = self.parts.controller;
        let (Some(history), Some(now)) = (controller.level_history(self.parts.id), self.now) else {
            return;
        };
        let room = super::curve::room(rect);
        let seconds = self.curves.length() * 60.0 / controller.play_tempo();
        let count = room.height() as usize;
        let levels = rows(history.newest_first(), seconds as f32, count.max(1));
        let color = visuals.selection.stroke.color.gamma_multiply(0.6);
        // One mesh: single rectangles have soft edges, so the rows would show as stripes.
        let mut bars = Mesh::default();
        for (n, level) in levels.iter().enumerate() {
            let part = (1.0 - level / FLOOR_DB).clamp(0.0, 1.0);
            let from = pos2(rect.left(), room.top() + n as f32);
            let row = Rect::from_min_size(from, Vec2::new(part * rect.width(), 1.0));
            bars.add_colored_rect(row, color);
        }
        painter.add(bars);
        let y = super::curve::back_y(room, now.back);
        let line = Stroke::new(1.0, visuals.strong_text_color());
        painter.hline(rect.x_range(), y, line);
        lfo_picture::paint_dot(ui, &painter, pos2(rect.right() - lfo_picture::DOT, y), 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_sound_is_at_the_top() {
        let point = |level: f32| TracePoint {
            seconds: 0.5,
            level,
            ..TracePoint::SILENCE
        };
        let points = [-3.0, -20.0, -6.0, -40.0].map(point);
        // Four seconds in eight rows: each point has a row, and its end is in the next one.
        let levels = rows(points.iter(), 4.0, 8);
        assert_eq!(levels[..5], [-3.0, -3.0, -6.0, -6.0, -40.0]);
        assert_eq!(levels[5], f32::NEG_INFINITY);
        // The picture is shorter than the history.
        assert_eq!(rows(points.iter(), 1.0, 2), [-3.0, -3.0]);
    }
}
