//! The panel of the auto pan: the level of both sides over one cycle, and the shape that a
//! person draws there.

use eframe::egui::{Key, Modifiers, Rect, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::auto_pan::{
    self, AMOUNT, DRAWN, LINE, OFFSET, PHASE, POINT_COUNT, RATE, SHAPE, SOFTEN, SYNC,
};
use sounder_dsp::{LfoShape, LfoWave};
use sounder_ui::handle::GRIP;

use super::{BUTTON_HEIGHT, Now, button_row, edit, faster, off_button, step_menu};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle, Sides};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture;

mod points;

use points::Grid;

/// The short names of the shapes.
const NAMES: [&str; 8] = [
    "Sine", "Triangle", "Saw up", "Saw down", "Square", "S&H", "Random", "Drawn",
];

/// The size of the button of a shape in points.
const SHAPE_BUTTON: Vec2 = vec2(58.0, BUTTON_HEIGHT);

/// The room of the numbers at the left edge in points.
const NUMBERS: f32 = 30.0;

/// The rows of the phase and of the offset in points: a point at an edge does not cover them.
const ROW: f32 = 18.0;

/// The levels with a line and a number.
const LINES: [(f32, &str); 5] = [
    (0.0, "0"),
    (0.25, ""),
    (0.5, "50"),
    (0.75, ""),
    (1.0, "100"),
];

const OLD_SHAPES: &str = "In this song of an older version something moves the shape, so the \
                          device keeps its seven old shapes. Use a new device to draw one.";

const NOT_DRAWN: &str = "Only a drawn shape has points. Click Drawn first.";

