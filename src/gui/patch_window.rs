//! The editor of a Sounder Patch in a window of its own.
//!
//! The button "Large" of a patch in the device panel opens it ([`button`]).
//! The window has the same content as the tab of the patch, so the device
//! panel or another view stays in sight. The list of the open windows is in the
//! egui memory: it is not a part of the project.

use eframe::egui::{self, Context, Id, Ui, Window};

use super::actions::Action;
use super::patch_editor;
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::settings::PatchTab;

/// The size of a new window in points.
const START_SIZE: [f32; 2] = [900.0, 520.0];

/// The smallest size of a window in points.
const MIN_SIZE: [f32; 2] = [560.0, 320.0];

/// Give the ID of the list of the open windows in the egui memory.
fn list_id() -> Id {
    Id::unique("patch windows")
}

/// Give the patches with an open window.
fn open(ctx: &Context) -> Vec<PatchTab> {
    ctx.data(|d| d.get_temp(list_id())).unwrap_or_default()
}

/// Show the button that opens or closes the window of `patch`.
pub fn button(ui: &mut Ui, patch: PatchTab) {
    let mut list = open(ui.ctx());
    let is_open = list.contains(&patch);
    if ui
        .add(egui::Button::new("Large").small().selected(is_open))
        .hint("Open the patch in a large window, or close the window")
        .clicked()
    {
        if is_open {
            list.retain(|other| *other != patch);
        } else {
            list.push(patch);
        }
        ui.data_mut(|d| d.insert_temp(list_id(), list));
    }
}

/// Show the open windows. The window of a removed patch closes.
pub fn show(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let mut list = open(ctx);
    if list.is_empty() {
        return;
    }
    list.retain(|patch| {
        if controller
            .patch_owner(patch_editor::tab_owner(controller, *patch))
            .is_none()
        {
            return false;
        }
        let mut open = true;
        Window::new(patch_editor::tab_label(controller, *patch))
            .id(Id::unique(("patch window", *patch)))
            .open(&mut open)
            .collapsible(false)
            .default_size(START_SIZE)
            .min_size(MIN_SIZE)
            .show(ctx, |ui| {
                patch_editor::content(ui, controller, *patch, actions);
            });
        open
    });
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}
