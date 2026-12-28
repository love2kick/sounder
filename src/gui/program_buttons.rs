//! MIDI learn and computer keys for the buttons of the program: the right-click menus of the
//! transport bar and the table in the window "Mappings".

use eframe::egui::{Button, Grid, Response, RichText, Ui, vec2};
use sounder_model::{LearnTarget, ProgramButton};
use sounder_ui::cell;

use super::actions::{Action, MidiAction};
use super::info::Hint;
use super::session;
use crate::controller::Controller;

/// The characters in the button of a MIDI connection: `MMC Deferred play`.
const MIDI_CHARS: usize = 18;

/// The characters in the button of a key: `CloseBracket`.
const KEY_CHARS: usize = 13;

/// Add a right-click menu with MIDI learn and the key mapping of `buttons` to `response`.
pub fn menu(
    response: &Response,
    controller: &Controller,
    buttons: &[ProgramButton],
    actions: &mut Vec<Action>,
) {
    response.context_menu(|ui| {
        for (index, &button) in buttons.iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.label(RichText::new(button.name()).strong());
            let target = LearnTarget::Program(button);
            session::learn_items(ui, controller, target, "MIDI learn", actions);
        }
    });
}

/// Show all buttons of the program with their MIDI connection and their key.
pub fn table(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    Grid::new("program buttons").striped(true).show(ui, |ui| {
        for button in ProgramButton::ALL {
            ui.label(button.name());
            midi_cell(ui, controller, button, actions);
            key_cell(ui, controller, button, actions);
            ui.end_row();
        }
    });
    for button in ProgramButton::ALL {
        if let Some(other) = controller.program_button_waits(button) {
            ui.weak(format!(
                "In this project the {} has the control of \"{button}\".",
                controller.control_name(other)
            ));
        }
    }
}

/// Show the MIDI connection of a button: a click starts MIDI learn, "✕" removes the connection.
fn midi_cell(
    ui: &mut Ui,
    controller: &Controller,
    button: ProgramButton,
    actions: &mut Vec<Action>,
) {
    let target = LearnTarget::Program(button);
    let source = controller.midi_source(target);
    let waits = controller.learn_waiting() == Some(target);
    let text = match source {
        _ if waits => "Press a button…".to_owned(),
        Some(source) => source.name(),
        None => "MIDI learn".to_owned(),
    };
    let hint = source.map_or_else(
        || format!("Connect a button of your MIDI device to \"{button}\""),
        |source| format!("{source}. Click to connect another button to \"{button}\""),
    );
    if mapping_button(ui, text, MIDI_CHARS, waits)
        .hint(hint)
        .clicked()
    {
        actions.push(if waits {
            MidiAction::CancelLearn.into()
        } else {
            MidiAction::Learn(target).into()
        });
    }
    if remove_button(ui, source.is_some()) {
        actions.push(MidiAction::ForgetLearn(target).into());
    }
}

/// Show the key of a button: a click waits for a new key, "✕" removes the mapping.
fn key_cell(
    ui: &mut Ui,
    controller: &Controller,
    button: ProgramButton,
    actions: &mut Vec<Action>,
) {
    let target = LearnTarget::Program(button);
    let key = controller.mapped_key(target);
    let waits = controller.key_learn_waiting() == Some(target);
    let text = match key {
        _ if waits => "Press a key…".to_owned(),
        Some(key) => key.to_owned(),
        None => "Map key".to_owned(),
    };
    if mapping_button(ui, text, KEY_CHARS, waits)
        .hint(format!("Connect a computer key to \"{button}\""))
        .clicked()
    {
        actions.push(if waits {
            MidiAction::CancelLearn.into()
        } else {
            MidiAction::LearnKey(target).into()
        });
    }
    if remove_button(ui, key.is_some()) {
        actions.push(MidiAction::ForgetKey(target).into());
    }
}

/// Show a button that keeps its width while its text changes.
fn mapping_button(ui: &mut Ui, text: String, chars: usize, selected: bool) -> Response {
    let size = vec2(cell::box_width(ui, chars), ui.spacing().interact_size.y);
    ui.add_sized(size, Button::new(text).selected(selected).truncate())
}

/// Show the button "✕" of a mapping. Give `true` after a click.
fn remove_button(ui: &mut Ui, exists: bool) -> bool {
    ui.add_enabled(exists, Button::new("✕").small())
        .hint("Remove the mapping")
        .clicked()
}