/// The panel of an auto pan.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Now,
    wave: LfoWave,
    /// The drawn points, or none for a fixed shape.
    points: Vec<[f32; 2]>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, now: Now) -> Self {
        let is_drawn = parts.values[SHAPE] == DRAWN;
        Self {
            parts,
            now,
            wave: auto_pan::wave(&parts.values),
            points: if is_drawn {
                auto_pan::points(&parts.values)
            } else {
                Vec::new()
            },
        }
    }

    fn is_drawn(&self) -> bool {
        !self.points.is_empty()
    }

    /// Show the panel.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        size: Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        ui.vertical(|ui| {
            button_row(ui, size.x, |ui| {
                self.shapes(ui, knobs, actions);
                step_menu(ui, knobs, SYNC, super::SYNC, actions);
                self.parts.large_button(ui);
            });
            self.picture(ui, size, actions);
            ui.horizontal_top(|ui| {
                let list = [
                    (AMOUNT, "Amount"),
                    (RATE, "Rate"),
                    (PHASE, "Phase"),
                    (OFFSET, "Offset"),
                    (SOFTEN, "Soften"),
                ];
                self.parts.knobs(ui, knobs, &list, knob_hint, actions);
                self.parts.mark(ui);
                self.drawing_controls(ui, knobs, actions);
            });
        });
    }

    /// Show the buttons of the shapes.
    fn shapes(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        for (step, name) in NAMES.into_iter().enumerate() {
            let to = step as f32;
            // An old range has less shapes: the last one shows the reason.
            if to > self.parts.infos[SHAPE].max {
                off_button(ui, name, SHAPE_BUTTON, OLD_SHAPES);
                continue;
            }
            let state = (SHAPE, to, self.parts.values[SHAPE] == to);
            let button = (SHAPE_BUTTON, name, shape_hint(name));
            self.parts.switch(ui, knobs, button, state, actions);
        }
    }

    /// Show the buttons of the line and of the grid of a drawn shape.
    fn drawing_controls(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let size = vec2(64.0, BUTTON_HEIGHT);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
            ui.spacing_mut().interact_size.y = size.y;
            ui.add_space((self.parts.knob_height() - 2.0 * size.y - 4.0) / 2.0);
            ui.horizontal(|ui| {
                for (step, name, hint) in [
                    (0.0, "Corners", "Straight lines between the points"),
                    (
                        1.0,
                        "Smooth",
                        "A smooth line through the points. It never goes over a point",
                    ),
                    (
                        2.0,
                        "Steps",
                        "The level stays until the next point: a gate or a pattern",
                    ),
                ] {
                    if self.is_drawn() {
                        let state = (LINE, step, self.parts.values[LINE] == step);
                        (self.parts).switch(ui, knobs, (size, name, hint), state, actions);
                    } else {
                        off_button(ui, name, size, NOT_DRAWN);
                    }
                }
            });
            ui.horizontal(|ui| {
                let present = self.grid(ui);
                for grid in Grid::ALL {
                    if !self.is_drawn() {
                        off_button(ui, grid.name(), size, NOT_DRAWN);
                        continue;
                    }
                    let button = eframe::egui::Button::selectable(grid == present, grid.name());
                    let hint = "The grid of the points over the cycle. Shift moves a point \
                                without the grid";
                    if ui.add_sized(size, button).hint(hint).clicked() {
                        ui.data_mut(|d| d.insert_temp(self.grid_id(), grid));
                    }
                }
            });
        });
    }

    /// Show the level of both sides over the cycle with all handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Auto pan level picture");
        let room = Rect::from_min_max(
            rect.min + vec2(NUMBERS, ROW),
            rect.max - vec2(GRIP.x + 6.0, ROW),
        );
        let axes = Axes::new(room, 1.0, 0.0).within(rect);
        let hot = self.hot_point(ui);
        response.context_menu(|ui| self.menu(ui, None, actions));
        self.add_point(ui, &response, axes, actions);
        response.hint(if self.is_drawn() {
            "The level of the sides in percent over one cycle. Strong line: the left side, as you \
             draw it. Weak line: the right side. Dots: now. Drag a point to move it, double-click \
             the picture to add one (up to 16), double-click a point to remove it.\nRight-click \
             for the menu."
        } else {
            "The level of the sides in percent over one cycle. Strong line: the left side. Weak \
             line: the right side, if Phase is not 0°. Dots: now. S&H and Random: an example, and \
             a line at the level of now.\nDrawn lets you draw a shape. Right-click for the menu."
        });
        let values = &self.parts.values;
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes);
        }
        let at = |degrees: f32| axes.x(degrees / 360.0);
        let degrees = |x: f32| axes.part(x) * 360.0;
        let off = values[AMOUNT] == 0.0;
        let list = [
            LfoHandle {
                name: "Offset handle",
                text: "O",
                index: OFFSET,
                at: pos2(at(values[OFFSET]), rect.top() + GRIP.y / 2.0),
                is_off: off,
                help: "where the cycle starts at the first beat",
                drag: Drag::Along(&degrees),
            },
            LfoHandle {
                name: "Phase handle",
                text: "P",
                index: PHASE,
                at: lfo_picture::at_bottom(rect, at(values[PHASE])),
                is_off: off,
                help: "how far the right side runs ahead. 0° is a tremolo, 180° moves the sound \
                       from side to side",
                drag: Drag::Along(&degrees),
            },
            LfoHandle {
                name: "Amount handle",
                text: "A",
                index: AMOUNT,
                at: pos2(
                    rect.right() - GRIP.x / 2.0 - 1.0,
                    axes.y(auto_pan::gain(values[AMOUNT], -1.0)),
                ),
                is_off: off,
                help: "how far the level goes down",
                drag: Drag::Up(&|y| 1.0 - axes.value(y)),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, None, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
        self.point_handles(ui, rect, axes, hot, actions);
    }

    /// Paint the grid, the start of the cycle and the sides.
    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes) {
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        let values = &self.parts.values;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let columns = match self.grid(ui) {
            Grid::Parts(count) if self.is_drawn() => count,
            _ => 4,
        };
        for n in 0..=columns {
            let is_quarter = n % (columns / 4) == 0;
            let color = line.gamma_multiply(if is_quarter { 1.0 } else { 0.5 });
            let x = axes.x(f32::from(n) / f32::from(columns));
            painter.vline(x, axes.rect.y_range(), Stroke::new(1.0, color));
        }
        if values[OFFSET] % 360.0 != 0.0 {
            let ink = sounder_ui::widgets::dim_color(visuals);
            let x = axes.x(values[OFFSET] / 360.0);
            painter.vline(x, axes.rect.y_range(), Stroke::new(1.0, ink));
        }
        let sides = Sides {
            wave: &self.wave,
            ahead: values[PHASE] / 360.0,
            now: self.now,
        };
        sides.paint(ui, axes, |lfo| auto_pan::gain(values[AMOUNT], lfo));
    }

    /// Show the menu of the picture or of a point.
    fn menu(&self, ui: &mut Ui, point: Option<usize>, actions: &mut Vec<Action>) {
        let parts = self.parts;
        if let Some(n) = point {
            menu_item(ui, "Remove point", self.remove_point(n), actions);
            ui.separator();
        }
        menu_item(ui, "Draw this shape", self.draw_this(), actions);
        ui.separator();
        for (name, phase) in [("Tremolo", 0.0), ("Pan", 180.0)] {
            menu_item(ui, name, edit(parts, name, vec![(PHASE, phase)]), actions);
        }
        ui.separator();
        let points: Vec<usize> = (POINT_COUNT..parts.infos.len()).chain([LINE]).collect();
        let name = "Reset drawn shape";
        menu_item(ui, name, parts.reset(name, &points), actions);
        let name = "Reset movement";
        let indices = [AMOUNT, SHAPE, RATE, SYNC, PHASE, OFFSET, SOFTEN];
        menu_item(ui, name, parts.reset(name, &indices), actions);
    }

    /// Give the action that makes points from the present shape, or `None` for a drawn or a
    /// random one.
    fn draw_this(&self) -> Option<Action> {
        let parts = self.parts;
        if self.is_drawn() || parts.infos[SHAPE].max < DRAWN {
            return None;
        }
        let shape = LfoShape::from_step(parts.values[SHAPE]);
        let (line, points) = auto_pan::drawing(shape)?;
        let mut changes = auto_pan::point_params(&points);
        changes.extend([(SHAPE, DRAWN), (LINE, line as usize as f32)]);
        Some(Action::EditDevice(parts.id, "Draw this shape", changes))
    }

    /// Do the keys of the panel: Left and Right move the phase by 5 degrees, Up and Down the
    /// amount, Page Up and Page Down the speed, Enter changes between pan and tremolo, Delete
    /// removes the point under the pointer. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let removes = ui.input_mut(|input| {
            [Key::Delete, Key::Backspace]
                .map(|key| input.consume_key(Modifiers::NONE, key))
                .contains(&true)
        });
        if let Some(n) = self.hot_point(ui).filter(|_| removes) {
            actions.extend(self.remove_point(n));
        }
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let phase = if parts.values[PHASE] == 0.0 {
                180.0
            } else {
                0.0
            };
            actions.extend(edit(parts, "Phase", vec![(PHASE, phase)]));
        }
        for (index, count, step) in [(PHASE, along, 5.0), (AMOUNT, up, 0.05)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * step * fine));
            }
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, Some(SYNC), (page, fine)));
        }
    }
}

