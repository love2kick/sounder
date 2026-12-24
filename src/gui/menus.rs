//! The right-click menus for tracks, instruments and effect devices, and the
//! track colors.
//!
//! The Session view, the Arrangement view and the mixer use the same menus.
//! Each item gives an [`Action`]. All track, instrument and device changes are
//! undo steps in the controller.

use crate::mcp::companion::AskTarget;
use eframe::egui::{
    AsIdSalt, Button, Color32, Id, Rect, Response, RichText, Role, Sense, TextEdit, Ui, UiBuilder,
    WidgetInfo, vec2,
};
use sounder_engine::{ChannelTarget, DeviceKind, InstrumentKind, TrackId};
use sounder_model::{DeviceModel, TrackModel};
use sounder_plugin::Owner;

use super::View;
use super::actions::{Action, RoutingAction};
use super::devices::plugin_menu;
use super::sound_chooser::SoundGoal;
use crate::controller::{Controller, DeviceChoice, NewTrack, RangeBounce, RenderMode};
use crate::gui::info::Hint;
use crate::settings::ViewTab;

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

/// Show `contents` in an area that takes clicks and right-clicks on its
/// background. The widgets in `contents` get their own clicks first.
pub fn clickable(ui: &mut Ui, id_salt: impl AsIdSalt, contents: impl FnOnce(&mut Ui)) -> Response {
    ui.scope_builder(
        UiBuilder::new().id_salt(id_salt).sense(Sense::click()),
        contents,
    )
    .response
}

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
        actions.push(Action::DuplicateTrack(track.id));
        ui.close();
    }
    ui.separator();
    if ui.button("Rename…").clicked() {
        actions.push(Action::OpenRename(track.id));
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
        actions.push(Action::OpenSaveTrackPreset(track.id));
        ui.close();
    }
    ui.menu_button("Color", |ui| {
        color_items(
            ui,
            track.color,
            "Color of the position",
            |color| Action::TrackColor(track.id, color),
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
    ask_agent_item(ui, AskTarget::Track(track.id), actions);
    ui.separator();
    if ui.button("Delete the track").clicked() {
        actions.push(Action::RemoveTrack(track.id));
        ui.close();
    }
}

/// Show the item that opens the window "Add automation" for `channel`.
fn automation_item(ui: &mut Ui, channel: ChannelTarget, actions: &mut Vec<Action>) {
    if ui
        .add(Button::new("Add automation…").shortcut_text("Ctrl+Alt+A"))
        .hint(
            "Find the volume, a knob of the instrument or a knob of an effect, and draw its \
             changes along the song",
        )
        .clicked()
    {
        actions.push(Action::ChooseAutomation(channel));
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
        actions.push(Action::FoldLanes(channel, !folded));
        ui.close();
    }
}

/// Show the freeze items of a track: "Freeze to audio" (or "Back to MIDI"
/// for a frozen track), "Bounce to new track" and "Freeze all MIDI tracks".
pub fn freeze_items(ui: &mut Ui, controller: &Controller, id: TrackId, actions: &mut Vec<Action>) {
    let busy = controller.is_rendering();
    let Some(track) = controller.project().track(id) else {
        return;
    };
    if controller.is_frozen(id) {
        unfreeze_item(ui, id, actions);
    } else if track.is_midi()
        && ui
            .add_enabled(!busy, Button::new("Freeze to audio"))
            .why("A render runs. Wait for it to end")
            .hint(
                "Render the instrument and its effects into audio. Each MIDI clip becomes an \
                 audio clip in the same place, with the tail of its sound. Cut, warp and add \
                 effects to it like other audio. \"Back to MIDI\" gives the instrument back",
            )
            .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Freeze,
        )));
        ui.close();
    }
    if ui
        .add_enabled(!busy, Button::new("Bounce to new track"))
        .why("A render runs. Wait for it to end")
        .hint("Render the track after its effects to a new audio track and mute the track")
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Bounce,
        )));
        ui.close();
    }
    if ui
        .add_enabled(!busy, Button::new("Freeze all MIDI tracks"))
        .why("A render runs. Wait for it to end")
        .hint("Freeze each MIDI track to audio, as one undo step")
        .clicked()
    {
        actions.push(Action::FreezeAllMidi);
        ui.close();
    }
}

