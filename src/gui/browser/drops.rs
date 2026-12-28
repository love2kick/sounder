//! The drops of browser items on the parts of the window, and the button of a hot-swap.

use eframe::egui::{self, Button, Response, Ui};
use sounder_engine::TrackId;

use super::SAMPLE_SWAP_HINT;
use crate::browser::BrowserItem;
use crate::controller::{Controller, Place};
use crate::gui::actions::{Action, BrowserAction};
use crate::gui::info::Hint;

/// The payload of a drag from the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserDrag(pub BrowserItem);

/// Accept a browser item that the user drops on `response`: it goes to `place`.
///
/// The response shows a frame and the label shows the result while an item
/// is over it. Give `true` if an item was dropped.
pub fn accept_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    place: Place,
    actions: &mut Vec<Action>,
) -> bool {
    crate::gui::dnd::item_target(ui, response, controller, place, actions)
}

/// Make `response` the instrument of `track` as a target: a browser item
/// replaces the instrument or loads into it. An effect goes to the target around
/// it. Give `true` if an item was dropped.
pub fn accept_instrument_drop(
    ui: &Ui,
    response: &Response,
    controller: &Controller,
    track: TrackId,
    actions: &mut Vec<Action>,
) -> bool {
    let fits = egui::DragAndDrop::payload::<BrowserDrag>(ui.ctx())
        .is_some_and(|drag| !matches!(drag.0, BrowserItem::Effect(_)));
    let place = Place::Replace(sounder_plugin::Owner::Instrument(track));
    fits && accept_drop(ui, response, controller, place, actions)
}

/// Show the hot-swap button of a device or a pad: it selects it as the target
/// of the browser. `sample` tells if the place takes samples.
pub fn hot_swap_button(
    ui: &mut Ui,
    place: Place,
    name: &str,
    sample: bool,
    actions: &mut Vec<Action>,
) {
    let hint = if sample {
        SAMPLE_SWAP_HINT
    } else {
        "Hot-swap: double-click an item in the browser to replace this"
    };
    if ui.add(Button::new("⇄").frame(false)).hint(hint).clicked() {
        actions.push(BrowserAction::HotSwap(place, name.to_owned()).into());
    }
}
