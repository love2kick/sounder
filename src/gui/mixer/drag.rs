//! The drag of a track by the name of its strip.

use eframe::egui::{Id, Sense, Ui};
use sounder_engine::TrackId;
use sounder_model::TrackModel;

use crate::controller::Controller;
use crate::gui::actions::{Action, SelectAction};
use crate::gui::info::Hint;
use crate::gui::{View, menus};

/// The hint of the drag handle of a track.
pub const DRAG_HINT: &str = "Drag the track to a new position, into a group or out of it. A group \
                             takes its tracks along. Right-click for the track menu.";

/// The drag payload of a track: the user drags a track to a new position.
#[derive(Debug, Clone, Copy)]
pub struct TrackDrag(pub TrackId);

/// Show a handle that drags a track to a new position.
///
/// A click on the handle selects the track and a right-click gives the track
/// menu of `view`, like the rest of the header.
pub fn drag_handle(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    view: View,
    actions: &mut Vec<Action>,
) {
    let handle = ui.dnd_drag_source(
        Id::unique(("track drag", track.id.0)),
        TrackDrag(track.id),
        |ui| {
            ui.weak("⠿");
        },
    );
    // The drag source of egui takes drags only.
    let response = handle.response.interact(Sense::click()).hint(DRAG_HINT);
    if response.clicked() {
        actions.push(SelectAction::Track(track.id).into());
    }
    response.context_menu(|ui| menus::track_menu(ui, controller, track, view, actions));
}
