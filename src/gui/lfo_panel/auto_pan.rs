//! The panel of the auto pan: the level of both sides over one cycle, and the shape that a
//! person draws there.

use eframe::egui::{Rect, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::LfoWave;
use sounder_dsp::effects::auto_pan::{
    self, AMOUNT, DRAWING, OFFSET, PHASE, RATE, SHAPE, SOFTEN, SYNC,
};
use sounder_ui::handle::GRIP;

use super::{BUTTON_HEIGHT, Now, button_row, edit, faster, off_button, step_menu};
use crate::gui::actions::Action;
use crate::gui::drawn_points::{Drawing, Places};
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle, Sides};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with};
use crate::gui::picture;
use crate::gui::shortcuts::KeyCommand;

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

/// The least amount that the places of the points use: at 0 % all levels are one line.
const LEAST_AMOUNT: f32 = 0.1;

/// The panel of an auto pan.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Now,
    wave: LfoWave,
    drawing: Drawing<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, now: Now) -> Self {
        Self {
            parts,
            now,
            wave: auto_pan::wave(&parts.values),
            drawing: Drawing::new(parts, DRAWING),
        }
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
            ui.horizontal(|ui| self.drawing.line_buttons(ui, knobs, size, actions));
            ui.horizontal(|ui| self.drawing.grid_buttons(ui, size));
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
        let amount = self.parts.values[AMOUNT].max(LEAST_AMOUNT);
        let places = Places {
            place: &|[time, level]| {
                let gain = auto_pan::gain(amount, 2.0 * level - 1.0);
                pos2(axes.x(time), axes.y(gain))
            },
            point: &|at| [axes.part(at.x), 1.0 - (1.0 - axes.value(at.y)) / amount],
            is_off: self.parts.values[AMOUNT] == 0.0,
        };
        response.context_menu(|ui| self.menu(ui, None, actions));
        self.drawing.add_point(ui, &response, &places, actions);
        response.hint(if self.drawing.is_drawn() {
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
        let menu = |ui: &mut Ui, n, actions: &mut Vec<Action>| self.menu(ui, Some(n), actions);
        self.drawing.handles(ui, rect, &places, actions, menu);
    }

    /// Paint the grid, the start of the cycle and the sides.
    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes) {
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        self.drawing.paint_grid(ui, rect, axes);
        let values = &self.parts.values;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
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
        self.drawing.menu(ui, (point, None), actions);
        ui.separator();
        for (name, phase) in [("Tremolo", 0.0), ("Pan", 180.0)] {
            // Enter goes to the other one of the two.
            let next = if parts.values[PHASE] == 0.0 {
                180.0
            } else {
                0.0
            };
            let key = (phase == next).then_some(KeyCommand::PanelSwitch);
            let action = edit(parts, name, vec![(PHASE, phase)]);
            menu_item_with(ui, name, key, action, actions);
        }
        ui.separator();
        menu_item(ui, "Reset drawn shape", self.drawing.reset(), actions);
        let name = "Reset movement";
        let indices = [AMOUNT, SHAPE, RATE, SYNC, PHASE, OFFSET, SOFTEN];
        menu_item(ui, name, parts.reset(name, &indices), actions);
    }

    /// Do the keys of the panel: Left and Right move the phase by 5 degrees, Up and Down the
    /// amount, Page Up and Page Down the speed, Enter changes between pan and tremolo, Delete
    /// removes the point under the pointer. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        self.drawing.keys(ui, actions);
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
