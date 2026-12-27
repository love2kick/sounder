//! The automation lane editor. The Arrangement view and the clip editor use it.
//!
//! - A double-click on the lane adds a point.
//! - A drag on a point moves it. A double-click or the context menu removes it.
//! - Ctrl+click on a point adds it to the selection or removes it. Shift+drag
//!   on the lane selects the points in a range. A drag on a selected point
//!   moves all selected points. The Delete key (in the view) removes them.
//! - Shift+drag also keeps its time range on the grid. The context menu writes a
//!   shape into it, and scales or stretches the selected points.
//! - Alt+drag up or down on a segment bends its curve. The context menu of a
//!   point has the curve of the segment after it.
//! - In draw mode, a drag on the lane draws points on the grid.
//! - Positions snap to the grid of the view.
//! - The left edge shows the value scale. The time and the value show next
//!   to a point or the line under the pointer, and next to a moved point.
//! - An empty lane shows the value without automation as a dashed line.
//! - A lane with fewer than two points tells how to add one.

use eframe::egui::containers::menu::{MenuConfig, SubMenuButton};
use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Id, Modifiers, PopupCloseBehavior, Pos2, Rect,
    Sense, Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_model::automation::shape;
use sounder_model::{AutomationOwner, AutomationPoint, AutomationTarget, Envelope, MAX_CURVE};

use super::actions::{Action, AutomationAction};
use crate::controller::{AutomationShape, ScaleFrom, ShapeEdit, ValueScale};
use crate::gui::info::Hint;

/// The radius of a point in points.
const POINT_RADIUS: f32 = 4.0;

/// The space above and below the curve in points.
const PADDING: f32 = 4.0;

/// The number of line parts that show a bent segment.
const CURVE_PARTS: usize = 16;

/// The curve change for one point of vertical drag.
const CURVE_PER_POINT: f32 = 0.02;

/// The distance in points from the line that shows the value under the pointer.
const LINE_HIT: f32 = 6.0;

/// The size of the texts of the value scale and the value labels.
const LABEL_SIZE: f32 = 9.5;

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

/// A drag on a lane that is in progress.
#[derive(Debug, Clone, PartialEq)]
enum LaneDrag {
    /// A move of the selected points (or of one point): the start and the
    /// current pointer position as tick and value.
    Points {
        indexes: Vec<usize>,
        from: (f64, f32),
        to: (f64, f32),
    },
    /// A range selection from a tick to a tick.
    Band { from: f64, to: f64 },
    /// A bend of the segment after point `index`.
    Curve { index: usize, curve: f32 },
    /// A drawn stroke: the points on the grid. The last one is under the pointer.
    Draw { points: Vec<(f64, f32)> },
}

/// The edit state of the lanes of a view: one drag and one point selection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LaneState {
    /// The lane and the drag in progress.
    drag: Option<(AutomationOwner, AutomationTarget, LaneDrag)>,
    /// The lane and the indexes of its selected points.
    selection: Option<(AutomationOwner, AutomationTarget, Vec<usize>)>,
    /// The lane and the time range (ticks on the grid) of the last Shift+drag:
    /// the place of a shape.
    range: Option<(AutomationOwner, AutomationTarget, (f64, f64))>,
    /// The value that stays when the menu scales points.
    scale_from: ScaleFrom,
    /// Tells if a drag on a lane draws points.
    pub draw: bool,
}

impl LaneState {
    /// Give the remove action of the selected points, and clear the selection.
    pub fn take_delete(&mut self) -> Option<Action> {
        let (owner, target, indexes) = self.selection.take()?;
        (!indexes.is_empty()).then_some(Action::Automation(AutomationAction::RemovePoints(
            owner, target, indexes,
        )))
    }

    /// Tell if a drag changes a time: then the view scrolls at its edges.
    pub fn drags_time(&self) -> bool {
        let drag = self.drag.as_ref().map(|(.., drag)| drag);
        drag.is_some_and(|drag| !matches!(drag, LaneDrag::Curve { .. }))
    }

