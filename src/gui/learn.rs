//! MIDI learn on the controls of all views: the items of the right-click menus and the mark of a
//! connected control.
//!
//! A knob or a list with a label shows the text of the mark in its label. All other controls show
//! a dot in their upper right corner, which does not move them.

use eframe::egui::{Popup, Response, SetOpenCommand, Ui, vec2};

use super::actions::{Action, MidiAction};
use super::info::Hint;
use super::theme::Palette;
use crate::controller::{Controller, LearnTarget};

/// The radius of the dot of a connected control in points, and of the ring around it.
const DOT: (f32, f32) = (2.5, 3.5);

/// Give the mapping mark of a control: `CC 74` for a MIDI connection,
/// `Key Q` for a key mapping, `…` while learn waits, else empty.
pub fn mark_text(controller: &Controller, target: LearnTarget) -> String {
    if controller.learn_waiting() == Some(target) || controller.key_learn_waiting() == Some(target)
    {
        return "…".to_owned();
    }
    let source = controller.midi_source(target).map(|source| source.name());
    let key = controller
        .mapped_key(target)
        .map(|key| format!("Key {key}"));
    match (source, key) {
        (Some(source), Some(key)) => format!("{source} · {key}"),
        (source, key) => source.or(key).unwrap_or_default(),
    }
}

/// Paint the dot of a control that changes `targets` if one of them has a connection, and tell the
/// connection under the pointer.
pub fn mark(response: &Response, controller: &Controller, targets: &[LearnTarget]) {
    let texts = targets.iter().map(|target| mark_text(controller, *target));
    let texts: Vec<String> = texts.filter(|text| !text.is_empty()).collect();
    if texts.is_empty() {
        return;
    }
    let palette = Palette::of_ctx(&response.ctx);
    let painter = (response.ctx)
        .layer_painter(response.layer_id)
        .with_clip_rect(response.interact_rect);
    let at = response.rect.right_top() + vec2(-DOT.1, DOT.1);
    painter.circle_filled(at, DOT.1, palette.panel);
    painter.circle_filled(at, DOT.0, palette.strong);
    if response.contains_pointer() {
        let text = if texts.iter().any(|text| text == "…") {
            "Learn waits for this control".to_owned()
        } else {
            format!("{}: connected to this control", texts.join(" · "))
        };
        // The info view keeps the text of the control.
        let _ = response.clone().on_hover_text(text);
    }
}

/// Show the MIDI items of a target: learn a controller or a button, and remove the connection.
/// `name` is the part of a control with more than one value, or empty.
pub fn midi_items(
    ui: &mut Ui,
    controller: &Controller,
    (name, target): (&str, LearnTarget),
    actions: &mut Vec<Action>,
) {
    let of = |text: &str| {
        if name.is_empty() {
            text.to_owned()
        } else {
            format!("{text}: {name}")
        }
    };
    if controller.learn_waiting() == Some(target) {
        if ui.button(of("Cancel MIDI learn")).clicked() {
            actions.push(MidiAction::CancelLearn.into());
            ui.close();
        }
    } else {
        let hint = if controller.takes_press(target) {
            "Then press a button on your MIDI device for the next value, or move a controller"
        } else {
            "Then move a controller on your MIDI device"
        };
        if ui.button(of("MIDI learn")).hint(hint).clicked() {
            actions.push(MidiAction::Learn(target).into());
            ui.close();
        }
    }
    if let Some(source) = controller.midi_source(target)
        && ui
            .button(of(&format!("Remove MIDI connection ({})", source.name())))
            .clicked()
    {
        actions.push(MidiAction::ForgetLearn(target).into());
        ui.close();
    }
}

/// Show the MIDI items of all values that a handle or a picture changes, each with its name. One
/// value needs no name.
pub fn part_items(
    ui: &mut Ui,
    controller: &Controller,
    parts: &[(&str, LearnTarget)],
    actions: &mut Vec<Action>,
) {
    for (name, target) in parts {
        let name = if parts.len() == 1 { "" } else { name };
        midi_items(ui, controller, (name, *target), actions);
    }
}

/// Give a picture that takes only drags its right-click menu with the MIDI items of the values
/// that a drag changes, and its mark. The drag stays as it is.
pub fn picture_menu(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    parts: &[(&str, LearnTarget)],
    actions: &mut Vec<Action>,
) {
    let targets: Vec<LearnTarget> = parts.iter().map(|(_, target)| *target).collect();
    mark(response, controller, &targets);
    let opens = response.contains_pointer() && ui.input(|input| input.pointer.secondary_clicked());
    Popup::menu(response)
        .id(response.id.with("learn menu"))
        .open_memory(opens.then_some(SetOpenCommand::Bool(true)))
        .at_pointer_fixed()
        .show(|ui| part_items(ui, controller, parts, actions));
}
