//! The picture of the filter of the repeats over the spectrum of the output.

use eframe::egui::{self, CursorIcon, Sense, Ui, Vec2};
use sounder_dsp::effects::beat_repeat::{FILTER, FREQUENCY, QUALITY};
use sounder_ui::graphs::FrequencyPlot;

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, FilterSpot, Spot};
use crate::gui::small_mono;

/// The top and the bottom of the picture in dB.
const RANGE_DB: (f32, f32) = (18.0, -48.0);

impl Panel<'_> {
    /// Show the filter with the handle "F" (frequency and Q).
    pub(super) fn filter_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let rate = parts.controller.sample_rate().unwrap_or(48_000) as f32;
        let spectrum = parts.controller.spectrum(parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[0.0, -12.0, -24.0, -36.0],
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let (response, axes) = plot.show(ui, |hz| self.plan.filter_db(hz).unwrap_or(0.0));
        response.widget_info(|| {
            let text = "Beat repeat filter picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.turn_chance(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "Line: the filter of the repeats. The input has no filter. Filled area: the spectrum \
             after the device.\nWheel: chance. Right-click for the menu.",
        );

        let both = [FREQUENCY, QUALITY];
        let quality = &parts.infos[QUALITY];
        let part = quality.to_normalized(parts.values[QUALITY]);
        let values = (parts.values[FREQUENCY], part);
        let at = FilterSpot::place(&axes, values);
        let is_off = !self.is_on(FILTER);
        let spot = Spot {
            name: "Repeat filter handle",
            text: "F",
            at,
            index: FREQUENCY,
            is_off,
            cursor: CursorIcon::Move,
        };
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            let (hz, to) = FilterSpot::values(&axes, values, place);
            if (hz, to) != values {
                // Both values in each step: the drag is one undo step.
                let to = quality.from_normalized(to.clamp(0.0, 1.0));
                let quality = parts.settle(ui, QUALITY, to);
                let changes = vec![
                    (FREQUENCY, parts.settle(ui, FREQUENCY, hz)),
                    (QUALITY, quality),
                ];
                actions.push(DeviceAction::Params(parts.id, changes).into());
            }
        }
        self.turn_chance(ui, &shown.response, actions);
        let text = format!("{} · Q {}", parts.text(FREQUENCY), parts.text(QUALITY));
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            let off = if is_off {
                "\nThe filter is off: choose a type over the picture."
            } else {
                ""
            };
            format!(
                "Filter of the repeats: {text}\nDrag left and right for the frequency, up and \
                 down for the Q. Shift: fine steps. Double-click: the default values.{off}"
            )
        });
    }
}
