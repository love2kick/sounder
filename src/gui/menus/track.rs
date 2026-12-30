//! The menus of a track, of a return track, of the master and of an empty area.

use eframe::egui::{RichText, Ui};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::TrackModel;

use super::instrument::show_instrument_item;
use super::routing::routing_items;
use super::{color_items, effect_items, freeze_items, open_tab_item};
use crate::controller::{Controller, NewTrack};
use crate::gui::View;
use crate::gui::actions::{
    Action, AskNameAction, AutomationAction, DeviceAction, MixerAction, ShowAction, TrackAction,
};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, Shortcut, menu_button};
use crate::gui::sound_chooser::SoundGoal;
use crate::settings::ViewTab;

/// Show the menu of a track: add a track next to it, duplicate, delete, rename and color.
///
/// `view` is the view with the menu. Only the Arrangement has "Add automation…".
pub fn track_menu(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    view: View,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(format!("{} {}", track.id, track.name)).strong());
    if view == View::Arrangement {
        automation_item(ui, ChannelTarget::Track(track.id), actions);
        fold_lanes_item(ui, controller, ChannelTarget::Track(track.id), actions);
        ui.separator();
    }
    new_track_items(ui, Some(track.id), actions);
    if ui.button("Duplicate track").clicked() {
        actions.push(TrackAction::Duplicate(track.id).into());
        ui.close();
    }
    ui.separator();
    if ui.add(menu_button("Rename…", KeyCommand::Rename)).clicked() {
        actions.push(AskNameAction::Track(track.id).into());
        ui.close();
    }
    if ui
        .button("Save track as preset…")
        .hint(
            "Save the instrument, the effects, the color, the volume, the sends and the routing, \
             without clips and automation. The preset is in the browser under Tracks",
        )
        .clicked()
    {
        actions.push(AskNameAction::TrackPreset(track.id).into());
        ui.close();
    }
    ui.menu_button("Color", |ui| {
        color_items(
            ui,
            track.color,
            "Color of the position",
            |color| Action::Track(TrackAction::Color(track.id, color)),
            actions,
        );
    });
    ui.menu_button("Routing", |ui| {
        routing_items(ui, controller, track, actions)
    });
    if track.is_midi() {
        show_instrument_item(ui, track.id, actions);
    }
    freeze_items(ui, controller, track.id, actions);
    open_tab_item(
        ui,
        "Open the devices as a tab",
        ViewTab::Devices(ChannelTarget::Track(track.id)),
        actions,
    );
    ui.separator();
    if ui
        .add(menu_button("Delete the track", KeyCommand::Delete))
        .clicked()
    {
        actions.push(TrackAction::Remove(track.id).into());
        ui.close();
    }
}

/// Show the item that opens the window "Add automation" for `channel`.
fn automation_item(ui: &mut Ui, channel: ChannelTarget, actions: &mut Vec<Action>) {
    if ui
        .add(menu_button("Add automation…", Shortcut::AddAutomation))
        .hint(
            "Find the volume, a knob of the instrument or a knob of an effect, and draw its \
             changes along the song",
        )
        .clicked()
    {
        actions.push(ShowAction::ChooseAutomation(channel).into());
        ui.close();
    }
}

/// Show the item that folds or unfolds the automation lanes of `channel`, if it has lanes.
fn fold_lanes_item(
    ui: &mut Ui,
    controller: &Controller,
    channel: ChannelTarget,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let owner = sounder_model::AutomationOwner::of_channel(channel);
    if project.lanes(owner).is_none_or(<[_]>::is_empty) {
        return;
    }
    let folded = project.lanes_folded(owner);
    let (text, hint) = if folded {
        (
            "Show automation lanes",
            "Show each automation lane of this channel again",
        )
    } else {
        (
            "Hide automation lanes",
            "Show the automation lanes as one thin strip. They keep their points and play",
        )
    };
    if ui.button(text).hint(hint).clicked() {
        actions.push(AutomationAction::FoldLanes(channel, !folded).into());
        ui.close();
    }
}

/// Show the menu of a return track (`Some`) or of the master (`None`) in `view`
/// (see [`track_menu`]).
pub fn bus_menu(
    ui: &mut Ui,
    controller: &Controller,
    ret: Option<&sounder_model::ReturnModel>,
    view: View,
    actions: &mut Vec<Action>,
) {
    let target = ret.map_or(ChannelTarget::Master, |r| ChannelTarget::Return(r.id));
    let name = ret.map_or_else(|| "Master".to_owned(), |r| format!("{} {}", r.id, r.name));
    ui.label(RichText::new(name).strong());
    if view == View::Arrangement {
        automation_item(ui, target, actions);
        fold_lanes_item(ui, controller, target, actions);
        ui.separator();
    }
    ui.menu_button("Add effect", |ui| {
        effect_items(
            ui,
            controller,
            false,
            |choice| Action::Device(DeviceAction::Insert(target, None, choice)),
            actions,
        );
    });
    open_tab_item(
        ui,
        "Open the devices as a tab",
        ViewTab::Devices(target),
        actions,
    );
    ui.separator();
    if ui
        .add(menu_button("Add return track", Shortcut::AddReturn))
        .clicked()
    {
        actions.push(MixerAction::AddReturn.into());
        ui.close();
    }
    if let Some(ret) = ret {
        crate::gui::mixer::solo_safe_item(ui, ret.id, ret.channel.solo_safe, actions);
    }
    if let Some(ret) = ret
        && ui.button("Delete the return track").clicked()
    {
        actions.push(MixerAction::RemoveReturn(ret.id).into());
        ui.close();
    }
}

/// Show the menu of an empty area: add a track or a return track at the end.
pub fn add_menu(ui: &mut Ui, actions: &mut Vec<Action>) {
    new_track_items(ui, None, actions);
    if ui
        .add(menu_button("Add return track", Shortcut::AddReturn))
        .clicked()
    {
        actions.push(MixerAction::AddReturn.into());
        ui.close();
    }
}

/// Show the items for a new track with an instrument and a new audio track:
/// next to the track `after` in its group, or at the end.
fn new_track_items(ui: &mut Ui, after: Option<TrackId>, actions: &mut Vec<Action>) {
    // The shortcuts add next to the selected track.
    let keys = |shortcut: Shortcut| after.map(|_| shortcut.into());
    let place = if after.is_some() {
        "The new track goes next to this track, into the same group"
    } else {
        "The new track goes to the end"
    };
    if ui
        .add(menu_button(
            "Add instrument…",
            keys(Shortcut::AddInstrument),
        ))
        .hint(format!(
            "Find an instrument, a preset, a track preset or a drum kit. {place}"
        ))
        .clicked()
    {
        actions.push(ShowAction::ChooseSound(SoundGoal::Add(after)).into());
        ui.close();
    }
    if ui
        .add(menu_button(
            "Add audio track",
            keys(Shortcut::AddAudioTrack),
        ))
        .hint(place)
        .clicked()
    {
        actions.push(TrackAction::Add(NewTrack::Audio, after).into());
        ui.close();
    }
}
