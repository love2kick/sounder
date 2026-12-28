//! The rows of the pitches and the places of the notes on the screen.

use eframe::egui::{Pos2, Rect};
use sounder_model::Note;

use crate::gui::edge_scroll::in_view;
use crate::gui::envelope::TimeAxis;

/// A place in the notes that stays there when the view scrolls: a tick, and a height in
/// points from the top of the first row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Place {
    pub(super) tick: f64,
    pub(super) y: f32,
}

/// The pitches that the piano roll shows, one row each, from the top.
pub(super) struct Rows {
    pub(super) pitches: Vec<u8>,
    /// The row of each pitch, or `None` for a pitch that the fold hides.
    index: [Option<usize>; 128],
}

impl Rows {
    /// Make the rows of the pitches that `visible` accepts, high pitches at the top.
    /// Without a visible pitch, all pitches get a row.
    pub(super) fn new(visible: impl Fn(u8) -> bool) -> Self {
        let mut pitches: Vec<u8> = (0..=127).rev().filter(|p| visible(*p)).collect();
        if pitches.is_empty() {
            pitches = (0..=127).rev().collect();
        }
        let mut index = [None; 128];
        for (row, pitch) in pitches.iter().enumerate() {
            index[usize::from(*pitch)] = Some(row);
        }
        Self { pitches, index }
    }

    /// The row of the visible pitch nearest to `pitch`.
    pub(super) fn nearest(&self, pitch: u8) -> usize {
        (0..=127u8)
            .flat_map(|distance| {
                [
                    pitch.saturating_add(distance),
                    pitch.saturating_sub(distance),
                ]
            })
            .find_map(|p| self.index[usize::from(p.min(127))])
            .unwrap_or(0)
    }
}

/// The screen positions of the note area.
pub(super) struct Grid {
    pub(super) rect: Rect,
    pub(super) axis: TimeAxis,
    pub(super) pitch_scroll: f32,
    pub(super) rows: Rows,
    /// The height of one row in points.
    pub(super) row: f32,
}

impl Grid {
    /// The top of the row of a row index.
    pub(super) fn row_y(&self, row: usize) -> f32 {
        self.rect.top() + row as f32 * self.row - self.pitch_scroll
    }

    /// The top of the row of a pitch, or `None` if the fold hides the pitch.
    fn y_of(&self, pitch: u8) -> Option<f32> {
        self.rows.index[usize::from(pitch.min(127))].map(|row| self.row_y(row))
    }

    /// Give the place at a point of the screen.
    pub(super) fn place_at(&self, at: Pos2) -> Place {
        Place {
            tick: self.axis.tick_of(at.x),
            y: at.y - self.rect.top() + self.pitch_scroll,
        }
    }

    /// Give the point of a place on the screen, also out of the view.
    pub(super) fn pos_of(&self, place: Place) -> Pos2 {
        let y = self.rect.top() + place.y - self.pitch_scroll;
        Pos2::new(self.axis.x_of(place.tick), y)
    }

    /// The tick of a drag with the pointer at `pointer`: past an edge, the tick of the edge.
    pub(super) fn drag_tick(&self, pointer: Pos2) -> f64 {
        self.axis.tick_of(in_view(self.rect, pointer).x)
    }

    pub(super) fn pitch_at(&self, y: f32) -> u8 {
        let row = ((y - self.rect.top() + self.pitch_scroll) / self.row).floor();
        let last = self.rows.pitches.len() - 1;
        self.rows.pitches[(row.max(0.0) as usize).min(last)]
    }

    /// The rectangle of a note, or `None` if the fold hides its pitch.
    pub(super) fn note_rect(&self, note: &Note) -> Option<Rect> {
        let left = self.axis.x_of(note.start);
        let right = self.axis.x_of(note.start + note.length).max(left + 3.0);
        let top = self.y_of(note.pitch)?;
        Some(Rect::from_min_max(
            Pos2::new(left, top + 1.0),
            Pos2::new(right, top + self.row - 1.0),
        ))
    }
}

/// Tell if a pitch is a black key.
pub(super) fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

#[cfg(test)]
mod tests;
