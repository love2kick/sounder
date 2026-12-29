//! The picture of the transfer curve with the handles of the threshold, the
//! ratio and the knee, and a dot at the level of now.

use eframe::egui::{self, CursorIcon, Response, Sense, Stroke, Ui, Vec2, pos2};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::Spot;
use crate::gui::transfer_picture::Axes;

/// The input levels in dB at the left and at the right edge.
const INPUT_DB: (f32, f32) = (-66.0, 12.0);

/// The output levels in dB at the bottom and at the top. The bottom is lower
/// than the left edge: so the knee has its own row under the threshold.
const OUTPUT_DB: (f32, f32) = (-72.0, 12.0);

/// The levels in dB with a line.
const LINES_DB: [f32; 5] = [-48.0, -36.0, -24.0, -12.0, 0.0];

/// The time in seconds whose highest level the dot shows.
const DOT_SECONDS: f32 = 0.04;

impl Panel<'_> {
    /// Show the output level over the input level.
    pub(super) fn transfer_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let axes = Axes {
            rect,
            input_db: INPUT_DB,
            output_db: OUTPUT_DB,
        };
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
                actions.extend(match text {
                    "K" => {
                        self.parts
                            .drag_to(ui, index, 2.0 * (axes.input(place.x) - curve.threshold))
                    }
                    "R" => {
                        let (level, wet) = (axes.input(right), axes.output(place.y));
                        let ratio = curve.ratio_through(level, wet);
                        if self.is_glue {
                            Some(self.set_ratio(ratio))
                        } else {
                            self.parts.drag_to(ui, index, ratio)
                        }
                    }
                    _ => self.parts.drag_to(ui, index, axes.input(place.x)),
                });
            }
            self.parts.explain(ui, rect, shown, &spot, help);
        }
    }

    /// Paint the grid, the knee, the curves and the dot.
    fn paint_curve(&self, ui: &Ui, axes: Axes) {
        let curve = &self.curve;
        let half = curve.knee / 2.0;
        let knee = (curve.threshold - half, curve.threshold + half);
        axes.grid(ui, knee, &LINES_DB);
        let painter = ui.painter_at(axes.rect);
        let dim = axes.dim(ui);
        painter.vline(axes.x(curve.threshold), axes.rect.y_range(), dim);
        if curve.has_dry() {
            axes.curve(&painter, dim, |db| curve.wet(db));
        }
        let strong = Stroke::new(2.0, ui.visuals().selection.stroke.color);
        axes.curve(&painter, strong, |db| curve.output(db));

        let history = self.parts.controller.level_history(self.parts.id);
        let now = history.map(|h| h.recent(DOT_SECONDS).level);
        if let Some(level) = now.filter(|level| *level > INPUT_DB.0) {
            axes.dot(ui, level, curve.output(level));
        }
    }
}
