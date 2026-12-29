//! The transfer curve of the clipper with the handles of the gain, the ceiling
//! and the knee, and a dot at the level of now.

use eframe::egui::{self, CursorIcon, Sense, Stroke, Ui, Vec2, pos2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::clipper::{self, CEILING, GAIN, KNEE};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::Spot;
use crate::gui::transfer_picture::Axes;

/// The input levels in dB at the left and at the right edge, and the output
/// levels at the bottom and at the top.
const LEVELS_DB: (f32, f32) = (-48.0, 12.0);

/// The levels in dB with a line.
const LINES_DB: [f32; 4] = [-36.0, -24.0, -12.0, 0.0];

impl Panel<'_> {
    /// Show the output level over the input level.
    pub(super) fn clip_curve(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let axes = Axes {
            rect,
            input_db: LEVELS_DB,
            output_db: LEVELS_DB,
        };
        response.widget_info(|| {
            let text = "Transfer curve picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        if ui.is_rect_visible(rect) {
            self.paint_clip(ui, axes);
        }
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The input level goes from left to right (-48 to 12 dB), the output level from bottom \
             to top. Weak line: the sound without the clip. Light area: the clip bends or cuts the \
             sound. Dot: the level of the input now.\nRight-click for the menu.",
        );
        self.clip_handles(ui, axes, actions);
    }

    /// Give the input level in dB at which the curve starts to bend.
    fn bend_start(&self) -> f32 {
        let values = &self.parts.values;
        let start = gain_to_db(1.0 - values[KNEE]);
        (values[CEILING] - values[GAIN] + start).max(LEVELS_DB.0)
    }

    /// Show the handles "K" (knee), "C" (ceiling) and "G" (gain).
    fn clip_handles(&self, ui: &Ui, axes: Axes, actions: &mut Vec<Action>) {
        let (rect, values) = (axes.rect, &self.parts.values);
        let (gain, ceiling) = (values[GAIN], values[CEILING]);
        let handles = [
            (
                "Knee handle",
                "K",
                KNEE,
                pos2(axes.x(self.bend_start()), rect.bottom()),
                CursorIcon::ResizeHorizontal,
                "the soft bend before the ceiling starts here",
            ),
            (
                "Ceiling handle",
                "C",
                CEILING,
                pos2(rect.right() - GRIP.x / 2.0, axes.y(ceiling)),
                CursorIcon::ResizeVertical,
                self.places.line.help,
            ),
            (
                "Gain handle",
                "G",
                GAIN,
                axes.point(ceiling - gain, ceiling),
                CursorIcon::ResizeHorizontal,
                "an input level at the handle reaches the ceiling",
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
                let value = match index {
                    // The part of the ceiling at which the bend starts gives the knee.
                    KNEE => 1.0 - db_to_gain(axes.input(place.x) + gain - ceiling),
                    CEILING => axes.output(place.y),
                    _ => ceiling - axes.input(place.x),
                };
                actions.extend(self.parts.drag_to(ui, index, value));
            }
            self.parts.explain(ui, rect, shown, &spot, help);
        }
    }

    /// Paint the grid, the curves, the ceiling and the dot.
    fn paint_clip(&self, ui: &Ui, axes: Axes) {
        let values = &self.parts.values;
        axes.grid(ui, (self.bend_start(), LEVELS_DB.1), &LINES_DB);
        let painter = ui.painter_at(axes.rect);
        let dim = axes.dim(ui);
        painter.hline(axes.rect.x_range(), axes.y(values[CEILING]), dim);
        axes.curve(&painter, dim, |db| {
            gain_to_db(clipper::uncut(values, db_to_gain(db)))
        });
        let output = |db: f32| gain_to_db(clipper::transfer(values, db_to_gain(db)));
        let strong = Stroke::new(2.0, ui.visuals().selection.stroke.color);
        axes.curve(&painter, strong, output);
        // The engine reports the level of the input for the dot.
        let status = self.parts.controller.device_status(self.parts.id);
        let level = status.map(|status| status.display);
        if let Some(level) = level.filter(|level| *level > LEVELS_DB.0) {
            axes.dot(ui, level, output(level));
        }
    }
}
