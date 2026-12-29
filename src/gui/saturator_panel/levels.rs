//! The output level of the saturator over its input level, with the handles of
//! the drive and of the output, and a dot at the level of now.

use eframe::egui::{self, CursorIcon, Sense, Stroke, Ui, Vec2, pos2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::saturator::{DRIVE, OUTPUT};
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

/// The level in dB of a fold that gives silence. It is under the picture.
const SILENCE_DB: f32 = -120.0;

impl Panel<'_> {
    /// Show the output level over the input level.
    pub(super) fn level_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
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
            self.paint_levels(ui, axes);
        }
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The input level goes from left to right (-48 to 12 dB), the output level from bottom \
             to top. Weak line: the sound without the curve. Light area: the drive brings the \
             sound over 0 dB. Dot: the level now, after Tone before.\nRight-click for the menu.",
        );
        let values = &self.parts.values;
        let (drive, output) = (values[DRIVE], values[OUTPUT]);
        let handles = [
            (
                "Output handle",
                "O",
                OUTPUT,
                pos2(rect.right() - GRIP.x / 2.0, axes.y(output)),
                CursorIcon::ResizeVertical,
                "the level of a full sample of the curve",
            ),
            (
                "Drive handle",
                "D",
                DRIVE,
                axes.point(-drive, self.output_db(-drive).max(LEVELS_DB.0)),
                CursorIcon::ResizeHorizontal,
                "the drive brings an input level at the handle to 0 dB",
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
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
            let shown = self.parts.handle(ui, rect, &spot, at, actions, menu);
            if let Some(place) = shown.place {
                let value = if index == DRIVE {
                    -axes.input(place.x)
                } else {
                    axes.output(place.y)
                };
                actions.extend(self.parts.drag_to(ui, index, value));
            }
            self.parts.explain(ui, rect, shown, &spot, help);
        }
    }

    /// Give the output level in dB for the input level `db`: the louder side of
    /// an uneven curve.
    fn output_db(&self, db: f32) -> f32 {
        let x = db_to_gain(db);
        let peak = self.transfer.at(x).abs().max(self.transfer.at(-x).abs());
        gain_to_db(peak).max(SILENCE_DB)
    }

    /// Paint the grid, the curves and the dot.
    fn paint_levels(&self, ui: &Ui, axes: Axes) {
        let drive = self.parts.values[DRIVE];
        axes.grid(ui, (-drive, LEVELS_DB.1), &LINES_DB);
        let painter = ui.painter_at(axes.rect);
        axes.curve(&painter, axes.dim(ui), |db| {
            gain_to_db(self.transfer.straight(db_to_gain(db)).abs()).max(SILENCE_DB)
        });
        let strong = Stroke::new(2.0, ui.visuals().selection.stroke.color);
        axes.curve(&painter, strong, |db| self.output_db(db));
        if let Some(level) = self.level.filter(|level| *level > LEVELS_DB.0) {
            axes.dot(ui, level, self.output_db(level));
        }
    }
}
