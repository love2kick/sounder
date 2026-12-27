//! The menu items for the routing: groups, outputs, inputs and side-chains.

use eframe::egui::{Button, Ui};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::TrackModel;

use crate::controller::Controller;
use crate::gui::actions::{Action, EditAction, RoutingAction, TrackAction};
use crate::gui::info::Hint;

/// Show the routing items of a track: group, output, audio input, crossfader and render.
pub(super) fn routing_items(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let id = track.id;
    let mut push = |ui: &mut Ui, action: RoutingAction| {
        actions.push(Action::Routing(action));
        ui.close();
    };
    if ui
        .button("Group track")
        .hint("Put the track into a new group track")
        .clicked()
    {
        push(ui, RoutingAction::Group(id));
    }
    ui.menu_button("Move to group", |ui| {
        move_to_group_items(ui, controller, track, actions);
    })
    .response
    .hint("Put the track into a group, after its last track, or out of its group");
    if track.routing.group {
        group_items(ui, track, actions);
    }
    ui.menu_button("Output", |ui| output_items(ui, controller, track, actions));
    audio_input_items(ui, controller, track, actions);
    if !track.is_midi() && !track.routing.group {
        monitor_menu(ui, track, actions);
    }
    crossfader_menu(ui, track, actions);
}

/// Show the items of a group track: fold, arm its tracks and ungroup.
fn group_items(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    let id = track.id;
    let mut push = |ui: &mut Ui, action: RoutingAction| {
        actions.push(Action::Routing(action));
        ui.close();
    };
    let fold = if track.routing.folded {
        "Unfold group"
    } else {
        "Fold group"
    };
    if ui.button(fold).clicked() {
        push(ui, RoutingAction::Fold(id, !track.routing.folded));
    }
    if ui.button("Arm all MIDI tracks").clicked() {
        push(ui, RoutingAction::ArmGroup(id, true));
    }
    if ui.button("Disarm all MIDI tracks").clicked() {
        push(ui, RoutingAction::ArmGroup(id, false));
    }
    if ui
        .button("Ungroup")
        .hint("Remove the group track and keep its tracks")
        .clicked()
    {
        push(ui, RoutingAction::Ungroup(id));
    }
}

/// Show the menu that sets when an audio track plays its input.
fn monitor_menu(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    let id = track.id;
    ui.menu_button("Monitor", |ui| {
        for (monitor, text) in [
            (sounder_model::Monitor::In, "In: always play the input"),
            (
                sounder_model::Monitor::Auto,
                "Auto: play the input when armed",
            ),
            (sounder_model::Monitor::Off, "Off: never play the input"),
        ] {
            if ui.radio(track.monitor == monitor, text).clicked() {
                actions.push(TrackAction::Monitor(id, monitor).into());
                ui.close();
            }
        }
    })
    .response
    .hint("When the track plays the input channels through its devices");
}

/// Show the menu that puts a track on a side of the crossfader.
fn crossfader_menu(ui: &mut Ui, track: &TrackModel, actions: &mut Vec<Action>) {
    let id = track.id;
    ui.menu_button("Crossfader", |ui| {
        for side in [
            sounder_model::Crossfade::None,
            sounder_model::Crossfade::A,
            sounder_model::Crossfade::B,
        ] {
            let label = match side {
                sounder_model::Crossfade::None => "Off",
                sounder_model::Crossfade::A => "Side A",
                sounder_model::Crossfade::B => "Side B",
            };
            if ui.radio(track.routing.crossfade == side, label).clicked() {
                actions.push(Action::Routing(RoutingAction::Crossfade(id, side)));
                ui.close();
            }
        }
    });
}

/// Show the groups that a track can move into: "No group", each group track, and
/// a new group. A group that cannot take the track is grey with the reason.
fn move_to_group_items(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let id = track.id;
    let project = controller.project();
    let now = project.group_of(id);
    let others = project.tracks().iter();
    let groups = others.filter(|t| t.routing.group && t.id != id);
    let groups = groups.map(|t| (Some(t.id), format!("{} {}", t.id, t.name)));
    for (group, name) in std::iter::once((None, "No group".to_owned())).chain(groups) {
        let drop = controller.group_drop(id, group);
        let plan = controller.plan_track_drop(id, drop);
        let free = plan.is_ok() && group != now;
        let button = ui
            .add_enabled(free, Button::new(name).selected(group == now))
            .why(match &plan {
                Err(reason) => reason.clone(),
                Ok(_) => "The track is there now".to_owned(),
            });
        if button
            .hint_with(|| plan.map_or_else(|e| e, |plan| plan.doing))
            .clicked()
        {
            actions.push(TrackAction::Drop(id, drop).into());
            ui.close();
        }
    }
    ui.separator();
    if ui
        .button("New group")
        .hint("Put the track into a new group track")
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Group(id)));
        ui.close();
    }
}

