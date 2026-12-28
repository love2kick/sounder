//! The keys of the selected device.

use eframe::egui::{Key, Modifiers, Ui};
use sounder_engine::ChannelTarget;
use sounder_model::DeviceModel;

use super::{DevicePanelUi, Selected};
use crate::controller::Controller;
use crate::gui::actions::{Action, DeviceAction, InstrumentAction, RackAction};

/// Do the keys of the selected device: Delete, Ctrl+D, Ctrl+C and Ctrl+V.
///
/// The panel takes the keys before the views, so a selected device gets them
/// and a selected clip or slot does not. A text field with the focus gets
/// the keys first.
pub(super) fn selection_keys(
    ui: &Ui,
    controller: &Controller,
    panel: &DevicePanelUi,
    target: ChannelTarget,
    devices: &[DeviceModel],
    actions: &mut Vec<Action>,
) {
    let Some(selected) = panel.selected else {
        return;
    };
    // The keys of a patch graph or a picture under the pointer belong to them.
    let ctx = ui.ctx();
    if ctx.egui_wants_keyboard_input()
        || crate::gui::patch_editor::has_keys(ctx)
        || crate::gui::large_view::has_keys(ctx)
    {
        return;
    }
    let (delete, duplicate, copy, cut, paste, group) = ui.input_mut(|input| {
        (
            input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace),
            input.consume_key(Modifiers::COMMAND, Key::D),
            input.consume_key(Modifiers::COMMAND, Key::C),
            input.consume_key(Modifiers::COMMAND, Key::X),
            input.consume_key(Modifiers::COMMAND, Key::V),
            input.consume_key(Modifiers::COMMAND, Key::G),
        )
    });
    match selected {
        Selected::Device(id) => {
            if delete {
                actions.push(DeviceAction::Remove(id).into());
            }
            if duplicate {
                actions.push(DeviceAction::Duplicate(id).into());
            }
            if group {
                actions.push(RackAction::Group(id).into());
            }
            if copy {
                actions.push(DeviceAction::Copy(id).into());
            }
            if cut {
                actions.push(DeviceAction::Cut(id).into());
            }
            if paste && controller.has_copied_device() {
                let after = devices.iter().position(|d| d.id == id).map(|p| p + 1);
                actions.push(DeviceAction::Paste(target, after).into());
            }
        }
        Selected::Instrument(track) => {
            if delete {
                actions.push(InstrumentAction::Set(track, None).into());
            }
            if paste && controller.has_copied_device() {
                actions.push(DeviceAction::Paste(target, None).into());
            }
        }
    }
}
