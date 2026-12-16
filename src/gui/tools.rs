//! The windows of the mappings (MIDI learn and key map) and of the undo history.

use eframe::egui::{self, Color32, RichText, Ui};

use super::actions::Action;
use crate::controller::Controller;

/// Show the window with all MIDI connections and key mappings. `open` closes it.
pub fn mappings_window(
    ctx: &egui::Context,
    open: &mut bool,
    controller: &Controller,
    actions: &mut Vec<Action>,
) {
    egui::Window::new("Mappings")
        .open(open)
        .default_size([460.0, 360.0])
        .show(ctx, |ui| {
            ui.label(
                "Right-click a knob, a fader, a scene or a slot: \"MIDI learn\" connects a \
                 MIDI controller, \"Map computer key\" connects a key. Esc stops the wait.",
            );
            waiting(ui, controller, actions);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.separator();
                ui.label(RichText::new("MIDI").strong());
                if controller.learned().is_empty() {
                    ui.weak("No MIDI connections.");
                }
                for ((channel, cc), target) in controller.learned() {
                    row(ui, format!("CC {cc} (channel {})", channel + 1), || {
                        actions.push(Action::ForgetLearn(*target));
                    })
                    .on_hover_text(target.to_string());
                    ui.label(format!("    → {target}"));
                }
                ui.separator();
                ui.label(RichText::new("Keys").strong());
                if controller.key_mappings().is_empty() {
                    ui.weak("No key mappings.");
                }
                for (key, target) in controller.key_mappings() {
                    row(ui, format!("Key {key}"), || {
                        actions.push(Action::ForgetKey(*target));
                    });
                    ui.label(format!("    → {target}"));
                }
            });
        });
}

/// Show the target that waits for a MIDI controller or a key, with a cancel button.
fn waiting(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let text = match (controller.learn_waiting(), controller.key_learn_waiting()) {
        (Some(target), _) => format!("Move a MIDI controller for the {target}."),
        (_, Some(target)) => format!("Press a key for the {target}."),
        (None, None) => return,
    };
    ui.horizontal(|ui| {
        ui.colored_label(Color32::YELLOW, text);
        if ui.button("Cancel").clicked() {
            actions.push(Action::CancelLearn);
        }
    });
}

/// Show one mapping with a remove button. Gives the response of the label.
fn row(ui: &mut Ui, text: String, remove: impl FnOnce()) -> egui::Response {
    ui.horizontal(|ui| {
        if ui.small_button("✕").on_hover_text("Remove").clicked() {
            remove();
        }
        ui.monospace(text)
    })
    .inner
}

/// Give the history step for a click on an entry: `index` counts from the
/// start state (0) over the undo steps to the redo steps. `undo` is the
/// number of undo steps. A negative value undoes, a positive value redoes.
fn step_to(index: usize, undo: usize) -> i32 {
    index as i32 - undo as i32
}

/// Show the undo history. A click on an entry goes to the state after that edit.
pub fn history_window(
    ctx: &egui::Context,
    open: &mut bool,
    controller: &Controller,
    actions: &mut Vec<Action>,
) {
    egui::Window::new("Undo history")
        .open(open)
        .default_size([320.0, 380.0])
        .show(ctx, |ui| {
            let (undo, redo) = controller.history_labels();
            ui.weak("Click an entry to go back or forward to the state after it.");
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    let entries = std::iter::once("Start (the opened project)")
                        .chain(undo.iter().copied())
                        .chain(redo.iter().copied());
                    for (index, label) in entries.enumerate() {
                        let current = index == undo.len();
                        let text = if index > undo.len() {
                            RichText::new(label).weak().italics()
                        } else {
                            RichText::new(label)
                        };
                        if ui.selectable_label(current, text).clicked() && !current {
                            actions.push(Action::StepHistory(step_to(index, undo.len())));
                        }
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_entries_give_their_steps() {
        // Start, a, b, c (current), d, e: the current state is after c.
        assert_eq!(step_to(0, 3), -3);
        assert_eq!(step_to(2, 3), -1);
        assert_eq!(step_to(3, 3), 0);
        assert_eq!(step_to(5, 3), 2);
    }
}
