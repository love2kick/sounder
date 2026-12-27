//! The points of the drawn curves of a time shaper: the handles, the grid, the selected point, and
//! how a point comes and goes.

use eframe::egui::{CursorIcon, Id, Pos2, Rect, Response, Stroke, StrokeKind, Ui, pos2};
use sounder_dsp::effects::drawn_shape::LineKind;
use sounder_dsp::effects::time_shaper::{CurvePoint, MAX_POINTS, REPEATS, point_params};

use super::{Panel, Tab};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};

/// The steps of the grid from silence to the full level.
const LEVEL_STEPS: f32 = 8.0;

/// The names of the points for the accessibility tools, and the characters in the boxes.
const POINTS: [(&str, &str); MAX_POINTS] = [
    ("Point 1", "1"),
    ("Point 2", "2"),
    ("Point 3", "3"),
    ("Point 4", "4"),
    ("Point 5", "5"),
    ("Point 6", "6"),
    ("Point 7", "7"),
    ("Point 8", "8"),
    ("Point 9", "9"),
    ("Point 10", "10"),
    ("Point 11", "11"),
    ("Point 12", "12"),
    ("Point 13", "13"),
    ("Point 14", "14"),
    ("Point 15", "15"),
    ("Point 16", "16"),
];

/// The grid of the points: a state of the window, not a part of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Grid {
    Sixteenth,
    Eighth,
    Free,
}

impl Grid {
    pub(super) const ALL: [Self; 3] = [Self::Sixteenth, Self::Eighth, Self::Free];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Sixteenth => "Grid 1/16",
            Self::Eighth => "Grid 1/8",
            Self::Free => "Grid free",
        }
    }

    /// The length of a step in quarter notes, or 0.
    pub(super) fn beats(self) -> f64 {
        match self {
            Self::Sixteenth => 0.25,
            Self::Eighth => 0.5,
            Self::Free => 0.0,
        }
    }

    /// Bring a part of `length` quarter notes to the grid. The end counts as a line too.
    fn snap(self, part: f32, length: f64) -> f32 {
        let step = self.beats();
        if step == 0.0 {
            return part;
        }
        let beats = f64::from(part) * length;
        let line = (beats / step).round() * step;
        let nearest = if (length - beats).abs() < (line - beats).abs() {
            length
        } else {
            line
        };
        (nearest / length).clamp(0.0, 1.0) as f32
    }
}

