//! The picture of the frequencies of the redux: the spectrum of the output, the
//! two cuts and a line at half of the new rate.

use eframe::egui::{self, CursorIcon, Rect, Sense, Ui, Vec2, pos2};
use sounder_dsp::effects::redux::{self, CUT_AFTER, CUT_BEFORE, RATE};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;
use crate::gui::theme::Palette;

/// The top and the bottom of the picture in dB.
const RANGE_DB: (f32, f32) = (12.0, -48.0);

/// The highest frequency of the picture in Hz.
const TOP_HZ: f32 = 20_000.0;

/// The space between the rows of the two handles in points.
const ROW: f32 = GRIP.y + 2.0;

impl Panel<'_> {
    /// Show the gain of the cuts over the frequency.
    pub(super) fn tone_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let spectrum = self.parts.controller.spectrum(self.parts.id);
        let rate = self.sample_rate;
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[0.0, -12.0, -24.0],
            foot: 2.0 * ROW,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let cuts = [CUT_BEFORE, CUT_AFTER].map(|index| self.parts.values[index]);
        let (response, axes) = plot.show(ui, |hz| {
            cuts.iter().map(|cut| redux::cut_db(*cut, hz, rate)).sum()
        });
        response.widget_info(|| {
            let text = "Redux frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "Line: the gain of both cuts. Filled area: the spectrum after the device. Colored \
             area: over half of the Rate. Sound there folds back to lower pitches.\nRight-click \
             for the menu.",
        );
        self.half_line(ui, &axes, actions);
        self.cut_handles(ui, &axes, actions);
    }

    /// Show the line at half of the new rate. A drag changes the rate.
    fn half_line(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let info = &parts.infos[RATE];
        let half = (parts.values[RATE] / 2.0).min(TOP_HZ);
        let over = axes.rect.with_min_x(axes.x(half));
        let warning = Palette::of_ui(ui).warning.gamma_multiply(0.12);
        ui.painter_at(axes.rect).rect_filled(over, 0.0, warning);
        let line = picture::split_line(
            ui,
            axes,
            parts.part_id("half line"),
            half,
            || "Half rate line".to_owned(),
            || info.to_normalized(parts.values[RATE]),
        );
        if let Some(hz) = line.hz {
            // The right edge of the picture is the full rate.
            let rate = if hz >= TOP_HZ { info.max } else { 2.0 * hz };
            actions.extend(parts.drag_to(ui, RATE, rate));
        }
        if line.response.double_clicked() {
            actions.extend(parts.reset("Reset value", &[RATE]));
        }
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        parts.learn_menu(&line.response, &[RATE], actions, menu);
        let text = format!("Rate {}", parts.text(RATE));
        if line.hot {
            picture::tag(ui, axes.rect, line.grip, text.clone());
        }
        line.response.hint_with(|| {
            format!(
                "{text}: the line is at half of it. Sound to the right of the line folds back.\n\
                 Drag to change. Shift: fine steps. Double-click: {}.",
                info.format(info.default)
            )
        });
    }

    /// Show the handles "1" (cut before the steps) and "2" (cut after them) at the bottom.
    fn cut_handles(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let rect: Rect = axes.rect;
        let bottom = rect.bottom() - GRIP.y / 2.0;
        for (index, name, text, row, help) in [
            (
                CUT_BEFORE,
                "Cut before handle",
                "1",
                1.0,
                "the high cut before the steps. At the right edge it is off",
            ),
            (
                CUT_AFTER,
                "Cut after handle",
                "2",
                0.0,
                "the high cut after the steps. At the right edge it is off",
            ),
        ] {
            let at = pos2(axes.x(self.parts.values[index]), bottom - row * ROW);
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off: self.is_off(index),
                cursor: CursorIcon::ResizeHorizontal,
            };
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
            let shown = self.parts.handle(ui, rect, &spot, at, actions, menu);
            if let Some(place) = shown.place {
                actions.extend(self.parts.drag_to(ui, index, axes.hz(place.x)));
            }
            self.parts.explain(ui, rect, shown, &spot, help);
        }
    }
}