    /// Forget a drag that ended out of the view.
    pub fn end_drag(&mut self) {
        self.drag = None;
    }

    /// Tell if points or a time range are selected.
    pub fn is_active(&self) -> bool {
        self.selection.is_some() || self.range.is_some()
    }

    /// The owner of the lane with the selected points or the time range, or `None`.
    pub fn owner(&self) -> Option<AutomationOwner> {
        let points = self.selection.as_ref().map(|(owner, ..)| *owner);
        points.or_else(|| self.range.map(|(owner, ..)| owner))
    }

    /// Clear the point selection and the time range.
    pub fn clear(&mut self) {
        self.selection = None;
        self.range = None;
    }

    /// The time range of a lane, or `None`.
    fn range_of(&self, owner: AutomationOwner, target: AutomationTarget) -> Option<(f64, f64)> {
        self.range
            .filter(|(o, t, _)| *o == owner && *t == target)
            .map(|(_, _, range)| range)
    }

    /// Tell if points are selected.
    pub fn has_selection(&self) -> bool {
        self.selection.as_ref().is_some_and(|s| !s.2.is_empty())
    }

    fn selected(&self, owner: AutomationOwner, target: AutomationTarget) -> &[usize] {
        match &self.selection {
            Some((o, t, indexes)) if *o == owner && *t == target => indexes,
            _ => &[],
        }
    }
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
    /// The value of the target without automation (the fader or the knob),
    /// shown as a dashed line on an empty lane. `None` shows no line.
    pub base: Option<f32>,
    /// The time signature for the time labels.
    pub signature: TimeSignature,
    /// The cycle length of a shape in ticks: the snap of the view, or `None`
    /// without snap.
    pub cycle: Option<f64>,
    /// Gives the low and the high value of a shape in a time range.
    pub shape_values: &'a dyn Fn((f64, f64)) -> Option<(f32, f32)>,
}

impl LaneEdit<'_> {
    /// Give the time and the value as one text, for example "3.2.000 · -6.0 dB".
    fn label(&self, tick: f64, value: f32) -> String {
        let time = MusicalPosition::from_ticks(tick.max(0.0), self.signature);
        format!("{time} · {}", self.scale.format(value))
    }
}

