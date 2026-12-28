//! The controller lane of the piano roll: the values of one controller of a MIDI clip.
//!
//! A value holds until the next value (a step line). Mouse actions:
//!
//! - A double-click on an empty place adds a value. A double-click or a
//!   right-click on a point removes it.
//! - A drag on a point moves it in time and value.
//! - A drag on an empty place draws values on the grid.
//! - Shift and a drag on an empty place draw a ramp: a straight line of values
//!   from the press point to the pointer, one value each sixty-fourth note.
//! - Escape cancels a drag.
//!
//! The edits apply when the mouse button is released. Each edit is one undo step.

use eframe::egui::{
    Align2, Color32, Id, Key, Modifiers, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2,
};
use sounder_core::midi::{BEND_CENTER, ControlKind, ControlPoint};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::MidiClip;

use super::actions::{Action, MidiClipAction};
use super::edge_scroll::in_view;
use super::envelope::TimeAxis;
use crate::controller::ClipRef;
use crate::gui::info::Hint;

/// The distance in points at which the pointer hits a point.
const HIT: f32 = 6.0;

/// The width of the label column left of the lane in points.
const LABEL_WIDTH: f32 = 46.0;

/// The color of the values.
const COLOR: Color32 = Color32::from_rgb(140, 220, 140);

/// A drag in the lane that is in progress.
#[derive(Debug, Clone, PartialEq)]
pub struct ControlDrag {
    /// The values of the lane during the drag.
    points: Vec<ControlPoint>,
    /// The index in `points` of the point that moves, or `None` for a draw.
    moving: Option<usize>,
    /// The tick and the value where the next line of the draw starts: the press of a ramp,
    /// or the last drawn value.
    from: (f64, u16),
    /// Tells if the draw is a ramp (Shift at the press).
    ramp: bool,
}

/// The distance in ticks between the values of a ramp: a sixty-fourth note.
const RAMP_STEP: f64 = TICKS_PER_QUARTER as f64 / 16.0;

/// Give the value text of a kind for people: the pitch bend from -8192 to 8191.
fn value_text(kind: ControlKind, value: u16) -> String {
    match kind {
        ControlKind::PitchBend => format!("{:+}", i32::from(value) - i32::from(BEND_CENTER)),
        _ => value.to_string(),
    }
}

/// Give the points of the lane with a line from (`start`, `from`) to (`tick`,
/// `to`): one value each `step` ticks, the points in the range go away.
fn line_over(
    points: &[ControlPoint],
    kind: ControlKind,
    step: f64,
    (start, from): (f64, u16),
    (tick, to): (f64, u16),
) -> Vec<ControlPoint> {
    let (low, high) = if start <= tick {
        (start, tick)
    } else {
        (tick, start)
    };
    let mut result: Vec<ControlPoint> = points
        .iter()
        .filter(|p| p.tick < low - 1e-6 || p.tick > high + 1e-6)
        .copied()
        .collect();
    let steps = ((high - low) / step).round() as usize;
    for n in 0..=steps {
        // The end is always the new value, also for a line of one value.
        let (n, steps) = if n == steps { (1, 1) } else { (n, steps) };
        // The product first: a place on the grid stays an exact number.
        let part = |way: f64| way * n as f64 / steps as f64;
        let at = start + part(tick - start);
        let value = f64::from(from) + part(f64::from(to) - f64::from(from));
        result.push(ControlPoint {
            tick: at,
            kind,
            value: value.round() as u16,
        });
    }
    result.sort_by(|a, b| a.tick.total_cmp(&b.tick));
    result
}

/// Give the points of the lane with a ramp (see [`line_over`]): a value that repeats the
/// value before it goes away.
fn ramp_over(
    points: &[ControlPoint],
    kind: ControlKind,
    from: (f64, u16),
    to: (f64, u16),
) -> Vec<ControlPoint> {
    let mut result = line_over(points, kind, RAMP_STEP, from, to);
    result.dedup_by(|a, b| a.value == b.value && a.tick > b.tick);
    result
}

/// The controller lane of a MIDI clip in one frame.
pub struct ControlLane<'a> {
    /// The place of the lane.
    pub rect: Rect,
    /// The time axis of the notes.
    pub axis: &'a TimeAxis,
    /// The clip.
    pub clip: ClipRef,
    /// The content of the clip.
    pub midi: &'a MidiClip,
    /// The controller that the lane shows.
    pub kind: ControlKind,
    /// Gives a tick on the grid.
    pub snap: &'a dyn Fn(f64) -> f64,
    /// The grid step of the draw in ticks (`None`: a thirty-second note).
    pub step: Option<f64>,
}

