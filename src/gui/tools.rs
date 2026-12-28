//! The windows of the mappings (MIDI learn and key map) and of the undo history.

use eframe::egui::{self, RichText, Ui};

use super::actions::{Action, HistoryAction, MidiAction};
use super::program_buttons;
use crate::controller::{Controller, LearnTarget};

/// Show the window with all MIDI connections and key mappings. `open` closes it.
pub fn mappings_window(
    ctx: &egui::Context,
    open: &mut bool,
    controller: &Controller,
    actions: &mut Vec<Action>,
) {
    egui::Window::new("Mappings")
        .open(open)
        .default_size([460.0, 480.0])
        .show(ctx, |ui| {
            ui.label(
                "Right-click a knob, a fader, a scene, a slot or a transport button: \"MIDI \
                 learn\" connects a MIDI controller, \"Map computer key\" connects a key. Esc \
                 stops the wait.",
            );
            waiting(ui, controller, actions);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.separator();
                ui.label(RichText::new("Program buttons, the same in all projects").strong());
                program_buttons::table(ui, controller, actions);
                ui.separator();
                ui.label(RichText::new("MIDI in this project").strong());
                let learned = controller.learned().iter();
                let mut learned = learned.filter(|(_, t)| !t.is_program()).peekable();
                if learned.peek().is_none() {
                    ui.weak("No MIDI connections.");
                }
                for (source, target) in learned {
                    row(ui, source.to_string(), || {
                        actions.push(MidiAction::ForgetLearn(*target).into());
                    })
                    .on_hover_text(controller.control_name(*target));
                    ui.label(format!("    → {}", controller.control_name(*target)));
                }
                ui.separator();
                ui.label(RichText::new("Keys in this project").strong());
                let keys = controller.key_mappings().iter();
                let mut keys = keys.filter(|(_, t)| !t.is_program()).peekable();
                if keys.peek().is_none() {
                    ui.weak("No key mappings.");
                }
                for (key, target) in keys {
                    row(ui, format!("Key {key}"), || {
                        actions.push(MidiAction::ForgetKey(*target).into());
                    });
                    ui.label(format!("    → {}", controller.control_name(*target)));
                }
            });
        });
}

/// Tell what the person does now to connect `target` with the name `name`.
pub fn learn_text(controller: &Controller, target: LearnTarget, name: &str) -> String {
    if target.is_button() {
        format!("Press a button of your MIDI device for the {name}.")
    } else if controller.takes_press(target) {
        format!("Press a button or move a controller of your MIDI device for the {name}.")
    } else {
        format!("Move a MIDI controller for the {name}.")
    }
}

/// Show the target that waits for a MIDI controller or a key, with a cancel button.
fn waiting(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let text = match (controller.learn_waiting(), controller.key_learn_waiting()) {
        (Some(target), _) => learn_text(controller, target, &controller.control_name(target)),
        (_, Some(target)) => {
            format!("Press a key for the {}.", controller.control_name(target))
        }
        (None, None) => {
            // The line stays: the rows under it keep their places.
            ui.horizontal(|ui| {
                ui.weak("Sounder waits for no controller and no key.");
                ui.add_visible(false, egui::Button::new("Cancel"));
            });
            return;
        }
    };
    ui.horizontal(|ui| {
        ui.colored_label(super::theme::Palette::of_ui(ui).warning, text);
        if ui.button("Cancel").clicked() {
            actions.push(MidiAction::CancelLearn.into());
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

/// The prefix of the undo steps of agent tool calls (see `mcp::agent`).
const AGENT_PREFIX: &str = "Agent: ";

/// Give the runs of history entries: the start index and the length. Two or
/// more agent steps in a row make one run, each other entry is a run of one.
fn history_runs(labels: &[&str]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let agent = label.starts_with(AGENT_PREFIX);
        match runs.last_mut() {
            Some((start, len)) if agent && labels[*start].starts_with(AGENT_PREFIX) => *len += 1,
            _ => runs.push((index, 1)),
        }
    }
    runs
}

/// Show the undo history. A click on an entry goes to the state after that edit.
///
/// The steps of agent tool calls in a row show as one line "Agent: N calls"
/// with an arrow that shows each call.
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
                    let labels: Vec<&str> = std::iter::once("Start (the opened project)")
                        .chain(undo.iter().copied())
                        .chain(redo.iter().copied())
                        .collect();
                    let entry =
                        |ui: &mut Ui, index: usize, text: String, actions: &mut Vec<Action>| {
                            let current = index == undo.len();
                            let text = if index > undo.len() {
                                RichText::new(text).weak().italics()
                            } else {
                                RichText::new(text)
                            };
                            if ui.selectable_label(current, text).clicked() && !current {
                                actions
                                    .push(HistoryAction::Step(step_to(index, undo.len())).into());
                            }
                        };
                    for (start, len) in history_runs(&labels) {
                        if len == 1 {
                            entry(ui, start, labels[start].to_owned(), actions);
                            continue;
                        }
                        let id = ui.scope_id().with(("agent run", start));
                        let mut expanded = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
                        let last = start + len - 1;
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(if expanded { "⏷" } else { "⏵" })
                                .on_hover_text("Show or hide each call")
                                .clicked()
                            {
                                expanded = !expanded;
                            }
                            let tool = labels[last].trim_start_matches(AGENT_PREFIX);
                            entry(
                                ui,
                                last,
                                format!("Agent: {len} calls (last: {tool})"),
                                actions,
                            );
                        });
                        ui.data_mut(|d| d.insert_temp(id, expanded));
                        if expanded {
                            ui.indent(id, |ui| {
                                for (index, label) in
                                    labels.iter().enumerate().take(last + 1).skip(start)
                                {
                                    entry(ui, index, (*label).to_owned(), actions);
                                }
                            });
                        }
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_steps_in_a_row_make_one_run() {
        let labels = [
            "Start",
            "Add track",
            "Agent: track_add",
            "Agent: notes_write",
            "Agent: param_set",
            "Delete",
            "Agent: undo",
        ];
        assert_eq!(
            history_runs(&labels),
            vec![(0, 1), (1, 1), (2, 3), (5, 1), (6, 1)]
        );
    }

    #[test]
    fn history_entries_give_their_steps() {
        // Start, a, b, c (current), d, e: the current state is after c.
        assert_eq!(step_to(0, 3), -3);
        assert_eq!(step_to(2, 3), -1);
        assert_eq!(step_to(3, 3), 0);
        assert_eq!(step_to(5, 3), 2);
    }
}
