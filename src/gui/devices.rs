//! The device panel: the instrument and the effect chain of one channel.
//!
//! A menu selects the channel: a track, a return track or the master. The
//! title shows the channel color, the instrument and the number of effects.
//! A MIDI track shows its instrument first. Each effect device is a box with
//! a power switch (bypass), its name, move buttons, a remove button and one
//! control for each parameter (see [`super::params`]). The controls come from
//! the parameter list of the device, so all devices use the same panel code.
//!
//! A right-click on a box opens its menu (see [`super::menus`]). The "+" at
//! the end of the chain adds an effect.

use eframe::egui::{
    Button, ComboBox, Frame, Popup, Response, RichText, ScrollArea, Sense, Ui, vec2,
};
use sounder_engine::{ChannelTarget, model_params};
use sounder_model::{DeviceModel, Project};
use sounder_plugin::{Owner, PluginStatus};

use super::actions::Action;
use super::params::{self, ParamTarget};
use super::{instrument, menus};
use crate::controller::{Controller, LearnTarget};

/// The size of the "+" button at the end of the chain in points.
const ADD_SIZE: [f32; 2] = [56.0, 56.0];

/// The parameter count above which an effect box uses two columns.
const LONG_LIST: usize = 12;

/// Show the instrument box of a MIDI track. Other channels show nothing.
fn instrument_box(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    let ChannelTarget::Track(id) = target else {
        return;
    };
    let Some(track) = controller.project().track(id).filter(|t| t.is_midi()) else {
        return;
    };
    let response = device_frame(ui, ("instrument box", id.0), |ui| {
        instrument::show(ui, controller, track, keys, actions);
    });
    response.context_menu(|ui| {
        menus::instrument_menu(ui, controller, track, actions);
    });
}

/// Show the panel for the channel `selected`. Change `selected` when the user picks another channel.
///
/// `None`, or a channel that does not exist, selects the armed track (or the
/// first track, or the master). `keys` tells if the computer keyboard plays notes.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    selected: &mut Option<ChannelTarget>,
    keys: bool,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let selected = match selected {
        Some(target) if project.has_channel(*target) => target,
        _ => selected.insert(default_channel(controller)),
    };

    ui.horizontal(|ui| {
        let (bar, _) = ui.allocate_exact_size(vec2(6.0, 18.0), Sense::hover());
        ui.painter()
            .rect_filled(bar, 1.0, channel_color(project, *selected));
        ComboBox::from_id_salt("device_channel")
            .selected_text(RichText::new(channel_name(project, *selected)).strong())
            .show_ui(ui, |ui| {
                for target in channels(project) {
                    ui.selectable_value(selected, target, channel_name(project, target));
                }
            })
            .response
            .on_hover_text("The channel that the device panel shows");
        ui.label(channel_summary(controller, *selected));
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
    // The chain scrolls inside the panel: the panel keeps the height that the user set.
    ScrollArea::both()
        .id_salt("device_chain")
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                let devices = project.devices(target).unwrap_or_default();
                // The MIDI effects come first, then the instrument, then the audio effects.
                let midi_count = devices.iter().take_while(|d| d.kind.is_midi()).count();
                for (position, device) in devices.iter().enumerate() {
                    if position == midi_count {
                        instrument_box(ui, controller, target, keys, actions);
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
                    instrument_box(ui, controller, target, keys, actions);
                }
                add_target(ui, controller, target, devices.is_empty(), actions);
            });
        });
}

/// Show the large "+" at the end of the chain: a click or a right-click opens the effect menu.
fn add_target(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    empty: bool,
    actions: &mut Vec<Action>,
) {
    ui.vertical(|ui| {
        let button = ui
            .add_sized(ADD_SIZE, Button::new(RichText::new("+").size(26.0)))
            .on_hover_text("Add an effect at the end of the chain");
        if empty {
            ui.weak("No effects yet.");
        }
        let items = |ui: &mut Ui, actions: &mut Vec<Action>| {
            ui.label(RichText::new("Add an effect").strong());
            menus::effect_items(
                ui,
                controller,
                menus::is_midi_track(controller, target),
                |choice| Action::InsertDevice(target, None, choice),
                actions,
            );
        };
        Popup::menu(&button).show(|ui| items(ui, actions));
        button.context_menu(|ui| items(ui, actions));
    });
}

