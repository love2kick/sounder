//! The keys of the steps: the arrows select a step and change it while the pointer is on the steps.

use eframe::egui::{Key, Modifiers, Rect, Stroke, StrokeKind, Ui};
use sounder_mdrc::{TableStep, WaveStep};

use super::bars::BarStep;
use super::editor::{Editor, column};
use super::waves::{ROWS, is_lit, with_button};
use crate::gui::actions::Action;
use crate::gui::drawn_steps::Drawn;
use crate::gui::{panel_window, picture};

/// The part of the numbers of the drags that the keys use: a drag has the number of its frame.
const KEYS: u64 = 1 << 63;

/// The selected step with the selected button of a wave table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Selected {
    step: usize,
    row: usize,
}

/// Give `place` after a movement by `steps` in a row of `count` places.
fn moved(place: usize, steps: f32, count: usize) -> usize {
    let last = count.saturating_sub(1) as f32;
    (place as f32 + steps).clamp(0.0, last) as usize
}

impl<T: TableStep> Editor<'_, T> {
    /// Give the selected step, or `None` before the first selection.
    fn selection(&self, ui: &Ui) -> Option<Selected> {
        let selected = ui.data(|d| d.get_temp::<Selected>(self.id))?;
        let last = self.table.steps().len().saturating_sub(1);
        Some(Selected {
            step: selected.step.min(last),
            ..selected
        })
    }

    fn select(&self, ui: &Ui, selected: Selected) {
        ui.data_mut(|d| d.insert_temp(self.id, selected));
    }

    /// Select the last step that a drag draws.
    pub(super) fn select_drawn(&self, ui: &Ui, drawn: &Drawn, step_at: impl Fn(f32) -> usize) {
        let old = self.selection(ui).unwrap_or_default();
        let step = step_at(drawn.at().x);
        self.select(ui, Selected { step, ..old });
    }

    /// Paint a line around the selected step in `rect`.
    pub(super) fn show_selection(&self, ui: &Ui, rect: Rect) {
        if let Some(Selected { step, .. }) = self.selection(ui) {
            let cell = column(rect, self.table.steps().len(), step);
            let line = Stroke::new(1.0, ui.visuals().selection.stroke.color);
            ui.painter()
                .rect_stroke(cell, 2.0, line, StrokeKind::Inside);
        }
    }

    /// Take Left, Right, Insert and Delete while the pointer is on the steps in `rect`. Give the
    /// selected step and the other keys. The first key selects the first step only.
    fn step_keys(
        &self,
        ui: &Ui,
        rect: Rect,
        actions: &mut Vec<Action>,
    ) -> Option<(Selected, picture::Keys)> {
        if !panel_window::takes_keys(ui, rect.intersect(ui.clip_rect())) {
            return None;
        }
        let keys = picture::keys(ui);
        let (adds, removes) = ui.input_mut(|input| {
            let mut has = |key| input.consume_key(Modifiers::NONE, key);
            let deletes = [has(Key::Delete), has(Key::Backspace)];
            (has(Key::Insert), deletes.contains(&true))
        });
        let has_key = keys.enter || adds || removes || keys.steps.iter().any(|n| *n != 0.0);
        if !has_key {
            return None;
        }
        let Some(mut selected) = self.selection(ui) else {
            self.select(ui, Selected::default());
            return None;
        };
        let count = self.table.steps().len();
        if adds {
            self.insert(selected.step, actions);
            selected.step += 1;
        } else if removes {
            self.remove(selected.step, actions);
        } else {
            selected.step = moved(selected.step, keys.steps[0], count);
            // A step out of view comes into view.
            let cell = column(rect, count, selected.step);
            if keys.steps[0] != 0.0 {
                ui.scroll_to_rect(cell, None);
            }
        }
        self.select(ui, selected);
        (!adds && !removes).then_some((selected, keys))
    }

    /// Put `new` in the place of the step `step`. Fast keys on one step are one undo step.
    fn change(&self, step: usize, new: T, actions: &mut Vec<Action>) {
        let mut steps = self.table.steps().to_vec();
        steps[step] = new;
        let stroke = Some(KEYS + step as u64);
        self.set(&steps, self.table.settings(), stroke, actions);
    }
}

