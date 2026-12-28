//! The look of the bands on the picture.

use eframe::egui::{self, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use sounder_dsp::effects::distortion::{BAND, Kind, STATE_MUTE, STATE_ON};
use sounder_ui::graphs::{self, FrequencyAxes};
use sounder_ui::handle::GRIP;

use super::Panel;
use super::sound_picture::DRIVE_BAR;
use crate::gui::label_font;
use crate::gui::track_controls::SOLO_COLOR;

/// The distance of the points of an area on the picture in points.
const AREA_STEP: usize = 3;

impl Panel<'_> {
    /// Paint the areas of the bands and the bars of their drives.
    pub(super) fn areas(&self, ui: &Ui, axes: &FrequencyAxes, selected: usize) {
        let painter = ui.painter_at(axes.rect);
        let visuals = ui.visuals();
        let (accent, text) = (visuals.selection.stroke.color, visuals.text_color());
        let width = axes.rect.width() as usize;
        let solo = (0..self.count()).find(|n| self.is_solo(*n));
        for (n, place) in BAND.iter().enumerate().take(self.count()) {
            let is_selected = n == selected;
            let color = if is_selected { accent } else { text };
            let (low, high) = self.response.range(n);
            if solo == Some(n) {
                self.solo_mark(ui, &painter, axes, n);
            } else if solo.is_some() {
                // This band is silent now: only its handle stays.
                continue;
            }
            if self.state(n) != STATE_MUTE {
                let line: Vec<Pos2> = (0..=width / AREA_STEP)
                    .map(|step| axes.rect.left() + (step * AREA_STEP) as f32)
                    .map(|x| axes.point(axes.hz(x), self.response.band_db(n, axes.hz(x))))
                    .collect();
                let strength = if is_selected { 0.22 } else { 0.08 };
                graphs::fill_below(&painter, axes.rect, &line, color.gamma_multiply(strength));
                if !is_selected {
                    let line = line.into_iter().filter(|at| at.y < axes.rect.bottom());
                    let stroke = Stroke::new(1.0, color.gamma_multiply(0.5));
                    painter.add(Shape::line(line.collect(), stroke));
                }
            }
            if self.state(n) == STATE_ON && self.kind(n) != Kind::Clean {
                let info = &self.parts.infos[place.drive];
                let part = (self.parts.values[place.drive] / info.max).max(0.0);
                let bar = Rect::from_x_y_ranges(
                    axes.x(low) + 2.0..=axes.x(high) - 2.0,
                    axes.rect.bottom() - DRIVE_BAR * part..=axes.rect.bottom(),
                );
                painter.rect_filled(bar, 0.0, color.gamma_multiply(0.45));
            }
        }
    }

    /// Paint the range of the band `n` that sounds alone, with a text.
    fn solo_mark(&self, ui: &Ui, painter: &egui::Painter, axes: &FrequencyAxes, n: usize) {
        let (low, high) = self.response.range(n);
        let area = Rect::from_x_y_ranges(axes.x(low)..=axes.x(high), axes.rect.y_range());
        painter.rect_filled(area, 0.0, SOLO_COLOR.gamma_multiply(0.25));
        let font = label_font(ui.style());
        let galley = painter.layout_no_wrap("Solo".to_owned(), font, egui::Color32::BLACK);
        let size = galley.size() + vec2(8.0, 2.0);
        // At the top, or under the handles of the split lines (a narrow band) and of
        // the band. Always in the picture.
        let room = axes.rect.shrink2(size / 2.0);
        let x = area.center().x.clamp(room.left(), room.right());
        let place = |top: f32| Rect::from_min_size(pos2(x - size.x / 2.0, top), size);
        let grip = self.grip_box(axes, n);
        let (top, under_lines) = (axes.rect.top() + 1.0, axes.rect.top() + GRIP.y + 2.0);
        let is_narrow = area.width() < size.x + 2.0 * GRIP.x;
        let first = place(if is_narrow { under_lines } else { top });
        let rect = if first.expand(1.0).intersects(grip) {
            place(under_lines.max(grip.bottom() + 2.0))
        } else {
            first
        };
        painter.rect_filled(rect, 3.0, SOLO_COLOR);
        painter.galley(rect.min + vec2(4.0, 1.0), galley, egui::Color32::BLACK);
    }
}