/// Give the color of a channel: the track color, or the color of the text for others.
fn channel_color(project: &Project, target: ChannelTarget) -> eframe::egui::Color32 {
    match target {
        ChannelTarget::Track(id) => project
            .tracks()
            .iter()
            .position(|t| t.id == id)
            .map_or(eframe::egui::Color32::GRAY, |index| {
                menus::track_color(&project.tracks()[index], index)
            }),
        _ => eframe::egui::Color32::GRAY,
    }
}

/// Give the short description of a channel: the instrument (with the preset) and the effect count.
fn channel_summary(controller: &Controller, target: ChannelTarget) -> String {
    let project = controller.project();
    let effects = project.devices(target).map_or(0, |d| d.len());
    let effects = match effects {
        0 => "no effects".to_owned(),
        1 => "1 effect".to_owned(),
        n => format!("{n} effects"),
    };
    let instrument = match target {
        ChannelTarget::Track(id) => project.track(id).filter(|t| t.is_midi()).map(|t| {
            t.instrument.as_ref().map_or_else(
                || "no instrument".to_owned(),
                |i| match controller.plugin_preset_name(Owner::Instrument(id)) {
                    Some(preset) => format!("{} ({preset})", i.name()),
                    None => i.name().to_owned(),
                },
            )
        }),
        _ => None,
    };
    match instrument {
        Some(instrument) => format!("· {instrument} · {effects}"),
        None => format!("· {effects}"),
    }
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

/// Give the name of a channel for the menu, for example `3 Bass` or `FX (return)`.
fn channel_name(project: &Project, target: ChannelTarget) -> String {
    match target {
        ChannelTarget::Track(id) => {
            let name = project.track(id).map_or("", |t| t.name.as_str());
            format!("{id} {name}")
        }
        ChannelTarget::Return(id) => {
            let name = project.return_track(id).map_or("", |r| r.name.as_str());
            format!("{name} (return)")
        }
        ChannelTarget::Master => "Master".to_owned(),
    }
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
        let on = !device.bypass;
        let power = RichText::new("⏻").color(if on {
            ui.visuals().selection.stroke.color
        } else {
            ui.visuals().weak_text_color()
        });
        if ui
            .selectable_label(on, power)
            .on_hover_text(if on {
                "The device is on. Click to turn it off (bypass)."
            } else {
                "The device is off (bypass). Click to turn it on."
            })
            .clicked()
        {
            actions.push(Action::DeviceBypass(device.id, on));
        }
        let mut title = RichText::new(device.name()).strong();
        if device.bypass {
            title = title.weak();
        }
        ui.label(title)
            .on_hover_text(format!("Device {}. Right-click for more.", device.id));
        if device.plugin.is_some() {
            plugin_status(ui, controller, Owner::Device(device.id), actions);
        }
        if ui
            .add_enabled(position > 0, Button::new("◀"))
            .on_hover_text("Move to the left")
            .clicked()
        {
            actions.push(Action::MoveDevice(device.id, position - 1));
        }
        if ui
            .add_enabled(position + 1 < count, Button::new("▶"))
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
    let infos = model_params(device);
    // Plugins with many parameters use two columns: the box stays short.
    let columns = if infos.len() > LONG_LIST { 2 } else { 1 };
    params::show_list(
        ui,
        controller,
        ("device", id.0),
        infos,
        &device.params,
        &ParamTarget {
            columns,
            learn: |index| LearnTarget::Device(id, index),
            action: |index, value| Action::DeviceParam(id, index, value),
        },
        actions,
    );
}

/// Show the plugins of the catalog (effects, or `instruments`) as menu buttons, and a rescan button.
///
/// Only plugins whose name or vendor contains `filter` show. A click adds the
/// action that `action` makes from the plugin ID.
pub fn plugin_menu(
    ui: &mut Ui,
    controller: &Controller,
    instruments: bool,
    filter: &str,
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
    let plugins: Vec<_> = plugins
        .into_iter()
        .filter(|p| menus::matches(filter, &p.name) || menus::matches(filter, &p.vendor))
        .collect();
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
                    .button("Open window")
                    .on_hover_text("Open the window of the plugin")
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
        assert_eq!(
            channel_name(&project, ChannelTarget::Return(ret)),
            "FX (return)"
        );
        assert_eq!(channel_name(&project, ChannelTarget::Master), "Master");
    }
}
