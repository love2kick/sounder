//! The selection of slots: one slot, or the rectangle between two corners.

use std::ops::Range;

use eframe::egui::{Pos2, Rect, Ui};
use sounder_engine::TrackId;

use super::edits::block_cells;
use super::grid::shown_tracks;
use super::{Block, Cell, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, SceneAction};

/// A press that can select a rectangle of slots.
#[derive(Debug, Clone, Copy)]
pub(super) struct Band {
    /// The slot of the press: one corner of the rectangle.
    pub(super) from: Cell,
    /// Tells if Shift was down at the press: a click without a drag then
    /// extends the selection to the slot.
    pub(super) shift: bool,
    /// Tells if the pointer moved: the press is a drag.
    pub(super) drag: bool,
}

impl SessionUi {
    /// Tell if a slot is selected: then the Delete key clears it, not the track.
    pub fn has_selected_slot(&self) -> bool {
        self.selected_slot.is_some()
    }

    /// The selected slot (track, scene index), or `None`.
    pub fn selected_slot(&self) -> Option<Cell> {
        self.selected_slot
    }

    /// Select one slot: the rectangle selection ends.
    pub(super) fn select(&mut self, cell: Cell) {
        self.selected_slot = Some(cell);
        self.anchor = None;
    }

    /// Select one slot and scroll the grid to it.
    pub fn show_slot(&mut self, cell: Cell) {
        self.select(cell);
        self.scroll_to_slot = Some(cell);
    }

    /// Move the selection to the slot of the same scene of `track`, if a slot is selected.
    pub fn follow_track(&mut self, track: TrackId) {
        if let Some((_, scene)) = self.selected_slot {
            self.select((track, scene));
        }
    }

    /// Select no slot: the keys act on the selected scene.
    pub(super) fn select_none(&mut self) {
        self.selected_slot = None;
        self.anchor = None;
    }

    /// Select the slots of `tracks` in the rows `rows`: the new place of a moved block.
    pub fn select_block(&mut self, tracks: &[TrackId], rows: Range<usize>) {
        if let (Some(&first), Some(&last)) = (tracks.first(), tracks.last())
            && !rows.is_empty()
        {
            self.select((first, rows.start));
            self.set_corner((last, rows.end - 1));
        }
    }

    /// Make a rectangle from the selected slot to `corner`.
    fn set_corner(&mut self, corner: Cell) {
        self.anchor = Some(corner).filter(|&c| Some(c) != self.selected_slot);
    }

    /// The selected block, if it has more than one slot and `cell` is in it:
    /// a drag and the slot menu then act on the block.
    pub(super) fn block_with(&self, cell: Cell) -> Option<Block> {
        self.block
            .clone()
            .filter(|(tracks, rows)| tracks.len() * rows.len() > 1 && self.is_selected(cell))
    }

    /// The full slots that a drag of `cell` moves: those of the selected block, or the cell.
    pub fn dragged_cells(&self, controller: &Controller, cell: Cell) -> Vec<Cell> {
        let (tracks, rows) = (self.block_with(cell)).unwrap_or((vec![cell.0], cell.1..cell.1 + 1));
        block_cells(controller, &tracks, &rows)
    }

    /// Select the line `scene` and scroll the grid to it.
    pub fn show_scene(&mut self, controller: &Controller, scene: usize) {
        self.select_none();
        self.scroll_to_slot = shown_tracks(controller.project())
            .first()
            .map(|&track| (track, scene));
    }

    /// Follow the pointer of a press that selects a rectangle, and end it at
    /// the release. The slot under the pointer (or the nearest one) is the
    /// selected slot, the slot of the press is the other corner.
    pub(super) fn follow_band(
        &mut self,
        ui: &Ui,
        controller: &Controller,
        actions: &mut Vec<Action>,
    ) {
        let Some(mut band) = self.band else {
            return;
        };
        let (down, moved, pointer) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.primary_down(),
                pointer.is_decidedly_dragging(),
                pointer.latest_pos(),
            )
        });
        band.drag |= down && moved;
        if band.drag
            && let Some(cell) = pointer.and_then(|p| self.nearest_slot(p))
        {
            self.select(cell);
            self.set_corner(band.from);
        }
        self.band = down.then_some(band);
        if down || !(band.drag || band.shift) {
            return;
        }
        if !band.drag {
            let corner = self.anchor.or(self.selected_slot);
            self.select(band.from);
            if let Some(corner) = corner {
                self.set_corner(corner);
            }
        }
        // The selected scene follows the row, as with the arrow keys.
        if let Some((_, row)) = self.selected_slot
            && row < controller.project().scenes().len()
            && row != controller.selected_scene()
        {
            actions.push(SceneAction::Select(row).into());
        }
    }

    /// Give the slot at `position`, or the nearest slot that the grid shows.
    fn nearest_slot(&self, position: Pos2) -> Option<Cell> {
        self.slot_rects
            .iter()
            .min_by(|(a, ..), (b, ..)| {
                let distance = |rect: &Rect| rect.distance_sq_to_pos(position);
                distance(a).total_cmp(&distance(b))
            })
            .map(|&(_, track, scene)| (track, scene))
    }

    /// Tell if a slot is in the selected block.
    pub(super) fn is_selected(&self, (track, row): Cell) -> bool {
        self.block
            .as_ref()
            .is_some_and(|(tracks, rows)| rows.contains(&row) && tracks.contains(&track))
    }

    /// Give the rectangle of `selected_slot` and `anchor` over the tracks in
    /// `shown` (the grid order), or `None` without a selected slot.
    pub(super) fn make_block(&self, shown: &[TrackId]) -> Option<Block> {
        let (track, row) = self.selected_slot?;
        let (other, other_row) = self.anchor.unwrap_or((track, row));
        let a = shown.iter().position(|&t| t == track)?;
        let b = shown.iter().position(|&t| t == other)?;
        Some((
            shown[a.min(b)..=a.max(b)].to_vec(),
            row.min(other_row)..row.max(other_row) + 1,
        ))
    }
}
