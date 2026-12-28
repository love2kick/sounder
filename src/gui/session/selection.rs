//! The selection of slots: one slot, or the rectangle between two corners.

use std::ops::Range;

use eframe::egui::Ui;
use sounder_engine::TrackId;

use super::places::Places;
use super::{Block, Cell};

/// A press that can select a rectangle of slots.
#[derive(Debug, Clone, Copy)]
struct Band {
    /// The slot of the press: one corner of the rectangle.
    from: Cell,
    /// Tells if Shift was down at the press: a click without a drag then
    /// extends the selection to the slot.
    shift: bool,
    /// Tells if the pointer moved: the press is a drag.
    drag: bool,
}

/// The selected slot, or the rectangle of slots.
#[derive(Default)]
pub(super) struct SlotSelection {
    /// The selected slot: the target of the slot keys. It can be empty.
    slot: Option<Cell>,
    /// The other corner of the rectangle selection, or `None` for one slot.
    corner: Option<Cell>,
    /// The selected block of this frame: the rectangle of `slot` and `corner`.
    block: Option<Block>,
    /// The press that selects a rectangle with the mouse, or `None`.
    band: Option<Band>,
}

impl SlotSelection {
    /// Start a frame: forget a slot of a track that is not in `shown` (the grid order) or under
    /// the last of the `rows`, and make the block.
    pub(super) fn start_frame(&mut self, shown: &[TrackId], rows: usize) {
        let valid = |cell: &Cell| shown.contains(&cell.0) && cell.1 < rows;
        self.slot = self.slot.filter(valid);
        self.corner = self.corner.filter(valid).filter(|_| self.slot.is_some());
        self.block = self.make_block(shown);
    }

    /// The selected slot, or `None`.
    pub(super) fn slot(&self) -> Option<Cell> {
        self.slot
    }

    /// The selected slot and the other corner of the rectangle.
    pub(super) fn ends(&self) -> (Option<Cell>, Option<Cell>) {
        (self.slot, self.corner)
    }

    /// Set the two corners that [`Self::ends`] gave.
    pub(super) fn set_ends(&mut self, (slot, corner): (Option<Cell>, Option<Cell>)) {
        self.slot = slot;
        self.corner = corner;
    }

    /// The selected block of this frame, or `None` without a selected slot.
    pub(super) fn block(&self) -> Option<&Block> {
        self.block.as_ref()
    }

    /// Select one slot: the rectangle selection ends.
    pub(super) fn select(&mut self, cell: Cell) {
        self.slot = Some(cell);
        self.corner = None;
    }

    /// Select no slot: the keys act on the selected scene.
    pub(super) fn clear(&mut self) {
        self.slot = None;
        self.corner = None;
    }

    /// Select the slots of `tracks` in the rows `rows`: the new place of a moved block.
    pub(super) fn select_block(&mut self, tracks: &[TrackId], rows: Range<usize>) {
        if let (Some(&first), Some(&last)) = (tracks.first(), tracks.last())
            && !rows.is_empty()
        {
            self.select((first, rows.start));
            self.set_corner((last, rows.end - 1));
        }
    }

    /// Make a rectangle from the selected slot to `corner`.
    fn set_corner(&mut self, corner: Cell) {
        self.corner = Some(corner).filter(|&c| Some(c) != self.slot);
    }

    /// Select `cell`. The other corner stays, or the slot before is the other corner.
    pub(super) fn extend_to(&mut self, cell: Cell) {
        let corner = self.corner.or(self.slot);
        self.select(cell);
        if let Some(corner) = corner {
            self.set_corner(corner);
        }
    }

    /// Tell if a slot is in the selected block.
    pub(super) fn contains(&self, (track, row): Cell) -> bool {
        self.block
            .as_ref()
            .is_some_and(|(tracks, rows)| rows.contains(&row) && tracks.contains(&track))
    }

    /// The selected block, if it has more than one slot and `cell` is in it:
    /// a drag and the slot menu then act on the block.
    pub(super) fn block_with(&self, cell: Cell) -> Option<Block> {
        self.block
            .clone()
            .filter(|(tracks, rows)| tracks.len() * rows.len() > 1 && self.contains(cell))
    }

    /// Tell if a press selects and does nothing else: a Shift press, until its release.
    pub(super) fn takes_press(&self, ui: &Ui) -> bool {
        let shift_press = || ui.input(|i| i.modifiers.shift && i.pointer.primary_down());
        self.band.map_or_else(shift_press, |band| band.shift)
    }

    /// Tell if a Shift press selects a rectangle now.
    pub(super) fn has_shift_band(&self) -> bool {
        self.band.is_some_and(|band| band.shift)
    }

    /// Start a rectangle at the press on `cell`.
    pub(super) fn start_band(&mut self, cell: Cell, shift: bool) {
        self.band = Some(Band {
            from: cell,
            shift,
            drag: false,
        });
    }

    /// Follow the pointer of a press that selects a rectangle, and end it at
    /// the release. The slot under the pointer (or the nearest one) is the
    /// selected slot, the slot of the press is the other corner. Tell if this frame ends a
    /// selection.
    pub(super) fn follow_band(&mut self, ui: &Ui, places: &Places) -> bool {
        let Some(mut band) = self.band else {
            return false;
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
            && let Some(cell) = pointer.and_then(|p| places.nearest_slot(p))
        {
            self.select(cell);
            self.set_corner(band.from);
        }
        self.band = down.then_some(band);
        if down || !(band.drag || band.shift) {
            return false;
        }
        if !band.drag {
            self.extend_to(band.from);
        }
        true
    }

    /// Give the rectangle of `slot` and `corner` over the tracks in
    /// `shown` (the grid order), or `None` without a selected slot.
    fn make_block(&self, shown: &[TrackId]) -> Option<Block> {
        let (track, row) = self.slot?;
        let (other, other_row) = self.corner.unwrap_or((track, row));
        let a = shown.iter().position(|&t| t == track)?;
        let b = shown.iter().position(|&t| t == other)?;
        Some((
            shown[a.min(b)..=a.max(b)].to_vec(),
            row.min(other_row)..row.max(other_row) + 1,
        ))
    }
}

#[cfg(test)]
mod tests;
