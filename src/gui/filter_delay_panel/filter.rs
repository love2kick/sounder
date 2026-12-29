//! The picture of the frequencies: the filter of the selected line for the first and for the
//! fourth repeat, the other lines as weak curves, and the spectrum of the output.

use eframe::egui::{self, CursorIcon, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::effects::filter_delay::{FREQUENCY, LINES, QUALITY};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, FilterSpot, Spot};
use crate::gui::small_mono;

/// The top and the bottom of the picture in dB.
const RANGE_DB: (f32, f32) = (18.0, -48.0);

/// The repeat of the second curve.
const LATE: usize = 4;

/// The space between two points of a thin curve in points.
const STEP: f32 = 2.0;

impl Panel<'_> {
    /// Show the filter of the selected line over the frequency, with the handle "C" (frequency and Q).
    pub(super) fn filter_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let rate = self.rate;
        let spectrum = self.parts.controller.spectrum(self.parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[0.0, -12.0, -24.0, -36.0],
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let (response, axes) = plot.show(ui, |hz| self.response.db(self.line, hz, 1));
        response.widget_info(|| {
            let text = "Filter delay frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.turn_feedback(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "Line: the filter of the selected line for the first repeat. Thin line: the same for \
             the fourth repeat, without the feedback. Weak lines: the filters of the other lines. \
             Filled area: the spectrum after the device.\nWheel: feedback of the selected line. \
             Right-click for the menu.",
        );
        if ui.is_rect_visible(axes.rect) {
            let accent = ui.visuals().selection.stroke.color;
            let weak = ui.visuals().text_color().gamma_multiply(0.35);
            for line in (0..LINES).filter(|line| *line != self.line) {
                paint_curve(ui, &axes, Stroke::new(1.0, weak), |hz| {
                    self.response.db(line, hz, 1)
                });
            }
            let late = Stroke::new(1.0, accent.gamma_multiply(0.7));
            paint_curve(ui, &axes, late, |hz| self.response.db(self.line, hz, LATE));
        }
        self.filter_handle(ui, &axes, actions);
    }

    /// Show the handle of the frequency (left and right) and of the quality (up and down).
    fn filter_handle(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let both = [self.index(FREQUENCY), self.index(QUALITY)];
        let quality = &parts.infos[both[1]];
        let part = quality.to_normalized(parts.values[both[1]]);
        let values = (parts.values[both[0]], part);
        let at = FilterSpot::place(axes, values);
        let spot = Spot {
            name: "Line filter handle",
            text: "C",
            at,
            index: both[0],
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            let (hz, to) = FilterSpot::values(axes, values, place);
            let mut changes = Vec::new();
            if hz != values.0 {
                changes.push((both[0], parts.settle(ui, both[0], hz)));
            }
            if to != part {
                let to = quality.from_normalized(to.clamp(0.0, 1.0));
                changes.push((both[1], parts.settle(ui, both[1], to)));
            }
            if !changes.is_empty() {
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        self.turn_feedback(ui, &shown.response, actions);
        let text = format!("{} · Q {}", parts.text(both[0]), parts.text(both[1]));
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Filter of line {}: {text}\nDrag left and right for the frequency, up and down \
                 for the Q. Shift: fine steps. Wheel: feedback. Double-click: the default values.",
                self.line + 1
            )
        });
    }
}

/// Paint a thin curve of a level in dB.
fn paint_curve(ui: &Ui, axes: &FrequencyAxes, stroke: Stroke, db: impl Fn(f32) -> f32) {
    let rect = axes.rect;
    let count = (rect.width() / STEP) as usize;
    let line = (0..=count)
        .map(|n| rect.left() + n as f32 * STEP)
        .map(|x| pos2(x, axes.y(db(axes.hz(x)))));
    ui.painter_at(rect).add(Shape::line(line.collect(), stroke));
}
