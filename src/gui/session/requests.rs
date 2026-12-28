//! What the window asks of the view: the selected slot, the slot under a drop, and the slot to go
//! to.

use std::ops::Range;

use eframe::egui::Pos2;
use sounder_engine::TrackId;

use super::edits::block_cells;
use super::grid::shown_tracks;
use super::{Cell, SessionUi};
use crate::controller::Controller;

impl SessionUi {
    /// Give the slot (track, scene index) under a window position, or `None`.
    pub fn slot_at(&self, position: Pos2) -> Option<Cell> {
        self.places.slot_at(position)
    }

    /// Scroll the grid so that the header of `track` is visible in the next frame.
    pub fn scroll_to(&mut self, track: TrackId) {
        self.reveal.show_track(track);
    }

    /// Tell if a slot is selected: then the Delete key clears it, not the track.
    pub fn has_selected_slot(&self) -> bool {
        self.selected_slot().is_some()
    }

    /// The selected slot (track, scene index), or `None`.
    pub fn selected_slot(&self) -> Option<Cell> {
        self.selection.slot()
    }

    /// Select one slot and scroll the grid to it.
    pub fn show_slot(&mut self, cell: Cell) {
        self.selection.select(cell);
        self.reveal.show_slot(Some(cell));
    }

    /// Move the selection to the slot of the same scene of `track`, if a slot is selected.
    pub fn follow_track(&mut self, track: TrackId) {
        if let Some((_, scene)) = self.selection.slot() {
            self.selection.select((track, scene));
        }
    }

    /// Select the slots of `tracks` in the rows `rows`: the new place of a moved block.
    pub fn select_block(&mut self, tracks: &[TrackId], rows: Range<usize>) {
        self.selection.select_block(tracks, rows);
    }

    /// The full slots that a drag of `cell` moves: those of the selected block, or the cell.
    pub fn dragged_cells(&self, controller: &Controller, cell: Cell) -> Vec<Cell> {
        let block = self.selection.block_with(cell);
        let (tracks, rows) = block.unwrap_or((vec![cell.0], cell.1..cell.1 + 1));
        block_cells(controller, &tracks, &rows)
    }

    /// Select the line `scene` and scroll the grid to it.
    pub fn show_scene(&mut self, controller: &Controller, scene: usize) {
        self.selection.clear();
        let shown = shown_tracks(controller.project());
        (self.reveal).show_slot(shown.first().map(|&track| (track, scene)));
    }
}