impl<T: BarStep> Editor<'_, T> {
    /// Take the keys of the bars in `rect`: Up and Down change the value, Page Up and Page Down the
    /// moves (an octave in the pitch table), and Enter the kind.
    pub(super) fn bar_keys(&self, ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
        let Some((selected, keys)) = self.step_keys(ui, rect, actions) else {
            return;
        };
        let [_, up, page] = keys.steps;
        let mut step = self.table.steps()[selected.step];
        if keys.enter {
            step = step.of_kind((step.kind() + 1) % T::KINDS.len());
        }
        if up != 0.0 {
            step = step.nudged(up, keys.fine);
        }
        if page != 0.0 {
            step = if T::HAS_MOVES {
                let moves = f32::from(step.moves()) + page;
                step.with_moves(moves.clamp(1.0, 255.0) as u8)
            } else {
                step.nudged(12.0 * page, false)
            };
        }
        self.change(selected.step, step, actions);
    }
}

impl Editor<'_, WaveStep> {
    /// Take the keys of the buttons in `rect`: Up and Down select a button, Enter switches it.
    pub(super) fn wave_keys(&self, ui: &Ui, rect: Rect, actions: &mut Vec<Action>) {
        if let Some((mut selected, keys)) = self.step_keys(ui, rect, actions) {
            selected.row = moved(selected.row, -keys.steps[1], ROWS.len());
            self.select(ui, selected);
            if keys.enter {
                let step = self.table.steps()[selected.step];
                let new = with_button(step, selected.row, !is_lit(step, selected.row));
                self.change(selected.step, new, actions);
            }
        }
    }

    /// Give the step and the row of the selected button.
    pub(super) fn selected_button(&self, ui: &Ui) -> Option<(usize, usize)> {
        self.selection(ui).map(|s| (s.step, s.row))
    }
}

#[cfg(test)]
mod tests {
    use sounder_mdrc::{CutoffStep, PitchStep, PulseStep};

    use super::*;

    fn nudged<T: BarStep>(text: &str, count: f32, fine: bool) -> String {
        let step: T = text.parse().unwrap();
        step.nudged(count, fine).to_string()
    }

    #[test]
    fn the_keys_change_a_value_in_its_range() {
        assert_eq!(nudged::<PitchStep>("+7", 1.0, false), "+8");
        assert_eq!(nudged::<PitchStep>("+48", 12.0, false), "+48");
        assert_eq!(nudged::<PitchStep>("=0", -1.0, false), "=0");
        assert_eq!(nudged::<PitchStep>("k1", -1.0, false), "k1");
        assert_eq!(nudged::<PitchStep>("k8", 1.0, false), "k8");
        assert_eq!(nudged::<PulseStep>("=2048", 1.0, true), "=2049");
        assert_eq!(nudged::<PulseStep>("=10", -1.0, false), "=0");
        assert_eq!(nudged::<PulseStep>("=4095", 1.0, false), "=4095");
        assert_eq!(nudged::<PulseStep>("+24*40", 1.0, false), "+31*40");
        assert_eq!(nudged::<CutoffStep>("-60*8", -1.0, true), "-61*8");
        assert_eq!(nudged::<CutoffStep>("+1023", 1.0, false), "+1023");
    }

    #[test]
    fn a_selection_stops_at_the_ends() {
        assert_eq!(moved(0, -1.0, 4), 0);
        assert_eq!(moved(2, 1.0, 4), 3);
        assert_eq!(moved(3, 1.0, 4), 3);
        assert_eq!(moved(0, 1.0, 0), 0);
    }

    #[test]
    fn each_kind_knows_its_place() {
        fn assert_kinds<T: BarStep>() {
            for kind in 0..T::KINDS.len() {
                assert_eq!(T::default().of_kind(kind).kind(), kind);
            }
        }
        assert_kinds::<PitchStep>();
        assert_kinds::<PulseStep>();
        assert_kinds::<CutoffStep>();
    }
}
