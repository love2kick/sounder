//! The Session view: a grid of clip slots. Tracks are columns, scenes are rows.
//! The first column has the scene buttons, so they are visible without a scroll.
//!
//! A project with tracks always shows at least [`MIN_ROWS`](grid::MIN_ROWS) rows. The rows
//! under the last scene are free rows: a free row becomes a scene (with the
//! free rows above it) when it gets a clip or a click on its scene button.
//! Thus the project file gets no empty scenes that the user did not ask for.
//!
//! All cells (full slots, empty slots, scene buttons, stop buttons) are one
//! rectangle of one size (see [`cell_paint`]):
//! the launch area on the left, the body on the right.
//!
//! A full slot:
//!
//! - The launch area: the state mark, and under it the kind of the clip ("MIDI" or
//!   "Audio"). A press sends a press to the engine, the release sends a release. Thus the
//!   gate and repeat launch modes work with the mouse. In the mode of new clips
//!   (toggle), a press on a clip that plays stops it.
//! - The body: the clip name, the length with the repeats in the line, the notes, and a thin
//!   line that shows the play position. A click selects the slot, a double-click opens
//!   the clip editor, a drag moves the clip to another slot (with Ctrl: copies
//!   it), a right-click opens the slot menu.
//! - While the clip gets the notes of the keys, "●" shows at the right of the body: a
//!   click ends the overdub.
//!
//! An empty slot:
//!
//! - The launch area (■) stops the track.
//! - The body says "Empty": a click there selects the slot and does nothing else.
//! - Under the pointer and in the selected slot, the right part of the body is a button:
//!   "+ 4 bars" on a MIDI track (an empty clip with the length of the line, the editor
//!   opens), "+ file…" on an audio track.
//! - The cell takes clips, files and browser items.
//!
//! No cell has a record button: a person selects a cell and uses "●" of the transport
//! bar, R or the slot menu (see [`record`]). A slot that records shows the count-in beats
//! and the bars, and a click on it ends the recording at the next bar.
//!
//! The length of a line shows small under its name. A click on it opens the lengths.
//!
//! A launch gives all tracks to the grid: the arrangement is silent until "Back
//! to the Arrangement" or a play in the Arrangement view. A waiting cell fills up
//! until its clip starts.
//!
//! A scene has the same two parts: the launch area launches the scene, the
//! name selects it (click), renames it (double-click), moves it (drag) and
//! opens the scene menu (right-click).
//!
//! The keys move the selected slot: Left and Right over the visible tracks
//! (left of the first track: the scene column), Up and Down over the rows
//! (the selected scene follows). Shift and an arrow key make a rectangle of
//! slots. Enter launches the selected slot, or the selected scene in the scene
//! column. N makes a clip in the selected slot, R records into it. Delete, Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D act on the rectangle as
//! one undo step.
//!
//! A click on a track header selects the track. A right-click on it opens the
//! track menu. A right-click on the empty area adds a track. The header has
//! the arm, mute and solo buttons of [`super::track_controls`]. The "Mixer
//! row" check box shows a volume and a pan slider under each column.

mod cell_paint;
mod cell_text;
mod clip_info;
mod edits;
mod empty_slot;
mod follow_editor;
mod full_slot;
mod grid;
mod group_frames;
mod hints;
mod keys;
mod launch_window;
mod line_items;
mod record;
mod repeat;
mod scene_cell;
mod scene_menu;
mod scene_window;
mod selection;
mod slot_cell;
mod slot_drops;
mod slot_menu;
#[cfg(test)]
mod test_access;
mod toolbar;
mod track_header;

use std::ops::Range;

use eframe::egui::{self, DragAndDrop, Id, Pos2, Rect, ScrollArea, Sense, Ui, Vec2b};
use sounder_engine::TrackId;

use crate::controller::{Controller, Place};
use crate::gui::actions::{Action, SlotAction};
use crate::gui::mixer::TrackDrag;
use crate::gui::{browser, edge_scroll, groups, line_light, menus};
use grid::{SPACING, grid, row_count, shown_tracks};
use hints::{centered_hint, empty_hint, no_scenes_hint, recent_buttons};
use keys::keys;
use launch_window::launch_window;
use scene_window::scene_window;
use selection::Band;
use toolbar::toolbar;

pub(super) use clip_info::{STREAM_WARP_HINT, slot_loop, streams_with_warp, warp_mark};
#[cfg(test)]
pub(super) use grid::MIN_ROWS;
pub use hints::RECENT_BUTTONS;
pub use record::{RecordPress, record_press};
pub(super) use toolbar::learn_items;

/// A slot (track, scene index).
type Cell = (TrackId, usize);

/// A block of slots: the tracks in the grid order and the rows.
type Block = (Vec<TrackId>, Range<usize>);

/// The drag payload of a scene (scene index).
pub(super) struct SceneDrag(pub(super) usize);

