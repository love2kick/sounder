//! The look of the tail and of the reflections.

use eframe::egui::{Align2, Pos2, Rect, Shape, Stroke, Ui, pos2};
use sounder_ui::graphs::{self, TimeAxes};

use super::{DECAY_DB, FLOOR_DB, LINES_HZ, Panel};
use crate::gui::{label_font, picture};

impl Panel<'_> {
    /// Paint the tail, the reflections and the live bars.
    pub(super) fn paint_time(&self, ui: &Ui, axes: &TimeAxes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let font = label_font(ui.style());
        if let Some((start, level)) = self.response.tail_start() {
            let top = rect.top() - 10.0;
            // Not limited to the picture: a line leaves it at its edge.
            let y = |db: f32| (rect.top() + rect.height() * db / FLOOR_DB).max(top);
            let line = |seconds: f32| -> Vec<Pos2> {
                let first = axes.x(start);
                let steps = ((rect.right() - first) / 3.0).max(0.0) as usize + 1;
                (0..=steps)
                    .map(|step| first + (step * 3) as f32)
                    .map(|x| (x, level + DECAY_DB * (axes.seconds_at(x) - start) / seconds))
                    .map(|(x, db)| pos2(x, y(db)))
                    .collect()
            };
            if self.is_frozen() {
                let band = Rect::from_min_max(pos2(axes.x(start), y(level)), rect.max);
                painter.rect_filled(band, 0.0, accent.gamma_multiply(0.25));
                painter.hline(band.x_range(), band.top(), Stroke::new(1.5, accent));
                let at = band.intersect(rect).center();
                painter.text(at, Align2::CENTER_CENTER, "Frozen", font, ink);
            } else {
                let [low, middle, high] = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
                let tail = line(middle);
                let color = accent.gamma_multiply(0.25);
                graphs::fill_below(&painter, rect, &tail, color);
                painter.add(Shape::line(tail, Stroke::new(1.5, accent)));
                let thin = Stroke::new(1.0, ink.gamma_multiply(0.7));
                for (seconds, name, db) in [(low, "L", -65.0), (high, "H", -45.0)] {
                    // Two equal lines are one line.
                    if (seconds / middle - 1.0).abs() < 0.03 {
                        continue;
                    }
                    painter.add(Shape::line(line(seconds), thin));
                    let time = start + seconds * (level - db) / -DECAY_DB;
                    let (align, dx) = if seconds > middle {
                        (Align2::LEFT_BOTTOM, 2.0)
                    } else {
                        (Align2::RIGHT_TOP, -2.0)
                    };
                    let at = pos2(axes.x(time) + dx, y(db));
                    painter.text(at, align, name, font.clone(), ink);
                }
            }
        }
        for tap in self.response.early() {
            let x = axes.x(tap.seconds);
            let (width, color) = if tap.right {
                (1.0, ink.gamma_multiply(0.55))
            } else {
                (1.5, ink)
            };
            painter.vline(x, axes.y(tap.db)..=rect.bottom(), Stroke::new(width, color));
        }
        picture::live_bars(ui, self.parts.controller, self.parts.id, rect, |db| {
            axes.y(db)
        });
    }
}