/// Show "Bounce to audio" for the time from `start` to `end` ticks of
/// `tracks`: a submenu with the tail switch and the two places for the audio.
pub fn bounce_menu(
    ui: &mut Ui,
    controller: &Controller,
    (tracks, start, end): (&[TrackId], f64, f64),
    actions: &mut Vec<Action>,
) {
    ui.menu_button("Bounce to audio", |ui| {
        let busy = controller.is_rendering();
        let tail_id = Id::unique("bounce-tail");
        let mut tail = ui.data(|d| d.get_temp::<bool>(tail_id)).unwrap_or(true);
        ui.checkbox(&mut tail, "Keep the tail").hint(
            "Keep the note ends, the reverb and the delay after the range, at most 10 seconds. \
             Without it, the audio ends with the range",
        );
        ui.data_mut(|d| d.insert_temp(tail_id, tail));
        for (in_place, name, texts, hint) in [
            (
                false,
                "To a new track",
                [
                    "The source does not change.",
                    "The new track is muted: the song sounds the same.",
                ],
                "Render the range of each track after its effects to an audio track below it",
            ),
            (
                true,
                "In place",
                [
                    "The clips in the range go away, their audio is on a track below",
                    "with the same fader, pan and sends. Undo brings the clips back.",
                ],
                "The effects are in the audio, so the track below has no effects. The source \
                 track keeps its effects for its other clips",
            ),
        ] {
            ui.separator();
            if ui
                .add_enabled(!busy, Button::new(name))
                .why("A render runs. Wait for it to end")
                .hint(hint)
                .clicked()
            {
                let bounce = RangeBounce {
                    start,
                    end,
                    in_place,
                    tail,
                };
                actions.push(Action::Routing(RoutingAction::BounceRange(
                    tracks.to_vec(),
                    bounce,
                )));
                ui.close();
            }
            for text in texts {
                ui.label(text);
            }
        }
    });
}

/// Show "Freeze track to audio" for a MIDI clip of track `id`: it freezes
/// the whole track, and each MIDI clip becomes an audio clip in its place.
pub fn freeze_clip_item(
    ui: &mut Ui,
    controller: &Controller,
    id: TrackId,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(
            !controller.is_rendering(),
            Button::new("Freeze track to audio"),
        )
        .why("A render runs. Wait for it to end")
        .hint(
            "Render the instrument and the effects of the track into audio. Each MIDI clip \
             of the track becomes an audio clip in the same place",
        )
        .clicked()
    {
        actions.push(Action::Routing(RoutingAction::Render(
            id,
            RenderMode::Freeze,
        )));
        ui.close();
    }
}

/// Show "Back to MIDI…" of a frozen track: a submenu asks first, because the
/// edits of the audio clips go away.
pub fn unfreeze_item(ui: &mut Ui, id: TrackId, actions: &mut Vec<Action>) {
    ui.menu_button("Back to MIDI…", |ui| {
        ui.label("The instrument, the effects and the MIDI clips come back.");
        ui.label("The edits of the audio clips after the freeze go away.");
        if ui
            .button("Back to MIDI")
            .hint("Unfreeze: put the instrument track back in place of the audio track")
            .clicked()
        {
            actions.push(Action::Routing(RoutingAction::Unfreeze(id)));
            ui.close();
        }
    });
}

/// The item "Ask the agent…": open the form of the agent panel for a thing.
pub fn ask_agent_item(ui: &mut Ui, target: AskTarget, actions: &mut Vec<Action>) {
    if ui
        .button("Ask the agent…")
        .hint("Ask an AI agent for a task on this. The agent can change only this part.")
        .clicked()
    {
        actions.push(Action::Agent(super::agents::AgentAction::Ask(target)));
        ui.close();
    }
}

