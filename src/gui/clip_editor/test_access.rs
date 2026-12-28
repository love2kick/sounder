//! What the window tests read from the editor.

use eframe::egui::Pos2;
use sounder_core::time::TimeSignature;
use sounder_engine::TrackId;
use sounder_model::{MidiClip, Note};

use super::ClipEditorUi;
use super::open_clip::OpenClip;
use crate::controller::ClipRef;

impl ClipEditorUi {
    /// The vertical scroll and the row height of the piano roll in points, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn pitch_view(&self) -> (f32, f32) {
        (self.view.pitch_scroll, self.view.row)
    }

    /// The place of `tick` in the middle of the row of `pitch`, for the window
    /// tests. All rows must show.
    #[cfg(test)]
    pub(in crate::gui) fn note_point(&self, tick: f64, pitch: u8) -> Pos2 {
        let rect = self.notes_rect.expect("the piano roll shows");
        let row = f32::from(127 - pitch) + 0.5;
        Pos2::new(
            self.view.axis(rect.left()).x_of(tick),
            rect.top() + row * self.view.row - self.view.pitch_scroll,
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
        (self.view.zoom, self.view.scroll)
    }

    /// Set the time zoom and the first tick of the view, for the window tests.
    #[cfg(test)]
    pub(in crate::gui) fn set_time_view(&mut self, (zoom, scroll): (f32, f64)) {
        (self.view.zoom, self.view.scroll) = (zoom, scroll);
    }
}

/// Open `midi` as a slot clip in 4/4, for the unit tests.
pub(super) fn open_clip(midi: &MidiClip) -> OpenClip<'_> {
    let track = TrackId(1);
    OpenClip {
        id: ClipRef::Slot(track, 0),
        track,
        midi,
        signature: TimeSignature::default(),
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