impl ControlLane<'_> {
    /// Show the lane and take its clicks and drags.
    pub fn show(&self, ui: &mut Ui, drag: &mut Option<ControlDrag>, actions: &mut Vec<Action>) {
        let clip_points: Vec<ControlPoint> = self
            .midi
            .controls()
            .iter()
            .filter(|c| c.kind == self.kind)
            .copied()
            .collect();
        // The points on the screen: a drag of the last frame shows its own.
        let shown = drag
            .as_ref()
            .map_or_else(|| clip_points.clone(), |d| d.points.clone());
        self.paint(ui, &shown);
        let response = ui.interact(
            self.rect,
            Id::unique(("control lane", self.clip)),
            Sense::click_and_drag(),
        );
        self.hint(&response, &shown);
        self.click(&response, &clip_points, &shown, actions);
        if response.drag_started()
            && let Some(pointer) = ui
                .input(|i| i.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
        {
            let ramp = ui.input(|i| i.modifiers.shift);
            *drag = Some(self.start_drag(&clip_points, &shown, pointer, ramp));
        }
        if drag.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            *drag = None;
        }
        if response.dragged()
            && let (Some(state), Some(pointer)) = (drag.as_mut(), response.interact_pointer_pos())
        {
            self.move_drag(state, &clip_points, pointer);
        }
        if response.drag_stopped()
            && let Some(state) = drag.take()
        {
            let label = if state.moving.is_some() {
                "Move controller value"
            } else {
                "Draw controller values"
            };
            let mut points = state.points;
            points.sort_by(|a, b| a.tick.total_cmp(&b.tick));
            self.apply(points, label, actions);
        }
    }

    /// Give the place of `value` from the top of the window.
    fn y_of(&self, value: u16) -> f32 {
        self.rect.bottom() - self.rect.height() * self.kind.normalized(value)
    }

    /// Give the value at `y`.
    fn value_at(&self, y: f32) -> u16 {
        self.kind
            .from_normalized((self.rect.bottom() - y) / self.rect.height())
    }

    /// Give the last tick that can have a value.
    fn last_tick(&self) -> f64 {
        (self.midi.length() - 1.0).max(0.0)
    }

    /// Give the tick on the grid at `x`.
    fn tick_at(&self, x: f32) -> f64 {
        (self.snap)(self.axis.tick_of(x)).clamp(0.0, self.last_tick())
    }

    /// Give the grid step of the draw in ticks.
    fn draw_step(&self) -> f64 {
        self.step.unwrap_or(f64::from(TICKS_PER_QUARTER) / 8.0)
    }

    /// Give the start of the grid step at `x`.
    fn step_at(&self, x: f32) -> f64 {
        let tick = self.axis.tick_of(x).clamp(0.0, self.last_tick());
        (tick / self.draw_step()).floor() * self.draw_step()
    }

    /// Give the index of the point of `points` under `pointer`.
    fn hit(&self, points: &[ControlPoint], pointer: Pos2) -> Option<usize> {
        points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let place = Pos2::new(self.axis.x_of(p.tick), self.y_of(p.value));
                (i, place.distance(pointer))
            })
            .filter(|(_, distance)| *distance < HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// Put `points` into the clip in place of the values of this controller.
    fn apply(&self, points: Vec<ControlPoint>, label: &str, actions: &mut Vec<Action>) {
        let mut all: Vec<ControlPoint> = self
            .midi
            .controls()
            .iter()
            .filter(|c| c.kind != self.kind)
            .copied()
            .collect();
        all.extend(points);
        actions.push(MidiClipAction::SetControls(self.clip, all, label.into()).into());
    }

    /// Paint the name of the controller and the step line: the rest value until the first
    /// point, then each value until the next point.
    fn paint(&self, ui: &Ui, points: &[ControlPoint]) {
        let (rect, axis) = (self.rect, self.axis);
        let painter = ui.painter_at(rect.expand2(Vec2::new(LABEL_WIDTH, 0.0)));
        painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
        painter.text(
            Pos2::new(rect.left() - LABEL_WIDTH + 4.0, rect.top() + 2.0),
            Align2::LEFT_TOP,
            self.kind.name(),
            super::label_font(ui.style()),
            ui.visuals().text_color(),
        );
        let mut x = rect.left();
        let mut y = self.y_of(self.kind.rest());
        let stroke = Stroke::new(1.5, COLOR);
        for point in points {
            let px = axis.x_of(point.tick);
            painter.line_segment([Pos2::new(x, y), Pos2::new(px, y)], stroke);
            let py = self.y_of(point.value);
            painter.line_segment([Pos2::new(px, y), Pos2::new(px, py)], stroke);
            painter.circle_filled(Pos2::new(px, py), 3.0, COLOR);
            (x, y) = (px, py);
        }
        let end = axis.x_of(self.midi.length()).min(rect.right());
        painter.line_segment([Pos2::new(x, y), Pos2::new(end.max(x), y)], stroke);
    }

    /// Show the value under the pointer and the mouse actions.
    fn hint(&self, response: &Response, points: &[ControlPoint]) {
        let Some(pointer) = response.hover_pos() else {
            return;
        };
        let value = match self.hit(points, pointer) {
            Some(index) => points[index].value,
            None => self.value_at(pointer.y),
        };
        let text = value_text(self.kind, value);
        response.clone().hint_with(|| {
            format!(
                "{text}. Double-click: add or remove a value. Drag: move a value or draw values. \
             Shift+drag: draw a ramp."
            )
        });
    }

    /// Add a value with a double-click, or remove the value under the pointer. `shown` are
    /// the points on the screen.
    fn click(
        &self,
        response: &Response,
        clip_points: &[ControlPoint],
        shown: &[ControlPoint],
        actions: &mut Vec<Action>,
    ) {
        if !response.double_clicked() && !response.secondary_clicked() {
            return;
        }
        let Some(pointer) = response.interact_pointer_pos() else {
            return;
        };
        let mut new = clip_points.to_vec();
        match self.hit(shown, pointer) {
            Some(index) => {
                new.remove(index);
                self.apply(new, "Remove controller value", actions);
            }
            None if response.double_clicked() => {
                let point = ControlPoint {
                    tick: self.tick_at(pointer.x),
                    kind: self.kind,
                    value: self.value_at(pointer.y),
                };
                new.retain(|p| p.tick != point.tick);
                new.push(point);
                self.apply(new, "Add controller value", actions);
            }
            None => {}
        }
    }

    /// Give a new drag from the press at `pointer`.
    fn start_drag(
        &self,
        clip_points: &[ControlPoint],
        shown: &[ControlPoint],
        pointer: Pos2,
        ramp: bool,
    ) -> ControlDrag {
        let tick = if ramp {
            self.tick_at(pointer.x)
        } else {
            self.step_at(pointer.x)
        };
        ControlDrag {
            points: clip_points.to_vec(),
            moving: self.hit(shown, pointer),
            from: (tick, self.value_at(pointer.y)),
            ramp,
        }
    }

    /// Move the drag to `pointer`: the point, the end of the ramp or the draw.
    fn move_drag(&self, state: &mut ControlDrag, clip_points: &[ControlPoint], pointer: Pos2) {
        // A drag past an edge acts on what the edge shows.
        let pointer = in_view(self.rect, pointer);
        let value = self.value_at(pointer.y);
        match state.moving {
            Some(index) => {
                if let Some(point) = state.points.get_mut(index) {
                    point.tick = self.tick_at(pointer.x);
                    point.value = value;
                }
            }
            None if state.ramp => {
                let to = (self.tick_at(pointer.x), value);
                state.points = ramp_over(clip_points, self.kind, state.from, to);
            }
            None => {
                // From the last drawn value, so a quick move leaves no gap.
                let to = (self.step_at(pointer.x), value);
                state.points =
                    line_over(&state.points, self.kind, self.draw_step(), state.from, to);
                state.from = to;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(tick: f64, value: u16) -> ControlPoint {
        ControlPoint {
            tick,
            kind: ControlKind::Cc(1),
            value,
        }
    }

    #[test]
    fn a_line_replaces_the_points_of_the_range() {
        let points = [
            point(0.0, 1),
            point(100.0, 2),
            point(230.0, 3),
            point(400.0, 4),
        ];
        let line = |from, to| line_over(&points, ControlKind::Cc(1), 120.0, from, to);
        let result = line((120.0, 5), (240.0, 9));
        let drawn = [point(120.0, 5), point(240.0, 9)];
        assert_eq!(result, [&points[..2], &drawn, &points[3..]].concat());
        // A line to the left works the same way.
        assert_eq!(line((240.0, 9), (120.0, 5)), result);
        // A line of one value has the new value.
        let result = line((120.0, 5), (120.0, 9));
        assert_eq!(result[2], point(120.0, 9));
        assert_eq!(result.len(), 5);
    }

    #[test]
    fn ramp_draws_a_line_of_values() {
        let points = [point(0.0, 5), point(100.0, 9), point(2_000.0, 4)];
        let step = RAMP_STEP;
        let to = (step * 4.0, 100);
        let result = ramp_over(&points, ControlKind::Cc(1), (0.0, 0), to);
        let values: Vec<(f64, u16)> = result.iter().map(|p| (p.tick, p.value)).collect();
        assert_eq!(
            values,
            [
                (0.0, 0),
                (step, 25),
                (step * 2.0, 50),
                (step * 3.0, 75),
                (step * 4.0, 100),
                (2_000.0, 4)
            ]
        );
    }

    #[test]
    fn bend_values_show_with_a_sign() {
        assert_eq!(value_text(ControlKind::PitchBend, 0), "-8192");
        assert_eq!(value_text(ControlKind::PitchBend, 8_192), "+0");
        assert_eq!(value_text(ControlKind::Cc(1), 64), "64");
    }
}
