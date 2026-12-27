//! The picture of a transfer curve: the output level over the input level. The
//! panels of the compressors and of the clipper paint their curves into it.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, Ui, pos2};
use sounder_ui::widgets::dim_color;

use super::small_mono;

/// The radius of the dot of the level in points.
const DOT: f32 = 4.0;

/// The axes of the picture.
#[derive(Clone, Copy)]
pub struct Axes {
    pub rect: Rect,
    /// The input levels in dB at the left and at the right edge.
    pub input_db: (f32, f32),
    /// The output levels in dB at the bottom and at the top.
    pub output_db: (f32, f32),
}

impl Axes {
    /// Give the x position of an input level in dB.
    pub fn x(&self, input: f32) -> f32 {
        let part = (input - self.input_db.0) / (self.input_db.1 - self.input_db.0);
        self.rect.left() + self.rect.width() * part
    }

    /// Give the y position of an output level in dB.
    pub fn y(&self, output: f32) -> f32 {
        let part = (output - self.output_db.0) / (self.output_db.1 - self.output_db.0);
        self.rect.bottom() - self.rect.height() * part
    }

    /// Give the place of an input level and its output level.
    pub fn point(&self, input: f32, output: f32) -> Pos2 {
        pos2(self.x(input), self.y(output))
    }

    /// Give the input level at an x position, also outside the picture.
    pub fn input(&self, x: f32) -> f32 {
        let part = (x - self.rect.left()) / self.rect.width();
        self.input_db.0 + (self.input_db.1 - self.input_db.0) * part
    }

    /// Give the output level at a y position, also outside the picture.
    pub fn output(&self, y: f32) -> f32 {
        let part = (self.rect.bottom() - y) / self.rect.height();
        self.output_db.0 + (self.output_db.1 - self.output_db.0) * part
    }

    /// Paint the background with a light area for the input levels `area` in
    /// dB, a grid at `levels` and the line of a sound without a change.
    pub fn grid(&self, ui: &Ui, area: (f32, f32), levels: &[f32]) {
        let (rect, visuals) = (self.rect, ui.visuals());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let area = Rect::from_x_y_ranges(self.x(area.0)..=self.x(area.1), rect.y_range());
        let accent = visuals.selection.stroke.color;
        painter.rect_filled(area, 0.0, accent.gamma_multiply(0.15));
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let faint = Stroke::new(1.0, line.gamma_multiply(0.5));
        let ink = visuals.text_color().gamma_multiply(0.8);
        for db in levels {
            painter.vline(self.x(*db), rect.y_range(), faint);
            painter.hline(rect.x_range(), self.y(*db), faint);
            let at = pos2(rect.left() + 3.0, self.y(*db));
            let font = small_mono(ui.style());
            painter.text(at, Align2::LEFT_CENTER, format!("{db:.0}"), font, ink);
        }
        let ends = [self.input_db.0, self.input_db.1].map(|db| self.point(db, db));
        painter.extend(Shape::dashed_line(&ends, self.dim(ui), 3.0, 4.0));
    }

    /// Give the line of a weak curve.
    pub fn dim(&self, ui: &Ui) -> Stroke {
        Stroke::new(1.0, dim_color(ui.visuals()))
    }

    /// Paint a curve: `level` gives the output level in dB for an input level in dB.
    pub fn curve(&self, painter: &Painter, stroke: Stroke, level: impl Fn(f32) -> f32) {
        let columns = self.rect.width() as usize / 2;
        let points = (0..=columns).map(|n| {
            let part = n as f32 / columns.max(1) as f32;
            let input = self.input_db.0 + (self.input_db.1 - self.input_db.0) * part;
            self.point(input, level(input))
        });
        painter.add(Shape::line(points.collect(), stroke));
    }

    /// Paint the dot of the level of now.
    pub fn dot(&self, ui: &Ui, input: f32, output: f32) {
        let visuals = ui.visuals();
        let (color, edge): (Color32, _) = (visuals.strong_text_color(), visuals.extreme_bg_color);
        let at = self.point(input, output);
        let edge = Stroke::new(1.0, edge);
        ui.painter_at(self.rect).circle(at, DOT, color, edge);
    }
}
