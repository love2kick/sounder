//! The rows of the tracks and of the other channels: their heights and their places.

use eframe::egui::{Color32, Pos2, Rect};
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, Project, TrackModel};

use super::{ArrangementUi, HEADER_WIDTH, ROW_HEIGHT, lane_headers};
use crate::controller::Controller;
use crate::gui::menus;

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
    let top = state.rows.top(index);
    Rect::from_min_max(
        Pos2::new(state.view.timeline.left(), top),
        Pos2::new(
            state.view.timeline.right(),
            top + state.rows.clip_height(index),
        ),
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

/// The places of the rows in the last frame.
pub(super) struct Rows {
    /// The rows of the tracks (the clip row and the lanes), in the track order.
    pub(super) tracks: Vec<(TrackId, Rect)>,
    /// The automation rows of the return tracks and the master.
    pub(super) channels: Vec<(AutomationOwner, Rect)>,
    /// The clip row height of each track, in the track order.
    pub(super) clip_heights: Vec<f32>,
    /// The width of the track headers with the rails of the groups.
    pub(super) header_width: f32,
    /// The frames of the groups, for the window tests.
    #[cfg(test)]
    pub(super) frames: super::group_frames::Frames,
}

impl Default for Rows {
    fn default() -> Self {
        Self {
            tracks: Vec::new(),
            channels: Vec::new(),
            clip_heights: Vec::new(),
            header_width: HEADER_WIDTH,
            #[cfg(test)]
            frames: super::group_frames::Frames::default(),
        }
    }
}

impl Rows {
    /// The clip row height of the track at `index`.
    pub(super) fn clip_height(&self, index: usize) -> f32 {
        self.clip_heights.get(index).copied().unwrap_or(ROW_HEIGHT)
    }

    /// The top of the row of the track at `index`.
    pub(super) fn top(&self, index: usize) -> f32 {
        self.tracks.get(index).map_or(0.0, |(_, row)| row.top())
    }

    /// The row of a track or of another channel, or `None` if it has no row.
    pub(super) fn of_channel(&self, channel: ChannelTarget) -> Option<Rect> {
        if let ChannelTarget::Track(id) = channel {
            return Some(self.tracks.iter().find(|(track, _)| *track == id)?.1);
        }
        let owner = AutomationOwner::of_channel(channel);
        Some(self.channels.iter().find(|(o, _)| *o == owner)?.1)
    }
}

/// The lane and the track that the view goes to in the next frame.
#[derive(Default)]
pub(in crate::gui) struct Reveal {
    /// The lane to scroll to and to mark (see [`ArrangementUi::reveal_lane`]).
    pub(super) lane: Option<(AutomationOwner, AutomationTarget)>,
    /// The track to scroll to.
    pub(super) track: Option<TrackId>,
    /// The lane with a mark, and the time until which it has the mark.
    pub(in crate::gui) marked: Option<(AutomationOwner, AutomationTarget, f64)>,
}

/// A track with its place in the track order and its color.
#[derive(Clone, Copy)]
pub(super) struct TrackRow<'a> {
    pub(super) track: &'a TrackModel,
    pub(super) index: usize,
    pub(super) color: Color32,
}

/// Give the tracks that show, in the track order.
pub(super) fn shown_tracks(project: &Project) -> impl Iterator<Item = TrackRow<'_>> {
    project
        .tracks()
        .iter()
        .enumerate()
        .filter(|(_, track)| !project.is_hidden(track.id))
        .map(|(index, track)| TrackRow {
            track,
            index,
            color: menus::track_color(track, index),
        })
}

#[cfg(test)]
mod tests;
