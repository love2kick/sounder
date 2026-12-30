//! The menu of an effect device and the list of the effects.

use eframe::egui::{Button, RichText, Ui};
use sounder_engine::{ChannelTarget, DeviceId, DeviceKind};
use sounder_model::DeviceModel;
use sounder_plugin::Owner;

use super::{filter_field, is_midi_track, matches, sidechain_items};
use crate::controller::{Controller, DeviceChoice};
use crate::gui::actions::{Action, DeviceAction, PluginAction, RackAction};
use crate::gui::devices::plugin_menu;
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// Show the effects as items: the MIDI effects (with `midi`), the built-in
/// audio effects and the CLAP effects.
pub fn effect_items(
    ui: &mut Ui,
    controller: &Controller,
    midi: bool,
    action: impl Fn(DeviceChoice) -> Action,
    actions: &mut Vec<Action>,
) {
    let filter = filter_field(ui);
    if midi && filter.is_empty() {
        ui.menu_button("MIDI effects", |ui| {
            for kind in DeviceKind::MIDI_EFFECTS {
                if ui
                    .button(kind.name())
                    .hint("A MIDI effect changes the notes before the instrument")
                    .clicked()
                {
                    actions.push(action(DeviceChoice::Builtin(kind)));
                    ui.close();
                }
            }
        });
        ui.separator();
    }
    // With a search text, the MIDI effects show in the same list.
    let midi_kinds = if midi && !filter.is_empty() {
        &DeviceKind::MIDI_EFFECTS[..]
    } else {
        &[]
    };
    for kind in midi_kinds
        .iter()
        .chain(DeviceKind::ALL.iter())
        .chain(if midi {
            &[DeviceKind::AudioRack, DeviceKind::MidiRack][..]
        } else {
            &[DeviceKind::AudioRack][..]
        })
    {
        if matches(&filter, kind.name()) && ui.button(kind.name()).clicked() {
            actions.push(action(DeviceChoice::Builtin(*kind)));
            ui.close();
        }
    }
    ui.separator();
    plugin_menu(
        ui,
        controller,
        false,
        &filter,
        |id| action(DeviceChoice::Plugin(id)),
        actions,
    );
}

/// Show the menu of an effect device: insert before or after, replace,
/// bypass, move and remove.
pub fn device_menu(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    device: &DeviceModel,
    position: usize,
    count: usize,
    actions: &mut Vec<Action>,
) {
    let id = device.id;
    ui.label(RichText::new(device.name()).strong());
    insert_items(ui, controller, (target, id, position), actions);
    ui.separator();
    let bypass = if device.bypass { "Turn on" } else { "Bypass" };
    if ui.button(bypass).clicked() {
        actions.push(DeviceAction::Bypass(id, !device.bypass).into());
        ui.close();
    }
    move_items(ui, id, position, count, actions);
    if ui
        .add(menu_button("Group into a rack", KeyCommand::GroupDevice))
        .hint("Put the device into a new rack")
        .clicked()
    {
        actions.push(RackAction::Group(id).into());
        ui.close();
    }
    if device.kind.takes_sidechain()
        && (device.kind != DeviceKind::Plugin || controller.plugin_takes_sidechain(id))
    {
        ui.menu_button("Side-chain", |ui| {
            sidechain_items(ui, controller, target, device, actions);
        });
    }
    plugin_window_item(ui, controller, Owner::Device(id), actions);
    ui.separator();
    if ui
        .add(menu_button("Duplicate", KeyCommand::Duplicate))
        .clicked()
    {
        actions.push(DeviceAction::Duplicate(id).into());
        ui.close();
    }
    copy_items(ui, controller, (target, id, position), actions);
    ui.separator();
    if ui.add(menu_button("Remove", KeyCommand::Delete)).clicked() {
        actions.push(DeviceAction::Remove(id).into());
        ui.close();
    }
}

/// Show the menus that insert a device beside the device `id`, or replace it.
fn insert_items(
    ui: &mut Ui,
    controller: &Controller,
    (target, id, position): (ChannelTarget, DeviceId, usize),
    actions: &mut Vec<Action>,
) {
    let midi = is_midi_track(controller, target);
    ui.menu_button("Insert before", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::Device(DeviceAction::Insert(target, Some(position), choice)),
            actions,
        );
    });
    ui.menu_button("Insert after", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::Device(DeviceAction::Insert(target, Some(position + 1), choice)),
            actions,
        );
    });
    ui.menu_button("Replace", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::Device(DeviceAction::Replace(id, choice)),
            actions,
        );
    });
}

/// Show the items that move the device `id` in its chain of `count` devices.
fn move_items(ui: &mut Ui, id: DeviceId, position: usize, count: usize, actions: &mut Vec<Action>) {
    if ui
        .add_enabled(position > 0, Button::new("Move left"))
        .why("Move left: the device is the first in the chain")
        .clicked()
    {
        actions.push(DeviceAction::Move(id, position - 1).into());
        ui.close();
    }
    if ui
        .add_enabled(position + 1 < count, Button::new("Move right"))
        .why("Move right: the device is the last in the chain")
        .clicked()
    {
        actions.push(DeviceAction::Move(id, position + 1).into());
        ui.close();
    }
}

/// Show the items that copy and cut the device `id`, and paste a device after it.
fn copy_items(
    ui: &mut Ui,
    controller: &Controller,
    (target, id, position): (ChannelTarget, DeviceId, usize),
    actions: &mut Vec<Action>,
) {
    if ui.add(menu_button("Copy", KeyCommand::Copy)).clicked() {
        actions.push(DeviceAction::Copy(id).into());
        ui.close();
    }
    if ui.add(menu_button("Cut", KeyCommand::Cut)).clicked() {
        actions.push(DeviceAction::Cut(id).into());
        ui.close();
    }
    if ui
        .add_enabled(
            controller.has_copied_device(),
            menu_button("Paste after", KeyCommand::Paste),
        )
        .why("Paste: no device is copied. Copy a device first (Ctrl+C)")
        .clicked()
    {
        actions.push(DeviceAction::Paste(target, Some(position + 1)).into());
        ui.close();
    }
}

/// Show "Open plugin window" and "Close plugin window" if the owner has a
/// running plugin with a window, and the "Run in own process" switch for a plugin.
pub(super) fn plugin_window_item(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    if controller.plugin_can_open_window(owner) {
        let open = controller.plugin_window_open(owner);
        if ui
            .button("Open plugin window")
            .hint(crate::gui::devices::window_hint(open))
            .clicked()
        {
            actions.push(PluginAction::OpenWindow(owner).into());
            ui.close();
        }
        if open
            && ui
                .button("Close plugin window")
                .hint("Close the window. The plugin plays on")
                .clicked()
        {
            actions.push(PluginAction::CloseWindow(owner).into());
            ui.close();
        }
    }
    if controller.plugin_status(owner).is_some() {
        let mut isolated = controller.plugin_isolated(owner);
        if ui
            .checkbox(&mut isolated, "Run in own process")
            .hint("A crash or a hang of the plugin then does not stop Sounder. Adds one block of latency.")
            .clicked()
        {
            actions.push(PluginAction::SetIsolated(owner, isolated).into());
            ui.close();
        }
    }
}
