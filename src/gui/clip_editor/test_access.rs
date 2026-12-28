//! What the window tests read from the editor.

use eframe::egui::Pos2;
use sounder_model::Note;

use super::ClipEditorUi;

impl ClipEditorUi {
    /// The vertical scroll and the row height of the piano roll in points, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn pitch_view(&self) -> (f32, f32) {
        (self.pitch_scroll, self.row)
    }

    /// The place of `tick` in the middle of the row of `pitch`, for the window
    /// tests. All rows must show.
    #[cfg(test)]
    pub(in crate::gui) fn note_point(&self, tick: f64, pitch: u8) -> Pos2 {
        let rect = self.notes_rect.expect("the piano roll shows");
        let row = f32::from(127 - pitch) + 0.5;
        Pos2::new(
            rect.left() + ((tick - self.scroll) * self.points_per_tick()) as f32,
            rect.top() + row * self.row - self.pitch_scroll,
        )
    }

    /// The selected notes, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn selected(&self) -> &[Note] {
        &self.selection
    }

    /// The time zoom and the first tick of the view, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn time_view(&self) -> (f32, f64) {
        (self.zoom, self.scroll)
    }

    /// Set the time zoom and the first tick of the view, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn set_time_view(&mut self, (zoom, scroll): (f32, f64)) {
        (self.zoom, self.scroll) = (zoom, scroll);
    }
}

/// Make a note with velocity 100, for the unit tests.
pub(super) fn note(start: f64, length: f64, pitch: u8) -> Note {
    Note {
        start,
        length,
        pitch,
        velocity: 100,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    }
}
