//! The picture of the steps of the redux: a sine through the real device, with
//! the handle of the bits.

use eframe::egui::{self, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::effects::redux::{self, BITS};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::Spot;

/// The space over and under a full sample in points.
const MARGIN: f32 = 6.0;

impl Panel<'_> {
    /// Show two periods of a full sine after the device.
    pub(super) fn step_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let text = "Redux step picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        if ui.is_rect_visible(rect) {
            self.paint_steps(ui, rect);
        }
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "A loud sine of 400 Hz after the device (5 ms). Weak line: the sine before it. The \
             height of a step comes from Bits, its length from Rate.\nRight-click for the menu.",
        );
        self.bits_handle(ui, rect, actions);
    }

    /// Paint the sine and the output of the device.
    fn paint_steps(&self, ui: &Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        painter.hline(rect.x_range(), rect.center().y, Stroke::new(1.0, line));
        let sound = redux::picture(&self.parts.values, self.sample_rate);
        let last = sound.len().max(2) as f32 - 1.0;
        let half = rect.height() / 2.0 - MARGIN;
        let at = |n: usize, y: f32| -> Pos2 {
            let x = rect.left() + rect.width() * n as f32 / last;
            pos2(x, rect.center().y - y * half)
        };
        let of = |side: usize| -> Vec<Pos2> {
            let points = sound.iter().enumerate();
            points.map(|(n, frame)| at(n, frame[side])).collect()
        };
        let weak = Stroke::new(1.0, dim_color(visuals));
        painter.add(Shape::line(of(0), weak));
        let strong = Stroke::new(1.5, visuals.selection.stroke.color);
        painter.add(Shape::line(of(1), strong));
    }

    /// Show the handle "B" of the bits at the right edge.
    fn bits_handle(&self, ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
        let info = &self.parts.infos[BITS];
        // The box stays in the picture, so its range is a box shorter.
        let (bottom, range) = (rect.bottom() - GRIP.y / 2.0, rect.height() - GRIP.y);
        let part = info.to_normalized(self.parts.values[BITS]);
        let at = pos2(rect.right() - GRIP.x / 2.0, bottom - range * part);
        let spot = Spot {
            name: "Bits handle",
            text: "B",
            at,
            index: BITS,
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = self.parts.handle(ui, rect, &spot, at, actions, menu);
        if let Some(place) = shown.place {
            let value = info.from_normalized((bottom - place.y) / range);
            actions.extend(self.parts.drag_to(ui, BITS, value));
        }
        let help = "up gives more and smaller steps";
        self.parts.explain(ui, rect, shown, &spot, help);
    }
}
