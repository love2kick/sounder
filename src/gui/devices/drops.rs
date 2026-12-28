//! The drops on the chain, and the "+" at its end.

use eframe::egui::{
    Button, DragAndDrop, Popup, Rect, Response, RichText, SetOpenCommand, Ui, pos2,
};
use sounder_engine::ChannelTarget;

use super::DeviceDrag;
use super::chain::Chain;
use crate::controller::{Controller, Place};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::browser::{self, BrowserDrag};
use crate::gui::info::Hint;
use crate::gui::menus;

/// The size of the "+" button at the end of the chain in points.
const ADD_SIZE: [f32; 2] = [56.0, 56.0];

/// The width of the hint of an empty device chain in points.
const EMPTY_TEXT_WIDTH: f32 = 150.0;

/// The width of the line that shows where a dragged device goes, in points.
const DROP_LINE: f32 = 3.0;

/// Accept a device or a browser item that the user drops on a track header:
/// it goes to the end of the chain of `target`.
///
/// Ctrl at the drop makes a copy of a device. The header shows a frame and
/// the label shows the result while an item is over it.
pub fn accept_device_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    target: ChannelTarget,
    actions: &mut Vec<Action>,
) {
    let chain = sounder_model::ChainRef::Channel(target);
    crate::gui::dnd::device_target(ui, response, controller, chain, None, actions);
    let place = match target {
        ChannelTarget::Track(track) => Place::Track(track),
        other => Place::Chain(other, None),
    };
    browser::accept_drop(ui, response, controller, place, actions);
}

/// Accept a device or a browser item that the user drops on a device box: it
/// goes before the box (left half) or after it (right half). A line shows the
/// place. Give the place in the chain while a dragged item is over the box.
pub(super) fn drop_target(
    ui: &Ui,
    response: &Response,
    chain: &Chain<'_>,
    position: usize,
    actions: &mut Vec<Action>,
) -> Option<usize> {
    let (controller, target) = (chain.controller, chain.target);
    let dragging = DragAndDrop::has_payload_of_type::<DeviceDrag>(ui.ctx())
        || DragAndDrop::has_payload_of_type::<BrowserDrag>(ui.ctx());
    let pointer = ui.input(|i| i.pointer.interact_pos())?;
    let after = pointer.x > response.rect.center().x;
    let at = position + usize::from(after);
    let is_over = dragging && response.contains_pointer();
    if is_over {
        let x = if after {
            response.rect.right()
        } else {
            response.rect.left()
        };
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(x - DROP_LINE / 2.0, response.rect.top()),
                pos2(x + DROP_LINE / 2.0, response.rect.bottom()),
            ),
            1.0,
            ui.visuals().selection.stroke.color,
        );
    }
    let chain = sounder_model::ChainRef::Channel(target);
    crate::gui::dnd::device_target(ui, response, controller, chain, Some(at), actions);
    crate::gui::dnd::item_target(
        ui,
        response,
        controller,
        Place::Chain(target, Some(at)),
        actions,
    );
    is_over.then_some(at)
}

/// Show the large "+" at the end of the chain: a click or a right-click opens
/// the effect menu, and a dropped device goes to the end of the chain.
pub(super) fn add_target(ui: &mut Ui, chain: &Chain<'_>, actions: &mut Vec<Action>) {
    let (controller, target) = (chain.controller, chain.target);
    ui.vertical(|ui| {
        let button = ui
            .add_sized(ADD_SIZE, Button::new(RichText::new("+").size(26.0)))
            .hint(
                "Add an effect at the end of the chain. Drop a device here to move it to the end.",
            );
        if chain.devices.is_empty() {
            ui.set_max_width(EMPTY_TEXT_WIDTH);
            ui.add(
                eframe::egui::Label::new(
                    RichText::new(
                        "← No effects yet. Drag an effect from the browser (Ctrl+Alt+B) \
                         here, or click +.",
                    )
                    .weak(),
                )
                .wrap(),
            );
        }
        accept_device_drop(ui, &button, controller, target, actions);
        let items = |ui: &mut Ui, actions: &mut Vec<Action>| {
            ui.label(RichText::new("Add an effect").strong());
            if controller.has_copied_device() && ui.button("Paste device (Ctrl+V)").clicked() {
                actions.push(DeviceAction::Paste(target, None).into());
                ui.close();
            }
            menus::effect_items(
                ui,
                controller,
                menus::is_midi_track(controller, target),
                |choice| Action::Device(DeviceAction::Insert(target, None, choice)),
                actions,
            );
        };
        // One popup for both mouse buttons: `Popup::menu` and `context_menu` of one widget
        // have the same ID, and the second one closes the popup that the first one opens.
        let open = if button.secondary_clicked() {
            Some(SetOpenCommand::Bool(true))
        } else {
            button.clicked().then_some(SetOpenCommand::Toggle)
        };
        Popup::menu(&button)
            .open_memory(open)
            .show(|ui| items(ui, actions));
    });
}
