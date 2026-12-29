//! The steps of the wave table: a column of buttons for each step.

use eframe::egui::{Align2, Rect, Role, Sense, Stroke, Ui, WidgetInfo, pos2};
use sounder_mdrc::{WaveStep, Waves};

use super::editor::{Editor, column, step_at};
use crate::gui::actions::Action;
use crate::gui::drawn_steps;
use crate::gui::info::Hint;
use crate::gui::text::small_font;

/// The rows from the top: the four waves, the three switches and the wave of the knobs.
pub(super) const ROWS: [&str; 8] = [
    "Tri", "Saw", "Pulse", "Noise", "Ring", "Sync", "Test", "Knobs",
];

/// Tell if the button `row` of `step` is lit.
pub(super) fn is_lit(step: WaveStep, row: usize) -> bool {
    match row {
        0..4 => (step.waves).is_some_and(|waves| waves.has(Waves::from_bits(1 << row))),
        4 => step.ring,
        5 => step.sync,
        6 => step.test,
        _ => step.waves.is_none(),
    }
}

/// Give `step` with the button `row` on or off.
pub(super) fn with_button(mut step: WaveStep, row: usize, on: bool) -> WaveStep {
    match row {
        0..4 => {
            let old = step.waves.unwrap_or(Waves::OFF).bits() & !(1 << row);
            step.waves = Some(Waves::from_bits(old | u8::from(on) << row));
        }
        4 => step.ring = on,
        5 => step.sync = on,
        6 => step.test = on,
        // Off: no wave, until the user selects one.
        _ => {
            step.waves = if on {
                None
            } else {
                step.waves.or(Some(Waves::OFF))
            }
        }
    }
    step
}

impl Editor<'_, WaveStep> {
    /// Show the steps.
    pub(super) fn wave_grid(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let names = |ui: &Ui, rect: Rect| {
            let line = rect.height() / ROWS.len() as f32;
            for (row, name) in ROWS.into_iter().enumerate() {
                let y = rect.top() + line * (row as f32 + 0.5);
                let (font, color) = (small_font(ui.style()), ui.visuals().text_color());
                let at = pos2(rect.left() + 2.0, y);
                ui.painter()
                    .text(at, Align2::LEFT_CENTER, name, font, color);
            }
        };
        self.grid(
            ui,
            names,
            |ui, rect, actions| {
                self.wave_keys(ui, rect, actions);
                self.buttons(ui, rect, actions);
            },
            actions,
        );
    }

    /// Show the buttons of all steps in `rect` and take the drag over them.
    fn buttons(&self, ui: &mut Ui, rect: Rect, actions: &mut Vec<Action>) {
        let id = self.id.with("waves");
        let response = ui.interact(rect, id, Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::labeled(Role::Image, true, "Wave steps"));
        self.paint_buttons(ui, rect);
        let steps = self.table.steps();
        let line = rect.height() / ROWS.len() as f32;
        let brush_id = id.with("brush");
        if let Some(drawn) = drawn_steps::drawn(ui, id.with("draw"), rect, &response) {
            let at = |x: f32| step_at(rect, steps.len(), x);
            let way = drawn.steps(at);
            self.select_drawn(ui, &drawn, at);
            if drawn.starts
                && let Some((step, y)) = way.first()
            {
                // The first button tells the row and if the drag switches on or off.
                let row = (((y - rect.top()) / line) as usize).min(ROWS.len() - 1);
                let brush = (row, !is_lit(steps[*step], row));
                ui.data_mut(|d| d.insert_temp(brush_id, brush));
            }
            let brush = ui.data(|d| d.get_temp::<(usize, bool)>(brush_id));
            if let Some((row, on)) = brush {
                let mut new = steps.to_vec();
                for (step, _) in way {
                    new[step] = with_button(new[step], row, on);
                }
                let settings = self.table.settings();
                self.set(&new, settings, Some(drawn.stroke), actions);
            }
        }
        self.step_menu(&response, rect, &[], actions);
        response.hint(
            "Click a wave or a switch of a step. Drag sideways: the same for more steps. Knobs: the \
             wave, the ring modulation and the sync of the page \"Sound\". Test: the oscillator rests. \
             Arrows and Enter: select a button and switch it. Right-click: more.",
        );
    }

    fn paint_buttons(&self, ui: &Ui, rect: Rect) {
        let visuals = ui.visuals();
        let painter = ui.painter();
        let line = rect.height() / ROWS.len() as f32;
        let edge = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let strong = Stroke::new(2.0, visuals.strong_text_color());
        let selected = self.selected_button(ui);
        let steps = self.table.steps();
        for (n, step) in steps.iter().enumerate() {
            let column = column(rect, steps.len(), n);
            for row in 0..ROWS.len() {
                let top = rect.top() + line * row as f32;
                let cell = Rect::from_x_y_ranges(column.x_range(), top..=top + line).shrink(1.0);
                let fill = if is_lit(*step, row) {
                    visuals.selection.bg_fill
                } else {
                    visuals.extreme_bg_color
                };
                let kind = eframe::egui::StrokeKind::Inside;
                let is_selected = selected == Some((n, row));
                let edge = if is_selected { strong } else { edge };
                painter.rect(cell, 2.0, fill, edge, kind);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_goes_on_and_off() {
        let start: WaveStep = "TPr".parse().unwrap();
        for row in 0..7 {
            let on = with_button(start, row, true);
            assert!(is_lit(on, row));
            assert!(!is_lit(with_button(on, row, false), row), "{row}");
        }
        assert_eq!(with_button(start, 1, true).to_string(), "TSPr");
        // The knobs and the own waves of a step exclude each other.
        let knobs = with_button(start, 7, true);
        assert_eq!(knobs.to_string(), ".r");
        assert_eq!(with_button(knobs, 7, false).to_string(), "-r");
        assert_eq!(with_button(knobs, 3, true).to_string(), "Nr");
    }
}
