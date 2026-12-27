//! The picture of the transfer curve with the handles of the threshold, the
//! ratio and the knee, and a dot at the level of now.

use eframe::egui::{
    self, Align2, CursorIcon, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::super::small_mono;
use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::Spot;

/// The input levels in dB at the left and at the right edge.
const INPUT_DB: (f32, f32) = (-66.0, 12.0);

/// The output levels in dB at the bottom and at the top. The bottom is lower
/// than the left edge: so the knee has its own row under the threshold.
const OUTPUT_DB: (f32, f32) = (-72.0, 12.0);

/// The levels in dB with a line.
const LINES_DB: [f32; 5] = [-48.0, -36.0, -24.0, -12.0, 0.0];

/// The time in seconds whose highest level the dot shows.
const DOT_SECONDS: f32 = 0.04;

/// The radius of the dot in points.
const DOT: f32 = 4.0;

/// The axes of the picture.
#[derive(Clone, Copy)]
struct Axes {
    rect: Rect,
}

impl Axes {
    fn x(self, input: f32) -> f32 {
        let part = (input - INPUT_DB.0) / (INPUT_DB.1 - INPUT_DB.0);
        self.rect.left() + self.rect.width() * part
    }

    fn y(self, output: f32) -> f32 {
        let part = (output - OUTPUT_DB.0) / (OUTPUT_DB.1 - OUTPUT_DB.0);
        self.rect.bottom() - self.rect.height() * part
    }

    fn point(self, input: f32, output: f32) -> Pos2 {
        pos2(self.x(input), self.y(output))
    }

    /// Give the input level at an x position, also outside the picture.
    fn input(self, x: f32) -> f32 {
        let part = (x - self.rect.left()) / self.rect.width();
        INPUT_DB.0 + (INPUT_DB.1 - INPUT_DB.0) * part
    }

    /// Give the output level at a y position, also outside the picture.
    fn output(self, y: f32) -> f32 {
        let part = (self.rect.bottom() - y) / self.rect.height();
        OUTPUT_DB.0 + (OUTPUT_DB.1 - OUTPUT_DB.0) * part
    }
}

impl Panel<'_> {
    /// Show the output level over the input level.
    pub(super) fn transfer_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let axes = Axes { rect };
        response.widget_info(|| {
            let text = "Transfer curve picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        if ui.is_rect_visible(rect) {
            self.paint_curve(ui, axes);
        }
        response.context_menu(|ui| self.menu(ui, actions));
        self.hint_curve(response);
        self.curve_handles(ui, axes, actions);
    }

    fn hint_curve(&self, response: Response) {
        response.hint(
            "The input level goes from left to right (-66 to 12 dB), the output level from bottom to \
             top. Light area: the knee. Dot: the level that the detector hears now.\nRight-click \
             for the menu.",
        );
    }

    /// Show the handles "T" (threshold), "R" (ratio) and "K" (knee).
    fn curve_handles(&self, ui: &Ui, axes: Axes, actions: &mut Vec<Action>) {
        let (rect, curve, places) = (axes.rect, &self.curve, self.places);
        let right = rect.right() - GRIP.x / 2.0;
        let handles = [
            (
                "Knee handle",
                "K",
                places.knee,
                // The knee is on both sides of the threshold.
                pos2(axes.x(curve.threshold + curve.knee / 2.0), rect.bottom()),
                CursorIcon::ResizeHorizontal,
                "the width of the soft start of the compression",
            ),
            (
                "Ratio handle",
                "R",
                places.ratio,
                pos2(right, axes.y(curve.straight(axes.input(right)))),
                CursorIcon::ResizeVertical,
                "how much the louder sound goes down",
            ),
            (
                "Threshold handle",
                "T",
                places.threshold,
                axes.point(curve.threshold, curve.wet(curve.threshold)),
                CursorIcon::ResizeHorizontal,
                "louder sound gets quieter",
            ),
        ];
        for (name, text, index, at, cursor, help) in handles {
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off: false,
                cursor,
            };
            let shown = self.handle(ui, rect, &spot, at, actions);
            if let Some(place) = shown.place {
                actions.push(match text {
                    "K" => self.set(index, 2.0 * (axes.input(place.x) - curve.threshold)),
                    "R" => {
                        let (level, wet) = (axes.input(right), axes.output(place.y));
                        self.set_ratio(curve.ratio_through(level, wet))
                    }
                    _ => self.set(index, axes.input(place.x)),
                });
            }
            self.explain(ui, rect, shown, &spot, help);
        }
    }

    /// Paint the grid, the knee, the curves and the dot.
    fn paint_curve(&self, ui: &Ui, axes: Axes) {
        let (rect, curve) = (axes.rect, &self.curve);
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let accent = visuals.selection.stroke.color;
        let knee = Rect::from_x_y_ranges(
            axes.x(curve.threshold - curve.knee / 2.0)..=axes.x(curve.threshold + curve.knee / 2.0),
            rect.y_range(),
        );
        painter.rect_filled(knee, 0.0, accent.gamma_multiply(0.15));
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let faint = Stroke::new(1.0, line.gamma_multiply(0.5));
        let ink = visuals.text_color().gamma_multiply(0.8);
        for db in LINES_DB {
            painter.vline(axes.x(db), rect.y_range(), faint);
            painter.hline(rect.x_range(), axes.y(db), faint);
            let at = pos2(rect.left() + 3.0, axes.y(db));
            let font = small_mono(ui.style());
            painter.text(at, Align2::LEFT_CENTER, format!("{db:.0}"), font, ink);
        }
        let dim = Stroke::new(1.0, dim_color(visuals));
        let ends = [INPUT_DB.0, INPUT_DB.1].map(|db| axes.point(db, db));
        painter.extend(Shape::dashed_line(&ends, dim, 3.0, 4.0));
        painter.vline(axes.x(curve.threshold), rect.y_range(), dim);

        let columns = rect.width() as usize / 2;
        let shape = |level: &dyn Fn(f32) -> f32| -> Vec<Pos2> {
            let points = (0..=columns).map(|n| {
                let part = n as f32 / columns.max(1) as f32;
                let input = INPUT_DB.0 + (INPUT_DB.1 - INPUT_DB.0) * part;
                axes.point(input, level(input))
            });
            points.collect()
        };
        if curve.has_dry() {
            painter.add(Shape::line(shape(&|db| curve.wet(db)), dim));
        }
        let strong = Stroke::new(2.0, accent);
        painter.add(Shape::line(shape(&|db| curve.output(db)), strong));

        let now = (self.controller.level_history(self.id)).map(|h| h.recent(DOT_SECONDS).level);
        if let Some(level) = now.filter(|level| *level > INPUT_DB.0) {
            let at = axes.point(level, curve.output(level));
            let edge = Stroke::new(1.0, visuals.extreme_bg_color);
            painter.circle(at, DOT, visuals.strong_text_color(), edge);
        }
    }
}
