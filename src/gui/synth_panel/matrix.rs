//! The matrix of the synth: its page, the actions of its slots and its items in the menu of a knob.

use eframe::egui::{self, Button, ComboBox, RichText, ScrollArea, Sense, Ui};
use sounder_dsp::synth2 as s2;
use sounder_engine::TrackId;
use sounder_ui::cell;
use sounder_ui::format::{SIGNED_PERCENT_CHARS, signed_percent};

use super::Panel;
use crate::controller::LearnTarget;
use crate::gui::actions::{Action, InstrumentAction};
use crate::gui::info::Hint;

/// The amount of a new matrix slot.
const NEW_AMOUNT: f32 = 0.5;

/// Give the action that puts `source` on parameter `index` in the first free
/// slot with [`NEW_AMOUNT`], or `None` if no slot is free or the matrix
/// cannot modulate the parameter.
fn add_slot(track: TrackId, values: &[f32], source: usize, index: usize) -> Option<Action> {
    let slot = s2::free_slot(values)?;
    let target = s2::target_step(index)?;
    Some(fill_slot(track, slot, (source, target, NEW_AMOUNT)))
}

/// Give the action that clears matrix slot `slot`.
fn clear_slot(track: TrackId, slot: usize) -> Action {
    fill_slot(track, slot, (0, 0, 0.0))
}

/// Give the action that writes matrix slot `slot` and turns it on.
fn fill_slot(track: TrackId, slot: usize, (source, target, amount): (usize, usize, f32)) -> Action {
    let values = vec![
        (s2::slot_param(slot, s2::SOURCE), source as f32),
        (s2::slot_param(slot, s2::TARGET), target as f32),
        (s2::slot_param(slot, s2::AMOUNT), amount),
        (s2::SLOT_ON1 + slot, 1.0),
    ];
    InstrumentAction::Params(track, values).into()
}

/// Show the items "Modulate in the matrix" and "Remove … modulation" in the right-click menu of a knob.
pub(super) fn modulate_menu(
    ui: &mut Ui,
    track: TrackId,
    values: &[f32],
    index: usize,
    actions: &mut Vec<Action>,
) {
    if s2::target_step(index).is_none() {
        return;
    }
    ui.separator();
    let free = s2::free_slot(values).is_some();
    ui.add_enabled_ui(free, |ui| {
        ui.menu_button("Modulate in the matrix", |ui| {
            for (source, name) in s2::SOURCE_NAMES.iter().enumerate().skip(1) {
                if ui.button(*name).clicked() {
                    actions.extend(add_slot(track, values, source, index));
                    ui.close();
                }
            }
        })
    })
    .response
    .on_disabled_hover_text("All 16 slots of the matrix are in use");
    for modulation in s2::modulations(values).filter(|m| m.target == index) {
        let text = format!("Remove {} modulation", s2::SOURCE_NAMES[modulation.source]);
        if ui.button(text).clicked() {
            actions.push(clear_slot(track, modulation.slot));
            ui.close();
        }
    }
}

impl<L, A> Panel<'_, L, A>
where
    L: Fn(usize) -> Option<LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    /// Show the used slots of the matrix in a table, and a button for a new slot.
    pub(super) fn matrix_page(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let track = self.track;
        let used: Vec<usize> = (0..s2::SLOTS)
            .filter(|&slot| {
                self.values[s2::slot_param(slot, s2::SOURCE)] > 0.5
                    || self.values[s2::slot_param(slot, s2::TARGET)] > 0.5
            })
            .collect();
        ScrollArea::vertical()
            .id_salt(("synth2 matrix", track.0))
            .max_height(190.0)
            .show(ui, |ui| {
                egui::Grid::new(("synth2 matrix grid", track.0))
                    .num_columns(6)
                    .striped(true)
                    .show(ui, |ui| {
                        for header in ["On", "Slot", "Source", "Target", "Amount", ""] {
                            ui.label(RichText::new(header).small().strong());
                        }
                        ui.end_row();
                        for slot in used {
                            self.matrix_row(ui, slot, actions);
                            ui.end_row();
                        }
                    });
            });
        self.new_slot_button(ui, actions);
    }

    /// Show the button that adds a slot.
    fn new_slot_button(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let free = s2::free_slot(self.values);
        if ui
            .add_enabled(free.is_some(), Button::new("+ Slot"))
            .why("+ Slot: all 16 slots are in use. Remove a slot first")
            .hint("Add a slot: LFO 1 on the cutoff of filter 1. Change the source and the target in the table.")
            .clicked()
            && let Some(slot) = free
        {
            let target = s2::target_step(s2::FILTER1 + s2::CUTOFF).unwrap_or(0);
            actions.push(fill_slot(self.track, slot, (s2::SRC_LFO1, target, 0.25)));
        }
    }

    /// Show one row of the matrix table.
    fn matrix_row(&self, ui: &mut Ui, slot: usize, actions: &mut Vec<Action>) {
        let track = self.track;
        let on_index = s2::SLOT_ON1 + slot;
        let mut on = self.values.get(on_index).is_none_or(|v| *v > 0.5);
        let switch = ui
            .checkbox(&mut on, "")
            .hint("Turn the slot off to hear the sound without it. The slot keeps its settings.");
        if self.knobs.attach(ui, &switch, on_index, actions) && switch.changed() {
            let value = if on { 1.0 } else { 0.0 };
            actions.push(InstrumentAction::Param(track, on_index, value).into());
        }
        ui.label(format!("{}", slot + 1));
        let source = s2::slot_param(slot, s2::SOURCE);
        let target = s2::slot_param(slot, s2::TARGET);
        self.step_menu(ui, source, (s2::SOURCE_NAMES, 110.0), actions);
        self.step_menu(ui, target, (s2::TARGET_NAMES, 140.0), actions);
        self.amount_slider(ui, s2::slot_param(slot, s2::AMOUNT), actions);
        if ui.small_button("🗑").hint("Clear the slot").clicked() {
            actions.push(clear_slot(track, slot));
        }
    }

    /// Show the menu of parameter `index` of a slot: the `names` of its steps in `width`.
    fn step_menu(
        &self,
        ui: &mut Ui,
        index: usize,
        (names, width): (&[&str], f32),
        actions: &mut Vec<Action>,
    ) {
        let track = self.track;
        let current = self.values[index] as usize;
        let menu = ComboBox::from_id_salt(("synth2 slot", track.0, index))
            .width(width)
            .selected_text(names.get(current).copied().unwrap_or("Off"))
            .show_ui(ui, |ui| {
                for (step, name) in names.iter().enumerate() {
                    if ui.selectable_label(step == current, *name).clicked() {
                        actions.push(InstrumentAction::Param(track, index, step as f32).into());
                    }
                }
            });
        self.knobs.attach(ui, &menu.response, index, actions);
    }

    /// Show the slider of the amount of a slot, parameter `index`.
    fn amount_slider(&self, ui: &mut Ui, index: usize, actions: &mut Vec<Action>) {
        let mut value = self.values[index];
        ui.horizontal(|ui| {
            let text = signed_percent(value);
            let range = -1.0..=1.0;
            let slider = cell::slider_cell(ui, &mut value, range, &text, SIGNED_PERCENT_CHARS);
            if slider.changed() {
                actions.push(InstrumentAction::Param(self.track, index, value).into());
            }
            // The slider of egui takes drags only.
            let clicks = slider.interact(Sense::click());
            if self.knobs.attach(ui, &clicks, index, actions) && clicks.double_clicked() {
                actions.push(InstrumentAction::Param(self.track, index, 0.0).into());
            }
        });
    }
}

#[cfg(test)]
mod tests;