/// Show the "Open as a tab" item: the clip editor or the device chain in its
/// own tab of the view tab bar.
pub fn open_tab_item(ui: &mut Ui, text: &str, tab: ViewTab, actions: &mut Vec<Action>) {
    if ui
        .button(text)
        .hint("Keep it open as its own tab next to Session, Arrangement and Mixer")
        .clicked()
    {
        actions.push(Action::OpenTab(tab));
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
            |choice| Action::InsertDevice(target, None, choice),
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
    if ui.button("Add return track").clicked() {
        actions.push(Action::AddReturn);
        ui.close();
    }
    if let Some(ret) = ret {
        super::mixer::solo_safe_item(ui, ret.id, ret.channel.solo_safe, actions);
    }
    if ret.is_none() {
        ask_agent_item(ui, AskTarget::Master, actions);
    }
    if let Some(ret) = ret
        && ui.button("Delete the return track").clicked()
    {
        actions.push(Action::RemoveReturn(ret.id));
        ui.close();
    }
}

/// Show the menu of an empty area: add a track or a return track at the end.
pub fn add_menu(ui: &mut Ui, actions: &mut Vec<Action>) {
    new_track_items(ui, None, actions);
    if ui.button("Add return track").clicked() {
        actions.push(Action::AddReturn);
        ui.close();
    }
}

/// Show the items for a new track with an instrument and a new audio track:
/// next to the track `after` in its group, or at the end.
fn new_track_items(ui: &mut Ui, after: Option<TrackId>, actions: &mut Vec<Action>) {
    // The shortcuts add next to the selected track.
    let button = |text: &str, keys: &str| {
        let button = Button::new(text.to_owned());
        if after.is_some() {
            button.shortcut_text(keys)
        } else {
            button
        }
    };
    let place = if after.is_some() {
        "The new track goes next to this track, into the same group"
    } else {
        "The new track goes to the end"
    };
    if ui
        .add(button("Add instrument…", "Ctrl+Alt+I"))
        .hint(format!(
            "Find an instrument, a preset, a track preset or a drum kit. {place}"
        ))
        .clicked()
    {
        actions.push(Action::ChooseSound(SoundGoal::Add(after)));
        ui.close();
    }
    if ui
        .add(button("Add audio track", "Ctrl+T"))
        .hint(place)
        .clicked()
    {
        actions.push(Action::AddTrack(NewTrack::Audio, after));
        ui.close();
    }
}

/// Show the item that selects the track `id` and shows its instrument in the device panel.
fn show_instrument_item(ui: &mut Ui, id: TrackId, actions: &mut Vec<Action>) {
    if ui
        .button("Show instrument")
        .hint("Show the instrument in the device panel. \"Replace…\" is there too")
        .clicked()
    {
        actions.push(Action::OpenInstrument(id));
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
        actions.push(Action::ChooseSound(SoundGoal::Replace(track.id)));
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
        actions.push(Action::ChooseSound(SoundGoal::Add(Some(track.id))));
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
            Action::SelectTrack(track.id)
        } else {
            Action::OpenInstrument(track.id)
        });
    }
    if !frozen {
        super::browser::accept_instrument_drop(ui, &response, controller, track.id, actions);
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
        actions.push(Action::DefaultMidiTrack(None));
        ui.close();
    }
}

