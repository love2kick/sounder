//! The picture of the curve of the saturator after the drive, and the points
//! of the curve "Free".

use eframe::egui::{self, CursorIcon, Sense, Ui, Vec2};
use sounder_core::level::db_to_gain;
use sounder_dsp::effects::saturator::{INPUTS, POINT};

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::Spot;
use crate::gui::shape_picture::{self, ShapeAxes};

impl Panel<'_> {
    /// Show the output of the curve for each sample after the drive.
    pub(super) fn shape_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let text = "Saturator curve picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The curve: the input after the drive goes from left to right (-100 to 100 %), the \
             output from bottom to top. Thick part: the level now. With \"Free\" you drag the \
             points.\nRight-click for the menu.",
        );
        let color = ui.visuals().selection.stroke.color;
        let reach = self.level.map(|db| db_to_gain(db) * self.transfer.drive);
        let axes = shape_picture::paint(ui, rect, color, reach, |x| self.transfer.shape(x));
        if self.is_free() {
            for n in 0..INPUTS.len() {
                self.point(ui, rect, axes, n, actions);
            }
        }
    }

    /// Show the handle of point `n` of the free curve. With the mirror, the
    /// point on the other side makes the opposite move.
    fn point(
        &self,
        ui: &Ui,
        rect: egui::Rect,
        axes: ShapeAxes,
        n: usize,
        actions: &mut Vec<Action>,
    ) {
        let parts = &self.parts;
        let (index, other) = (POINT + n, POINT + INPUTS.len() - 1 - n);
        let at = axes.point(INPUTS[n], parts.values[index]);
        let spot = Spot {
            name: parts.infos[index].name,
            text: "",
            at,
            index,
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let is_mirrored = self.is_mirrored(ui);
        let both = [index, other];
        let resets = if is_mirrored { &both[..] } else { &both[..1] };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, rect, &spot, (at, resets), actions, menu);
        if let Some(place) = shown.place {
            let to = parts.infos[index].clamp(axes.output(place.y));
            let mut changes = vec![(index, to)];
            if is_mirrored {
                let step = to - parts.values[index];
                changes.push((other, parts.infos[other].clamp(parts.values[other] - step)));
            }
            actions.push(DeviceAction::Params(parts.id, changes).into());
        }
        let help = if is_mirrored {
            "the output of the curve at this input. The other side moves too (Mirror)"
        } else {
            "the output of the curve at this input"
        };
        parts.explain(ui, rect, shown, &spot, help);
    }
}
