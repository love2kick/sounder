//! The automation lanes of the tracks, the return tracks and the master.

use eframe::egui::{self, Color32, Rect, Ui};
use sounder_model::{AutomationLane, AutomationOwner, AutomationTarget};

use super::rows::{CHANNEL_ROW, LANE_HEIGHT, channel_height, lane_height, lane_rect_at};
use super::snap::snap_tick;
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
    let rows = state.channel_rows.clone();
    for (owner, rect) in rows {
        let band = Rect::from_x_y_ranges(
            state.timeline.x_range(),
            rect.top()..=rect.top() + CHANNEL_ROW,
        )
        .intersect(state.timeline);
        if band.is_positive() {
            ui.painter()
                .rect_filled(band, 0.0, Color32::from_rgba_unmultiplied(90, 140, 255, 12));
        }
        let lanes = controller.project().lanes(owner).unwrap_or_default();
        automation_lanes(
            ui,
            controller,
            state,
            owner,
            lanes,
            (rect.top() + CHANNEL_ROW, LANE_HEIGHT),
            Palette::of_ui(ui).loop_on,
            actions,
        );
    }
}

/// Show automation lanes that start at `top` in the timeline area. Each
/// lane is `height` points high. Folded lanes show as a strip.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state, the lanes and their place"
)]
pub(super) fn automation_lanes(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    owner: AutomationOwner,
    lanes: &[AutomationLane],
    (top, height): (f32, f32),
    color: Color32,
    actions: &mut Vec<Action>,
) {
    if lanes.is_empty() {
        return;
    }
    if controller.project().lanes_folded(owner) {
        lane_headers::timeline_strip(ui, owner.channel(), top, state.timeline, actions);
        return;
    }
    let signature = controller.settings().time_signature;
    let axis = state.axis();
    let snap_state = (state.snap, state.timeline);
    let map = state.tempo_map.clone();
    let snap = |tick: f64| snap_tick(map.as_deref(), snap_state.0, signature, tick);
    for (number, lane) in lanes.iter().enumerate() {
        let rect = lane_rect_at(
            top,
            height,
            number,
            snap_state.1.left(),
            snap_state.1.right(),
        );
        if !rect.intersects(state.timeline) {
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
            color: color.gamma_multiply(1.4),
            base: controller.target_value(owner.channel(), lane.target),
            signature,
            cycle: snap_state.0.ticks(signature),
            shape_values: &|range| controller.shape_values(owner, lane.target, range),
        };
        envelope::show_lane(
            ui,
            rect,
            state.timeline,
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
            let row = state.clip_row(index);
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
    let Some((owner, target, until)) = state.marked else {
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
            .iter()
            .position(|(track, _)| *track == id)
            .map(|index| {
                let row = state.clip_row(index);
                (state.rows[index].1.top() + row, lane_height(row))
            }),
        None => state
            .channel_rows
            .iter()
            .find(|(o, _)| *o == owner)
            .map(|(_, rect)| (rect.top() + CHANNEL_ROW, LANE_HEIGHT)),
    };
    let (Some(number), Some((top, height)), true) = (number, place, left > 0.0) else {
        state.marked = None;
        return;
    };
    let edges = (state.timeline.left(), state.timeline.right());
    let rect = lane_rect_at(top, height, number, edges.0, edges.1);
    let painter = ui.painter_at(state.timeline);
    painter.rect_stroke(
        rect,
        2.0,
        Palette::of_ui(ui).stroke(2.5, Palette::of_ui(ui).selected),
        egui::StrokeKind::Inside,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(left));
}

impl ArrangementUi {
    /// Show the lane of `target` in the next frame: scroll to it and mark it.
    /// The rows of the return tracks and the master show for one of their lanes.
    pub fn reveal_lane(&mut self, owner: AutomationOwner, target: AutomationTarget) {
        self.reveal = Some((owner, target));
        if owner.track().is_none() {
            self.channel_lanes = Some(true);
        }
    }
}