/// Show the effects as items: the MIDI effects (with `midi`), the built-in
/// audio effects and the CLAP effects.
pub fn effect_items(
    ui: &mut Ui,
    controller: &Controller,
    midi: bool,
    action: impl Fn(DeviceChoice) -> Action,
    actions: &mut Vec<Action>,
) {
    let filter = filter_field(ui);
    if midi && filter.is_empty() {
        ui.menu_button("MIDI effects", |ui| {
            for kind in DeviceKind::MIDI_EFFECTS {
                if ui
                    .button(kind.name())
                    .hint("A MIDI effect changes the notes before the instrument")
                    .clicked()
                {
                    actions.push(action(DeviceChoice::Builtin(kind)));
                    ui.close();
                }
            }
        });
        ui.separator();
    }
    // With a search text, the MIDI effects show in the same list.
    let midi_kinds = if midi && !filter.is_empty() {
        &DeviceKind::MIDI_EFFECTS[..]
    } else {
        &[]
    };
    for kind in midi_kinds
        .iter()
        .chain(DeviceKind::ALL.iter())
        .chain(if midi {
            &[DeviceKind::AudioRack, DeviceKind::MidiRack][..]
        } else {
            &[DeviceKind::AudioRack][..]
        })
    {
        if matches(&filter, kind.name()) && ui.button(kind.name()).clicked() {
            actions.push(action(DeviceChoice::Builtin(*kind)));
            ui.close();
        }
    }
    ui.separator();
    plugin_menu(
        ui,
        controller,
        false,
        &filter,
        |id| action(DeviceChoice::Plugin(id)),
        actions,
    );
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
    if has_instrument && ui.button("Remove instrument").clicked() {
        actions.push(Action::SetInstrument(id, None));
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
                    actions.push(Action::CopyInstrument(id, to));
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
        actions.push(Action::ConvertSynth(id));
        ui.close();
    }
    plugin_window_item(ui, controller, Owner::Instrument(id), actions);
}

/// Show the menu of an effect device: insert before or after, replace,
/// bypass, move and remove.
pub fn device_menu(
    ui: &mut Ui,
    controller: &Controller,
    target: ChannelTarget,
    device: &DeviceModel,
    position: usize,
    count: usize,
    actions: &mut Vec<Action>,
) {
    let id = device.id;
    let midi = is_midi_track(controller, target);
    ui.label(RichText::new(device.name()).strong());
    ui.menu_button("Insert before", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::InsertDevice(target, Some(position), choice),
            actions,
        );
    });
    ui.menu_button("Insert after", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::InsertDevice(target, Some(position + 1), choice),
            actions,
        );
    });
    ui.menu_button("Replace", |ui| {
        effect_items(
            ui,
            controller,
            midi,
            |choice| Action::ReplaceDevice(id, choice),
            actions,
        );
    });
    ui.separator();
    let bypass = if device.bypass { "Turn on" } else { "Bypass" };
    if ui.button(bypass).clicked() {
        actions.push(Action::DeviceBypass(id, !device.bypass));
        ui.close();
    }
    if ui
        .add_enabled(position > 0, Button::new("Move left"))
        .why("Move left: the device is the first in the chain")
        .clicked()
    {
        actions.push(Action::MoveDevice(id, position - 1));
        ui.close();
    }
    if ui
        .add_enabled(position + 1 < count, Button::new("Move right"))
        .why("Move right: the device is the last in the chain")
        .clicked()
    {
        actions.push(Action::MoveDevice(id, position + 1));
        ui.close();
    }
    if ui
        .button("Group into a rack")
        .hint("Put the device into a new rack (Ctrl+G)")
        .clicked()
    {
        actions.push(Action::GroupIntoRack(id));
        ui.close();
    }
    if device.kind.takes_sidechain()
        && (device.kind != DeviceKind::Plugin || controller.plugin_takes_sidechain(id))
    {
        ui.menu_button("Side-chain", |ui| {
            let own = match target {
                ChannelTarget::Track(track) => Some(track),
                _ => None,
            };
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
        });
    }
    plugin_window_item(ui, controller, Owner::Device(id), actions);
    ui.separator();
    if ui.button("Duplicate (Ctrl+D)").clicked() {
        actions.push(Action::DuplicateDevice(id));
        ui.close();
    }
    if ui.button("Copy (Ctrl+C)").clicked() {
        actions.push(Action::CopyDevice(id));
        ui.close();
    }
    if ui.button("Cut (Ctrl+X)").clicked() {
        actions.push(Action::CutDevice(id));
        ui.close();
    }
    if ui
        .add_enabled(
            controller.has_copied_device(),
            Button::new("Paste after (Ctrl+V)"),
        )
        .why("Paste: no device is copied. Copy a device first (Ctrl+C)")
        .clicked()
    {
        actions.push(Action::PasteDevice(target, Some(position + 1)));
        ui.close();
    }
    ask_agent_item(ui, AskTarget::Device(target, id), actions);
    ui.separator();
    if ui.button("Remove (Delete)").clicked() {
        actions.push(Action::RemoveDevice(id));
        ui.close();
    }
}

