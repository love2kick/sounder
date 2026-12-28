//! What a device panel shares with its windows: the panel as a value, the list of the open large
//! windows and the keys.
//!
//! A device panel with a picture opens its large window with the button "Large" ([`button`]).
//! The list of the open windows is in the egui memory: it is not a part of the project. The
//! module [`super::large_view`] shows the windows.
//!
//! The keys of such a panel work while the pointer is on it ([`takes_keys`]).

use eframe::egui::{self, Context, Id, Ui};
use sounder_engine::DeviceId;
use sounder_model::DeviceModel;

use super::actions::Action;
use super::info::Hint;
use crate::controller::Controller;

/// The space in points that a window has around a panel at its smallest width.
const MARGIN: f32 = 10.0;

/// Shows a panel: the device, and `true` for the large view, where the pictures fill the window.
type Show = fn(&mut Ui, &Controller, &DeviceModel, bool, &mut Vec<Action>);

/// The panel of a device kind (see [`super::device_panels`]).
#[derive(Clone, Copy)]
pub struct DevicePanel {
    show: Show,
    start: [f32; 2],
    min: [f32; 2],
    has_spectrum: bool,
}

impl DevicePanel {
    /// Make a panel. `width` is its least width in points. `start` is the size of a new large
    /// window, and `min_height` its smallest height.
    pub const fn new(show: Show, width: f32, start: [f32; 2], min_height: f32) -> Self {
        Self {
            show,
            start,
            min: [width + MARGIN, min_height],
            has_spectrum: true,
        }
    }

    /// Give the same panel without the live spectrum of the device in its picture.
    pub const fn quiet(self) -> Self {
        Self {
            has_spectrum: false,
            ..self
        }
    }

    /// Show the panel of `device`. In the large view (`large`) the pictures fill the window.
    pub fn show(
        &self,
        ui: &mut Ui,
        controller: &Controller,
        device: &DeviceModel,
        large: bool,
        actions: &mut Vec<Action>,
    ) {
        (self.show)(ui, controller, device, large, actions);
    }

    /// Give the size of a new large window and its smallest size in points.
    pub fn window_sizes(&self) -> ([f32; 2], [f32; 2]) {
        (self.start, self.min)
    }

    /// Tell if the large view asks for the live spectrum of the device. The spectrum analyzer
    /// and the tuner ask for it on their own (see [`super::scope_choice`]).
    pub fn has_spectrum(&self) -> bool {
        self.has_spectrum
    }
}

/// The ID of the pass in which the pointer was on a panel with keys.
fn hover_id() -> Id {
    Id::unique("device panel keys")
}

/// Tell if the keys belong to the panel in `rect`: the pointer is on it and
/// the user does not type a text.
pub fn takes_keys(ui: &Ui, rect: egui::Rect) -> bool {
    if !ui.rect_contains_pointer(rect) {
        return false;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(hover_id(), pass));
    !ui.ctx().egui_wants_keyboard_input()
}

/// Tell if the pointer was on a panel with keys in the last frame: then Delete
/// and the arrow keys belong to its selection, not to the device or the view.
pub fn has_keys(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(hover_id()))
        .is_some_and(|last| last + 1 >= pass)
}

/// The ID of the list of the open windows in the egui memory.
fn list_id() -> Id {
    Id::unique("large device views")
}

/// Give the devices with a large view. The last one opened last.
pub fn open_devices(ctx: &Context) -> Vec<DeviceId> {
    ctx.data(|d| d.get_temp(list_id())).unwrap_or_default()
}

/// Open the large view of a device.
pub fn open_device(ctx: &Context, id: DeviceId) {
    let mut list = open_devices(ctx);
    list.retain(|other| *other != id);
    list.push(id);
    set_open_devices(ctx, list);
}

/// Show the button that opens or closes the large view of a device.
pub fn button(ui: &mut Ui, id: DeviceId) {
    let is_open = open_devices(ui.ctx()).contains(&id);
    if ui
        .add(egui::Button::new("Large").selected(is_open))
        .hint("Open the device in a large window, or close the window")
        .clicked()
    {
        if is_open {
            let mut list = open_devices(ui.ctx());
            list.retain(|other| *other != id);
            set_open_devices(ui.ctx(), list);
        } else {
            open_device(ui.ctx(), id);
        }
    }
}

/// Keep the list of the devices with a large view.
pub fn set_open_devices(ctx: &Context, list: Vec<DeviceId>) {
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}