impl Panel<'_> {
    pub(super) fn grid_id(&self) -> Id {
        Id::unique(("time shaper grid", self.parts.id.0))
    }

    pub(super) fn grid(&self, ui: &Ui) -> Grid {
        ui.data(|d| d.get_temp(self.grid_id()))
            .unwrap_or(Grid::Sixteenth)
    }

    /// How often the curve of the tab runs in the pattern.
    fn repeats(&self) -> f32 {
        let step = self.parts.values[self.tab.curve().repeats] as usize;
        f32::from(REPEATS[step.min(REPEATS.len() - 1)])
    }

    /// Give the place of a point in the first run of the curve.
    fn place(&self, room: Rect, point: CurvePoint) -> Pos2 {
        let x = room.left() + room.width() * point.time / self.repeats();
        pos2(x, self.y(room, point.value))
    }

    /// Give the time and the value at a place, on the grid if Shift is not down.
    fn values_at(&self, ui: &Ui, room: Rect, at: Pos2) -> (f32, f32) {
        let repeats = self.repeats();
        let time = ((at.x - room.left()) / room.width() * repeats).clamp(0.0, 1.0);
        let down = ((at.y - room.top()) / room.height()).clamp(0.0, 1.0);
        let grid = if ui.input(|i| i.modifiers.shift) {
            Grid::Free
        } else {
            self.grid(ui)
        };
        let length = self.curves.length();
        let value = match self.tab {
            Tab::Time => grid.snap(down, length),
            Tab::Volume if grid == Grid::Free => 1.0 - down,
            Tab::Volume => ((1.0 - down) * LEVEL_STEPS).round() / LEVEL_STEPS,
        };
        (grid.snap(time, length / f64::from(repeats)), value)
    }

    /// Give the changes that store `points`, without the values that stay.
    fn changes(&self, points: &[CurvePoint]) -> Vec<(usize, f32)> {
        let mut changes = point_params(self.tab.curve(), points);
        changes.retain(|(index, value)| self.parts.values[*index] != *value);
        changes
    }

    /// Give the action that stores `points` in an undo step of its own.
    fn store(&self, label: &'static str, points: &[CurvePoint]) -> Option<Action> {
        let changes = self.changes(points);
        (!changes.is_empty()).then_some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            label,
            changes,
        )))
    }

    /// Add a point at a double-click on the picture, with the line of the point before it.
    pub(super) fn add_point(
        &self,
        ui: &Ui,
        response: &Response,
        room: Rect,
        actions: &mut Vec<Action>,
    ) {
        let has_points = self.tab == Tab::Volume || !self.points.is_empty();
        if !has_points || self.points.len() >= MAX_POINTS || !response.double_clicked() {
            return;
        }
        // Only the first run of the curve has points.
        let end = room.left() + room.width() / self.repeats();
        if let Some(at) = response.interact_pointer_pos().filter(|at| at.x <= end) {
            let (time, value) = self.values_at(ui, room, at);
            let place = self.points.partition_point(|point| point.time <= time);
            let before = place.checked_sub(1).or(Some(0));
            let line = before.and_then(|n| self.points.get(n));
            let line = line.map_or(LineKind::Corners, |point| point.line);
            let mut points = self.points.clone();
            points.insert(place, CurvePoint::new(time, value, line));
            actions.extend(self.store("Add point", &points));
        }
    }

    /// Give the action that removes a point. The last one stays.
    pub(super) fn remove_point(&self, n: usize) -> Option<Action> {
        if n >= self.points.len() || self.points.len() < 2 {
            return None;
        }
        let mut points = self.points.clone();
        points.remove(n);
        self.store("Remove point", &points)
    }

    /// Give the action that sets the line after point `n`, or all lines.
    pub(super) fn set_line(&self, n: Option<usize>, line: LineKind) -> Option<Action> {
        let mut points = self.points.clone();
        for (place, point) in points.iter_mut().enumerate() {
            if n.is_none_or(|n| n == place) {
                point.line = line;
            }
        }
        self.store("Line", &points)
    }

    fn selected_id(&self) -> Id {
        Id::unique(("time shaper point", self.parts.id.0, self.tab as u8))
    }

    /// Give the point that the user clicked last.
    pub(super) fn selected(&self, ui: &Ui) -> Option<usize> {
        ui.data(|d| d.get_temp::<Option<usize>>(self.selected_id()))
            .flatten()
            .filter(|n| *n < self.points.len())
    }

    pub(super) fn select(&self, ui: &Ui, point: Option<usize>) {
        ui.data_mut(|d| d.insert_temp(self.selected_id(), point));
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot point")
    }

    /// Give the point that had the pointer in the last frame.
    pub(super) fn hot_point(&self, ui: &Ui) -> Option<usize> {
        ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()))
            .flatten()
    }

    /// Show the points. The point under the pointer is on top: another one does not take a
    /// drag from it.
    pub(super) fn point_handles(
        &self,
        ui: &Ui,
        rect: Rect,
        room: Rect,
        last: Option<usize>,
        actions: &mut Vec<Action>,
    ) {
        let (parts, curve) = (&self.parts, self.tab.curve());
        let selected = self.selected(ui);
        let mut hot = None;
        let mut order: Vec<usize> = (0..self.points.len()).collect();
        order.sort_by_key(|n| Some(*n) == last);
        for n in order {
            let point = self.points[n];
            let at = self.place(room, point);
            let spot = Spot {
                name: POINTS[n].0,
                text: POINTS[n].1,
                at,
                index: curve.time(n),
                is_off: self.is_off(),
                cursor: CursorIcon::Move,
            };
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, Some(n), actions);
            // A double-click removes the point: it has no default value.
            let shown = parts.handle_of(ui, rect, &spot, (at, &[]), actions, menu);
            if shown.response.double_clicked() {
                actions.extend(self.remove_point(n));
                self.select(ui, None);
            } else if shown.response.clicked() || shown.response.drag_started() {
                self.select(ui, Some(n));
            }
            if let Some(to) = shown.place {
                let (time, value) = self.values_at(ui, room, to);
                // A point stays between its neighbors, so it keeps its number.
                let from = n.checked_sub(1).map_or(0.0, |n| self.points[n].time);
                let end = self.points.get(n + 1).map_or(1.0, |point| point.time);
                let moved = CurvePoint::new(time.clamp(from, end), value, point.line);
                if moved != point {
                    // The same two values in each step: the drag is one undo step.
                    let mut changes =
                        vec![(curve.time(n), moved.time), (curve.value(n), moved.value)];
                    if !self.changes(&self.points).is_empty() {
                        // Automation or an agent left another order: the first step sorts all.
                        let mut points = self.points.clone();
                        points[n] = moved;
                        changes = point_params(curve, &points);
                    }
                    actions.push(DeviceAction::Params(parts.id, changes).into());
                }
            }
            if selected == Some(n) {
                let edge = Stroke::new(1.5, ui.visuals().strong_text_color());
                let grip = shown.grip.expand(2.0);
                (ui.painter_at(rect)).rect_stroke(grip, 2.0, edge, StrokeKind::Inside);
            }
            let text = self.point_text(point);
            if shown.hot {
                hot = Some(n);
                picture::tag(ui, rect, shown.grip, text.clone());
            }
            shown.response.hint_with(|| {
                format!(
                    "Point {}: {text}\nDrag to move it. Shift: fine steps without the grid. \
                     Click: select it for Corners, Smooth line and Steps. Double-click or Delete: \
                     remove it.",
                    n + 1
                )
            });
        }
        ui.data_mut(|d| d.insert_temp(self.hot_id(), hot));
    }

    /// Tell the place of a point in quarter notes and its value.
    fn point_text(&self, point: CurvePoint) -> String {
        let length = self.curves.length() as f32;
        let beat = point.time * length / self.repeats() + 1.0;
        match self.tab {
            Tab::Time => {
                let back = point.value * length;
                format!("beat {beat:.2} · {back:.2} beats back")
            }
            Tab::Volume => format!("beat {beat:.2} · {:.0} %", point.value * 100.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_moves_a_point_to_its_lines() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} {b}");
        near(Grid::Sixteenth.snap(0.32, 4.0), 0.3125);
        near(Grid::Eighth.snap(0.32, 4.0), 0.375);
        near(Grid::Free.snap(0.32, 4.0), 0.32);
        // Half a quarter note has two steps of 1/16.
        near(Grid::Sixteenth.snap(0.4, 0.5), 0.5);
        // A pattern part that is not a multiple of the grid ends on its end.
        near(Grid::Eighth.snap(0.95, 0.75), 1.0);
        near(Grid::Eighth.snap(0.6, 0.75), 2.0 / 3.0);
    }
}
