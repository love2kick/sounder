//! The right-click menus for tracks, instruments and effect devices, and the
//! track colors.
//!
//! The Session view, the Arrangement view and the mixer use the same menus.
//! Each item gives an [`Action`]. All track, instrument and device changes are
//! undo steps in the controller.

mod device;
mod freeze;
mod instrument;
mod routing;
mod track;

use eframe::egui::{AsIdSalt, Button, Color32, Response, Sense, TextEdit, Ui, UiBuilder, vec2};
use sounder_engine::ChannelTarget;
use sounder_model::TrackModel;

use super::actions::{Action, ShowAction};
use crate::controller::Controller;
use crate::gui::info::Hint;
use crate::settings::ViewTab;

pub use self::device::{device_menu, effect_items};
pub use self::freeze::{bounce_menu, freeze_clip_item, freeze_items, unfreeze_item};
pub use self::instrument::{
    factory_midi_track_item, instrument_hover, instrument_menu, instrument_spot,
};
pub use self::routing::sidechain_items;
pub(super) use self::routing::{audio_input_items, output_items};
pub use self::track::{add_menu, bus_menu, track_menu};
pub use super::theme::{TRACK_COLORS, palette_color};

/// The number of colors that tracks without a color use, in the order of the positions.
const POSITION_COLORS: usize = 8;

/// Give the palette color index of a track at `index` in the track list.
pub fn color_index(track: &TrackModel, index: usize) -> u8 {
    track.color.unwrap_or((index % POSITION_COLORS) as u8)
}

/// Give the color of a track at `index` in the track list.
pub fn track_color(track: &TrackModel, index: usize) -> Color32 {
    palette_color(color_index(track, index))
}

/// Give the short instrument label of a track for the view headers: the
/// instrument name, or the kind of a track without an instrument.
pub fn instrument_label(track: &TrackModel) -> &str {
    match &track.instrument {
        Some(instrument) => instrument.name(),
        None if track.is_midi() => "No instrument",
        None if track.routing.group => "Group",
        None => "Audio",
    }
}

/// Show `contents` in an area that takes clicks and right-clicks on its
/// background. The widgets in `contents` get their own clicks first.
pub fn clickable(ui: &mut Ui, id_salt: impl AsIdSalt, contents: impl FnOnce(&mut Ui)) -> Response {
    ui.scope_builder(
        UiBuilder::new().id_salt(id_salt).sense(Sense::click()),
        contents,
    )
    .response
}

/// Show the "Open as a tab" item: the clip editor or the device chain in its
/// own tab of the view tab bar.
pub fn open_tab_item(ui: &mut Ui, text: &str, tab: ViewTab, actions: &mut Vec<Action>) {
    if ui
        .button(text)
        .hint("Keep it open as its own tab next to Session, Arrangement and Mixer")
        .clicked()
    {
        actions.push(ShowAction::Tab(tab).into());
        ui.close();
    }
}

/// Show a search field at the top of a menu and give its text. The field has
/// the keyboard focus and starts empty each time the menu opens.
pub(super) fn filter_field(ui: &mut Ui) -> String {
    let id = ui.scope_id().with("menu filter");
    let pass = ui.ctx().cumulative_pass_nr();
    let (mut text, last_pass) = ui
        .data(|d| d.get_temp::<(String, u64)>(id))
        .unwrap_or_default();
    let opened = last_pass + 1 < pass;
    if opened {
        text.clear();
    }
    let response = ui.add(
        TextEdit::singleline(&mut text)
            .hint_text("Search…")
            .desired_width(160.0),
    );
    if opened {
        response.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, (text.clone(), pass)));
    text
}

/// Tell if `name` contains `filter`, without case. An empty filter matches all names.
pub fn matches(filter: &str, name: &str) -> bool {
    name.to_lowercase().contains(&filter.trim().to_lowercase())
}

/// Show the color swatches of a track and the item for the color of the position.
/// Show the color swatches and the item without a color. `current` is the
/// selected palette index, `make` gives the action for a choice.
pub fn color_items(
    ui: &mut Ui,
    current: Option<u8>,
    none_label: &str,
    make: impl Fn(Option<u8>) -> Action,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(6.0 * 26.0);
        for (index, color) in TRACK_COLORS.iter().enumerate() {
            let index = index as u8;
            let swatch = Button::new("")
                .fill(*color)
                .selected(current == Some(index))
                .min_size(vec2(20.0, 20.0));
            if ui.add(swatch).clicked() {
                actions.push(make(Some(index)));
                ui.close();
            }
        }
    });
    if ui
        .add_enabled(current.is_some(), Button::new(none_label))
        .why("Nothing to remove: no color is set")
        .clicked()
    {
        actions.push(make(None));
        ui.close();
    }
}

/// Tell if a channel is a MIDI track: its chain can have MIDI effects.
pub fn is_midi_track(controller: &Controller, target: ChannelTarget) -> bool {
    match target {
        ChannelTarget::Track(id) => controller.project().track(id).is_some_and(|t| t.is_midi()),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
