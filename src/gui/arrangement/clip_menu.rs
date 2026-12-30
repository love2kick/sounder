//! The context menu of a clip on the timeline.

use eframe::egui::{self, Response, Ui};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::TrackId;
use sounder_model::{AudioTimelineClip, ClipId, TimelineContent};

use super::ArrangementUi;
use super::clip::ClipBlock;
use super::selection::{TimeRange, clips_span};
use crate::audio_edit::SliceMode;
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ClipAction, EditAction, ShowAction, TransportAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, Shortcut, menu_button};
use crate::gui::{audio_panel, menus};
use crate::settings::ViewTab;

/// Show the menu of a clip after a right-click.
pub(super) fn clip_menu(
    controller: &Controller,
    state: &ArrangementUi,
    block: &ClipBlock<'_>,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let clip = block.clip;
    let split_at = response.interact_pointer_pos().map(|p| {
        let tick = state.view.tick_of(p.x);
        state.grid.snapped(tick, settings.time_signature)
    });
    response.context_menu(|ui| {
        let is_midi = matches!(clip.content, TimelineContent::Midi(_));
        if is_midi && item(ui, "Edit notes…", KeyCommand::OpenClip) {
            actions.push(ShowAction::Editor(ClipRef::Timeline(clip.id)).into());
            ui.close();
        }
        menus::open_tab_item(ui, "Open as a tab", ViewTab::TimelineClip(clip.id), actions);
        if ui.button("Split here").clicked() {
            let at = split_at.unwrap_or(settings.position);
            actions.push(ClipAction::Split(clip.id, at).into());
            ui.close();
        }
        // The menu acts on all selected clips when this clip is one of them.
        let ids = if state.selection.contains(clip.id) {
            state.selection.clips()
        } else {
            vec![clip.id]
        };
        clips_items(ui, controller, state, &ids, actions);
        bounce_item(ui, controller, state, (block, &ids), actions);
        ui.separator();
        if ui
            .add(menu_button("Consolidate", KeyCommand::Consolidate))
            .hint("Join the clips in the range of this clip into one clip")
            .clicked()
        {
            let (start, end) = (clip.start(), clip.end(settings.tempo));
            edit(
                ui,
                EditAction::Consolidate(block.track.id, start, end),
                actions,
            );
        }
        match &clip.content {
            TimelineContent::Midi(_) => {
                menus::freeze_clip_item(ui, controller, block.track.id, actions);
            }
            TimelineContent::Audio(audio) => {
                warp_items(ui, controller, (clip.id, audio, &ids), actions);
                audio_items(ui, controller, clip.id, actions);
            }
        }
    });
}

/// Show a menu item with its key at the right. Give `true` after a click.
fn item(ui: &mut Ui, text: &str, command: impl Into<Option<KeyCommand>>) -> bool {
    ui.add(menu_button(text, command)).clicked()
}

/// Do `action` and close the menu.
fn edit(ui: &Ui, action: EditAction, actions: &mut Vec<Action>) {
    actions.push(Action::Edit(action));
    ui.close();
}

/// The items that act on all clips `ids`: duplicate, copy, cut, delete and loop.
fn clips_items(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    ids: &[ClipId],
    actions: &mut Vec<Action>,
) {
    let mut act = |ui: &Ui, action: ClipAction| {
        actions.push(action.into());
        ui.close();
    };
    if item(ui, "Duplicate", KeyCommand::Duplicate) {
        act(ui, ClipAction::DuplicateAll(ids.to_vec()));
    }
    if item(ui, "Copy", KeyCommand::Copy) {
        act(ui, ClipAction::Copy(ids.to_vec()));
    }
    if item(ui, "Cut", KeyCommand::Cut) {
        act(ui, ClipAction::Cut(ids.to_vec()));
    }
    if item(ui, "Delete", KeyCommand::Delete) {
        let delete = if state.ripple {
            ClipAction::RippleDelete(ids.to_vec())
        } else {
            ClipAction::DeleteAll(ids.to_vec())
        };
        act(ui, delete);
    }
    if item(ui, "Loop this", Shortcut::LoopThis) {
        if let Some((start, end)) = clips_span(controller, ids) {
            let signature = controller.settings().time_signature;
            let (start, end) = state.grid.loop_on_grid(start, end, signature);
            actions.push(TransportAction::LoopTicks(start, end).into());
        }
        ui.close();
    }
}

