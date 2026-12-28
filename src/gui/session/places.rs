//! Where the cells of the grid are, and where the grid scrolls to.

use eframe::egui::{Pos2, Rect};
use sounder_engine::TrackId;

use super::Cell;

/// The height of a track header before the first header shows, in points.
const USUAL_HEADER: f32 = 24.0;

/// The places of the last frame.
#[derive(Default)]
pub(super) struct Places {
    /// The slot cells, for a file drop on a slot.
    slots: Vec<(Rect, Cell)>,
    /// The height of a track header: a header out of view keeps this place.
    pub(super) header_height: f32,
    /// The frames of the groups.
    #[cfg(test)]
    pub(super) groups: Vec<(TrackId, Rect)>,
}

impl Places {
    /// Start a frame of the grid.
    pub(super) fn start_frame(&mut self) {
        self.slots.clear();
    }

    /// Keep the place of a slot.
    pub(super) fn add_slot(&mut self, rect: Rect, cell: Cell) {
        self.slots.push((rect, cell));
    }

    /// The slots that the grid shows, with their places.
    pub(super) fn slots(&self) -> &[(Rect, Cell)] {
        &self.slots
    }

    /// Give the slot at `position`, or `None`.
    pub(super) fn slot_at(&self, position: Pos2) -> Option<Cell> {
        let mut slots = self.slots.iter();
        slots
            .find(|(rect, _)| rect.contains(position))
            .map(|&(_, cell)| cell)
    }

    /// Give the slot at `position`, or the nearest slot that the grid shows.
    pub(super) fn nearest_slot(&self, position: Pos2) -> Option<Cell> {
        self.slots
            .iter()
            .min_by(|(a, _), (b, _)| {
                let distance = |rect: &Rect| rect.distance_sq_to_pos(position);
                distance(a).total_cmp(&distance(b))
            })
            .map(|&(_, cell)| cell)
    }

    /// Give the height that a header out of view takes.
    pub(super) fn header_place(&self) -> f32 {
        if self.header_height > 0.0 {
            self.header_height
        } else {
            USUAL_HEADER
        }
    }
}

/// The slot and the track that the grid scrolls into view.
#[derive(Default)]
pub(super) struct Reveal {
    slot: Option<Cell>,
    track: Option<TrackId>,
}

impl Reveal {
    /// Scroll the grid to `cell`.
    pub(super) fn show_slot(&mut self, cell: Option<Cell>) {
        self.slot = cell;
    }

    /// Scroll the grid to the header of `track` in the next frame.
    pub(super) fn show_track(&mut self, track: TrackId) {
        self.track = Some(track);
    }

    /// Forget a place that the grid cannot show: a track that is not in `shown` (its group is
    /// folded), or a row after the last one. The grid does not jump there later.
    pub(super) fn forget_hidden(&mut self, shown: &[TrackId], rows: usize) {
        self.slot
            .take_if(|(track, row)| !shown.contains(track) || *row >= rows);
        self.track.take_if(|track| !shown.contains(track));
    }

    /// Tell if the grid scrolls to a slot of the row `row`.
    pub(super) fn has_row(&self, row: usize) -> bool {
        self.slot.is_some_and(|(_, target)| target == row)
    }

    /// Tell if the grid scrolls to `cell`, and forget it then.
    pub(super) fn take_slot(&mut self, cell: Cell) -> bool {
        self.slot.take_if(|target| *target == cell).is_some()
    }

    /// Tell if the grid scrolls to `track`, and forget it then.
    pub(super) fn take_track(&mut self, track: TrackId) -> bool {
        self.track.take_if(|target| *target == track).is_some()
    }
}

#[cfg(test)]
mod tests;
