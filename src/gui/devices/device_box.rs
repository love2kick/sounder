//! The box of an effect device: the title bar and the controls.

use eframe::egui::{Button, RichText, Role, Sense, Ui, WidgetInfo};
use sounder_engine::model_params;
use sounder_model::{CollapsedBox, DeviceModel, RackOwner};
use sounder_plugin::Owner;

use super::DeviceDrag;
use super::plugin_box::{plugin_status, preset_bar};
use crate::controller::{Controller, LearnTarget, Place, percent};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::params::{self, ParamTarget};
use crate::gui::{browser, layouts, modulators, racks};

/// The width of the output meter in the title bar of a device, in points.
const METER_WIDTH: f32 = 36.0;

/// The characters of the CPU load cell of a device: `99.9 %`. A load of
/// 100 % or more runs over the left edge of the cell.
const LOAD_CHARS: usize = 6;

/// The width of the gain reduction bar of the compressor, in points.
const REDUCTION_WIDTH: f32 = 140.0;

/// Show the button that collapses box `key` to its title bar. Give `true` if
/// the box is collapsed. The project file keeps the state.
pub fn collapse_toggle(
    ui: &mut Ui,
    controller: &Controller,
    key: sounder_model::CollapsedBox,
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

/// Show one effect device: the title bar and, if the box is open, the knobs
/// (and the chains of a rack).
pub(crate) fn device_box(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let mut collapsed = false;
    ui.horizontal(|ui| {
        let this = CollapsedBox::Device(device.id);
        collapsed = collapse_toggle(ui, controller, this, actions);
        let on = !device.bypass;
        let power = RichText::new(crate::gui::fonts::POWER).color(if on {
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
        let mut title = RichText::new(controller.device_label(device.id)).strong();
        if device.bypass {
            title = title.weak();
        }
        // One widget takes the click and the drag: a widget inside a drag source
        // gets no click in egui 0.38 (D17 in the plan).
        let response = ui
            .add(eframe::egui::Label::new(title).sense(Sense::click_and_drag()))
            .hint(
                "Click to fold the box to its title. Drag to move the device: in the chain, \
                 to the + or to a track header. Ctrl at the drop makes a copy. Right-click \
                 for more.",
            );
        response.dnd_set_drag_payload(DeviceDrag(device.id));
        if response.clicked() {
            collapsed = !collapsed;
            actions.push(DeviceAction::SetCollapsed(this, collapsed).into());
        }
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
        if !collapsed {
            if device.plugin.is_some() {
                plugin_status(ui, controller, Owner::Device(device.id), actions);
            } else {
                preset_bar(ui, controller, Owner::Device(device.id), actions);
            }
        }
        let status = controller.device_status(device.id);
        let peak = status.map_or(0.0, |s| s.peak);
        if collapsed {
            // A narrow title bar: the collapsed chain fits more devices.
            sounder_ui::widgets::device_meter(ui, peak, METER_WIDTH);
        } else {
            browser::hot_swap_button(
                ui,
                Place::Replace(Owner::Device(device.id)),
                &device.name(),
                false,
                actions,
            );
            output_meter(ui, peak, status.map_or(0.0, |s| s.load));
        }
        if ui
            .add(Button::new("✕").frame(false))
            .hint("Remove the device (Delete)")
            .clicked()
        {
            actions.push(DeviceAction::Remove(device.id).into());
        }
    });
    let id = device.id;
    let favorites_of = device.plugin.as_ref().map(|_| Owner::Device(id));
    let favorites = device
        .plugin
        .as_ref()
        .map(sounder_model::PluginRef::favorite_indices)
        .unwrap_or_default();
    let target = ParamTarget {
        learn: |index| Some(LearnTarget::Device(id, index)),
        action: |index, value| Action::Device(DeviceAction::Param(id, index, value)),
        favorites_of,
        favorites,
        mapping: controller
            .rack_of_device(id)
            .map(|owner| (owner, params::MacroSource::Device(id))),
    };
    if collapsed {
        // One row of the main knobs: the chain fits more devices.
        params::show_main(
            ui,
            controller,
            ("device", id.0),
            model_params(device),
            &device.params,
            layouts::main_params(device.kind),
            &target,
            actions,
        );
        return;
    }
    if is_dynamics(device.kind) {
        let reduction = controller
            .device_status(device.id)
            .map_or(0.0, |s| s.reduction);
        let (label, hint) = if device.kind == sounder_engine::DeviceKind::Clipper {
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
    if device.kind == sounder_engine::DeviceKind::Eq {
        crate::gui::eq_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Distortion {
        crate::gui::distortion_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Reverb {
        crate::gui::reverb_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Delay {
        crate::gui::delay_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Convolution {
        crate::gui::convolution_panel::show(ui, controller, device, false, actions);
        return;
    }
    if crate::gui::compressor_panel::has_panel(device.kind) {
        crate::gui::compressor_panel::show(ui, controller, device, false, actions);
        return;
    }
    if crate::gui::level_panel::has_panel(device.kind) {
        crate::gui::level_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Saturator {
        crate::gui::saturator_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Redux {
        crate::gui::redux_panel::show(ui, controller, device, false, actions);
        return;
    }
    if crate::gui::filter_panel::has_panel(device.kind) {
        crate::gui::filter_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::GrainDelay {
        crate::gui::grain_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::FilterDelay {
        crate::gui::filter_delay_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::BeatRepeat {
        crate::gui::repeat_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::TimeShaper {
        crate::gui::shaper_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Vocoder {
        crate::gui::vocoder_panel::show(ui, controller, device, false, actions);
        return;
    }
    if crate::gui::large_view::show_tool(ui, controller, device, false, actions) {
        return;
    }
    if crate::gui::lfo_panel::has_panel(device.kind) {
        crate::gui::lfo_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Multiband {
        crate::gui::multiband_panel::show(ui, controller, device, false, actions);
        return;
    }
    if crate::gui::midi_panel::has_panel(device.kind) {
        crate::gui::midi_panel::show(ui, controller, device, false, actions);
        return;
    }
    if device.kind == sounder_engine::DeviceKind::Patch {
        crate::gui::patch_editor::device(
            ui,
            controller,
            crate::controller::PatchOwner::Device(id),
            &device.params,
            &target,
            false,
            actions,
        );
        return;
    }
    let knobs = |ui: &mut Ui, actions: &mut Vec<Action>| {
        params::show_device(
            ui,
            controller,
            ("device", id.0),
            model_params(device),
            &device.params,
            layouts::device_layout(device.kind),
            &target,
            None,
            None,
            actions,
        );
    };
    if crate::gui::modulator_panel::has_panel(device.kind) {
        // The targets go to the right of the panel: the box stays low.
        sounder_ui::widgets::parts_row(ui, |ui, lines| {
            crate::gui::modulator_panel::show(ui, controller, device, false, actions);
            lines.next(ui);
            modulators::show(ui, controller, device, actions);
        });
        return;
    }
    match &device.rack {
        // The chains of a rack go to the right of its knobs: the box stays low.
        Some(rack) => {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| knobs(ui, actions));
                let midi = device.kind == sounder_engine::DeviceKind::MidiRack;
                ui.vertical(|ui| {
                    racks::show(
                        ui,
                        controller,
                        RackOwner::Device(id),
                        rack,
                        midi,
                        &[],
                        actions,
                    );
                });
            });
        }
        None => knobs(ui, actions),
    }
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

/// Tell if a device kind reduces the gain and shows a gain reduction bar.
fn is_dynamics(kind: sounder_engine::DeviceKind) -> bool {
    use sounder_engine::DeviceKind;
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