/// Give the value texts of the scale: top, middle and bottom.
pub fn scale_texts(scale: ValueScale) -> [String; 3] {
    [1.0, 0.5, 0.0].map(|position| scale.format(scale.value_at(position)))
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

/// Give the points of the lane as they show during a drag: (tick, value, curve), sorted.
fn shown_points(lane: &LaneEdit<'_>, drag: Option<&LaneDrag>) -> Vec<(f64, f32, f32)> {
    let mut points: Vec<(f64, f32, f32)> = lane
        .points
        .iter()
        .map(|p| (p.tick, p.value, p.curve))
        .collect();
    match drag {
        Some(LaneDrag::Points { indexes, from, to }) => {
            let (ticks, value) = (to.0 - from.0, to.1 - from.1);
            for &index in indexes {
                if let Some(point) = points.get_mut(index) {
                    point.0 = (point.0 + ticks).max(0.0);
                    point.1 = lane.scale.clamp(point.1 + value);
                }
            }
        }
        Some(LaneDrag::Curve { index, curve }) => {
            if let Some(point) = points.get_mut(*index) {
                point.2 = *curve;
            }
        }
        Some(LaneDrag::Draw { points: drawn }) => {
            let ticks = || drawn.iter().map(|p| p.0);
            let low = ticks().fold(f64::INFINITY, f64::min);
            let high = ticks().fold(f64::NEG_INFINITY, f64::max);
            points.retain(|p| p.0 < low || p.0 > high);
            points.extend(drawn.iter().map(|&(t, v)| (t, v, 0.0)));
        }
        Some(LaneDrag::Band { .. }) | None => {}
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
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
    state: &mut LaneState,
    actions: &mut Vec<Action>,
) {
    let area = rect.intersect(visible);
    if !area.is_positive() {
        return;
    }
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, ui.visuals().faint_bg_color);
    let (owner, target, scale) = (lane.owner, lane.target, lane.scale);
    let drag = match &state.drag {
        Some((o, t, drag)) if *o == owner && *t == target => Some(drag.clone()),
        _ => None,
    };
    let points = shown_points(lane, drag.as_ref());

    let color = if lane.overridden {
        Color32::GRAY
    } else {
        lane.color
    };
    let to_screen = |tick: f64, value: f32| Pos2::new(axis.x_of(tick), y_of(rect, scale, value));
    if let (Some(first), Some(last)) = (points.first(), points.last()) {
        let mut line = vec![Pos2::new(area.left(), to_screen(first.0, first.1).y)];
        for pair in points.windows(2) {
            let ((t0, v0, curve), (t1, v1, _)) = (pair[0], pair[1]);
            line.push(to_screen(t0, v0));
            if scale.holds() {
                line.push(Pos2::new(axis.x_of(t1), to_screen(t0, v0).y));
            } else if curve != 0.0 {
                for part in 1..CURVE_PARTS {
                    let x = part as f32 / CURVE_PARTS as f32;
                    let tick = t0 + (t1 - t0) * f64::from(x);
                    line.push(to_screen(tick, v0 + (v1 - v0) * shape(x, curve)));
                }
            }
        }
        line.push(to_screen(last.0, last.1));
        line.push(Pos2::new(area.right(), to_screen(last.0, last.1).y));
        painter.add(egui::Shape::line(line, Stroke::new(1.5, color)));
    }
    if points.is_empty()
        && let Some(base) = lane.base
    {
        let y = y_of(rect, scale, base);
        painter.add(egui::Shape::dashed_line(
            &[Pos2::new(area.left(), y), Pos2::new(area.right(), y)],
            Stroke::new(1.0, Color32::GRAY),
            6.0,
            4.0,
        ));
    }
    if points.len() < 2 && drag.is_none() {
        let y = points.first().map(|p| p.1).or(lane.base);
        let line = y.map_or(rect.bottom(), |value| y_of(rect, scale, value));
        start_help(ui, &painter, area, line, state.draw);
    }
    // The value labels show while the pointer is on the lane: the scale then goes away.
    let pointer = ui.ctx().pointer_hover_pos().filter(|p| area.contains(*p));
    if pointer.is_none() && drag.is_none() {
        draw_scale(&painter, area, rect, scale, ui.visuals().weak_text_color());
    }
    if drag.is_none()
        && let Some(pointer) = pointer
    {
        let tick = axis.tick_of(pointer.x);
        let near_point = points
            .iter()
            .any(|p| to_screen(p.0, p.1).distance(pointer) <= POINT_RADIUS * 2.0);
        let on_line = shown_value(&points, tick, scale.holds())
            .map(|value| (value, y_of(rect, scale, value)))
            .filter(|(_, y)| (y - pointer.y).abs() <= LINE_HIT);
        if !near_point && let Some((value, y)) = on_line {
            value_label(
                &painter,
                area,
                Pos2::new(pointer.x, y),
                &lane.label(tick, value),
            );
        }
    }
    if let Some(LaneDrag::Draw { points: drawn }) = &drag
        && let Some(&(tick, value)) = drawn.last()
    {
        value_label(
            &painter,
            area,
            to_screen(tick, value),
            &lane.label(tick, value),
        );
    }
    if let Some(LaneDrag::Band { from, to }) = &drag {
        let band = Rect::from_x_y_ranges(
            axis.x_of(from.min(*to))..=axis.x_of(from.max(*to)),
            area.y_range(),
        );
        painter.rect_filled(band, 0.0, color.gamma_multiply(0.2));
    }

    if let Some((from, to)) = state.range_of(owner, target) {
        let band = Rect::from_x_y_ranges(axis.x_of(from)..=axis.x_of(to), area.y_range());
        let selection = ui.visuals().selection;
        painter.rect_filled(band, 0.0, selection.bg_fill.gamma_multiply(0.3));
        painter.rect_stroke(band, 0.0, selection.stroke, StrokeKind::Inside);
    }

    lane_background(ui, area, rect, axis, lane, snap, state, actions);

    let selected = state.selected(owner, target).to_vec();
    for (index, point) in lane.points.iter().enumerate() {
        lane_point(
            ui,
            area,
            rect,
            axis,
            lane,
            snap,
            state,
            (index, point),
            &selected,
            actions,
            &painter,
            color,
        );
    }
}

/// Give the value of shown points at `tick`, or `None` without points.
fn shown_value(points: &[(f64, f32, f32)], tick: f64, hold: bool) -> Option<f32> {
    let envelope = Envelope::new(
        points
            .iter()
            .map(|&(tick, value, curve)| AutomationPoint { tick, value, curve })
            .collect(),
    );
    envelope.value_at(tick, hold)
}

/// Tell in the middle of a lane without a curve how to add points. The text
/// stands on the free side of the line at the height `line`.
fn start_help(ui: &Ui, painter: &egui::Painter, area: Rect, line: f32, draw: bool) {
    let text = if draw {
        "Drag to draw points."
    } else {
        "Double-click to add a point. Drag a point to move it."
    };
    let font = super::label_font(ui.style());
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        font,
        ui.visuals().widgets.inactive.text_color(),
    );
    // Both ends of the lane keep room for the value scale.
    if galley.size().x + 100.0 > area.width() {
        return;
    }
    let half = galley.size().y / 2.0 + 1.0;
    let center = area.center().y;
    let y = if (line - center).abs() > half {
        center
    } else if line > center {
        line - half - 1.0
    } else {
        line + half + 1.0
    };
    let place = Rect::from_center_size(Pos2::new(area.center().x, y), galley.size());
    if area.contains_rect(place) {
        painter.galley(place.min, galley, Color32::PLACEHOLDER);
    }
}

