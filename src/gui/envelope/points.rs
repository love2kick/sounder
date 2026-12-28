//! A point of a lane: its look, its drag, its selection and its menu.

use eframe::egui::{self, Color32, CursorIcon, Id, Modifiers, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_model::{AutomationPoint, MAX_CURVE};

use super::menu::lane_menu;
use super::paint::value_label;
use super::{LaneDrag, LaneEdit, LaneState, POINT_RADIUS, value_at_y, y_of};
use crate::gui::actions::{Action, AutomationAction};
use crate::gui::info::Hint;
pub use crate::gui::time_axis::TimeAxis;

/// Show one point and handle its input: move, select, remove and curve menu.
#[expect(
    clippy::too_many_arguments,
    reason = "the lane, its place on the screen and the view state"
)]
pub(super) fn lane_point(
    ui: &mut Ui,
    area: Rect,
    rect: Rect,
    axis: &TimeAxis,
    lane: &LaneEdit<'_>,
    snap: &dyn Fn(f64) -> f64,
    state: &mut LaneState,
    (index, point): (usize, &AutomationPoint),
    selected: &[usize],
    actions: &mut Vec<Action>,
    painter: &egui::Painter,
    color: Color32,
) {
    let (owner, target, scale) = (lane.owner, lane.target, lane.scale);
    let mut shown = (point.tick, point.value);
    let mut dragged = false;
    if let Some((o, t, LaneDrag::Points { indexes, from, to })) = &state.drag
        && *o == owner
        && *t == target
        && indexes.contains(&index)
    {
        shown = (
            (shown.0 + to.0 - from.0).max(0.0),
            scale.clamp(shown.1 + to.1 - from.1),
        );
        dragged = true;
    }
    let center = Pos2::new(axis.x_of(shown.0), y_of(rect, scale, shown.1));
    // A dragged point keeps its widget: the widget tells the release.
    if !dragged && !area.contains(center) {
        return;
    }
    let is_selected = selected.contains(&index);
    painter.circle_filled(center, POINT_RADIUS, color);
    if is_selected {
        painter.circle_stroke(center, POINT_RADIUS + 2.0, Stroke::new(1.5, Color32::WHITE));
    }
    let hit = Rect::from_center_size(center, Vec2::splat(POINT_RADIUS * 3.0));
    let response = ui
        .interact(
            hit,
            Id::unique(("lane point", owner, target, index)),
            Sense::click_and_drag(),
        )
        .hint(scale.format(shown.1));
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    if response.hovered() || response.dragged() {
        value_label(painter, area, center, &lane.label(shown.0, shown.1));
    }
    let modifiers: Modifiers = ui.input(|i| i.modifiers);
    if response.clicked() && modifiers.ctrl {
        let mut indexes = selected.to_vec();
        match indexes.iter().position(|i| *i == index) {
            Some(at) => {
                indexes.remove(at);
            }
            None => indexes.push(index),
        }
        state.selection = Some((owner, target, indexes));
    }
    if response.drag_started() {
        let indexes = if is_selected {
            selected.to_vec()
        } else {
            vec![index]
        };
        let at = (point.tick, point.value);
        state.drag = Some((
            owner,
            target,
            LaneDrag::Points {
                indexes,
                from: at,
                to: at,
            },
        ));
    }
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
        && let Some((_, _, LaneDrag::Points { to, .. })) = state
            .drag
            .as_mut()
            .filter(|(o, t, _)| *o == owner && *t == target)
    {
        *to = (
            snap(axis.tick_of(area.x_range().clamp(pointer.x))).max(0.0),
            value_at_y(rect, scale, pointer.y),
        );
    }
    if response.drag_stopped()
        && let Some((_, _, LaneDrag::Points { indexes, from, to })) =
            state.drag.take_if(|(o, t, d)| {
                *o == owner && *t == target && matches!(d, LaneDrag::Points { .. })
            })
    {
        if indexes.len() == 1 {
            actions.push(Action::Automation(AutomationAction::MovePoint(
                owner,
                target,
                index,
                (point.tick + to.0 - from.0).max(0.0),
                point.value + to.1 - from.1,
            )));
        } else {
            actions.push(Action::Automation(AutomationAction::MovePoints(
                owner,
                target,
                indexes,
                to.0 - from.0,
                to.1 - from.1,
            )));
        }
        state.selection = None;
    }
    if response.double_clicked() {
        actions.push(AutomationAction::RemovePoint(owner, target, index).into());
    }
    let has_next = index + 1 < lane.points.len() && !scale.holds();
    response.context_menu(|ui| {
        ui.label(scale.format(point.value));
        if has_next {
            let mut curve = point.curve;
            let slider = egui::Slider::new(&mut curve, -MAX_CURVE..=MAX_CURVE)
                .text("Curve")
                .fixed_decimals(2);
            // `-0.95`.
            let slider = sounder_ui::cell::slider_box(ui, slider, 5);
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                actions.push(AutomationAction::SetCurve(owner, target, index, curve).into());
            }
            if ui.button("Straight line").clicked() {
                actions.push(AutomationAction::SetCurve(owner, target, index, 0.0).into());
                ui.close();
            }
        }
        // A shape has many points: a right-click often finds one of them.
        lane_menu(ui, lane, state, actions);
        ui.separator();
        if ui.button("Delete point").clicked() {
            actions.push(AutomationAction::RemovePoint(owner, target, index).into());
            ui.close();
        }
    });
}
