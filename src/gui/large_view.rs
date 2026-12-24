//! The large view: the panel of a device in a window of its own.
//!
//! A device panel with a picture opens it with the button "Large" ([`button`]).
//! The window shows the same panel with a larger picture. The list of the open
//! windows is in the egui memory: it is not a part of the project.

use eframe::egui::{self, Context, Id, Ui, Window};
use sounder_engine::{DeviceId, DeviceKind};

use super::actions::Action;
use super::eq_panel;
use super::info::Hint;
use crate::controller::Controller;

/// The size of a new window in points.
const START_SIZE: [f32; 2] = [900.0, 420.0];

/// The smallest size of the window in points.
const MIN_SIZE: [f32; 2] = [eq_panel::WIDTH + 10.0, 300.0];

/// The ID of the list of the open windows in the egui memory.
fn list_id() -> Id {
    Id::unique("large device views")
}

/// Give the devices with a large view. The last one opened last.
fn open(ctx: &Context) -> Vec<DeviceId> {
    ctx.data(|d| d.get_temp(list_id())).unwrap_or_default()
}

/// Open the large view of a device.
pub fn open_device(ctx: &Context, id: DeviceId) {
    let mut list = open(ctx);
    list.retain(|other| *other != id);
    list.push(id);
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}

/// Show the button that opens or closes the large view of a device.
pub fn button(ui: &mut Ui, id: DeviceId) {
    let is_open = open(ui.ctx()).contains(&id);
    if ui
        .add(egui::Button::new("Large").selected(is_open))
        .hint("Open the device in a large window, or close the window")
        .clicked()
    {
        if is_open {
            let mut list = open(ui.ctx());
            list.retain(|other| *other != id);
            ui.data_mut(|d| d.insert_temp(list_id(), list));
        } else {
            open_device(ui.ctx(), id);
        }
    }
}

/// Give the device whose spectrum the large view needs: the one that opened last.
pub fn scope(ctx: &Context, controller: &Controller) -> Option<DeviceId> {
    let on = |id: &DeviceId| (controller.project().device(*id)).is_some_and(|d| !d.bypass);
    open(ctx).into_iter().rfind(on)
}

/// Show the open windows. The window of a removed device closes.
pub fn show(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let mut list = open(ctx);
    if list.is_empty() {
        return;
    }
    let scope = scope(ctx, controller);
    if scope.is_some() && scope != controller.scope() {
        actions.push(Action::Scope(scope));
    }
    list.retain(|id| {
        let Some(device) = controller.project().device(*id) else {
            return false;
        };
        let project = controller.project();
        let place = project
            .device_channel(*id)
            .map_or_else(String::new, |channel| {
                super::devices::channel_name(project, channel)
            });
        let mut open = true;
        Window::new(format!("{} · {place}", controller.device_label(*id)))
            .id(Id::unique(("large device view", id.0)))
            .open(&mut open)
            .collapsible(false)
            .default_size(START_SIZE)
            .min_size(MIN_SIZE)
            .show(ctx, |ui| {
                if device.kind == DeviceKind::Eq {
                    eq_panel::show(ui, controller, device, true, actions);
                }
            });
        open
    });
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}