/// The item "Bounce to audio": for the time selection over this clip, else for the time of
/// the clips `ids`.
fn bounce_item(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    (block, ids): (&ClipBlock<'_>, &[ClipId]),
    actions: &mut Vec<Action>,
) {
    let end = block.clip.end(controller.settings().tempo);
    let over = |range: &&TimeRange| {
        range.tracks.contains(&block.track.id)
            && range.start < end
            && range.end > block.clip.start()
    };
    if let Some(range) = state.selection.range.as_ref().filter(over) {
        let range = (range.tracks.as_slice(), range.start, range.end);
        menus::bounce_menu(ui, controller, range, actions);
    } else if let Some((start, end)) = clips_span(controller, ids) {
        let project = controller.project();
        let mut tracks: Vec<TrackId> = Vec::new();
        for (owner, _) in ids.iter().filter_map(|id| project.clip(*id)) {
            if !tracks.contains(&owner) {
                tracks.push(owner);
            }
        }
        menus::bounce_menu(ui, controller, (&tracks, start, end), actions);
    }
}

/// The items for the warp of an audio clip.
fn warp_items(
    ui: &mut Ui,
    controller: &Controller,
    (clip, audio, ids): (ClipId, &AudioTimelineClip, &[ClipId]),
    actions: &mut Vec<Action>,
) {
    let on = audio.warp.is_none();
    if item(
        ui,
        if on { "Warp on" } else { "Warp off" },
        KeyCommand::Warp,
    ) {
        // The menu acts on the audio clips of the selection.
        for id in ids {
            if let Some((_, found)) = controller.project().clip(*id)
                && matches!(found.content, TimelineContent::Audio(_))
            {
                actions.push(audio_panel::warp_action(ClipRef::Timeline(*id), on));
            }
        }
        ui.close();
    }
    if item(ui, "Open in the Clip tab", Shortcut::ClipSettings) {
        actions.push(ShowAction::Editor(ClipRef::Timeline(clip)).into());
        ui.close();
    }
}

/// The items that change the audio of a clip or make something from it.
fn audio_items(ui: &mut Ui, controller: &Controller, clip: ClipId, actions: &mut Vec<Action>) {
    let signature = controller.settings().time_signature;
    ui.menu_button("Quantize audio", |ui| quantize_items(ui, clip, actions));
    if ui
        .button("Crossfade into next clip")
        .hint("A crossfade of one beat into the next audio clip on this track")
        .clicked()
    {
        let beat = f64::from(signature.ticks_per_beat());
        edit(ui, EditAction::CrossfadeNext(clip, beat), actions);
    }
    ui.menu_button("Slice to drum track", |ui| {
        let quarter = f64::from(TICKS_PER_QUARTER);
        let bar = f64::from(signature.ticks_per_bar());
        for (label, mode) in [
            ("Transients", SliceMode::Transients),
            ("1/16", SliceMode::Grid(quarter / 4.0)),
            ("1/8", SliceMode::Grid(quarter / 2.0)),
            ("1/4", SliceMode::Grid(quarter)),
            ("1 bar", SliceMode::Grid(bar)),
        ] {
            if ui.button(label).clicked() {
                edit(ui, EditAction::Slice(clip, mode), actions);
            }
        }
    });
    if ui
        .button("Drums to MIDI")
        .hint("Put the kick, snare and hi-hat hits of this clip as notes on a new drum track")
        .clicked()
    {
        edit(ui, EditAction::DrumsToMidi(clip), actions);
    }
}

/// The items of the menu "Quantize audio": the strength and the grids.
fn quantize_items(ui: &mut Ui, clip: ClipId, actions: &mut Vec<Action>) {
    let mut settings = audio_panel::quantize_settings(ui.ctx());
    let mut percent = settings.strength * 100.0;
    let slider = egui::Slider::new(&mut percent, 0.0..=100.0)
        .suffix(" %")
        .fixed_decimals(0)
        .text("Strength");
    sounder_ui::cell::slider_box(ui, slider, 5);
    settings.strength = percent / 100.0;
    audio_panel::set_quantize_settings(ui.ctx(), settings);
    for (name, quarters) in audio_panel::GRIDS {
        if ui
            .button(format!("To {name}"))
            .hint("Put the hits of the clip on the grid with warp markers. Turns warp on.")
            .clicked()
        {
            settings.grid = quarters * f64::from(TICKS_PER_QUARTER);
            audio_panel::set_quantize_settings(ui.ctx(), settings);
            let action = EditAction::QuantizeAudio(clip, settings.grid, settings.strength);
            edit(ui, action, actions);
        }
    }
}
