//! A shape that a person draws on a picture of an LFO: the handles of the points, the grid, the
//! controls, and how a point comes and goes.
//!
//! The auto pan ([`super::lfo_panel`]) and the LFO modulator ([`super::modulator_panel`]) use it.

use eframe::egui::{
    Button, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, Stroke, Ui, Vec2,
};
use sounder_dsp::LfoShape;
use sounder_dsp::effects::drawn_points::{DRAWN, DrawnParams};
use sounder_dsp::effects::drawn_shape::MAX_POINTS;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::lfo_panel::{self, off_button};
use super::lfo_picture::Axes;
use super::panel_parts::{PanelKnobs, Parts, menu_item_with};
use super::picture::{self, Spot};
use super::shortcuts::KeyCommand;

/// The steps of the grid from 0 to 100 % of the level.
const LEVEL_STEPS: f32 = 8.0;

const NOT_DRAWN: &str = "Only a drawn shape has points. Select Drawn first.";

const GRID: &str = "The grid of the points over the cycle. Shift moves a point without the grid";

/// The buttons of the lines between the points.
const LINES: [(&str, &str); 3] = [
    ("Corners", "Straight lines between the points"),
    (
        "Smooth",
        "A smooth line through the points. It never goes over a point",
    ),
    (
        "Steps",
        "The level stays until the next point: a gate or a pattern",
    ),
];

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
pub enum Grid {
    Free,
    Parts(u8),
}

impl Grid {
    const ALL: [Self; 3] = [Self::Parts(16), Self::Parts(8), Self::Free];

    fn name(self) -> &'static str {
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

/// How the points of a shape lie on a picture.
pub struct Places<'a> {
    /// Give the place of a point (the time and the level from 0 to 1).
    pub place: &'a dyn Fn([f32; 2]) -> Pos2,
    /// Give the time and the level at a place, without limits.
    pub point: &'a dyn Fn(Pos2) -> [f32; 2],
    /// Tells if the shape has no effect now.
    pub is_off: bool,
}

/// The drawn shape of a device.
pub struct Drawing<'a> {
    parts: &'a Parts<'a>,
    params: DrawnParams,
    /// The points, or none for a fixed shape.
    points: Vec<[f32; 2]>,
}

impl<'a> Drawing<'a> {
    /// Read the shape from the values of the device.
    pub fn new(parts: &'a Parts<'a>, params: DrawnParams) -> Self {
        let is_drawn = parts.values[params.shape] == DRAWN;
        Self {
            parts,
            params,
            points: if is_drawn {
                params.points(|index| parts.values[index])
            } else {
                Vec::new()
            },
        }
    }

    /// Tell if the device plays the drawn shape.
    pub fn is_drawn(&self) -> bool {
        !self.points.is_empty()
    }

    fn grid_id(&self) -> Id {
        Id::unique(("drawn shape grid", self.parts.id.0))
    }

    fn grid(&self, ui: &Ui) -> Grid {
        ui.data(|d| d.get_temp(self.grid_id()))
            .unwrap_or(Grid::ALL[0])
    }

    fn set_grid(&self, ui: &Ui, grid: Grid) {
        ui.data_mut(|d| d.insert_temp(self.grid_id(), grid));
    }

    /// Show the buttons of the lines.
    pub fn line_buttons(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        size: Vec2,
        actions: &mut Vec<Action>,
    ) {
        let index = self.params.line;
        for (step, (name, hint)) in LINES.into_iter().enumerate() {
            if self.is_drawn() {
                let to = step as f32;
                let state = (index, to, self.parts.values[index] == to);
                (self.parts).switch(ui, knobs, (size, name, hint), state, actions);
            } else {
                off_button(ui, name, size, NOT_DRAWN);
            }
        }
    }

    /// Show the buttons of the grids.
    pub fn grid_buttons(&self, ui: &mut Ui, size: Vec2) {
        let present = self.grid(ui);
        for grid in Grid::ALL {
            if !self.is_drawn() {
                off_button(ui, grid.name(), size, NOT_DRAWN);
                continue;
            }
            let button = Button::selectable(grid == present, grid.name());
            if ui.add_sized(size, button).hint(GRID).clicked() {
                self.set_grid(ui, grid);
            }
        }
    }

    /// Paint the lines of the grid over the cycle, or the quarters of a fixed shape.
    pub fn paint_grid(&self, ui: &Ui, rect: Rect, axes: Axes) {
        let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
        let columns = match self.grid(ui) {
            Grid::Parts(count) if self.is_drawn() => count,
            _ => 4,
        };
        for n in 0..=columns {
            let is_quarter = n % (columns / 4) == 0;
            let color = line.gamma_multiply(if is_quarter { 1.0 } else { 0.5 });
            let x = axes.x(f32::from(n) / f32::from(columns));
            ui.painter_at(rect)
                .vline(x, axes.rect.y_range(), Stroke::new(1.0, color));
        }
    }

    /// Give the time and the level at a place, on the grid if Shift is not down.
    fn point_at(&self, ui: &Ui, places: &Places<'_>, at: Pos2) -> [f32; 2] {
        let point = (places.point)(at).map(|part| part.clamp(0.0, 1.0));
        if ui.input(|i| i.modifiers.shift) {
            point
        } else {
            self.grid(ui).snap(point)
        }
    }