/// Show the choices for the output of a track: the master and the audio tracks.
pub(in crate::gui) fn output_items(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let id = track.id;
    let mut push = |ui: &mut Ui, output: Option<TrackId>| {
        actions.push(Action::Routing(RoutingAction::Output(id, output)));
        ui.close();
    };
    if ui.radio(track.routing.output.is_none(), "Master").clicked() {
        push(ui, None);
    }
    let project = controller.project();
    for other in project.tracks() {
        // A track inside this track cannot get its output: that is a cycle.
        if other.id == id || other.is_midi() || controller.is_inside(other.id, id) {
            continue;
        }
        let label = format!(
            "{} {}{}",
            other.id,
            other.name,
            if other.routing.group { " (group)" } else { "" }
        );
        if ui
            .radio(track.routing.output == Some(other.id), label)
            .clicked()
        {
            push(ui, Some(other.id));
        }
    }
}

/// Show the menus "Audio input" and "Input channels" of a track that has them.
pub(in crate::gui) fn audio_input_items(
    ui: &mut Ui,
    controller: &Controller,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let id = track.id;
    // A MIDI track with a plugin instrument can give an audio input to it
    // (a vocoder or a side-chain input of the plugin).
    let plugin_instrument = track
        .instrument
        .as_ref()
        .is_some_and(|i| i.kind == sounder_model::InstrumentKind::Plugin);
    if !track.routing.group && (!track.is_midi() || plugin_instrument) {
        ui.menu_button("Audio input", |ui| {
            if !track.is_midi()
                && ui
                    .radio(track.routing.resample, "Resampling (master output)")
                    .on_hover_text("Record the master output. The track does not play it.")
                    .clicked()
            {
                actions.push(Action::Routing(RoutingAction::Resample(
                    id,
                    !track.routing.resample,
                )));
                ui.close();
            }
            let current = track.routing.audio_input.map(|i| (i.track, i.tap));
            source_items(
                ui,
                controller,
                Some(id),
                current,
                |pick| {
                    Action::Routing(RoutingAction::Input(
                        id,
                        pick.map(|(track, tap)| sounder_model::AudioInput { track, tap }),
                    ))
                },
                actions,
            );
        });
    }
    if !track.is_midi() && !track.routing.group {
        ui.menu_button("Input channels", |ui| {
            let current = track.routing.external;
            let choices = (0..8_u16)
                .step_by(2)
                .map(|first| sounder_model::ExternalInput {
                    first,
                    stereo: true,
                })
                .chain((0..8_u16).map(|first| sounder_model::ExternalInput {
                    first,
                    stereo: false,
                }));
            for choice in choices {
                if ui.radio(current == choice, choice.name()).clicked() {
                    actions.push(Action::Edit(EditAction::ExternalInput(id, choice)));
                    ui.close();
                }
            }
        })
        .response
        .hint("The channels of the audio input device that a recording of this track takes");
    }
}

/// Show the source tracks for the side-chain of a device in the channel `target`.
pub fn sidechain_items(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    device: &sounder_model::DeviceModel,
    actions: &mut Vec<Action>,
) {
    let own = match target {
        ChannelTarget::Track(track) => Some(track),
        _ => None,
    };
    let id = device.id;
    source_items(
        ui,
        controller,
        own,
        device.sidechain.map(|s| (s.track, s.tap)),
        |pick| {
            Action::Routing(RoutingAction::Sidechain(
                id,
                pick.map(|(track, tap)| sounder_model::Sidechain { track, tap }),
            ))
        },
        actions,
    );
}

/// Show the source tracks for an audio input or a side-chain: "Off", then a
/// submenu with the taps for each track except `own`. `current` is the
/// current source. `pick` makes the action of a choice (`None` is off).
fn source_items(
    ui: &mut Ui,
    controller: &Controller,
    own: Option<TrackId>,
    current: Option<(TrackId, sounder_model::Tap)>,
    pick: impl Fn(Option<(TrackId, sounder_model::Tap)>) -> Action,
    actions: &mut Vec<Action>,
) {
    if ui.radio(current.is_none(), "Off").clicked() {
        actions.push(pick(None));
        ui.close();
    }
    for track in controller.project().tracks() {
        if Some(track.id) == own {
            continue;
        }
        let selected = current.is_some_and(|(t, _)| t == track.id);
        let label = format!(
            "{}{} {}",
            if selected { "● " } else { "" },
            track.id,
            track.name
        );
        ui.menu_button(label, |ui| {
            for tap in sounder_model::Tap::ALL {
                if ui
                    .radio(current == Some((track.id, tap)), tap.label())
                    .clicked()
                {
                    actions.push(pick(Some((track.id, tap))));
                    ui.close();
                }
            }
        });
    }
}
