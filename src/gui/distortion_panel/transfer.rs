//! The transfer curve of the selected band.

use eframe::egui::{self, CursorIcon, Rect, Sense, Ui, Vec2};
use sounder_dsp::effects::distortion::{BAND, Kind};
use sounder_ui::{handle, wheel};

use super::{DRIVE_PER_DRAG, NO_DRIVE, Panel};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::shape_picture;

/// The bias for one point of a drag on the transfer curve.
const BIAS_PER_DRAG: f32 = 0.01;

/// The shape for one point of the wheel.
const SHAPE_PER_POINT: f32 = 0.001;

impl Panel<'_> {
    /// Show the transfer curve of the selected band. A drag on it changes the
    /// drive and the bias.
    pub(super) fn transfer(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Transfer curve")
        });
        let place = &BAND[n];
        let kind = self.kind(n);
        if kind != Kind::Clean {
            let wheel = wheel::turn_points(ui, &response, response.id);
            if response.double_clicked() {
                let list = [place.drive, place.shape, place.bias];
                let changes = list.map(|index| (index, self.parts.infos[index].default));
                actions.push(self.edit("Reset curve", changes.to_vec()));
            } else if wheel != 0.0 {
                let shape = self.parts.values[place.shape] + wheel * SHAPE_PER_POINT;
                actions.extend(self.parts.roll_to(ui, place.shape, shape));
            } else if response.dragged() {
                let step = handle::drag_step(ui, &response);
                if step != Vec2::ZERO {
                    let changes = [
                        (place.drive, -step.y * DRIVE_PER_DRAG),
                        (place.bias, step.x * BIAS_PER_DRAG),
                    ]
                    .map(|(index, change)| {
                        let value = self.parts.values[index] + change;
                        (index, self.parts.moved_to(ui, index, value))
                    });
                    if changes
                        .iter()
                        .any(|(index, value)| self.parts.values[*index] != *value)
                    {
                        let changes = changes.to_vec();
                        actions.push(DeviceAction::Params(self.parts.id, changes).into());
                    }
                }
            }
        }
        if ui.is_rect_visible(rect) {
            self.paint_transfer(ui, rect, n);
        }
        response
            .on_hover_and_drag_cursor(CursorIcon::Move)
            .hint_with(|| {
                let text = match kind {
                    Kind::Clean => return NO_DRIVE.to_owned(),
                    Kind::Slew => " Slew acts on fast changes. The curve shows slow signals.",
                    _ => "",
                };
                format!(
                    "The output of band {} for each input level. The thick part is the level now.\
                     {text}\nDrag up and down: drive. Left and right: bias. Wheel: shape. \
                     Shift: fine steps. Double-click: defaults.",
                    n + 1
                )
            });
    }

    /// Paint the transfer curve of band `n`, from the input -1 to 1.
    fn paint_transfer(&self, ui: &Ui, rect: Rect, n: usize) {
        let transfer = self.response.transfer(n);
        let is_off = self.off_reason(n).is_some();
        let color = if is_off {
            sounder_ui::widgets::dim_color(ui.visuals())
        } else {
            ui.visuals().selection.stroke.color
        };
        let level = (self.parts.controller.scope() == Some(self.parts.id))
            .then(|| self.parts.controller.distortion_level((self.parts.id, n)))
            .flatten();
        // The level is after the drive, the axis is before it.
        let reach = (level.filter(|_| !is_off))
            .map(|db| sounder_core::level::db_to_gain(db) / transfer.drive);
        shape_picture::paint(ui, rect, color, reach, |x| transfer.at(x));
    }
}
