//! The toolbar over the grid and the MIDI learn items.

use eframe::egui::{Button, ComboBox, Ui};
use sounder_engine::Quantization;

use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, MidiAction, SceneAction, SlotAction, TransportAction};
use crate::gui::info::Hint;
use crate::gui::{line_light, menus, params};

/// Show the toolbar in groups: the launch grid, launch and stop, record,
/// scenes and tracks.
pub(super) fn toolbar(
    ui: &mut Ui,
    controller: &Controller,
    mixer_row: &mut bool,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        launch_grid(ui, controller, actions);
        stop_buttons(ui, controller, actions);
        line_light::separator(ui);
        record_button(ui, controller, actions);
        line_light::separator(ui);
        scene_buttons(ui, controller, actions);
        line_light::separator(ui);
        ui.menu_button("+ Track", |ui| menus::add_menu(ui, actions))
            .response
            .hint("Add a track with an instrument, an audio track or a return track at the end. Right-click the empty area for the same menu.");
        line_light::separator(ui);
        ui.checkbox(mixer_row, "Mixer row")
            .hint("Show a volume and a pan slider under each track column");
    });
}

/// Show the menu of the launch grid.
fn launch_grid(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let label = ui.label("Launch grid");
    let mut quantization = controller.settings().launch_quantization;
    ComboBox::from_id_salt("launch_quantization")
        .width(70.0)
        .selected_text(quantization.to_string())
        .show_ui(ui, |ui| {
            for value in Quantization::ALL {
                if ui
                    .selectable_value(&mut quantization, value, value.to_string())
                    .changed()
                {
                    actions.push(TransportAction::LaunchQuantization(quantization).into());
                }
            }
        })
        .response
        .labelled_by(label.id);
}

/// Show the buttons that stop all clips and go back to the arrangement.
fn stop_buttons(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    if ui
        .button("■ Stop all clips")
        .hint("Stop the clips of all tracks at the next grid step. All tracks are silent then.")
        .clicked()
    {
        actions.push(SlotAction::StopClips(None).into());
    }
    let off = controller.is_off_arrangement();
    let back = Button::new("Back to the Arrangement").selected(off);
    if ui
        .add_enabled(off, back)
        .why("Back to the Arrangement: the arrangement plays already")
        .hint("Stop all clips of the grid and give all tracks back to the arrangement. If the transport plays, the song goes on from its position.")
        .clicked()
    {
        actions.push(TransportAction::BackToArrangement.into());
    }
}

/// Show the button that records a played session into the arrangement.
fn record_button(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    let recording = controller.is_arrangement_recording();
    if ui
        .add(Button::new("● Record to the arrangement").selected(recording))
        .hint(
            "Record a played session: the clips that you launch and the armed tracks go into \
             the arrangement. Click again to stop the recording. \"●\" of the transport \
             bar records into the selected cell.",
        )
        .clicked()
    {
        actions.push(TransportAction::ArrangementRecord(!recording).into());
    }
}

/// Show the buttons and the menu for the scenes.
fn scene_buttons(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    if ui
        .button("+ Scene")
        .hint("Add a scene at the bottom (Ctrl+Shift+I)")
        .clicked()
    {
        actions.push(SceneAction::Add.into());
    }
    if ui
        .button("Capture scene")
        .hint(
            "Capture and insert scene: a new scene below the selected scene gets the clips that play now",
        )
        .clicked()
    {
        actions.push(SceneAction::Capture.into());
    }
    ui.menu_button("Scene keys", |ui| scene_keys_menu(ui, controller, actions))
        .response
        .hint("The keys and the MIDI buttons for the scene launch and the scene selection");
}

/// Show the scene keys and the MIDI learn items for the scene buttons.
fn scene_keys_menu(ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
    ui.label("Up and Down: select the scene above or below (also with a selected slot).");
    ui.label("Left and Right: select a slot. Left of the first track: the scene.");
    ui.label("Enter: launch the selected slot, or the selected scene.");
    ui.separator();
    let targets = [
        (
            LearnTarget::LaunchSelectedScene,
            "MIDI learn: launch the selected scene",
        ),
        (LearnTarget::SceneUp, "MIDI learn: scene up"),
        (LearnTarget::SceneDown, "MIDI learn: scene down"),
    ];
    for (target, text) in targets {
        learn_items(ui, controller, target, text, actions);
    }
}

/// Show a MIDI learn item for a target, and an item that removes its connection.
pub(in crate::gui) fn learn_items(
    ui: &mut Ui,
    controller: &Controller,
    target: LearnTarget,
    text: &str,
    actions: &mut Vec<Action>,
) {
    let waiting = controller.learn_waiting() == Some(target);
    let text = if waiting {
        format!("{text} (press a MIDI button…)")
    } else {
        text.to_owned()
    };
    if ui.button(text).clicked() {
        actions.push(MidiAction::Learn(target).into());
        ui.close();
    }
    if let Some(source) = controller.midi_source(target)
        && ui
            .button("Remove the MIDI connection")
            .hint_with(|| source.to_string())
            .clicked()
    {
        actions.push(MidiAction::ForgetLearn(target).into());
        ui.close();
    }
    params::key_items(ui, controller, target, actions);
}
