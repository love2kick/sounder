//! The rows of the tracks and of the other channels: their heights and their places.

use eframe::egui::{Pos2, Rect};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AutomationOwner, TrackModel};

use super::{ArrangementUi, ROW_HEIGHT, lane_headers};
use crate::controller::Controller;

/// The height of an automation lane of a track with the default height, and
/// of the lanes of the return tracks and the master, in points.
pub(super) const LANE_HEIGHT: f32 = 46.0;

/// The smallest height of an automation lane in points: a lower lane has no room
/// to set a point.
const MIN_LANE_HEIGHT: f32 = 30.0;

/// The height of a take lane.
pub(super) const TAKE_HEIGHT: f32 = 22.0;

/// The height of the name row of a return track or the master.
pub(super) const CHANNEL_ROW: f32 = 26.0;

/// The clip row of track `index` in the timeline area.
pub(super) fn row_timeline_rect(state: &ArrangementUi, index: usize) -> Rect {
    let top = state.rows.get(index).map_or(0.0, |(_, row)| row.top());
    Rect::from_min_max(
        Pos2::new(state.timeline.left(), top),
        Pos2::new(state.timeline.right(), top + state.clip_row(index)),
    )
}

/// The height of an automation lane of a track with the clip row height
/// `row`: the lanes scale with the track, down to [`MIN_LANE_HEIGHT`].
pub(super) fn lane_height(row: f32) -> f32 {
    (LANE_HEIGHT * row / ROW_HEIGHT).max(MIN_LANE_HEIGHT)
}

/// The height of a track with the clip row height `row`: the clip row, the
/// automation lanes and the take lanes.
pub(super) fn track_height(track: &TrackModel, row: f32) -> f32 {
    row + lanes_height(track, row) + track.takes.len() as f32 * TAKE_HEIGHT
}

/// The height of the automation lanes of a track with the clip row height `row`, or
/// of their strip.
pub(super) fn lanes_height(track: &TrackModel, row: f32) -> f32 {
    lane_headers::total_height(track.automation.len(), track.lanes_folded, lane_height(row))
}

/// Give the clip row height that makes `tracks` fill `room` (points), in
/// the limits of a track height.
pub(super) fn fit_height(room: f32, tracks: &[&TrackModel]) -> f32 {
    let (folded, open): (Vec<&TrackModel>, _) =
        tracks.iter().copied().partition(|t| t.lanes_folded);
    let lanes: usize = open.iter().map(|t| t.automation.len()).sum();
    let strips: f32 = folded.iter().map(|t| lanes_height(t, ROW_HEIGHT)).sum();
    let takes: usize = tracks.iter().map(|t| t.takes.len()).sum();
    // Each row counts one time, each lane its part of a row.
    let rows = tracks.len() as f32 + lanes as f32 * LANE_HEIGHT / ROW_HEIGHT;
    let room = room - takes as f32 * TAKE_HEIGHT - strips;
    let mut height = room / rows.max(1.0);
    if lane_height(height) <= MIN_LANE_HEIGHT {
        // The lanes stay at their smallest height: the rows share the rest.
        height = (room - lanes as f32 * MIN_LANE_HEIGHT) / tracks.len().max(1) as f32;
    }
    height.clamp(
        sounder_model::MIN_TRACK_HEIGHT,
        sounder_model::MAX_TRACK_HEIGHT,
    )
}

/// Give the clip row height `height` times `scale` in the limits of a track
/// height, at least one point away from `height` while the limit allows it.
pub(super) fn scaled_height(height: f32, scale: f32) -> f32 {
    let new = height * scale;
    let new = if scale > 1.0 {
        new.max(height + 1.0)
    } else {
        new.min(height - 1.0)
    };
    new.clamp(
        sounder_model::MIN_TRACK_HEIGHT,
        sounder_model::MAX_TRACK_HEIGHT,
    )
}

/// Give the rectangle of automation lane `lane` of lanes of the height
/// `height` that start at `top`.
pub(super) fn lane_rect_at(top: f32, height: f32, lane: usize, left: f32, right: f32) -> Rect {
    let top = top + lane as f32 * height;
    Rect::from_min_max(
        Pos2::new(left, top + 1.0),
        Pos2::new(right, top + height - 1.0),
    )
}

/// The owners of the automation rows of the return tracks and the master, if they show.
pub(super) fn channel_owners(controller: &Controller, show: bool) -> Vec<AutomationOwner> {
    if !show {
        return Vec::new();
    }
    controller
        .project()
        .returns()
        .iter()
        .map(|r| AutomationOwner::Return(r.id))
        .chain(std::iter::once(AutomationOwner::Master))
        .collect()
}

/// The height of the automation row of a return track or the master.
pub(super) fn channel_height(controller: &Controller, owner: AutomationOwner) -> f32 {
    let project = controller.project();
    let lanes = project.lanes(owner).map_or(0, <[_]>::len);
    CHANNEL_ROW + lane_headers::total_height(lanes, project.lanes_folded(owner), LANE_HEIGHT)
}

impl ArrangementUi {
    /// Tell if the view had no frame with tracks yet.
    pub fn rows_are_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Scroll to `track` in the next frame.
    pub fn reveal_track(&mut self, track: TrackId) {
        self.reveal_track = Some(track);
    }

    /// The height of the clip row of `track`: the height of a running edge
    /// drag, the height of the track or the default height.
    pub(super) fn row_height(&self, track: &TrackModel) -> f32 {
        match self.height_drag {
            Some((id, height)) if id == track.id => height.clamp(
                sounder_model::MIN_TRACK_HEIGHT,
                sounder_model::MAX_TRACK_HEIGHT,
            ),
            _ => track.height.unwrap_or(ROW_HEIGHT),
        }
    }

    /// The clip row height of the track at `index` in the last frame.
    pub(super) fn clip_row(&self, index: usize) -> f32 {
        self.clip_rows.get(index).copied().unwrap_or(ROW_HEIGHT)
    }

    /// Give the track header of a channel in the last frame: the place for the
    /// window "Add automation". `None` if the header is not in the view.
    pub fn header_rect(&self, channel: ChannelTarget) -> Option<Rect> {
        let row = match channel {
            ChannelTarget::Track(id) => self.rows.iter().find(|(track, _)| *track == id)?.1,
            _ => {
                let owner = AutomationOwner::of_channel(channel);
                self.channel_rows.iter().find(|(o, _)| *o == owner)?.1
            }
        };
        let column = Rect::from_x_y_ranges(
            self.timeline.left() - self.header_width..=self.timeline.left(),
            self.timeline.y_range(),
        );
        let header = row.intersect(column);
        header.is_positive().then_some(header)
    }

    /// Scroll so that the lane in `span` (its track, its top and its bottom, in
    /// points from the top of the rows) is in the view, with its track if both fit.
    pub(super) fn scroll_to_lane(&mut self, [track, top, bottom]: [f32; 3]) {
        let view = self.timeline.height();
        let first = if bottom - track <= view { track } else { top };
        if bottom > self.track_scroll + view {
            self.track_scroll = bottom - view;
        }
        self.track_scroll = self.track_scroll.min(first);
    }

    /// Give the track and the snapped position for a file drop at `position`, or `None`.
    pub fn drop_target(&self, position: Pos2, signature: TimeSignature) -> Option<(TrackId, f64)> {
        if !self.timeline.contains(position) {
            return None;
        }
        let (track, _) = self.rows.iter().find(|(_, rect)| rect.contains(position))?;
        Some((*track, self.snapped(self.tick_of(position.x), signature)))
    }
}

#[cfg(test)]
mod tests;
