//! The menus of the instrument of a track.

use eframe::egui::{Id, Rect, Role, Sense, Ui, WidgetInfo};
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::TrackModel;
use sounder_plugin::Owner;

use super::device::plugin_window_item;
use super::{instrument_label, unfreeze_item};
use crate::controller::Controller;
use crate::gui::actions::{Action, InstrumentAction, SelectAction, ShowAction, WindowAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};
use crate::gui::sound_chooser::SoundGoal;

/// Give the hover text of the instrument label of a track (see
/// [`instrument_label`]): the full instrument name and the preset.
pub fn instrument_hover(controller: &Controller, track: &TrackModel) -> String {
    let Some(instrument) = &track.instrument else {
        return match instrument_label(track) {
            "No instrument" => "No instrument: the notes go only to the MIDI output.",
            "Group" => "Group track: the tracks of the group play through it.",
            _ => "Audio track: it plays audio clips and records audio.",
        }
        .to_owned();
    };
    let mut text = format!("Instrument: {}", instrument.name());
    if let Some(preset) = controller.preset_name(Owner::Instrument(track.id)) {
        text.push_str(&format!(". Preset: {preset}"));
    }
    text.push_str(". Click: show it in the device panel. Right-click: replace it.");
    text
}

/// Show the item that selects the track `id` and shows its instrument in the device panel.
pub(super) fn show_instrument_item(ui: &mut Ui, id: TrackId, actions: &mut Vec<Action>) {
    if ui
        .button("Show instrument")
        .hint("Show the instrument in the device panel. \"Replace…\" is there too")
        .clicked()
    {
        actions.push(SelectAction::Instrument(id).into());
        ui.close();
    }
}

/// Show the item that opens the window "Replace instrument" for a MIDI track.
fn replace_instrument_item(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    let text = if track.instrument.is_some() {
        "Replace instrument…"
    } else {
        "Set instrument…"
    };
    if ui
        .button(text)
        .hint("Find another instrument, preset or drum kit for this track. The clips stay")
        .clicked()
    {
        actions.push(ShowAction::ChooseSound(SoundGoal::Replace(track.id)).into());
        ui.close();
    }
}

/// Show the menu of the instrument name in a track header.
fn instrument_name_menu(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    if controller.is_frozen(track.id) {
        unfreeze_item(ui, track.id, actions);
    } else {
        show_instrument_item(ui, track.id, actions);
        replace_instrument_item(ui, track, actions);
    }
    if ui
        .button("Add another instrument…")
        .hint("Add a new track with an instrument next to this track, in the same group")
        .clicked()
    {
        actions.push(ShowAction::ChooseSound(SoundGoal::Add(Some(track.id))).into());
        ui.close();
    }
}

/// Make `rect` the instrument of `track` in a track header: a click shows the
/// instrument, a right-click has its menu, and a browser item replaces it. A
/// track without an instrument has only the hover text. Call it before the
/// drop target of the header: the inner target comes first.
pub fn instrument_spot(
    ui: &Ui,
    controller: &Controller,
    track: &TrackModel,
    (id_salt, rect): (&str, Rect),
    actions: &mut Vec<Action>,
) {
    let frozen = controller.is_frozen(track.id);
    if !track.is_midi() && !frozen {
        return;
    }
    let response = ui
        .interact(rect, Id::unique((id_salt, track.id)), Sense::click())
        .hint_with(|| instrument_hover(controller, track));
    let name = instrument_label(track);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    if response.clicked() {
        actions.push(if frozen {
            Action::Window(WindowAction::Select(SelectAction::Track(track.id)))
        } else {
            Action::Window(WindowAction::Select(SelectAction::Instrument(track.id)))
        });
    }
    if !frozen {
        crate::gui::browser::accept_instrument_drop(ui, &response, controller, track.id, actions);
    }
    response.context_menu(|ui| instrument_name_menu(ui, controller, track, actions));
}

/// Show the item that takes the track preset for new MIDI tracks away.
pub fn factory_midi_track_item(ui: &mut Ui, actions: &mut Vec<Action>) {
    if ui
        .button("Back to the factory default MIDI track")
        .hint("Each new MIDI track has the instrument Synth again. The preset file stays")
        .clicked()
    {
        actions.push(Action::Window(WindowAction::DefaultMidiTrack(None)));
        ui.close();
    }
}

/// Show the menu of the instrument of a MIDI track: replace, remove, plugin window.
pub fn instrument_menu(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let id = track.id;
    let has_instrument = track.instrument.is_some();
    replace_instrument_item(ui, track, actions);
    if has_instrument
        && ui
            .add(menu_button("Remove instrument", KeyCommand::Delete))
            .clicked()
    {
        actions.push(InstrumentAction::Set(id, None).into());
        ui.close();
    }
    let others: Vec<_> = controller
        .project()
        .tracks()
        .iter()
        .filter(|t| t.is_midi() && t.id != id)
        .map(|t| (t.id, t.name.clone()))
        .collect();
    if has_instrument && !others.is_empty() {
        ui.menu_button("Copy instrument to", |ui| {
            for (to, name) in others {
                if ui
                    .button(name)
                    .hint("Put a copy of this instrument, with its sound, into that track")
                    .clicked()
                {
                    actions.push(InstrumentAction::Copy(id, to).into());
                    ui.close();
                }
            }
        });
    }
    let classic = track
        .instrument
        .as_ref()
        .is_some_and(|i| i.kind == InstrumentKind::Synth && i.plugin.is_none());
    if classic
        && ui
            .button("Convert to the new synth")
            .hint("The same sound with the new synth: more oscillators, filters and modulation")
            .clicked()
    {
        actions.push(InstrumentAction::ConvertSynth(id).into());
        ui.close();
    }
    plugin_window_item(ui, controller, Owner::Instrument(id), actions);
}