/// Draw the values of the top, the middle and the bottom of the lane at its left edge.
fn draw_scale(painter: &egui::Painter, area: Rect, rect: Rect, scale: ValueScale, color: Color32) {
    if rect.height() < 3.0 * (LABEL_SIZE + 2.0) {
        return;
    }
    let font = FontId::proportional(LABEL_SIZE);
    let [top, middle, bottom] = scale_texts(scale);
    let x = area.left() + 3.0;
    painter.text(
        Pos2::new(x, rect.top() + 1.0),
        Align2::LEFT_TOP,
        top,
        font.clone(),
        color,
    );
    painter.text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        middle,
        font.clone(),
        color,
    );
    painter.text(
        Pos2::new(x, rect.bottom() - 1.0),
        Align2::LEFT_BOTTOM,
        bottom,
        font,
        color,
    );
}

/// Draw a value label with a background next to `at`, inside `area`.
fn value_label(painter: &egui::Painter, area: Rect, at: Pos2, text: &str) {
    let font = FontId::proportional(LABEL_SIZE + 1.0);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let size = galley.size() + Vec2::new(8.0, 4.0);
    // Right of the place and above it. Near the right or the top edge, on the other side.
    let mut min = at + Vec2::new(8.0, -size.y - 4.0);
    if min.x + size.x > area.right() {
        min.x = at.x - 8.0 - size.x;
    }
    if min.y < area.top() {
        min.y = at.y + 4.0;
    }
    let mut frame = Rect::from_min_size(min, size);
    frame = frame.translate(Vec2::new(
        (area.left() - frame.left()).max(0.0),
        (area.bottom() - frame.bottom()).min(0.0),
    ));
    painter.rect_filled(frame, 3.0, Color32::from_black_alpha(200));
    painter.galley(frame.min + Vec2::new(4.0, 2.0), galley, Color32::WHITE);
}

/// Add `to` to a drawn stroke. The points of an older way between the last point and `to`
/// go away: a stroke back over the same place replaces them.
fn draw_to(points: &mut Vec<(f64, f32)>, to: (f64, f32)) {
    let last = points.last().map_or(to.0, |p| p.0);
    let (low, high) = (last.min(to.0), last.max(to.0));
    points.retain(|p| p.0 != to.0 && (p.0 <= low || p.0 >= high));
    points.push(to);
}

