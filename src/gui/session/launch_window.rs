//! The window with the launch settings of a slot clip.

use eframe::egui::{self, ComboBox, Slider, Ui};
use sounder_engine::Quantization;

use super::Cell;
use super::follow_editor::follow_editor;
use crate::controller::Controller;
use crate::gui::actions::{Action, SlotAction};
use crate::gui::info::Hint;

/// Show the window with the launch settings of the slot clip in `window`.
pub(super) fn launch_window(
    ctx: &egui::Context,
    controller: &Controller,
    window: &mut Option<Cell>,
    actions: &mut Vec<Action>,
) {
    let Some((track, scene)) = *window else {
        return;
    };
    let Some(slot) = controller.project().slot(track, scene) else {
        *window = None;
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
            changed |= grid_row(ui, &mut launch.quantization);
            changed |= ui
                .checkbox(&mut launch.legato, "Legato")
                .hint("The clip starts at the play position of the clip that it replaces")
                .changed();
            changed |= velocity_row(ui, &mut launch.velocity);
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
        *window = None;
    }
}

/// Show the launch grid of a clip. Give `true` if the user changed it.
fn grid_row(ui: &mut Ui, quantization: &mut Option<Quantization>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label("Launch grid");
        let text = quantization.map_or("Global".to_owned(), |q| q.to_string());
        ComboBox::from_id_salt("clip launch grid")
            .width(80.0)
            .selected_text(text)
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(quantization, None, "Global").changed();
                for value in Quantization::ALL {
                    changed |= ui
                        .selectable_value(quantization, Some(value), value.to_string())
                        .changed();
                }
            });
    })
    .response
    .hint("A scene launch always uses the global launch grid");
    changed
}

/// Show how much the launch velocity sets the clip volume. Give `true` if the user changed it.
fn velocity_row(ui: &mut Ui, velocity: &mut f32) -> bool {
    ui.horizontal(|ui| {
        ui.label("Velocity");
        let mut percent = *velocity * 100.0;
        let slider = Slider::new(&mut percent, 0.0..=100.0)
            .suffix(" %")
            .fixed_decimals(0);
        let changed = sounder_ui::cell::slider_box(ui, slider, 5)
            .hint("How much the launch velocity (from a MIDI button) sets the clip volume")
            .changed();
        if changed {
            *velocity = percent / 100.0;
        }
        changed
    })
    .inner
}
