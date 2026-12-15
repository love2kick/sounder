//! The automation lane editor. The Arrangement view and the clip editor use it.
//!
//! - A double-click on the lane adds a point.
//! - A drag on a point moves it. A double-click or the context menu removes it.
//! - Positions snap to the grid of the view.

use eframe::egui::{self, Color32, CursorIcon, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_model::{AutomationOwner, AutomationPoint, AutomationTarget};

use super::actions::Action;
use crate::controller::ValueScale;

/// The radius of a point in points.
const POINT_RADIUS: f32 = 4.0;

/// The space above and below the curve in points.
const PADDING: f32 = 4.0;

/// The conversion between ticks and x positions of a view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeAxis {
    /// The x position of tick `scroll`.
    pub left: f32,
    /// The tick at `left`.
    pub scroll: f64,
    /// The points for one tick.
    pub points_per_tick: f64,
}

impl TimeAxis {
    /// The x position of a tick.
    pub fn x_of(&self, tick: f64) -> f32 {
        self.left + ((tick - self.scroll) * self.points_per_tick) as f32
    }

    /// The tick at an x position.
    pub fn tick_of(&self, x: f32) -> f64 {
        self.scroll + f64::from(x - self.left) / self.points_per_tick
    }
}

/// A point drag that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointDrag {
    owner: AutomationOwner,
    target: AutomationTarget,
    index: usize,
    tick: f64,
    value: f32,
}

/// One lane to show and edit.
pub struct LaneEdit<'a> {
    /// The owner of the lane.
    pub owner: AutomationOwner,
    /// The parameter.
    pub target: AutomationTarget,
    /// The points, sorted by position.
    pub points: &'a [AutomationPoint],
    /// The value scale.
    pub scale: ValueScale,
    /// Tells if a manual change turned the lane off.
    pub overridden: bool,
    /// The color of the curve.
    pub color: Color32,
}

/// Give the y position of a value in `rect`.
pub fn y_of(rect: Rect, scale: ValueScale, value: f32) -> f32 {
    rect.bottom() - PADDING - scale.position_of(value) * (rect.height() - 2.0 * PADDING)
}

/// Give the value at a y position in `rect`.
pub fn value_at_y(rect: Rect, scale: ValueScale, y: f32) -> f32 {
    let position = (rect.bottom() - PADDING - y) / (rect.height() - 2.0 * PADDING).max(1.0);
    scale.value_at(position)
}

/// Show one lane in `rect`. Only the part in `visible` is drawn and takes input.
///
/// `snap` gives the tick on the grid of the view.
#[expect(
    clippy::too_many_arguments,
    reason = "the lane, its place on the screen and the view state"
)]
pub fn show_lane(
    ui: &mut Ui,
    rect: Rect,
    visible: Rect,
    axis: &TimeAxis,
    lane: &LaneEdit<'_>,
    snap: &dyn Fn(f64) -> f64,
    drag: &mut Option<PointDrag>,
    actions: &mut Vec<Action>,
) {
    let area = rect.intersect(visible);
    if !area.is_positive() {
        return;
    }
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().faint_bg_color);
    let (owner, target, scale) = (lane.owner, lane.target, lane.scale);
    let this_lane = |d: &PointDrag| d.owner == owner && d.target == target;

    // The points with the drag preview, sorted by position.
    let mut points: Vec<(f64, f32)> = lane.points.iter().map(|p| (p.tick, p.value)).collect();
    if let Some(d) = drag.filter(this_lane)
        && let Some(point) = points.get_mut(d.index)
    {
        *point = (d.tick, d.value);
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));

    let color = if lane.overridden {
        Color32::GRAY
    } else {
        lane.color
    };
    let to_screen =
        |(tick, value): (f64, f32)| Pos2::new(axis.x_of(tick), y_of(rect, scale, value));
    if let (Some(first), Some(last)) = (points.first(), points.last()) {
        let mut line = vec![Pos2::new(area.left(), to_screen(*first).y)];
        for pair in points.windows(2) {
            let (a, b) = (to_screen(pair[0]), to_screen(pair[1]));
            line.push(a);
            if scale.holds() {
                line.push(Pos2::new(b.x, a.y));
            }
        }
        line.push(to_screen(*last));
        line.push(Pos2::new(area.right(), to_screen(*last).y));
        painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));
    }

    // The background: a double-click adds a point.
    let background = ui.interact(area, Id::unique(("lane", owner, target)), Sense::click());
    if background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        actions.push(Action::AddAutomationPoint(
            owner,
            target,
            snap(axis.tick_of(pointer.x)),
            value_at_y(rect, scale, pointer.y),
        ));
    }
    background.on_hover_text(format!(
        "{}Double-click to add a point. Drag a point to move it. Double-click a point to remove it.",
        if lane.overridden {
            "Off: a manual change overrides this lane. "
        } else {
            ""
        }
    ));

    for (index, point) in lane.points.iter().enumerate() {
        let shown = match drag.filter(this_lane) {
            Some(d) if d.index == index => (d.tick, d.value),
            _ => (point.tick, point.value),
        };
        let center = to_screen(shown);
        if !area.contains(center) {
            continue;
        }
        painter.circle_filled(center, POINT_RADIUS, color);
        let hit = Rect::from_center_size(center, Vec2::splat(POINT_RADIUS * 3.0));
        let response = ui
            .interact(
                hit,
                Id::unique(("lane point", owner, target, index)),
                Sense::click_and_drag(),
            )
            .on_hover_text(scale.format(shown.1));
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        if response.drag_started() {
            *drag = Some(PointDrag {
                owner,
                target,
                index,
                tick: point.tick,
                value: point.value,
            });
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(d) = drag.as_mut().filter(|d| this_lane(d) && d.index == index)
        {
            d.tick = snap(axis.tick_of(pointer.x)).max(0.0);
            d.value = value_at_y(rect, scale, pointer.y);
        }
        if response.drag_stopped()
            && let Some(d) = drag.take().filter(|d| this_lane(d) && d.index == index)
        {
            actions.push(Action::MoveAutomationPoint(
                owner, target, index, d.tick, d.value,
            ));
        }
        if response.double_clicked() {
            actions.push(Action::RemoveAutomationPoint(owner, target, index));
        }
        response.context_menu(|ui| {
            ui.label(scale.format(point.value));
            if ui.button("Delete point").clicked() {
                actions.push(Action::RemoveAutomationPoint(owner, target, index));
                ui.close();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_converts_both_ways() {
        let axis = TimeAxis {
            left: 100.0,
            scroll: 960.0,
            points_per_tick: 0.1,
        };
        assert_eq!(axis.x_of(960.0), 100.0);
        assert_eq!(axis.x_of(1_960.0), 200.0);
        assert_eq!(axis.tick_of(200.0), 1_960.0);
    }

    #[test]
    fn values_map_to_lane_height() {
        let rect = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 48.0));
        assert_eq!(y_of(rect, ValueScale::Pan, -1.0), 44.0);
        assert_eq!(y_of(rect, ValueScale::Pan, 1.0), 4.0);
        assert_eq!(value_at_y(rect, ValueScale::Pan, 24.0), 0.0);
        assert_eq!(value_at_y(rect, ValueScale::Toggle, 10.0), 1.0);
    }
}
