//! The device panel: the instrument and the effect chain of one channel.
//!
//! A menu selects the channel: a track, a return track or the master. A MIDI
//! track shows its instrument first. Each effect device is a box with its
//! name, an "On" switch (bypass), move buttons, a remove button and one
//! control for each parameter. The controls come from the parameter list of
//! the device, so all devices use the same panel code.
//!
//! A right-click on a box opens its menu (see [`super::menus`]). A right-click
//! on the empty part of the chain adds an effect at the end.

use eframe::egui::{ComboBox, Frame, Grid, Response, RichText, ScrollArea, Slider, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::{ChannelTarget, model_params};
use sounder_model::{DeviceModel, Project};
use sounder_plugin::{Owner, PluginStatus};

use super::actions::Action;
use super::{instrument, menus};
use crate::controller::{Controller, LearnTarget};

/// The width of a parameter slider in points.
const SLIDER_WIDTH: f32 = 110.0;

/// The largest height of the device chain as a part of the window height.
const MAX_HEIGHT_PART: f32 = 0.45;

/// Show the instrument box of a MIDI track. Other channels show nothing.
fn instrument_box(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    actions: &mut Vec<Action>,
) {
    let ChannelTarget::Track(id) = target else {
        return;
    };
    let Some(track) = controller.project().track(id).filter(|t| t.is_midi()) else {
        return;
    };
    let response = device_frame(ui, ("instrument box", id.0), |ui| {
        instrument::show(ui, controller, track, actions);
    });
    response.context_menu(|ui| {
        menus::instrument_menu(ui, controller, track, actions);
    });
}

/// Show the panel for the channel `selected`. Change `selected` when the user picks another channel.
///
/// `None`, or a channel that does not exist, selects the armed track (or the
/// first track, or the master).
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    selected: &mut Option<ChannelTarget>,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let selected = match selected {
        Some(target) if project.has_channel(*target) => target,
        _ => selected.insert(default_channel(controller)),
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new("Devices").strong());
        ComboBox::from_id_salt("device_channel")
            .selected_text(channel_name(project, *selected))
            .show_ui(ui, |ui| {
                for target in channels(project) {
                    ui.selectable_value(selected, target, channel_name(project, target));
                }
            });
        let target = *selected;
        ui.menu_button("+ Add effect", |ui| {
            menus::effect_items(
                ui,
                controller,
                menus::is_midi_track(controller, target),
                |choice| Action::InsertDevice(target, None, choice),
                actions,
            );
        });
    });

    let target = *selected;
    // The panel takes at most a part of the window: the Session view stays visible.
    let max_height = ui.ctx().content_rect().height() * MAX_HEIGHT_PART;
    ScrollArea::both()
        .id_salt("device_chain")
        .auto_shrink([false, true])
        .max_height(max_height)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let devices = project.devices(target).unwrap_or_default();
                // The MIDI effects come first, then the instrument, then the audio effects.
                let midi_count = devices.iter().take_while(|d| d.kind.is_midi()).count();
                for (position, device) in devices.iter().enumerate() {
                    if position == midi_count {
                        instrument_box(ui, controller, target, actions);
                    }
                    let response = device_frame(ui, ("device box", device.id.0), |ui| {
                        device_box(ui, controller, device, position, devices.len(), actions);
                    });
                    response.context_menu(|ui| {
                        menus::device_menu(
                            ui,
                            controller,
                            target,
                            device,
                            position,
                            devices.len(),
                            actions,
                        );
                    });
                }
                if midi_count == devices.len() {
                    instrument_box(ui, controller, target, actions);
                }
                let hint = if devices.is_empty() {
                    "No effects. Right-click here or use \"+ Add effect\"."
                } else {
                    "Right-click here to add an effect."
                };
                let empty = menus::clickable(ui, ("empty chain", target), |ui| {
                    ui.set_min_size(eframe::egui::vec2(ui.available_width().max(160.0), 40.0));
                    ui.weak(hint);
                });
                empty.context_menu(|ui| {
                    ui.label(RichText::new("Add an effect").strong());
                    menus::effect_items(
                        ui,
                        controller,
                        menus::is_midi_track(controller, target),
                        |choice| Action::InsertDevice(target, None, choice),
                        actions,
                    );
                });
            });
        });
}

