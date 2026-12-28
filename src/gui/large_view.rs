//! The large view: the panel of a device in a window of its own.
//!
//! The window shows the same panel as the device box, with a larger picture. The list of the
//! open windows and the button that opens them are in [`super::panel_window`].

use eframe::egui::{Context, Id, Window};
use sounder_engine::DeviceId;
use sounder_model::DeviceModel;

use super::actions::Action;
use super::device_panels::panel_of;
use super::devices::channel_name;
use super::panel_window::{open_devices, set_open_devices};
use crate::controller::Controller;

/// The size of a new window and its smallest size in points for a device without a panel.
const PLAIN_SIZES: ([f32; 2], [f32; 2]) = ([900.0, 420.0], [470.0, 300.0]);

/// Give the device whose spectrum the large view needs: the one that opened last. Not each
/// panel shows a spectrum (see [`super::panel_window::DevicePanel::has_spectrum`]).
pub fn scope(ctx: &Context, controller: &Controller) -> Option<DeviceId> {
    let on = |id: &DeviceId| {
        let device = controller.project().device(*id);
        device
            .is_some_and(|d| !d.bypass && panel_of(d.kind).is_none_or(|panel| panel.has_spectrum()))
    };
    open_devices(ctx).into_iter().rfind(on)
}

/// Show the open windows. The window of a removed device closes.
pub fn show(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    let mut list = open_devices(ctx);
    if list.is_empty() {
        return;
    }
    list.retain(|id| {
        let device = controller.project().device(*id);
        device.is_some_and(|device| window(ctx, controller, device, actions))
    });
    set_open_devices(ctx, list);
}

/// Show the window of `device`. Give `false` if the user closed it.
fn window(
    ctx: &Context,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) -> bool {
    let project = controller.project();
    let place = project
        .device_channel(device.id)
        .map_or_else(String::new, |channel| channel_name(project, channel));
    let panel = panel_of(device.kind);
    let (start, min) = panel.map_or(PLAIN_SIZES, |panel| panel.window_sizes());
    let mut open = true;
    Window::new(format!("{} · {place}", controller.device_label(device.id)))
        .id(Id::unique(("large device view", device.id.0)))
        .open(&mut open)
        .collapsible(false)
        .default_size(start)
        .min_size(min)
        .show(ctx, |ui| {
            if let Some(panel) = panel {
                panel.show(ui, controller, device, true, actions);
            }
        });
    open
}