/// Handle the input on the lane background: add, band select, bend and draw.
#[expect(
    clippy::too_many_arguments,
    reason = "the lane, its place on the screen and the view state"
)]
fn lane_background(
    ui: &mut Ui,
    area: Rect,
    rect: Rect,
    axis: &TimeAxis,
    lane: &LaneEdit<'_>,
    snap: &dyn Fn(f64) -> f64,
    state: &mut LaneState,
    actions: &mut Vec<Action>,
) {
    let (owner, target, scale) = (lane.owner, lane.target, lane.scale);
    let background = ui.interact(
        area,
        Id::unique(("lane", owner, target)),
        Sense::click_and_drag(),
    );
    let modifiers = ui.input(|i| i.modifiers);
    let pointer = background.interact_pointer_pos();
    // The tick of a drag past an edge is the tick of the edge.
    let drag_tick = |pointer: Pos2| axis.tick_of(area.x_range().clamp(pointer.x));
    if background.double_clicked()
        && let Some(pointer) = pointer
    {
        actions.push(Action::Automation(AutomationAction::AddPoint(
            owner,
            target,
            snap(axis.tick_of(pointer.x)),
            value_at_y(rect, scale, pointer.y),
        )));
    }
    if background.clicked() && !modifiers.ctrl {
        state.clear();
    }
    background.context_menu(|ui| lane_menu(ui, lane, state, actions));
    if background.drag_started()
        && let Some(pointer) = pointer
    {
        let tick = axis.tick_of(pointer.x);
        let segment = lane
            .points
            .partition_point(|p| p.tick <= tick)
            .checked_sub(1);
        let drag = if state.draw {
            Some(LaneDrag::Draw {
                points: vec![(snap(tick).max(0.0), value_at_y(rect, scale, pointer.y))],
            })
        } else if modifiers.alt
            && !scale.holds()
            && let Some(index) = segment.filter(|i| i + 1 < lane.points.len())
        {
            Some(LaneDrag::Curve {
                index,
                curve: lane.points[index].curve,
            })
        } else if modifiers.shift {
            // The pointer moves some points before a drag starts.
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(pointer);
            Some(LaneDrag::Band {
                from: axis.tick_of(origin.x),
                to: tick,
            })
        } else {
            None
        };
        state.drag = drag.map(|d| (owner, target, d));
    }
    if background.dragged()
        && let Some(pointer) = pointer
        && let Some((_, _, drag)) = state
            .drag
            .as_mut()
            .filter(|(o, t, _)| *o == owner && *t == target)
    {
        match drag {
            LaneDrag::Draw { points } => {
                let tick = snap(drag_tick(pointer)).max(0.0);
                let value = value_at_y(rect, scale, pointer.y);
                draw_to(points, (tick, value));
            }
            LaneDrag::Curve { index, curve } => {
                // Up bends to a fast start for a rising segment.
                let rising = lane
                    .points
                    .get(*index + 1)
                    .is_some_and(|next| next.value >= lane.points[*index].value);
                let sign = if rising { 1.0 } else { -1.0 };
                *curve = (*curve + background.drag_delta().y * CURVE_PER_POINT * sign)
                    .clamp(-MAX_CURVE, MAX_CURVE);
            }
            LaneDrag::Band { to, .. } => *to = drag_tick(pointer),
            LaneDrag::Points { .. } => {}
        }
    }
    if background.drag_stopped()
        && let Some((_, _, drag)) = state.drag.take_if(|(o, t, _)| *o == owner && *t == target)
    {
        match drag {
            LaneDrag::Draw { points } => {
                actions.push(AutomationAction::Draw(owner, target, points).into());
            }
            LaneDrag::Curve { index, curve } => {
                actions.push(AutomationAction::SetCurve(owner, target, index, curve).into());
            }
            LaneDrag::Band { from, to } => {
                let (low, high) = (from.min(to), from.max(to));
                let (start, end) = (snap(low).max(0.0), snap(high).max(0.0));
                state.range = (end > start).then_some((owner, target, (start, end)));
                // The points on the edges of the shown range are in the selection too.
                let (low, high) = (low.min(start), high.max(end));
                let indexes = lane
                    .points
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| (low..=high).contains(&p.tick))
                    .map(|(i, _)| i)
                    .collect();
                state.selection = Some((owner, target, indexes));
            }
            LaneDrag::Points { .. } => {}
        }
    }
    let help = if state.draw {
        "Draw mode: drag to draw points on the grid."
    } else {
        "Double-click to add a point. Drag a point to move it. Ctrl+click selects points, \
         Shift+drag selects a range (right-click: ramps and shapes), Alt+drag on a segment bends it."
    };
    background.hint(if lane.overridden {
        format!("Off: a manual change overrides this lane. {help}")
    } else {
        help.to_owned()
    });
}