/// Give the channel to show when the selected channel is gone: the armed
/// track, the first track or the master.
fn default_channel(controller: &Controller) -> ChannelTarget {
    let project = controller.project();
    controller
        .armed_track()
        .or_else(|| project.tracks().first().map(|t| t.id))
        .map_or(ChannelTarget::Master, ChannelTarget::Track)
}

/// All channels, in the order of the mixer.
fn channels(project: &Project) -> Vec<ChannelTarget> {
    project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .chain(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        )
        .chain([ChannelTarget::Master])
        .collect()
}

/// Give the name of a channel for the menu, for example `3 Bass` or `r1 FX`.
fn channel_name(project: &Project, target: ChannelTarget) -> String {
    let name = match target {
        ChannelTarget::Track(id) => project.track(id).map(|t| t.name.as_str()),
        ChannelTarget::Return(id) => project.return_track(id).map(|r| r.name.as_str()),
        ChannelTarget::Master => return "Master".to_owned(),
    };
    format!("{target} {}", name.unwrap_or_default())
}

/// Show a device box. Give the response of its background for the right-click menu.
fn device_frame(
    ui: &mut Ui,
    id_salt: impl eframe::egui::AsIdSalt,
    contents: impl FnOnce(&mut Ui),
) -> Response {
    menus::clickable(ui, id_salt, |ui| {
        Frame::group(ui.style()).show(ui, |ui| {
            ui.vertical(contents);
        });
    })
}

/// Show one effect device: the header with the switches and the parameter controls.
fn device_box(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    position: usize,
    count: usize,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} {}", device.id, device.name())).strong());
        if device.plugin.is_some() {
            plugin_status(ui, controller, Owner::Device(device.id), actions);
        }
        let mut on = !device.bypass;
        if ui
            .toggle_value(&mut on, "On")
            .on_hover_text("Turn the device on or off (bypass)")
            .changed()
        {
            actions.push(Action::DeviceBypass(device.id, !on));
        }
        if ui
            .add_enabled(position > 0, eframe::egui::Button::new("◀"))
            .on_hover_text("Move to the left")
            .clicked()
        {
            actions.push(Action::MoveDevice(device.id, position - 1));
        }
        if ui
            .add_enabled(position + 1 < count, eframe::egui::Button::new("▶"))
            .on_hover_text("Move to the right")
            .clicked()
        {
            actions.push(Action::MoveDevice(device.id, position + 1));
        }
        if ui.button("✕").on_hover_text("Remove the device").clicked() {
            actions.push(Action::RemoveDevice(device.id));
        }
    });
    let id = device.id;
    Grid::new(("device", id.0))
        .num_columns(3)
        .spacing([6.0, 3.0])
        .show(ui, |ui| {
            for (index, info) in model_params(device).iter().enumerate() {
                let value = device.params.get(index).copied().unwrap_or(info.default);
                param_control(
                    ui,
                    controller,
                    ("device", id.0, index),
                    info,
                    value,
                    LearnTarget::Device(id, index),
                    |value| Action::DeviceParam(id, index, value),
                    actions,
                );
                ui.end_row();
            }
        });
}

/// Show the plugins of the catalog (effects, or `instruments`) as menu buttons, and a rescan button.
///
/// A click adds the action that `action` makes from the plugin ID.
pub fn plugin_menu(
    ui: &mut Ui,
    controller: &Controller,
    instruments: bool,
    action: impl Fn(String) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new("CLAP plugins").weak());
    let catalog = controller.plugin_catalog();
    let plugins: Vec<_> = if instruments {
        catalog.instruments().collect()
    } else {
        catalog.effects().collect()
    };
    if plugins.is_empty() {
        ui.weak("No plugins found.");
    }
    for plugin in plugins {
        let button = ui.button(&plugin.name).on_hover_text(format!(
            "{} {}\n{}",
            plugin.vendor,
            plugin.version,
            plugin.path.display()
        ));
        if button.clicked() {
            actions.push(action(plugin.id.clone()));
            ui.close();
        }
    }
    ui.separator();
    let text = if controller.plugin_scan_running() {
        "Scanning…"
    } else {
        "Rescan plugins"
    };
    if ui
        .add_enabled(
            !controller.plugin_scan_running(),
            eframe::egui::Button::new(text),
        )
        .on_hover_text("Search the CLAP folders again")
        .clicked()
    {
        actions.push(Action::RescanPlugins);
    }
}