/// Tell what a shape does.
fn shape_hint(name: &str) -> &'static str {
    match name {
        "Sine" => "Sine: the level moves softly",
        "Triangle" => "Triangle: the level moves in straight lines",
        "Saw up" => "Saw up: the level rises and then jumps down",
        "Saw down" => "Saw down: the level jumps up and then falls",
        "Square" => "Square: the level is full or down. Soften makes its edges round",
        "S&H" => "S&H: a new random level in each cycle",
        "Random" => "Random: the level goes softly to a new random level in each cycle",
        _ => {
            "Drawn: your own shape from up to 16 points. Double-click the picture to add a point. \
             With Steps it is a gate"
        }
    }
}

/// Tell what the control with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Amount" => "Amount: how far the level goes down. 100 % goes to silence",
        "Rate" => super::RATE,
        "Phase" => {
            "Phase: the right side runs ahead by this part of the cycle. 180° moves the sound from \
             side to side, 0° is a tremolo"
        }
        "Offset" => "Offset: the place in the shape at which the cycle starts",
        _ => {
            "Soften: the time in which the level goes to a new value. It makes the edges of a gate \
             round. 0 is off"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each shape has a button, in the order of the steps.
    #[test]
    fn the_buttons_have_the_names_of_the_steps() {
        assert_eq!(auto_pan::PARAMS[SHAPE].steps, NAMES);
    }
}