/// The factors of the menu for the values of the selected points.
const SCALE_FACTORS: [(&str, f32); 6] = [
    ("25 %", 0.25),
    ("50 %", 0.5),
    ("75 %", 0.75),
    ("125 %", 1.25),
    ("150 %", 1.5),
    ("200 %", 2.0),
];

/// The factors of the menu for the time of the selected points.
const TIME_FACTORS: [(&str, f64); 5] = [
    ("× 0.5", 0.5),
    ("× 0.667", 2.0 / 3.0),
    ("× 0.75", 0.75),
    ("× 1.5", 1.5),
    ("× 2", 2.0),
];

/// The context menu of a lane: the ramps, the shapes, the scale and the stretch.
fn lane_menu(ui: &mut Ui, lane: &LaneEdit<'_>, state: &mut LaneState, actions: &mut Vec<Action>) {
    let (owner, target) = (lane.owner, lane.target);
    let range = state.range_of(owner, target);
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    for (shape, hint) in [
        (
            AutomationShape::RampUp,
            "Fade in: one line from the low to the high value over the selected range",
        ),
        (
            AutomationShape::RampDown,
            "Fade out: one line from the high to the low value over the selected range",
        ),
    ] {
        let item = ui.add_enabled(range.is_some(), egui::Button::new(shape.name()));
        if item.clicked()
            && let Some(range) = range
        {
            // The indexes of the points change. The range stays for the next shape.
            state.selection = None;
            let edit = ShapeEdit {
                shape,
                range,
                cycle: quarter,
                values: None,
            };
            actions.push(AutomationAction::WriteShape(owner, target, edit).into());
            ui.close();
        }
        item.hint(hint).why(format!(
            "{}: select a range first (Shift+drag on the lane)",
            shape.name()
        ));
    }
    ui.add_enabled_ui(range.is_some(), |ui| {
        ui.menu_button("Shape", |ui| {
            let Some(range) = range else {
                return;
            };
            if let Some((low, high)) = (lane.shape_values)(range) {
                let (low, high) = (lane.scale.format(low), lane.scale.format(high));
                ui.label(format!("{low} to {high}"))
                    .hint("The values of the shape: the lowest and the highest value of the range");
            }
            for shape in AutomationShape::ALL.into_iter().filter(|s| s.repeats()) {
                let cycle = lane.cycle.unwrap_or(quarter);
                let hint = format!(
                    "One cycle is one step of the Snap: {} beats",
                    ((cycle / quarter) * 1_000.0).round() / 1_000.0
                );
                if ui.button(shape.name()).hint(hint).clicked() {
                    // The indexes of the points change. The range stays for the next shape.
                    state.selection = None;
                    let edit = ShapeEdit {
                        shape,
                        range,
                        cycle,
                        values: None,
                    };
                    actions.push(AutomationAction::WriteShape(owner, target, edit).into());
                    ui.close();
                }
            }
        });
    })
    .response
    .why("Shape: select a range first (Shift+drag on the lane)");
    points_menu(ui, lane, state, actions);
}