/// Show the routing items of a track: group, output, audio input, crossfader and render.
fn routing_items(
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
    let mut push = |ui: &mut Ui, action: RoutingAction| {
        actions.push(Action::Routing(action));
        ui.close();
    };
    if track.routing.group {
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
    ui.menu_button("Output", |ui| output_items(ui, controller, track, actions));
    audio_input_items(ui, controller, track, actions);
    if !track.is_midi() && !track.routing.group {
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
                    actions.push(Action::Monitor(id, monitor));
                    ui.close();
                }
            }
        })
        .response
        .hint("When the track plays the input channels through its devices");
    }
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
            actions.push(Action::DropTrack(id, drop));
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
pub(super) fn output_items(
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
pub(super) fn audio_input_items(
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
                    actions.push(Action::Edit(super::actions::EditAction::ExternalInput(
                        id, choice,
                    )));
                    ui.close();
                }
            }
        })
        .response
        .hint("The channels of the audio input device that a recording of this track takes");
    }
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

/// Tell if a channel is a MIDI track: its chain can have MIDI effects.
pub fn is_midi_track(controller: &Controller, target: ChannelTarget) -> bool {
    match target {
        ChannelTarget::Track(id) => controller.project().track(id).is_some_and(|t| t.is_midi()),
        _ => false,
    }
}

/// Show "Open plugin window" and "Close plugin window" if the owner has a
/// running plugin with a window, and the "Run in own process" switch for a plugin.
fn plugin_window_item(
    ui: &mut Ui,
    controller: &Controller,
    owner: Owner,
    actions: &mut Vec<Action>,
) {
    if controller.plugin_can_open_window(owner) {
        let open = controller.plugin_window_open(owner);
        if ui
            .button("Open plugin window")
            .hint(super::devices::window_hint(open))
            .clicked()
        {
            actions.push(Action::OpenPluginWindow(owner));
            ui.close();
        }
        if open
            && ui
                .button("Close plugin window")
                .hint("Close the window. The plugin plays on")
                .clicked()
        {
            actions.push(Action::ClosePluginWindow(owner));
            ui.close();
        }
    }
    if controller.plugin_status(owner).is_some() {
        let mut isolated = controller.plugin_isolated(owner);
        if ui
            .checkbox(&mut isolated, "Run in own process")
            .hint("A crash or a hang of the plugin then does not stop Sounder. Adds one block of latency.")
            .clicked()
        {
            actions.push(Action::SetPluginIsolated(owner, isolated));
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_model::Project;

    use super::*;

    #[test]
    fn track_color_uses_own_color_or_position() {
        let mut project = Project::new();
        let id = project.add_track("a");
        let track = project.track_mut(id).unwrap();
        assert_eq!(track_color(track, 9), TRACK_COLORS[1]);
        track.color = Some(11);
        assert_eq!(track_color(track, 0), TRACK_COLORS[11]);
        // A color index from a newer palette does not panic.
        track.color = Some(200);
        assert_eq!(
            track_color(track, 0),
            TRACK_COLORS[200 % TRACK_COLORS.len()]
        );
    }
}
