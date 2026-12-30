//! The empty places of the clip rows: clicks, drags, drops and the menu.

use eframe::egui::{Button, Id, Rect, Response, Sense, Stroke, Ui};
use sounder_core::time::MusicalPosition;
use sounder_model::TrackModel;

use super::ArrangementUi;
use super::row_drops::{draw_new_clip, slot_drop};
use super::rows::{TrackRow, row_timeline_rect, shown_tracks};
use super::selection::row_select_drag;
use crate::controller::{Controller, Place};
use crate::gui::actions::{
    Action, ClipAction, MidiClipAction, RangeEdit, SelectAction, TransportAction,
};
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::shortcuts::{Shortcut, menu_button};
use crate::gui::{browser, menus};

/// Show the empty places of all clip rows. The clips come on top of them.
pub(super) fn row_areas(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    for row in shown_tracks(controller.project()) {
        let rect = row_timeline_rect(state, row.index);
        // The row of a drag stays while the drag scrolls it out of the view.
        let dragged = state.drags.row.is_some_and(|drag| drag.row == row.index)
            || (state.drags.new_clip).is_some_and(|(id, _)| id == row.track.id);
        if dragged || rect.intersects(state.view.timeline) {
            row_area(ui, controller, state, (row, rect), actions);
        }
    }
}

/// Handle the empty place `rect` of one row: a click selects the track, a drag selects
/// or draws, and a right-click offers a paste.
fn row_area(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    (row, rect): (TrackRow<'_>, Rect),
    actions: &mut Vec<Action>,
) {
    let track = row.track;
    let response = ui.interact(
        shown_part(rect, state.view.timeline),
        Id::unique(("arrangement row", track.id)),
        Sense::click_and_drag(),
    );
    let signature = controller.settings().time_signature;
    let tick = (response.interact_pointer_pos()).map(|position| {
        state
            .grid
            .snapped(state.view.drag_tick(position), signature)
    });
    click_row(controller, state, track, &response, tick, actions);
    // In Draw mode a drag on the row of a MIDI track draws a new clip.
    if state.lanes.draw && track.is_midi() {
        let place = (track.id, tick);
        draw_new_clip(ui, state, &response, place, signature, actions);
    } else {
        row_select_drag(ui, controller, state, &response, row.index);
    }
    // A sample or a MIDI file lands on the timeline at the pointer.
    let pointer = response
        .contains_pointer()
        .then(|| ui.ctx().pointer_latest_pos())
        .flatten();
    let place = pointer.map_or(Place::Track(track.id), |position| {
        let tick = state.view.tick_of(position.x);
        Place::Timeline(track.id, state.grid.snapped(tick, signature))
    });
    browser::accept_drop(ui, &response, controller, place, actions);
    slot_drop(ui, controller, state, &response, (track, place), actions);
    draw_insert(ui, state, track, rect);
    // The menu keeps the place of the right-click: the pointer moves to the menu.
    if response.secondary_clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        state.menus.row_tick = (state.grid).snapped(state.view.tick_of(position.x), signature);
    }
    response.context_menu(|ui| row_menu(ui, controller, state, track, actions));
}

/// Handle the clicks on a row at the snapped `tick`.
fn click_row(
    controller: &Controller,
    state: &mut ArrangementUi,
    track: &TrackModel,
    response: &Response,
    tick: Option<f64>,
    actions: &mut Vec<Action>,
) {
    if response.clicked() {
        state.selection.clear();
        state.selection.track = Some(track.id);
        state.selection.insert = tick;
        state.marker.tick = tick.unwrap_or(state.marker.tick);
        actions.push(SelectAction::Track(track.id).into());
    }
    // A double-click on a MIDI track makes a clip, on an audio track it moves the play position.
    if response.double_clicked()
        && let Some(tick) = tick
    {
        if track.is_midi() {
            let signature = controller.settings().time_signature;
            let length = state.grid.new_clip_length(signature);
            actions.push(MidiClipAction::InsertOnTimeline(track.id, tick, length).into());
        } else {
            actions.push(TransportAction::Locate(tick).into());
        }
    }
}

/// Draw the insert position of a paste: a thin line in the selected row.
fn draw_insert(ui: &Ui, state: &ArrangementUi, track: &TrackModel, rect: Rect) {
    if state.selection.track == Some(track.id)
        && let Some(insert) = state.selection.insert
    {
        let x = state.view.x_of(insert);
        if state.view.timeline.x_range().contains(x) {
            let stroke = Stroke::new(1.0, ui.visuals().selection.stroke.color);
            ui.painter().vline(x, rect.y_range(), stroke);
        }
    }
}

/// The menu of an empty place of a row.
fn row_menu(
    ui: &mut Ui,
    controller: &Controller,
    state: &ArrangementUi,
    track: &TrackModel,
    actions: &mut Vec<Action>,
) {
    let signature = controller.settings().time_signature;
    let bar_ticks = f64::from(signature.ticks_per_bar());
    let at = state.menus.row_tick;
    let range = state.selection.range.as_ref();
    if let Some(range) = range.filter(|range| range.tracks.contains(&track.id)) {
        if ui
            .add(menu_button("Loop this", Shortcut::LoopThis))
            .hint("Set the loop to the time selection and turn the loop on")
            .clicked()
        {
            let (start, end) = state.grid.loop_on_grid(range.start, range.end, signature);
            actions.push(TransportAction::LoopTicks(start, end).into());
            ui.close();
        }
        let range = (range.tracks.as_slice(), range.start, range.end);
        menus::bounce_menu(ui, controller, range, actions);
    }
    let bar = MusicalPosition::from_ticks(at, signature).bar;
    // No keys here: Ctrl+V and Shift+Insert act at the insert marker, these entries at the pointer.
    let paste = Button::new(format!("Paste here (bar {bar})"));
    if ui
        .add_enabled(controller.has_clipboard(), paste)
        .why("Paste: nothing is copied. Copy a clip first (Ctrl+C)")
        .clicked()
    {
        actions.push(ClipAction::Paste(track.id, at).into());
        ui.close();
    }
    if ui
        .button("Insert silence here (1 bar)")
        .hint("Move the clips after this place one bar later. A clip over the place is cut.")
        .clicked()
    {
        let tracks = vec![track.id];
        let edit = ClipAction::Range(RangeEdit::InsertTime, tracks, at, at + bar_ticks);
        actions.push(edit.into());
        ui.close();
    }
    if track.is_midi()
        && ui
            .button("Insert MIDI clip here")
            .hint("An empty MIDI clip of one bar. The clip editor opens it.")
            .clicked()
    {
        actions.push(MidiClipAction::InsertOnTimeline(track.id, at, bar_ticks).into());
        ui.close();
    }
}
