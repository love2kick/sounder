//! The context menu of the ruler.

use eframe::egui::{Response, Ui};
use sounder_core::time::TimeSignature;

use super::ArrangementUi;
use crate::controller::{Controller, LearnTarget};
use crate::gui::actions::{Action, ClipAction, RangeEdit, SongAction};
use crate::gui::info::Hint;
use crate::gui::shortcuts::{KeyCommand, menu_button};
use crate::gui::{menus, session};

/// The time signatures of the menu.
const SIGNATURES: [(u8, u8); 7] = [(4, 4), (3, 4), (2, 4), (5, 4), (6, 8), (7, 8), (12, 8)];

/// Show the menu of the ruler after a right-click.
pub(super) fn ruler_menu(
    controller: &Controller,
    state: &mut ArrangementUi,
    response: &Response,
    actions: &mut Vec<Action>,
) {
    let settings = controller.settings();
    let at = response.interact_pointer_pos().map(|p| {
        let tick = state.view.tick_of(p.x);
        state.grid.snapped(tick, settings.time_signature)
    });
    response.context_menu(|ui| {
        let at = at.unwrap_or(settings.position);
        if ui
            .checkbox(&mut state.overview.shows, "Overview of the song")
            .hint("Show the full song above the ruler")
            .clicked()
        {
            ui.close();
        }
        if ui.button("Add locator here").clicked() {
            actions.push(SongAction::AddLocator(at).into());
            ui.close();
        }
        if ui.button("Add tempo point here").clicked() {
            let tempo = controller.tempo_timeline_48k().tempo_at(at);
            actions.push(SongAction::AddTempoPoint(at, tempo, false).into());
            ui.close();
        }
        range_items(ui, controller, state, actions);
        signature_items(ui, controller, at, actions);
        ui.separator();
        let learn = [
            (LearnTarget::NextLocator, "MIDI learn: next locator"),
            (LearnTarget::PreviousLocator, "MIDI learn: previous locator"),
        ];
        for (target, text) in learn {
            session::learn_items(ui, controller, target, text, actions);
        }
    });
}

/// The items for the time selection.
fn range_items(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let range = state.selection.range.as_ref();
    if let Some(range) = range {
        let range = (range.tracks.as_slice(), range.start, range.end);
        menus::bounce_menu(ui, controller, range, actions);
    }
    let delete = menu_button("Delete time (close the gap)", KeyCommand::DeleteTime);
    if ui
        .add_enabled(range.is_some(), delete)
        .why("Delete time: select a time range first (drag on an empty place of a track)")
        .hint(
            "Delete the time selection on all tracks. The later clips, automation, \
             locators and tempo points move earlier.",
        )
        .clicked()
        && let Some(range) = range
    {
        let tracks = range.tracks.clone();
        let edit = ClipAction::Range(RangeEdit::DeleteTime, tracks, range.start, range.end);
        actions.push(edit.into());
        ui.close();
    }
}

/// The items that add a time signature change at `at` or remove one.
fn signature_items(ui: &mut Ui, controller: &Controller, at: f64, actions: &mut Vec<Action>) {
    ui.menu_button("Time signature from this bar", |ui| {
        for (numerator, denominator) in SIGNATURES {
            if let Some(signature) = TimeSignature::new(numerator, denominator)
                && ui.button(signature.to_string()).clicked()
            {
                actions.push(SongAction::AddSignatureChange(at, signature).into());
                ui.close();
            }
        }
    });
    let changes = &controller.project().song().signatures;
    if changes.is_empty() {
        return;
    }
    ui.menu_button("Remove a time signature change", |ui| {
        let tempo = controller.tempo_timeline_48k();
        for (index, change) in changes.iter().enumerate() {
            let label = format!(
                "{}/{} at bar {}",
                change.numerator,
                change.denominator,
                tempo.position(change.tick).bar
            );
            if ui.button(label).clicked() {
                actions.push(SongAction::RemoveSignatureChange(index).into());
                ui.close();
            }
        }
    });
}
