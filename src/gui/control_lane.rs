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

use eframe::egui::{Align2, Color32, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, Vec2};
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

/// Show the lane of `kind` for a MIDI clip. `snap` gives a tick on the grid,
/// `step` is the grid step of the draw (`None`: a thirty-second note).
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub fn show(
    ui: &mut Ui,
    rect: Rect,
    axis: &TimeAxis,
    midi: &MidiClip,
    kind: ControlKind,
    snap: &dyn Fn(f64) -> f64,
    step: Option<f64>,
    drag: &mut Option<ControlDrag>,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect.expand2(Vec2::new(LABEL_WIDTH, 0.0)));
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    painter.text(
        Pos2::new(rect.left() - LABEL_WIDTH + 4.0, rect.top() + 2.0),
        Align2::LEFT_TOP,
        kind.name(),
        super::label_font(ui.style()),
        ui.visuals().text_color(),
    );
    let clip_points: Vec<ControlPoint> = midi
        .controls()
        .iter()
        .filter(|c| c.kind == kind)
        .copied()
        .collect();
    let points = drag.as_ref().map_or(&clip_points, |d| &d.points);
    let y_of = |value: u16| rect.bottom() - rect.height() * kind.normalized(value);
    let value_at = |y: f32| kind.from_normalized((rect.bottom() - y) / rect.height());
    let last_tick = (midi.length() - 1.0).max(0.0);
    let tick_at = |x: f32| snap(axis.tick_of(x)).clamp(0.0, last_tick);
    let draw_step = step.unwrap_or(f64::from(TICKS_PER_QUARTER) / 8.0);
    // The start of the grid step under the pointer.
    let step_at = |x: f32| {
        let tick = axis.tick_of(x).clamp(0.0, last_tick);
        (tick / draw_step).floor() * draw_step
    };

    // The step line: the rest value until the first point, then each value until the next point.
    let mut x = rect.left();
    let mut y = y_of(kind.rest());
    let stroke = Stroke::new(1.5, COLOR);
    for point in points {
        let px = axis.x_of(point.tick);
        painter.line_segment([Pos2::new(x, y), Pos2::new(px, y)], stroke);
        let py = y_of(point.value);
        painter.line_segment([Pos2::new(px, y), Pos2::new(px, py)], stroke);
        painter.circle_filled(Pos2::new(px, py), 3.0, COLOR);
        (x, y) = (px, py);
    }
    let end = axis.x_of(midi.length()).min(rect.right());
    painter.line_segment([Pos2::new(x, y), Pos2::new(end.max(x), y)], stroke);

    let response = ui.interact(
        rect,
        Id::unique(("control lane", clip)),
        Sense::click_and_drag(),
    );
    let hit = |pointer: Pos2| {
        points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    i,
                    Pos2::new(axis.x_of(p.tick), y_of(p.value)).distance(pointer),
                )
            })
            .filter(|(_, distance)| *distance < HIT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let apply = |points: Vec<ControlPoint>, label: &str, actions: &mut Vec<Action>| {
        let mut all: Vec<ControlPoint> = midi
            .controls()
            .iter()
            .filter(|c| c.kind != kind)
            .copied()
            .collect();
        all.extend(points);
        actions.push(MidiClipAction::SetControls(clip, all, label.into()).into());
    };

    if let Some(pointer) = response.hover_pos() {
        let text = match hit(pointer) {
            Some(index) => value_text(kind, points[index].value),
            None => value_text(kind, value_at(pointer.y)),
        };
        response.clone().hint_with(|| {
            format!(
                "{text}. Double-click: add or remove a value. Drag: move a value or draw values. \
             Shift+drag: draw a ramp."
            )
        });
    }
    if (response.double_clicked() || response.secondary_clicked())
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let mut new = clip_points.clone();
        match hit(pointer) {
            Some(index) => {
                new.remove(index);
                apply(new, "Remove controller value", actions);
            }
            None if response.double_clicked() => {
                let point = ControlPoint {
                    tick: tick_at(pointer.x),
                    kind,
                    value: value_at(pointer.y),
                };
                new.retain(|p| p.tick != point.tick);
                new.push(point);
                apply(new, "Add controller value", actions);
            }
            None => {}
        }
    }
    if response.drag_started()
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos())
    {
        let ramp = ui.input(|i| i.modifiers.shift);
        let tick = if ramp {
            tick_at(pointer.x)
        } else {
            step_at(pointer.x)
        };
        *drag = Some(ControlDrag {
            points: clip_points.clone(),
            moving: hit(pointer),
            from: (tick, value_at(pointer.y)),
            ramp,
        });
    }
    if drag.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        *drag = None;
    }
    if response.dragged()
        && let (Some(state), Some(pointer)) = (drag.as_mut(), response.interact_pointer_pos())
    {
        // A drag past an edge acts on what the edge shows.
        let pointer = in_view(rect, pointer);
        let value = value_at(pointer.y);
        match state.moving {
            Some(index) => {
                if let Some(point) = state.points.get_mut(index) {
                    point.tick = tick_at(pointer.x);
                    point.value = value;
                }
            }
            None if state.ramp => {
                let to = (tick_at(pointer.x), value);
                state.points = ramp_over(&clip_points, kind, state.from, to);
            }
            None => {
                // From the last drawn value, so a quick move leaves no gap.
                let to = (step_at(pointer.x), value);
                state.points = line_over(&state.points, kind, draw_step, state.from, to);
                state.from = to;
            }
        }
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
        apply(points, label, actions);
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