    /// Add a point at a double-click on the picture.
    pub fn add_point(
        &self,
        ui: &Ui,
        response: &Response,
        places: &Places<'_>,
        actions: &mut Vec<Action>,
    ) {
        let count = self.points.len();
        if !self.is_drawn() || count >= MAX_POINTS || !response.double_clicked() {
            return;
        }
        if let Some(at) = response.interact_pointer_pos() {
            let [time, level] = self.point_at(ui, places, at);
            let place = self.params.first + 2 * count;
            let changes = vec![
                (self.params.count, (count + 1) as f32),
                (place, time),
                (place + 1, level),
            ];
            actions.push(DeviceAction::Edit(self.parts.id, "Add point", changes).into());
        }
    }

    /// Give the action that removes a point. The last one stays.
    fn remove_point(&self, n: usize) -> Option<Action> {
        if n >= self.points.len() || self.points.len() < 2 {
            return None;
        }
        let mut points = self.points.clone();
        points.remove(n);
        let changes = self.params.point_changes(&points);
        Some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            "Remove point",
            changes,
        )))
    }

    /// Give the action that makes points from the present shape, or `None` for a drawn or a
    /// random one.
    pub fn draw_this(&self) -> Option<Action> {
        let parts = self.parts;
        let shape = self.params.shape;
        if self.is_drawn() || parts.infos[shape].max < DRAWN {
            return None;
        }
        let changes = self.params.draw(LfoShape::from_step(parts.values[shape]))?;
        Some(Action::Device(DeviceAction::Edit(
            parts.id,
            "Draw this shape",
            changes,
        )))
    }

    /// Give the action that brings the points of the start back.
    pub fn reset(&self) -> Option<Action> {
        let params = &self.params;
        let points = params.first..params.first + 2 * MAX_POINTS;
        let all: Vec<usize> = points.chain([params.count, params.line]).collect();
        self.parts.reset("Reset drawn shape", &all)
    }

    /// Show the first items of the menu of the picture, or of a `point`. `draw` tells the keys
    /// of "Draw this shape".
    pub fn menu(
        &self,
        ui: &mut Ui,
        (point, draw): (Option<usize>, Option<KeyCommand>),
        actions: &mut Vec<Action>,
    ) {
        if let Some(n) = point {
            menu_item_with(
                ui,
                "Remove point",
                KeyCommand::Delete,
                self.remove_point(n),
                actions,
            );
            ui.separator();
        }
        menu_item_with(ui, "Draw this shape", draw, self.draw_this(), actions);
    }

    /// Show the lines and the grids as items of the menu of the picture.
    pub fn menu_settings(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let index = self.params.line;
        let is_drawn = self.is_drawn();
        for (step, (name, hint)) in LINES.into_iter().enumerate() {
            let to = step as f32;
            let button = Button::selectable(is_drawn && self.parts.values[index] == to, name);
            if (ui.add_enabled(is_drawn, button).hint(hint).why(NOT_DRAWN)).clicked() {
                actions.extend(lfo_panel::edit(self.parts, "Line", vec![(index, to)]));
                ui.close();
            }
        }
        ui.separator();
        for grid in Grid::ALL {
            let button = Button::selectable(is_drawn && self.grid(ui) == grid, grid.name());
            if (ui.add_enabled(is_drawn, button).hint(GRID).why(NOT_DRAWN)).clicked() {
                self.set_grid(ui, grid);
                ui.close();
            }
        }
    }

    /// Remove the point under the pointer with Delete or Backspace.
    pub fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let removes = ui.input_mut(|input| {
            [Key::Delete, Key::Backspace]
                .map(|key| input.consume_key(Modifiers::NONE, key))
                .contains(&true)
        });
        if let Some(n) = self.hot_point(ui).filter(|_| removes) {
            actions.extend(self.remove_point(n));
        }
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot point")
    }

    /// Give the point that had the pointer in the last frame.
    fn hot_point(&self, ui: &Ui) -> Option<usize> {
        ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()))
            .flatten()
    }

    /// Show the points on the picture in `rect`. The point under the pointer is on top: another
    /// one does not take a drag from it. `menu` shows the menu of a point.
    pub fn handles(
        &self,
        ui: &Ui,
        rect: Rect,
        places: &Places<'_>,
        actions: &mut Vec<Action>,
        menu: impl Fn(&mut Ui, usize, &mut Vec<Action>),
    ) {
        let parts = self.parts;
        let last = self.hot_point(ui);
        let mut hot = None;
        let mut order: Vec<usize> = (0..self.points.len()).collect();
        order.sort_by_key(|n| Some(*n) == last);
        for n in order {
            let point = self.points[n];
            let index = self.params.first + 2 * n;
            let at = (places.place)(point);
            let spot = Spot {
                name: POINTS[n].0,
                text: POINTS[n].1,
                at,
                index,
                is_off: places.is_off,
                cursor: CursorIcon::Move,
            };
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| menu(ui, n, actions);
            // A double-click removes the point: it has no default value.
            let shown = parts.handle_of(ui, rect, &spot, (at, &[]), actions, menu);
            if shown.response.double_clicked() {
                actions.extend(self.remove_point(n));
            }
            if let Some(to) = shown.place {
                let [time, level] = self.point_at(ui, places, to);
                let changes = vec![(index, time), (index + 1, level)];
                if point != [time, level] {
                    actions.push(DeviceAction::Params(parts.id, changes).into());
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
