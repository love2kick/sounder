//! The large window of a Sounder synth.
//!
//! The button "Large" in the preset header opens it ([`button`]). The window has the preset header
//! and all parts of the synth at once, in their full size. It stays open while another track is
//! selected. The list of the open windows is in the egui memory: it is not a part of the project.
//!
//! Only MDRC has a large form now ([`has_window`]): the pictures of the other synths have fixed
//! sizes.

use eframe::egui::{self, Context, Id, Ui, Vec2, Window, vec2};
use sounder_engine::TrackId;
use sounder_model::TrackModel;

use super::actions::Action;
use super::info::Hint;
use super::{instrument, mdrc_panel};
use crate::controller::Controller;

/// The size of the content of a new window in points.
const START_SIZE: Vec2 = vec2(1_340.0, 760.0);

/// The room of the preset header and the edges around the panel in points.
const AROUND: Vec2 = vec2(12.0, 44.0);

/// The room that the window leaves at the edges of the program window in points.
const EDGE: Vec2 = vec2(40.0, 80.0);

/// Give the ID of the list of the open windows in the egui memory.
fn list_id() -> Id {
    Id::unique("synth windows")
}

/// Give the ID of the window of the synth of `track`.
pub fn window_id(track: TrackId) -> Id {
    Id::unique(("synth window", track.0))
}

/// Give the tracks whose synth has an open window.
fn open(ctx: &Context) -> Vec<TrackId> {
    ctx.data(|d| d.get_temp(list_id())).unwrap_or_default()
}

/// Tell if the synth of `track` has a large window.
pub fn has_window(track: &TrackModel) -> bool {
    let instrument = track.instrument.as_ref();
    let plugin = instrument.and_then(|instrument| instrument.plugin.as_ref());
    plugin.is_some_and(|plugin| plugin.id == sounder_mdrc::ID)
}

/// Show the button that opens or closes the window of the synth of `track`.
pub fn button(ui: &mut Ui, track: TrackId) {
    let mut list = open(ui.ctx());
    let is_open = list.contains(&track);
    if ui
        .add(egui::Button::new("Large").selected(is_open))
        .hint("Open the synth in a large window, or close the window")
        .clicked()
    {
        if is_open {
            list.retain(|other| *other != track);
        } else {
            list.push(track);
        }
        ui.data_mut(|d| d.insert_temp(list_id(), list));
    }
}

/// Show the open windows. The window of a synth that is gone closes. `favorites` are the favourite
/// browser items of the settings.
pub fn show(
    ctx: &Context,
    controller: &Controller,
    favorites: &[String],
    actions: &mut Vec<Action>,
) {
    let mut list = open(ctx);
    if list.is_empty() {
        return;
    }
    let least = mdrc_panel::least_window() + AROUND;
    let start = START_SIZE.min(ctx.content_rect().size() - EDGE).max(least);
    list.retain(|id| {
        let track = controller.project().track(*id);
        let Some(track) = track.filter(|track| has_window(track)) else {
            return false;
        };
        let name = track.instrument.as_ref().map_or("", |i| i.name());
        let mut open = true;
        Window::new(format!("{name} · {}", track.name))
            .id(window_id(*id))
            .open(&mut open)
            .collapsible(false)
            .default_size(start)
            .min_size(least)
            .show(ctx, |ui| {
                instrument::large(ui, controller, track, favorites, actions);
            });
        open
    });
    ctx.data_mut(|d| d.insert_temp(list_id(), list));
}