/// The state of the Session view between frames.
#[derive(Default)]
pub struct SessionUi {
    /// The slot that the user holds down with the primary mouse button.
    held: Option<Cell>,
    /// The slot cells of the last frame, for a file drop on a slot.
    slot_rects: Vec<(Rect, TrackId, usize)>,
    /// The frames of the groups in the last frame.
    #[cfg(test)]
    group_rects: Vec<(TrackId, Rect)>,
    /// The selected slot: the target of the slot keys. It can be empty.
    selected_slot: Option<Cell>,
    /// The other corner of the rectangle selection, or `None` for one slot.
    anchor: Option<Cell>,
    /// The selected block of this frame: the rectangle of `selected_slot` and `anchor`.
    block: Option<Block>,
    /// The press that selects a rectangle with the mouse, or `None`.
    band: Option<Band>,
    /// The slot that the grid scrolls into view.
    scroll_to_slot: Option<Cell>,
    /// The slot that Enter pressed: the release of Enter releases it.
    enter_held: Option<Cell>,
    /// Tells if the mixer row with a volume and a pan slider shows under the grid.
    pub mixer_row: bool,
    /// The scene of the open scene settings window.
    scene_window: Option<usize>,
    /// The slot of the open clip launch window.
    launch_window: Option<Cell>,
    /// The track whose header the grid scrolls into view in the next frame.
    scroll_to: Option<TrackId>,
    /// The empty slot that the last press hit, for the double-click.
    empty_press: Option<Cell>,
    /// The empty slot and the time of the last release on it. A press on the
    /// same slot soon after is the second click of a double-click.
    empty_release: Option<(Cell, f64)>,
    /// Tells if the computer keyboard piano plays notes: W is then a note, not the warp key.
    pub keyboard_piano: bool,
    /// Tells if R is a note ("Keys in scale"), not the record key.
    pub r_plays: bool,
    /// The newest recent projects, for the buttons of an empty project (at most [`RECENT_BUTTONS`]).
    pub recent_projects: Vec<std::path::PathBuf>,
    /// The height of a track header in the last frame: a header out of view
    /// keeps this place.
    header_height: f32,
}

impl SessionUi {
    /// Give the slot (track, scene index) under a window position, or `None`.
    pub fn slot_at(&self, position: egui::Pos2) -> Option<Cell> {
        self.slot_rects
            .iter()
            .find(|(rect, ..)| rect.contains(position))
            .map(|&(_, track, scene)| (track, scene))
    }

    /// Scroll the grid so that the header of `track` is visible in the next frame.
    pub fn scroll_to(&mut self, track: TrackId) {
        self.scroll_to = Some(track);
    }
}

/// Show the toolbar, the grid and the settings windows. Add the actions of the user to `actions`.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut SessionUi,
    selected: Option<TrackId>,
    actions: &mut Vec<Action>,
) {
    // A slot of a track that is gone or hidden, or under the last row, is not selected.
    let shown = shown_tracks(controller.project());
    let rows = row_count(controller.project());
    let valid = |cell: &Cell| shown.contains(&cell.0) && cell.1 < rows;
    state.selected_slot = state.selected_slot.filter(valid);
    state.anchor = state
        .anchor
        .filter(valid)
        .filter(|_| state.selected_slot.is_some());
    state.block = state.make_block(&shown);
    toolbar(ui, controller, state, actions);
    line_light::separator(ui);

    state.slot_rects.clear();
    let mut down_now = None;

    // A solid scroll bar: a person sees that more tracks are to the right.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let area = ScrollArea::both().auto_shrink([false, false]);
    // Only the headers take a track, and only the lines take a line.
    let axes = Vec2b::new(
        !DragAndDrop::has_payload_of_type::<SceneDrag>(ui.ctx()),
        !DragAndDrop::has_payload_of_type::<TrackDrag>(ui.ctx()),
    );
    edge_scroll::show_area(ui, Id::unique("session grid"), area, axes, |ui| {
        // The background takes the right-clicks on the empty area. The
        // grid cells are on top of it.
        let view = ui.clip_rect();
        let background = menus::clickable(ui, "session background", |ui| {
            ui.set_min_size(ui.available_size());
            grid(ui, controller, state, selected, &mut down_now, actions);
            if let Some(hint) = no_scenes_hint(controller.project()) {
                ui.add_space(4.0);
                ui.weak(hint);
            }
        });
        if let Some(hint) = empty_hint(controller.project()) {
            let bottom = centered_hint(ui, view, hint);
            recent_buttons(ui, view, bottom, &state.recent_projects, actions);
        }
        browser::accept_drop(ui, &background, controller, Place::NewTrack, actions);
        // A dragged track goes to the end on the area right of the last track.
        let slots = state.slot_rects.iter().map(|(rect, ..)| rect.right());
        let after = view.with_min_x(slots.fold(view.left(), f32::max) + SPACING);
        groups::accept_drop_at_end(ui, &background, controller, after, actions);
        background.context_menu(|ui| menus::add_menu(ui, actions));
        // The free area under the grid and right of it: the scope above
        // covers the grid only (D57).
        let grid_rect = background.rect;
        let free = [
            Rect::from_min_max(Pos2::new(view.left(), grid_rect.bottom()), view.max),
            Rect::from_min_max(
                Pos2::new(grid_rect.right(), view.top()),
                Pos2::new(view.right(), grid_rect.bottom()),
            ),
        ];
        for (index, rect) in free.into_iter().enumerate() {
            if rect.width() < 1.0 || rect.height() < 1.0 {
                continue;
            }
            let area = ui.interact(
                rect,
                egui::Id::unique(("session free area", index)),
                Sense::click(),
            );
            browser::accept_drop(ui, &area, controller, Place::NewTrack, actions);
            area.context_menu(|ui| menus::add_menu(ui, actions));
        }
    });

    // The release of the slot that the user held: the gate and repeat modes need it.
    if state.held != down_now
        && let Some((track, scene)) = state.held
    {
        actions.push(SlotAction::Release(track, scene).into());
        if state.empty_press == Some((track, scene)) {
            state.empty_release = Some(((track, scene), ui.input(|input| input.time)));
        }
    }
    state.held = down_now;

    state.follow_band(ui, controller, actions);
    keys(ui, controller, state, &shown, actions);
    scene_window(ui.ctx(), controller, state, actions);
    launch_window(ui.ctx(), controller, state, actions);
}

#[cfg(test)]
mod tests;
