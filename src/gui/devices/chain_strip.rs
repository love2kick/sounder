//! The map of the chain: one small box for each device.

use eframe::egui::{Frame, Id, Rect, RichText, Sense, Stroke, Ui, vec2};
use sounder_model::{ChainRef, DeviceModel};

use super::chain::Chain;
use super::{DeviceDrag, DevicePanelUi, Selected};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::{agents, dnd};

/// The width of the meter in a box of the chain strip, in points.
const STRIP_METER_WIDTH: f32 = 18.0;

/// The longest device name in a box of the chain strip, in characters.
const STRIP_NAME_CHARS: usize = 18;

/// Show the map of the chain: one small box for each device with its power
/// state, its name and its meter. A click selects the device and scrolls the
/// chain to it. A drag moves the device, and a box takes dropped devices.
pub(super) fn chain_strip(
    ui: &mut Ui,
    chain: &Chain<'_>,
    panel: &mut DevicePanelUi,
    actions: &mut Vec<Action>,
) {
    let controller = chain.controller;
    let place = ChainRef::Channel(chain.target);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for (position, device) in chain.devices.iter().enumerate() {
            let selected = panel.selected == Some(Selected::Device(device.id));
            let peak = controller.device_status(device.id).map_or(0.0, |s| s.peak);
            let name = controller.device_label(device.id);
            let rect = strip_box(ui, device, &name, selected, peak);
            let id = Id::unique(("strip box", device.id.0));
            let response = ui
                .interact(rect, id, Sense::click_and_drag())
                .hint_with(|| {
                    format!(
                        "{name}: click to show it in the chain, drag to move it. \
                         Ctrl at the drop makes a copy."
                    )
                });
            if response.drag_started() {
                if controller.agent_changed_device(device.id) {
                    let mark = response.rect.expand2(vec2(10.0, 4.0));
                    agents::paint_mark(ui.painter(), mark);
                }
                response.dnd_set_drag_payload(DeviceDrag(device.id));
            }
            if response.clicked() {
                panel.selected = Some(Selected::Device(device.id));
                panel.scroll = true;
            }
            dnd::device_target(ui, &response, controller, place, Some(position), actions);
        }
    });
}

/// Show the box of a device with the name `name` in the chain strip. Give its rectangle.
fn strip_box(ui: &mut Ui, device: &DeviceModel, name: &str, selected: bool, peak: f32) -> Rect {
    let mut frame = Frame::group(ui.style()).inner_margin(vec2(4.0, 1.0));
    if selected {
        frame = frame.stroke(Stroke::new(2.0, ui.visuals().selection.stroke.color));
    }
    frame
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let power = if device.bypass { "○" } else { "●" };
                let mut text = RichText::new(format!("{power} {}", strip_name(name))).small();
                if device.bypass {
                    text = text.weak();
                }
                ui.add(eframe::egui::Label::new(text).selectable(false));
                sounder_ui::widgets::device_meter(ui, peak, STRIP_METER_WIDTH);
            });
        })
        .response
        .rect
}

/// Give the name of a device for the chain strip: at most
/// [`STRIP_NAME_CHARS`] characters, with "…" at the end of a longer name.
fn strip_name(name: &str) -> String {
    if name.chars().count() <= STRIP_NAME_CHARS {
        return name.to_owned();
    }
    let short: String = name.chars().take(STRIP_NAME_CHARS - 1).collect();
    format!("{short}…")
}
