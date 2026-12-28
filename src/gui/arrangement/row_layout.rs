//! The layout of the rows in a frame: their heights, the vertical scroll and their places.

use eframe::egui::{Pos2, Rect, Ui, Vec2, Vec2b};
use sounder_engine::TrackId;
use sounder_model::{AutomationOwner, Project, TrackModel};

use super::ArrangementUi;
use super::automation_lanes::{LANE_MARK, lane_span};
use super::background::{GRID_NOTICE_HEIGHT, silent};
use super::group_frames::Frames;
use super::headers::ADD_TRACK_HEIGHT;
use super::rows::{channel_height, channel_owners, fit_height, scaled_height, track_height};
use crate::controller::Controller;
use crate::gui::actions::{Action, TrackAction};

/// What the rows of a frame depend on, besides the project and the view.
pub(super) struct RowPlan<'a> {
    /// The area of the headers and the timeline.
    pub(super) area: Rect,
    /// The frames of the groups: they need room between the rows.
    pub(super) frames: &'a Frames,
    /// Tells if the rows of the return tracks and the master show.
    pub(super) channels: bool,
    /// Tells if the user clicked "↕ Fit".
    pub(super) fit_tracks: bool,
    /// The factor for all track heights of Alt and the wheel.
    pub(super) height_scale: Option<f32>,
    /// The axes on which a drag scrolls the view at its edges.
    pub(super) edges: Vec2b,
}

/// The heights of the rows of a frame.
struct Heights {
    /// The full height of each track, 0 for a hidden track.
    tracks: Vec<f32>,
    /// The return tracks and the master, if they show.
    channels: Vec<AutomationOwner>,
    /// The height of all rows of `channels`.
    all_channels: f32,
}

/// Give all rows their place for this frame, and scroll the view to the row that it
/// goes to.
pub(super) fn lay_out_rows(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    plan: &RowPlan<'_>,
    actions: &mut Vec<Action>,
) {
    let tracks = controller.project().tracks();
    state.rows.clip_heights = tracks.iter().map(|t| state.drags.row_height(t)).collect();
    let heights = measure(controller, state, plan);
    change_heights(
        controller.project(),
        state,
        plan,
        heights.all_channels,
        actions,
    );
    reveal(ui, controller, state, &heights, plan.frames.top());
    let max_scroll = max_scroll(controller, state, &heights, plan.frames.top());
    state.view.track_scroll = state.view.track_scroll.clamp(0.0, max_scroll);
    state.view.scroll_at_edges(ui, plan.edges, max_scroll);
    place_rows(controller, state, plan, heights);
}

/// Measure the rows.
fn measure(controller: &Controller, state: &ArrangementUi, plan: &RowPlan<'_>) -> Heights {
    let project = controller.project();
    let tracks = project
        .tracks()
        .iter()
        .zip(&state.rows.clip_heights)
        .enumerate()
        .map(|(index, (track, row))| {
            if project.is_hidden(track.id) {
                0.0
            } else {
                track_height(track, *row) + plan.frames.extra(index)
            }
        })
        .collect();
    let channels = channel_owners(controller, plan.channels);
    let heights = channels.iter().map(|o| channel_height(controller, *o));
    Heights {
        tracks,
        all_channels: heights.sum(),
        channels,
    }
}

/// Change the track heights for "↕ Fit" and for Alt and the wheel.
fn change_heights(
    project: &Project,
    state: &mut ArrangementUi,
    plan: &RowPlan<'_>,
    channels_height: f32,
    actions: &mut Vec<Action>,
) {
    if !plan.fit_tracks && plan.height_scale.is_none() {
        return;
    }
    let tracks = project.tracks();
    let visible: Vec<&TrackModel> = tracks.iter().filter(|t| !project.is_hidden(t.id)).collect();
    if plan.fit_tracks {
        let extra: f32 = (0..tracks.len()).map(|i| plan.frames.extra(i)).sum();
        let room = state.view.timeline.height() - channels_height - plan.frames.top() - extra;
        let height = fit_height(room, &visible);
        actions.push(heights_action(&visible, |_| height));
        state.view.track_scroll = 0.0;
    }
    if let Some(scale) = plan.height_scale {
        actions.push(heights_action(&visible, |track| {
            scaled_height(state.drags.row_height(track), scale)
        }));
    }
}

/// Give the action that sets the height of each of `tracks` to the one of `height`.
fn heights_action(tracks: &[&TrackModel], height: impl Fn(&TrackModel) -> f32) -> Action {
    let heights: Vec<(TrackId, Option<f32>)> =
        tracks.iter().map(|t| (t.id, Some(height(t)))).collect();
    Action::Track(TrackAction::Heights(heights))
}

/// Give the largest vertical scroll: the end of the rows is at the lower edge of the view.
fn max_scroll(
    controller: &Controller,
    state: &ArrangementUi,
    heights: &Heights,
    frames_top: f32,
) -> f32 {
    let mut rows_height = frames_top + heights.tracks.iter().sum::<f32>() + heights.all_channels;
    if !heights.tracks.is_empty() {
        // The button "+ Track" under the last header scrolls into the view.
        rows_height += ADD_TRACK_HEIGHT;
    }
    // The notice of a play of the grid covers the last points of the rows.
    let notice = if silent(controller) {
        GRID_NOTICE_HEIGHT
    } else {
        0.0
    };
    (rows_height + notice - state.view.timeline.height()).max(0.0)
}

/// Scroll to the lane and to the track that the view goes to. The lane gets a mark.
fn reveal(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    heights: &Heights,
    frames_top: f32,
) {
    let rows = (heights.tracks.as_slice(), heights.channels.as_slice());
    if let Some((owner, target)) = state.reveal.lane.take()
        && let Some(lane) = lane_span(controller, state, rows, owner, target)
    {
        state.view.scroll_to_rows(lane.map(|y| y + frames_top));
        state.reveal.marked = Some((owner, target, ui.input(|i| i.time) + LANE_MARK));
    }
    if let Some(track) = state.reveal.track.take()
        && let Some(index) = controller.project().track_index(track)
    {
        let top = frames_top + heights.tracks[..index].iter().sum::<f32>();
        (state.view).scroll_to_rows([top, top, top + heights.tracks[index]]);
    }
}

/// Put the rows under each other, from the vertical scroll of the view.
fn place_rows(
    controller: &Controller,
    state: &mut ArrangementUi,
    plan: &RowPlan<'_>,
    heights: Heights,
) {
    let area = plan.area;
    let mut top = state.view.timeline.top() - state.view.track_scroll + plan.frames.top();
    let mut place = |height: f32| {
        let row = Rect::from_min_size(Pos2::new(area.left(), top), Vec2::new(area.width(), height));
        top += height;
        row
    };
    let tracks = controller.project().tracks().iter().zip(&heights.tracks);
    state.rows.tracks = tracks.map(|(t, height)| (t.id, place(*height))).collect();
    let channels = heights.channels.into_iter();
    state.rows.channels = channels
        .map(|owner| (owner, place(channel_height(controller, owner))))
        .collect();
}
