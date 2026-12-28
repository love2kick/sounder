//! The title bar of the box of a device: fold, power, name, preset and meters.

use eframe::egui::{Button, Label, RichText, Role, Sense, Ui, WidgetInfo};
use sounder_model::{CollapsedBox, DeviceModel};
use sounder_plugin::Owner;

use super::DeviceDrag;
use super::plugin_box::{plugin_status, preset_bar};
use crate::controller::{Controller, Place, percent};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::browser;
use crate::gui::fonts::POWER;
use crate::gui::info::Hint;

/// The width of the output meter in the title bar of a device, in points.
const METER_WIDTH: f32 = 36.0;

/// The characters of the CPU load cell of a device: `99.9 %`. A load of
/// 100 % or more runs over the left edge of the cell.
const LOAD_CHARS: usize = 6;

/// Show the button that collapses box `key` to its title bar. Give `true` if
/// the box is collapsed. The project file keeps the state.
pub fn collapse_toggle(
    ui: &mut Ui,
    controller: &Controller,
    key: CollapsedBox,
    actions: &mut Vec<Action>,
) -> bool {
    let mut collapsed = controller.is_collapsed(key);
    let icon = if collapsed { "▸" } else { "▾" };
    let hover = if collapsed {
        "Show the controls"
    } else {
        "Show only the title bar"
    };
    if ui.add(Button::new(icon).frame(false)).hint(hover).clicked() {
        collapsed = !collapsed;
        actions.push(DeviceAction::SetCollapsed(key, collapsed).into());
    }
    collapsed
}

/// Show the title bar of `device`. Give `true` if the box is collapsed.
pub(super) fn title_bar(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) -> bool {
    let mut collapsed = false;
    ui.horizontal(|ui| {
        let this = CollapsedBox::Device(device.id);
        collapsed = collapse_toggle(ui, controller, this, actions);
        power_button(ui, device, actions);
        if name(ui, controller, device) {
            collapsed = !collapsed;
            actions.push(DeviceAction::SetCollapsed(this, collapsed).into());
        }
        sidechain_mark(ui, controller, device);
        if !collapsed {
            let owner = Owner::Device(device.id);
            if device.plugin.is_some() {
                plugin_status(ui, controller, owner, actions);
            } else {
                preset_bar(ui, controller, owner, actions);
            }
        }
        meters(ui, controller, device, collapsed, actions);
        if ui
            .add(Button::new("✕").frame(false))
            .hint("Remove the device (Delete)")
            .clicked()
        {
            actions.push(DeviceAction::Remove(device.id).into());
        }
    });
    collapsed
}

/// Show the button that turns the device on and off.
fn power_button(ui: &mut Ui, device: &DeviceModel, actions: &mut Vec<Action>) {
    let on = !device.bypass;
    let power = RichText::new(POWER).color(if on {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().weak_text_color()
    });
    let button = ui.selectable_label(on, power);
    button.widget_info(|| WidgetInfo::selected(Role::Button, true, on, "⏻"));
    if button
        .hint(if on {
            "The device is on. Click to turn it off (bypass)."
        } else {
            "The device is off (bypass). Click to turn it on."
        })
        .clicked()
    {
        actions.push(DeviceAction::Bypass(device.id, on).into());
    }
}

/// Show the name of the device: the handle for a drag. Give `true` after a click.
fn name(ui: &mut Ui, controller: &Controller, device: &DeviceModel) -> bool {
    let mut title = RichText::new(controller.device_label(device.id)).strong();
    if device.bypass {
        title = title.weak();
    }
    // One widget takes the click and the drag: a widget inside a drag source
    // gets no click in egui 0.38 (D17 in the plan).
    let response = ui
        .add(Label::new(title).sense(Sense::click_and_drag()))
        .hint(
            "Click to fold the box to its title. Drag to move the device: in the chain, \
             to the + or to a track header. Ctrl at the drop makes a copy. Right-click \
             for more.",
        );
    response.dnd_set_drag_payload(DeviceDrag(device.id));
    response.clicked()
}

/// Show the track whose signal controls the device, if there is one.
fn sidechain_mark(ui: &mut Ui, controller: &Controller, device: &DeviceModel) {
    if let Some(side) = device.sidechain
        && let Some(source) = controller.project().track(side.track)
    {
        ui.weak(format!("SC ← {}", source.name)).hint_with(|| {
            format!(
                "Side-chain: the signal of track {} {} ({}) controls the device. \
                 Right-click → Side-chain to change it.",
                source.id,
                source.name,
                side.tap.label()
            )
        });
    }
}

/// Show the output meter, and in an open box the button of the browser and the CPU load.
fn meters(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    collapsed: bool,
    actions: &mut Vec<Action>,
) {
    let status = controller.device_status(device.id);
    let peak = status.map_or(0.0, |s| s.peak);
    if collapsed {
        // A narrow title bar: the collapsed chain fits more devices.
        sounder_ui::widgets::device_meter(ui, peak, METER_WIDTH);
        return;
    }
    let place = Place::Replace(Owner::Device(device.id));
    browser::hot_swap_button(ui, place, &device.name(), false, actions);
    output_meter(ui, peak, status.map_or(0.0, |s| s.load));
}

/// Show the output peak (a linear gain) and the CPU load (a part of the audio
/// time) of a device in its title bar.
pub fn output_meter(ui: &mut Ui, peak: f32, load: f32) {
    let db = sounder_core::level::gain_to_db(peak);
    let level = if peak > 0.0 {
        format!("{db:.1} dB")
    } else {
        "silence".to_owned()
    };
    let hover = format!("Output peak: {level}\nCPU load: {}", percent(load));
    sounder_ui::widgets::device_meter(ui, peak, METER_WIDTH).hint(&hover);
    sounder_ui::cell::small_value_text(ui, &percent(load), LOAD_CHARS).hint(hover);
}
