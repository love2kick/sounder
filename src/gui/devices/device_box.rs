//! The box of an effect device: the title bar and the controls.

use eframe::egui::Ui;
use sounder_engine::{DeviceKind, model_params};
use sounder_model::{DeviceModel, RackModel, RackOwner};
use sounder_plugin::Owner;

use super::title_bar::title_bar;
use crate::controller::{Controller, LearnTarget, PatchOwner};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::device_panels::panel_of;
use crate::gui::info::Hint;
use crate::gui::panel_window::DevicePanel;
use crate::gui::params::{self, DevicePage, ParamTarget, ParamView};
use crate::gui::{layouts, modulators, patch_editor, racks};

/// The width of the gain reduction bar of the compressor, in points.
const REDUCTION_WIDTH: f32 = 140.0;

/// Show one effect device: the title bar and, if the box is open, its panel or its knobs
/// (and the chains of a rack).
pub(crate) fn device_box(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let collapsed = title_bar(ui, controller, device, actions);
    let target = param_target(controller, device);
    let view = ParamView {
        controller,
        id_salt: ("device", device.id.0),
        infos: model_params(device),
        values: &device.params,
        target: &target,
    };
    if collapsed {
        // One row of the main knobs: the chain fits more devices.
        params::show_main(ui, &view, layouts::main_params(device.kind), actions);
        return;
    }
    if is_dynamics(device.kind) {
        reduction_row(ui, controller, device);
    }
    if let Some(panel) = panel_of(device.kind) {
        panel_row(ui, controller, device, panel, actions);
        return;
    }
    if device.kind == DeviceKind::Patch {
        let owner = PatchOwner::Device(device.id);
        patch_editor::device(
            ui,
            controller,
            owner,
            &device.params,
            &target,
            false,
            actions,
        );
        return;
    }
    let page = DevicePage {
        layout: layouts::device_layout(device.kind),
        ..DevicePage::default()
    };
    let knobs = |ui: &mut Ui, actions: &mut Vec<Action>| {
        params::show_device(ui, &view, &page, actions);
    };
    match &device.rack {
        // The chains of a rack go to the right of its knobs: the box stays low.
        Some(rack) => {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| knobs(ui, actions));
                ui.vertical(|ui| chains(ui, controller, device, rack, actions));
            });
        }
        None => knobs(ui, actions),
    }
}

/// Show the panel of a device, and the targets of a modulator to the right of it: the box stays
/// low.
fn panel_row(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    panel: DevicePanel,
    actions: &mut Vec<Action>,
) {
    if !device.kind.is_modulator() {
        panel.show(ui, controller, device, false, actions);
        return;
    }
    sounder_ui::widgets::parts_row(ui, |ui, lines| {
        panel.show(ui, controller, device, false, actions);
        lines.next(ui);
        modulators::show(ui, controller, device, actions);
    });
}

/// Give the targets of the controls of a device.
fn param_target(
    controller: &Controller,
    device: &DeviceModel,
) -> ParamTarget<impl Fn(usize) -> Option<LearnTarget> + use<>, impl Fn(usize, f32) -> Action + use<>>
{
    let id = device.id;
    let plugin = device.plugin.as_ref();
    ParamTarget {
        learn: move |index| Some(LearnTarget::Device(id, index)),
        action: move |index, value| Action::Device(DeviceAction::Param(id, index, value)),
        favorites_of: plugin.map(|_| Owner::Device(id)),
        favorites: plugin
            .map(sounder_model::PluginRef::favorite_indices)
            .unwrap_or_default(),
        mapping: controller
            .rack_of_device(id)
            .map(|owner| (owner, params::MacroSource::Device(id))),
    }
}

/// Show the chains of a rack.
fn chains(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    rack: &RackModel,
    actions: &mut Vec<Action>,
) {
    let owner = RackOwner::Device(device.id);
    let midi = device.kind == DeviceKind::MidiRack;
    racks::show(ui, controller, owner, rack, midi, &[], actions);
}

/// Show the gain reduction of a dynamics device.
fn reduction_row(ui: &mut Ui, controller: &Controller, device: &DeviceModel) {
    let reduction = controller
        .device_status(device.id)
        .map_or(0.0, |s| s.reduction);
    let (label, hint) = if device.kind == DeviceKind::Clipper {
        (
            "Clip",
            "The part of the peaks that the clip cuts (0 to -24 dB)",
        )
    } else {
        ("GR", "The gain reduction of the device (0 to -24 dB)")
    };
    ui.horizontal(|ui| {
        ui.small(label);
        sounder_ui::widgets::gain_reduction_bar(ui, reduction, REDUCTION_WIDTH).hint(hint);
        // `-24.0 dB`.
        let text = format!("{reduction:.1} dB");
        sounder_ui::cell::small_value_text(ui, &text, 8);
    });
}

/// Tell if a device kind reduces the gain and shows a gain reduction bar.
fn is_dynamics(kind: DeviceKind) -> bool {
    matches!(
        kind,
        DeviceKind::Compressor
            | DeviceKind::Gate
            | DeviceKind::Glue
            | DeviceKind::Multiband
            | DeviceKind::Limiter
            | DeviceKind::Clipper
    )
}
