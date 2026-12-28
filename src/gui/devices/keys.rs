//! The keys of the selected device.

use eframe::egui::{Key, Modifiers, Ui};
use sounder_engine::{DeviceId, TrackId};

use super::chain::Chain;
use super::{DevicePanelUi, Selected};
use crate::gui::actions::{Action, DeviceAction, InstrumentAction, RackAction};
use crate::gui::{panel_window, patch_editor};

/// The keys that the user pressed in this frame.
struct Pressed {
    delete: bool,
    duplicate: bool,
    copy: bool,
    cut: bool,
    paste: bool,
    group: bool,
}

impl Pressed {
    /// Take the keys: the views do not get them.
    fn take(ui: &Ui) -> Self {
        ui.input_mut(|input| Self {
            delete: input.consume_key(Modifiers::NONE, Key::Delete)
                || input.consume_key(Modifiers::NONE, Key::Backspace),
            duplicate: input.consume_key(Modifiers::COMMAND, Key::D),
            copy: input.consume_key(Modifiers::COMMAND, Key::C),
            cut: input.consume_key(Modifiers::COMMAND, Key::X),
            paste: input.consume_key(Modifiers::COMMAND, Key::V),
            group: input.consume_key(Modifiers::COMMAND, Key::G),
        })
    }
}

/// Do the keys of the selected device: Delete, Ctrl+D, Ctrl+G, Ctrl+C, Ctrl+X and Ctrl+V.
///
/// The panel takes the keys before the views, so a selected device gets them
/// and a selected clip or slot does not. A text field with the focus gets
/// the keys first.
pub(super) fn selection_keys(
    ui: &Ui,
    chain: &Chain<'_>,
    panel: &DevicePanelUi,
    actions: &mut Vec<Action>,
) {
    let Some(selected) = panel.selected else {
        return;
    };
    // The keys of a patch graph or a picture under the pointer belong to them.
    let ctx = ui.ctx();
    if ctx.egui_wants_keyboard_input() || patch_editor::has_keys(ctx) || panel_window::has_keys(ctx)
    {
        return;
    }
    let pressed = Pressed::take(ui);
    match selected {
        Selected::Device(id) => device_keys(chain, id, &pressed, actions),
        Selected::Instrument(track) => instrument_keys(chain, track, &pressed, actions),
    }
}

/// Do the keys for the selected effect device `id`.
fn device_keys(chain: &Chain<'_>, id: DeviceId, pressed: &Pressed, actions: &mut Vec<Action>) {
    if pressed.delete {
        actions.push(DeviceAction::Remove(id).into());
    }
    if pressed.duplicate {
        actions.push(DeviceAction::Duplicate(id).into());
    }
    if pressed.group {
        actions.push(RackAction::Group(id).into());
    }
    if pressed.copy {
        actions.push(DeviceAction::Copy(id).into());
    }
    if pressed.cut {
        actions.push(DeviceAction::Cut(id).into());
    }
    if pressed.paste && chain.controller.has_copied_device() {
        let after = chain.devices.iter().position(|d| d.id == id);
        let after = after.map(|position| position + 1);
        actions.push(DeviceAction::Paste(chain.target, after).into());
    }
}

/// Do the keys for the selected instrument of `track`.
fn instrument_keys(
    chain: &Chain<'_>,
    track: TrackId,
    pressed: &Pressed,
    actions: &mut Vec<Action>,
) {
    if pressed.delete {
        actions.push(InstrumentAction::Set(track, None).into());
    }
    if pressed.paste && chain.controller.has_copied_device() {
        actions.push(DeviceAction::Paste(chain.target, None).into());
    }
}
