//! The window with the launch settings of a slot clip.

use eframe::egui::{self, ComboBox, Slider};
use sounder_engine::Quantization;

use super::SessionUi;
use super::follow_editor::follow_editor;
use crate::controller::Controller;
use crate::gui::actions::{Action, SlotAction};
use crate::gui::info::Hint;

/// Show the window with the launch settings of a slot clip.
pub(super) fn launch_window(
    ctx: &egui::Context,
    controller: &Controller,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    let Some((track, scene)) = state.launch_window else {
        return;
    };
    let Some(slot) = controller.project().slot(track, scene) else {
        state.launch_window = None;
        return;
    };
    let signature = controller.settings().time_signature;
    let mut launch = slot.launch;
    let mut changed = false;
    let mut open = true;
    egui::Window::new(format!("Launch settings: {}", slot.name))
        .id(egui::Id::unique("clip launch settings"))
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Launch grid");
                let text = launch
                    .quantization
                    .map_or("Global".to_owned(), |q| q.to_string());
                ComboBox::from_id_salt("clip launch grid")
                    .width(80.0)
                    .selected_text(text)
                    .show_ui(ui, |ui| {
                        changed |= ui
                            .selectable_value(&mut launch.quantization, None, "Global")
                            .changed();
                        for value in Quantization::ALL {
                            changed |= ui
                                .selectable_value(
                                    &mut launch.quantization,
                                    Some(value),
                                    value.to_string(),
                                )
                                .changed();
                        }
                    });
            })
            .response
            .hint("A scene launch always uses the global launch grid");
            changed |= ui
                .checkbox(&mut launch.legato, "Legato")
                .hint("The clip starts at the play position of the clip that it replaces")
                .changed();
            ui.horizontal(|ui| {
                ui.label("Velocity");
                let mut percent = launch.velocity * 100.0;
                let slider = Slider::new(&mut percent, 0.0..=100.0)
                    .suffix(" %")
                    .fixed_decimals(0);
                if sounder_ui::cell::slider_box(ui, slider, 5)
                    .hint("How much the launch velocity (from a MIDI button) sets the clip volume")
                    .changed()
                {
                    launch.velocity = percent / 100.0;
                    changed = true;
                }
            });
            ui.separator();
            if let Some(follow) = follow_editor(ui, launch.follow, signature, "the clip length") {
                launch.follow = follow;
                changed = true;
            }
        });
    if changed {
        actions.push(SlotAction::Launch(track, scene, launch).into());
    }
    if !open {
        state.launch_window = None;
    }
}
