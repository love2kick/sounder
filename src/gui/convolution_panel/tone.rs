//! The picture of the shelves and the cuts of the wet sound, with their handles.

use eframe::egui::{self, CursorIcon, Rect, Sense, Ui, Vec2, pos2};
use sounder_dsp::effects::convolution::{
    HIGH_CUT, HIGH_FREQ, HIGH_GAIN, LOW_CUT, LOW_FREQ, LOW_GAIN, Response,
};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::GRIP;

use super::super::small_mono;
use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};

/// The top and the bottom of the picture in dB: the range of the shelves and
/// room for the handles of the cuts.
const RANGE_DB: (f32, f32) = (15.0, -33.0);

impl Panel<'_> {
    /// Show the gain of the wet sound over the frequency.
    pub(super) fn tone_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let curve = Response::new(&self.parts.values, self.rate);
        let curve = |hz: f32| curve.db(hz);
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[12.0, 0.0, -12.0, -24.0],
            foot: GRIP.y + 1.0,
            part: Some(&curve),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let (response, axes) = plot.show(ui, curve);
        response.widget_info(|| {
            let text = "Impulse frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The tone of the wet sound: two shelves and two cuts.\nRight-click for the menu.",
        );
        let mut tags = Vec::new();
        self.cut_handles(ui, &axes, &mut tags, actions);
        self.shelf_handles(ui, &axes, &mut tags, actions);
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Show the handles of the two cuts at the bottom of the picture.
    fn cut_handles(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        for (index, name, text) in [
            (LOW_CUT, "Low cut handle", "<"),
            (HIGH_CUT, "High cut handle", ">"),
        ] {
            let is_off = self.is_default(index);
            let y = axes.rect.bottom() - GRIP.y / 2.0;
            let at = pos2(axes.x(self.parts.values[index]), y);
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off,
                cursor: CursorIcon::ResizeHorizontal,
            };
            let shown = self.handle(ui, axes.rect, &spot, at, actions);
            if let Some(place) = shown.place {
                actions.extend(self.parts.drag_to(ui, index, axes.hz(place.x)));
            }
            let value = if is_off {
                "off".to_owned()
            } else {
                self.parts.text(index)
            };
            let name = self.parts.infos[index].name;
            if shown.hot {
                tags.push((shown.grip, format!("{name} {value}")));
            }
            shown.response.hint_with(|| {
                format!(
                    "{name} of the wet sound: {value}\nDrag: frequency. At the edge of the \
                     picture it is off. Shift: fine steps. Double-click: off."
                )
            });
        }
    }

    /// Show the handles "L" (low shelf) and "H" (high shelf).
    fn shelf_handles(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        for (freq, gain, name, text) in [
            (LOW_FREQ, LOW_GAIN, "Low shelf handle", "L"),
            (HIGH_FREQ, HIGH_GAIN, "High shelf handle", "H"),
        ] {
            let at = axes.point(self.parts.values[freq], self.parts.values[gain]);
            let spot = Spot {
                name,
                text,
                at,
                index: gain,
                is_off: self.is_default(gain),
                cursor: CursorIcon::Move,
            };
            let shown = self.handle(ui, axes.rect, &spot, at, actions);
            if let Some(place) = shown.place {
                let part = (place.y - axes.rect.top()) / axes.rect.height();
                let db = axes.top_db + (axes.bottom_db - axes.top_db) * part;
                actions.push(self.set_both([
                    (freq, self.parts.settle(ui, freq, axes.hz(place.x))),
                    (gain, self.parts.settle(ui, gain, db)),
                ]));
            }
            let [hz, db] = [freq, gain].map(|index| self.parts.text(index));
            let name = self.parts.infos[gain].name;
            if shown.hot {
                tags.push((shown.grip, format!("{name} {db} · {hz}")));
            }
            let side = if gain == LOW_GAIN { "under" } else { "above" };
            shown.response.hint_with(|| {
                format!(
                    "{name} {db} {side} {hz}\nDrag: frequency and gain of the wet sound. Shift: \
                     fine steps. Double-click: {}.",
                    self.default_text(gain)
                )
            });
        }
    }
}
