//! The points of the drawn shape of an auto pan: the handles, the grid, and how a point
//! comes and goes.

use eframe::egui::{CursorIcon, Id, Pos2, Rect, Response, Ui, pos2};
use sounder_dsp::effects::auto_pan::{self, AMOUNT, FIRST_POINT, POINT_COUNT};
use sounder_dsp::effects::drawn_shape::MAX_POINTS;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::Axes;
use crate::gui::picture::{self, Spot};

/// The least amount that the places of the points use: at 0 % all levels are one line.
const LEAST_AMOUNT: f32 = 0.1;

/// The steps of the grid from 0 to 100 % of the level.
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
    Free,
    Parts(u8),
}

impl Grid {
    pub(super) const ALL: [Self; 3] = [Self::Parts(16), Self::Parts(8), Self::Free];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Free => "Grid free",
            Self::Parts(8) => "Grid 8",
            Self::Parts(_) => "Grid 16",
        }
    }

    /// Bring a point (the time and the level) to the grid.
    fn snap(self, [time, level]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::Free => [time, level],
            Self::Parts(count) => {
                let count = f32::from(count);
                [
                    (time * count).round() / count,
                    (level * LEVEL_STEPS).round() / LEVEL_STEPS,
                ]
            }
        }
    }
}

impl Panel<'_> {
    pub(super) fn grid_id(&self) -> Id {
        Id::unique(("auto pan grid", self.parts.id.0))
    }

    pub(super) fn grid(&self, ui: &Ui) -> Grid {
        ui.data(|d| d.get_temp(self.grid_id()))
            .unwrap_or(Grid::ALL[0])
    }

    /// The amount for the places of the points.
    fn amount(&self) -> f32 {
        self.parts.values[AMOUNT].max(LEAST_AMOUNT)
    }

    /// Give the place of a point on the line.
    fn place(&self, axes: Axes, [time, level]: [f32; 2]) -> Pos2 {
        let gain = auto_pan::gain(self.amount(), 2.0 * level - 1.0);
        pos2(axes.x(time), axes.y(gain))
    }

    /// Give the time and the level at a place, on the grid if Shift is not down.
    fn point_at(&self, ui: &Ui, axes: Axes, at: Pos2) -> [f32; 2] {
        let level = 1.0 - (1.0 - axes.value(at.y)) / self.amount();
        let point = [axes.part(at.x), level].map(|part| part.clamp(0.0, 1.0));
        if ui.input(|i| i.modifiers.shift) {
            point
        } else {
            self.grid(ui).snap(point)
        }
    }

    /// Add a point at a double-click on the picture.
    pub(super) fn add_point(
        &self,
        ui: &Ui,
        response: &Response,
        axes: Axes,
        actions: &mut Vec<Action>,
    ) {
        let count = self.points.len();
        if !self.is_drawn() || count >= MAX_POINTS || !response.double_clicked() {
            return;
        }
        if let Some(at) = response.interact_pointer_pos() {
            let [time, level] = self.point_at(ui, axes, at);
            let place = FIRST_POINT + 2 * count;
            let changes = vec![
                (POINT_COUNT, (count + 1) as f32),
                (place, time),
                (place + 1, level),
            ];
            actions.push(Action::EditDevice(self.parts.id, "Add point", changes));
        }
    }

    /// Give the action that removes a point. The last one stays.
    pub(super) fn remove_point(&self, n: usize) -> Option<Action> {
        if n >= self.points.len() || self.points.len() < 2 {
            return None;
        }
        let mut points = self.points.clone();
        points.remove(n);
        let changes = auto_pan::point_params(&points);
        Some(Action::EditDevice(self.parts.id, "Remove point", changes))
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot point")
    }

    /// Give the point that had the pointer in the last frame.
    pub(super) fn hot_point(&self, ui: &Ui) -> Option<usize> {
        ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()))
            .flatten()
    }

    /// Show the points. The point under the pointer is on top: another one does
    /// not take a drag from it.
    pub(super) fn point_handles(
        &self,
        ui: &Ui,
        rect: Rect,
        axes: Axes,
        last: Option<usize>,
        actions: &mut Vec<Action>,
    ) {
        let parts = self.parts;
        let mut hot = None;
        let mut order: Vec<usize> = (0..self.points.len()).collect();
        order.sort_by_key(|n| Some(*n) == last);
        for n in order {
            let point = self.points[n];
            let index = FIRST_POINT + 2 * n;
            let at = self.place(axes, point);
            let spot = Spot {
                name: POINTS[n].0,
                text: POINTS[n].1,
                at,
                index,
                is_off: parts.values[AMOUNT] == 0.0,
                cursor: CursorIcon::Move,
            };
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, Some(n), actions);
            // A double-click removes the point: it has no default value.
            let shown = parts.handle_of(ui, rect, &spot, (at, &[]), actions, menu);
            if shown.response.double_clicked() {
                actions.extend(self.remove_point(n));
            }
            if let Some(to) = shown.place {
                let [time, level] = self.point_at(ui, axes, to);
                let changes = vec![(index, time), (index + 1, level)];
                if point != [time, level] {
                    actions.push(Action::DeviceParams(parts.id, changes));
                }
            }
            let text = format!("{} · {}", parts.text(index), parts.text(index + 1));
            if shown.hot {
                hot = Some(n);
                picture::tag(ui, rect, shown.grip, text.clone());
            }
            shown.response.hint_with(|| {
                format!(
                    "Point {}: time and level {text}\nDrag to move it. Shift: fine steps without \
                     the grid. Double-click or Delete: remove it.",
                    n + 1
                )
            });
        }
        ui.data_mut(|d| d.insert_temp(self.hot_id(), hot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_moves_a_point_to_its_lines() {
        assert_eq!(Grid::Parts(8).snap([0.26, 0.9]), [0.25, 0.875]);
        assert_eq!(Grid::Parts(16).snap([0.32, 0.95]), [0.3125, 1.0]);
        assert_eq!(Grid::Free.snap([0.26, 0.9]), [0.26, 0.9]);
    }
}
