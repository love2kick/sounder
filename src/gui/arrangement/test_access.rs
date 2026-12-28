//! What the window tests read from the view.

use eframe::egui::{Pos2, Rect, Vec2};
use sounder_engine::TrackId;
use sounder_model::{ClipId, Section};

use super::rows::{lane_height, lane_rect_at};
use super::{ArrangementUi, section_bar};
use crate::gui::envelope;

impl ArrangementUi {
    /// The rectangle of a section in the section bar, for the window tests.
    pub fn section_rect(&self, section: &Section) -> Rect {
        Rect::from_x_y_ranges(
            self.view.x_of(section.start)..=self.view.x_of(section.end),
            self.view.ruler_top - section_bar::HEIGHT..=self.view.ruler_top,
        )
    }

    /// The clip row of `track` in the last frame (the header and the timeline),
    /// for the window tests.
    pub(in crate::gui) fn row_rect(&self, track: TrackId) -> Option<Rect> {
        let index = self.rows.tracks.iter().position(|(id, _)| *id == track)?;
        let row = self.rows.tracks[index].1;
        Some(Rect::from_min_size(
            row.min,
            Vec2::new(row.width(), self.rows.clip_height(index)),
        ))
    }

    /// The frames of the groups in the last frame with their group tracks, for
    /// the window tests.
    pub(in crate::gui) fn group_rects(&self) -> Vec<(TrackId, Rect)> {
        self.rows.frames.rects(self)
    }

    /// Give the screen rectangle of the clip row part from `start` to `end`
    /// (ticks) of a track in the last frame, or `None` if the track has no row.
    pub(in crate::gui) fn timeline_rect(
        &self,
        track: TrackId,
        start: f64,
        end: f64,
    ) -> Option<Rect> {
        // The first row of a track is its clip row, the lanes follow.
        let (_, row) = self.rows.tracks.iter().find(|(id, _)| *id == track)?;
        let rect = Rect::from_x_y_ranges(
            self.view.x_of(start)..=self.view.x_of(end),
            row.top() + 2.0..=row.bottom() - 2.0,
        );
        Some(rect.intersect(self.view.timeline))
    }

    /// The rectangle of automation lane `lane` of a track, for the window tests.
    pub(in crate::gui) fn lane_rect(&self, track: TrackId, lane: usize) -> Option<Rect> {
        let index = self.rows.tracks.iter().position(|(id, _)| *id == track)?;
        let (top, row) = (
            self.rows.tracks[index].1.top(),
            self.rows.clip_height(index),
        );
        let (left, right) = (self.view.timeline.left(), self.view.timeline.right());
        Some(lane_rect_at(top + row, lane_height(row), lane, left, right))
    }

    /// The screen place of a point of an automation lane, for the window tests.
    pub(in crate::gui) fn lane_point(
        &self,
        track: TrackId,
        lane: usize,
        point: (f64, f32),
        scale: crate::controller::ValueScale,
    ) -> Option<Pos2> {
        let rect = self.lane_rect(track, lane)?;
        Some(Pos2::new(
            self.view.x_of(point.0),
            envelope::y_of(rect, scale, point.1),
        ))
    }

    /// The time selection (tracks, start and end in ticks), for the window tests.
    pub fn time_selection(&self) -> Option<(Vec<TrackId>, f64, f64)> {
        let range = self.selection.range.as_ref()?;
        Some((range.tracks.clone(), range.start, range.end))
    }

    /// The selected clips, for the window tests.
    pub(in crate::gui) fn selected_clips(&self) -> Vec<ClipId> {
        self.selection.clips()
    }

    /// The overview strip of the last frame and the left edge of the view in
    /// ticks, for the window tests.
    pub(in crate::gui) fn overview_state(&self) -> (Rect, f64) {
        (self.overview.rect, self.view.scroll)
    }

    /// Tell if the view drew the waveform of clip `id` in the last frame.
    pub(in crate::gui) fn has_wave(&self, id: ClipId) -> bool {
        self.shapes.waves.contains_key(&id)
    }
}