/// The menu parts that change the selected points, or the points inside the
/// range if no point is selected.
fn points_menu(ui: &mut Ui, lane: &LaneEdit<'_>, state: &mut LaneState, actions: &mut Vec<Action>) {
    let (owner, target) = (lane.owner, lane.target);
    let mut indexes = state.selected(owner, target).to_vec();
    if indexes.is_empty()
        && let Some((start, end)) = state.range_of(owner, target)
    {
        // The points on the edges keep the values outside the range.
        indexes = (0..lane.points.len())
            .filter(|&i| lane.points[i].tick > start && lane.points[i].tick < end)
            .collect();
    }
    let why = "Select two or more points first (Shift+drag on the lane, or Ctrl+click)";
    let enabled = indexes.len() > 1;
    ui.add_enabled_ui(enabled, |ui| {
        // A click on "From" keeps the menu open.
        let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let menu = SubMenuButton::new("Scale the values").config(stays);
        menu.ui(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("From");
                for (from, name) in [
                    (ScaleFrom::Top, "Top"),
                    (ScaleFrom::Middle, "Middle"),
                    (ScaleFrom::Bottom, "Bottom"),
                ] {
                    ui.selectable_value(&mut state.scale_from, from, name)
                        .hint("The value that stays the same");
                }
            });
            for (text, factor) in SCALE_FACTORS {
                if ui.button(text).clicked() {
                    let from = state.scale_from;
                    let indexes = indexes.clone();
                    actions.push(Action::Automation(AutomationAction::ScalePoints(
                        owner, target, indexes, factor, from,
                    )));
                    ui.close();
                }
            }
        });
    })
    .response
    .why(why);
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Stretch the points", |ui| {
            for (text, factor) in TIME_FACTORS {
                if ui
                    .button(text)
                    .hint("The first point stays. The points replace the points that they cover.")
                    .clicked()
                {
                    // The indexes and the range do not fit the new points.
                    state.clear();
                    let indexes = indexes.clone();
                    actions.push(Action::Automation(AutomationAction::StretchPoints(
                        owner, target, indexes, factor,
                    )));
                    ui.close();
                }
            }
        });
    })
    .response
    .why(why);
}

/// Show one point and handle its input: move, select, remove and curve menu.
#[expect(
    clippy::too_many_arguments,
    reason = "the lane, its place on the screen and the view state"
)]
fn lane_point(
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
    fn a_stroke_back_replaces_its_points() {
        let mut points = vec![(4.0, 0.1)];
        for tick in [5.0, 6.0, 7.0] {
            draw_to(&mut points, (tick, 0.2));
        }
        draw_to(&mut points, (7.0, 0.3));
        assert_eq!(points, [(4.0, 0.1), (5.0, 0.2), (6.0, 0.2), (7.0, 0.3)]);
        draw_to(&mut points, (5.0, 0.4));
        assert_eq!(points, [(4.0, 0.1), (7.0, 0.3), (5.0, 0.4)]);
        draw_to(&mut points, (2.0, 0.5));
        assert_eq!(points, [(7.0, 0.3), (5.0, 0.4), (2.0, 0.5)]);
    }

    #[test]
    fn the_line_of_a_stroke_hides_all_points_of_its_range() {
        // The stroke went right to 8 and then left to 2: its first and last point are not
        // the ends of its range.
        let old = [1.0, 3.5, 7.5, 9.0].map(|tick| AutomationPoint::new(tick, 0.9));
        let lane = LaneEdit {
            owner: AutomationOwner::Master,
            target: AutomationTarget::Volume,
            points: &old,
            scale: ValueScale::Pan,
            overridden: false,
            color: Color32::WHITE,
            base: None,
            signature: TimeSignature::default(),
            cycle: None,
            shape_values: &|_| None,
        };
        let points = vec![(4.0, 0.1), (8.0, 0.2), (2.0, 0.3)];
        let shown = shown_points(&lane, Some(&LaneDrag::Draw { points }));
        let ticks: Vec<f64> = shown.iter().map(|p| p.0).collect();
        assert_eq!(ticks, [1.0, 2.0, 4.0, 8.0, 9.0]);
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
