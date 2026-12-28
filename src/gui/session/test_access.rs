//! What the window tests read from the view.

use eframe::egui::Rect;
use sounder_engine::TrackId;

use super::{Cell, SessionUi};

impl SessionUi {
    /// Give the rectangle of a slot cell in the last frame, or `None` if the
    /// grid did not show it.
    pub fn slot_rect(&self, cell: Cell) -> Option<Rect> {
        let mut slots = self.places.slots().iter();
        slots
            .find(|&&(_, shown)| shown == cell)
            .map(|&(rect, _)| rect)
    }

    /// The height of a track header in the last frame, in points.
    pub fn header_height(&self) -> f32 {
        self.places.header_height
    }

    /// The frames of the groups in the last frame with their group tracks, for
    /// the window tests.
    pub fn group_rects(&self) -> &[(TrackId, Rect)] {
        &self.places.groups
    }

    /// The selected slot and the other corner of the rectangle selection.
    pub fn selection(&self) -> (Option<Cell>, Option<Cell>) {
        self.selection.ends()
    }
}