/// Show the state of a plugin: "missing" with the reason, or a window button.
pub fn plugin_status(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    match controller.plugin_status(owner) {
        Some(PluginStatus::Missing(reason)) => {
            ui.colored_label(ui.visuals().error_fg_color, "missing")
                .on_hover_text(format!(
                    "{reason}\nThe project keeps the plugin state. Install the plugin and rescan."
                ));
        }
        Some(PluginStatus::Running) => {
            if controller.plugin_has_window(owner)
                && ui
                    .button("Window")
                    .on_hover_text("Open the plugin window")
                    .clicked()
            {
                actions.push(Action::OpenPluginWindow(owner));
            }
            preset_bar(ui, controller, owner, actions);
        }
        None => {}
    }
}

/// Show the preset menu of a running plugin, the previous and next buttons and "Save".
fn preset_bar(ui: &mut Ui, controller: &Controller, owner: Owner, actions: &mut Vec<Action>) {
    let current = controller.plugin_preset_name(owner).unwrap_or("Presets");
    ui.menu_button(current, |ui| {
        let list = controller.plugin_presets(owner);
        if list.is_empty() {
            ui.weak("No presets");
        }
        let mut user = false;
        for entry in list {
            if !entry.factory && !user {
                ui.separator();
                user = true;
            }
            if ui.button(&entry.name).clicked() {
                actions.push(Action::LoadPreset(owner, entry.path));
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Load a preset of the plugin");
    if ui
        .small_button("◀")
        .on_hover_text("Previous preset")
        .clicked()
    {
        actions.push(Action::StepPreset(owner, -1));
    }
    if ui.small_button("▶").on_hover_text("Next preset").clicked() {
        actions.push(Action::StepPreset(owner, 1));
    }
    if ui
        .small_button("Save…")
        .on_hover_text("Save the plugin state as a user preset")
        .clicked()
    {
        actions.push(Action::OpenSavePreset(owner));
    }
    if controller.is_fm6(owner) {
        if ui
            .small_button("Import .syx…")
            .on_hover_text("Import a SysEx voice or a bank of 32 voices as user presets")
            .clicked()
        {
            actions.push(Action::OpenSysexDialog(owner, false));
        }
        if ui
            .small_button("Export .syx…")
            .on_hover_text("Save the current voice as a SysEx file")
            .clicked()
        {
            actions.push(Action::OpenSysexDialog(owner, true));
        }
    }
}

/// Show the name, the control and the MIDI learn button of one parameter.
///
/// A continuous parameter gets a slider on the scale of the parameter (log
/// for times and frequencies). A double click sets the default value. A
/// stepped parameter gets a menu.
#[expect(
    clippy::too_many_arguments,
    reason = "one control needs the parameter, its value, its learn target and its action"
)]
pub fn param_control(
    ui: &mut Ui,
    controller: &Controller,
    id_salt: impl eframe::egui::AsIdSalt,
    info: &ParamInfo,
    value: f32,
    learn: LearnTarget,
    action: impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.label(info.name);
    if info.steps.is_empty() {
        let mut position = info.to_normalized(value);
        let response = ui.add_sized(
            [SLIDER_WIDTH, 18.0],
            Slider::new(&mut position, 0.0..=1.0)
                .show_value(false)
                .text(info.format(value)),
        );
        if response.double_clicked() {
            actions.push(action(info.default));
        } else if response.changed() {
            actions.push(action(info.from_normalized(position)));
        }
    } else {
        let mut step = value as usize;
        ComboBox::from_id_salt(id_salt)
            .width(SLIDER_WIDTH)
            .selected_text(info.format(value))
            .show_ui(ui, |ui| {
                for (n, name) in info.steps.iter().enumerate() {
                    if ui.selectable_value(&mut step, n, *name).changed() {
                        actions.push(action(n as f32));
                    }
                }
            });
    }
    instrument::learn_button(ui, controller, learn, actions);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_list_has_tracks_returns_and_master() {
        let mut project = Project::new();
        let track = project.add_track("Drums");
        let ret = project.add_return("FX");
        assert_eq!(
            channels(&project),
            [
                ChannelTarget::Track(track),
                ChannelTarget::Return(ret),
                ChannelTarget::Master
            ]
        );
        assert_eq!(
            channel_name(&project, ChannelTarget::Track(track)),
            "1 Drums"
        );
        assert_eq!(channel_name(&project, ChannelTarget::Return(ret)), "r1 FX");
        assert_eq!(channel_name(&project, ChannelTarget::Master), "Master");
    }
}
