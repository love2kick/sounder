//! The automation lanes of the tracks, the return tracks and the master.

use eframe::egui::{self, Color32, Rect, Ui};
use sounder_model::{AutomationLane, AutomationOwner, AutomationTarget};

use super::rows::{CHANNEL_ROW, LANE_HEIGHT, channel_height, lane_height, lane_rect_at};
use super::{ArrangementUi, lane_headers};
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::envelope::{self, LaneEdit};
use crate::gui::theme::Palette;

/// The time in seconds that a lane keeps its mark after "Add automation".
pub(super) const LANE_MARK: f64 = 2.0;

/// Show the automation lanes of the return tracks and the master.
pub(super) fn channel_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    actions: &mut Vec<Action>,
) {
    let rows = state.rows.channels.clone();
    for (owner, rect) in rows {
        let band = Rect::from_x_y_ranges(
            state.view.timeline.x_range(),
            rect.top()..=rect.top() + CHANNEL_ROW,
        )
        .intersect(state.view.timeline);
        if band.is_positive() {
            ui.painter()
                .rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(90, 140, 255, 12));
        }
        let lanes = controller.project().lanes(owner).unwrap_or_default();
        let lanes = LaneRows {
            owner,
            lanes,
            top: rect.top() + CHANNEL_ROW,
            height: LANE_HEIGHT,
            color: Palette::of_ui(ui).loop_on,
        };
        automation_lanes(ui, controller, state, &lanes, actions);
    }
}

/// The automation lanes of a channel with their place.
pub(super) struct LaneRows<'a> {
    pub(super) owner: AutomationOwner,
    pub(super) lanes: &'a [AutomationLane],
    /// The top of the first lane.
    pub(super) top: f32,
    /// The height of each lane.
    pub(super) height: f32,
    pub(super) color: Color32,
}

/// Show the automation lanes `rows` in the timeline area. Folded lanes show as a strip.
pub(super) fn automation_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    rows: &LaneRows<'_>,
    actions: &mut Vec<Action>,
) {
    let owner = rows.owner;
    if rows.lanes.is_empty() {
        return;
    }
    if controller.project().lanes_folded(owner) {
        lane_headers::timeline_strip(ui, owner.channel(), rows.top, state.view.timeline, actions);
        return;
    }
    let signature = controller.settings().time_signature;
    let axis = state.view.axis();
    let timeline = state.view.timeline;
    let grid = &state.grid;
    let snap = |tick: f64| grid.snapped(tick, signature);
    for (number, lane) in rows.lanes.iter().enumerate() {
        let (left, right) = (timeline.left(), timeline.right());
        let rect = lane_rect_at(rows.top, rows.height, number, left, right);
        if !rect.intersects(timeline) {
            continue;
        }
        let Some(info) = controller.target_info(owner.channel(), lane.target) else {
            continue;
        };
        let edit = LaneEdit {
            owner,
            target: lane.target,
            points: lane.envelope.points(),
            scale: info.scale,
            overridden: lane.overridden,
            color: rows.color.gamma_multiply(1.4),
            base: controller.target_value(owner.channel(), lane.target),
            signature,
            cycle: grid.step.ticks(signature),
            shape_values: &|range| controller.shape_values(owner, lane.target, range),
        };
        envelope::show_lane(
            ui,
            rect,
            timeline,
            &axis,
            &edit,
            &snap,
            &mut state.lanes,
            actions,
        );
    }
}

/// Give the top of the track, the top and the bottom of the lane of `target` in
/// points from the top of the first row, or `None` if the lane does not show.
/// `heights` and `channels` are the rows of the tracks and of the other channels.
pub(super) fn lane_span(
    controller: &Controller,
    state: &ArrangementUi,
    (heights, channels): (&[f32], &[AutomationOwner]),
    owner: AutomationOwner,
    target: AutomationTarget,
) -> Option<[f32; 3]> {
    let project = controller.project();
    let lanes = project
        .lanes(owner)
        .filter(|_| !project.lanes_folded(owner))?;
    let number = lanes.iter().position(|lane| lane.target == target)? as f32;
    let (track, row, height) = match owner.track() {
        Some(id) => {
            let index = project.track_index(id).filter(|_| !project.is_hidden(id))?;
            let row = state.rows.clip_height(index);
            (heights[..index].iter().sum::<f32>(), row, lane_height(row))
        }
        None => {
            let place = channels.iter().position(|o| *o == owner)?;
            let before = channels[..place].iter();
            let before: f32 = before.map(|o| channel_height(controller, *o)).sum();
            (
                heights.iter().sum::<f32>() + before,
                CHANNEL_ROW,
                LANE_HEIGHT,
            )
        }
    };
    let top = track + row + number * height;
    Some([track, top, top + height])
}

/// Paint the frame of the marked lane (see [`ArrangementUi::reveal_lane`]) until
/// its time ends. Then the window sleeps again.
pub(super) fn mark_lane(ui: &Ui, controller: &Controller, state: &mut ArrangementUi) {
    let Some((owner, target, until)) = state.reveal.marked else {
        return;
    };
    let left = until - ui.input(|i| i.time);
    let project = controller.project();
    let lanes = project
        .lanes(owner)
        .filter(|_| !project.lanes_folded(owner));
    let number = lanes
        .unwrap_or_default()
        .iter()
        .position(|lane| lane.target == target);
    let place = match owner.track() {
        Some(id) => state
            .rows
            .tracks
            .iter()
            .position(|(track, _)| *track == id)
            .map(|index| {
                let row = state.rows.clip_height(index);
                (state.rows.top(index) + row, lane_height(row))
            }),
        None => (state.rows.of_channel(owner.channel()))
            .map(|rect| (rect.top() + CHANNEL_ROW, LANE_HEIGHT)),
    };
    let (Some(number), Some((top, height)), true) = (number, place, left > 0.0) else {
        state.reveal.marked = None;
        return;
    };
    let edges = (state.view.timeline.left(), state.view.timeline.right());
    let rect = lane_rect_at(top, height, number, edges.0, edges.1);
    let painter = ui.painter_at(state.view.timeline);
    painter.rect_stroke(
        rect,
        2.0,
        Palette::of_ui(ui).stroke(2.5, Palette::of_ui(ui).selected),
        egui::StrokeKind::Inside,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
}
