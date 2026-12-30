//! The panel of the LFO modulator: its cycle, and the shape that a person draws there.

use eframe::egui::{Rect, Stroke, Ui, Vec2, pos2};
use sounder_dsp::modulator::lfo::{
    DELAY, DRAWING, FADE, PHASE, POLARITY, RATE, RETRIGGER, SHAPE, SOFTEN, SYNC, polar,
};
use sounder_dsp::{LfoWave, Movement};
use sounder_ui::handle::GRIP;

use super::{BUTTON_HEIGHT, Live, Speed, history};
use crate::gui::actions::Action;
use crate::gui::drawn_points::{Drawing, Places};
use crate::gui::info::Hint;
use crate::gui::lfo_panel::{self, button_row, faster, step_menu};
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle, Sides};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture;
use crate::gui::shortcuts::KeyCommand;

const SPEED: Speed = Speed {
    rate: RATE,
    sync: SYNC,
};

/// The values with a line and a number for an output from -1 to 1 and for one from 0 to 1. The
/// picture has the wave from -1 to 1 in both cases.
const LINES: [[(f32, &str); 5]; 2] = [
    [(0.0, "0"), (0.5, ""), (-0.5, ""), (1.0, "1"), (-1.0, "-1")],
    [(-1.0, "0"), (-0.5, ""), (0.0, "0.5"), (0.5, ""), (1.0, "1")],
];

/// The panel of an LFO.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
    wave: LfoWave,
    drawing: Drawing<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self {
            parts,
            live,
            wave: DRAWING.wave(|index| parts.values[index]),
            drawing: Drawing::new(parts, DRAWING),
        }
    }

    fn is_unipolar(&self) -> bool {
        self.parts.values[POLARITY] >= 0.5
    }

    /// Show the panel.
    pub(super) fn show(
        &self,
        ui: &mut Ui,
        size: Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        button_row(ui, size.x, |ui| {
            step_menu(ui, knobs, SHAPE, SHAPE_HINT, actions);
            step_menu(ui, knobs, SYNC, lfo_panel::SYNC, actions);
            let (to, is_on) = (f32::from(!self.is_unipolar()), self.is_unipolar());
            let hint = "The output goes from 0 to 1 instead of -1 to 1: it moves a target only to \
                        one side";
            let look = (super::button(64.0), "Unipolar", hint);
            (self.parts).switch(ui, knobs, look, (POLARITY, to, is_on), actions);
            self.parts.large_button(ui);
        });
        let (height, lower) = super::heights(ui, self.parts, size.y);
        self.picture(ui, Vec2::new(size.x, height), actions);
        if let Some(lower) = lower {
            let polarity = usize::from(self.is_unipolar());
            let lines = [
                LINES[0],
                [(0.0, "0"), (0.25, ""), (0.5, "0.5"), (0.75, ""), (1.0, "1")],
            ];
            let bottom = if self.is_unipolar() { 0.0 } else { -1.0 };
            let size = Vec2::new(size.x, lower);
            history::show(ui, size, self.live, bottom, &lines[polarity]);
        }
        ui.horizontal_top(|ui| {
            let list = [(RATE, "Rate"), (PHASE, "Phase"), (SOFTEN, "Soften")];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            self.parts.mark(ui);
            super::named(ui, knobs, RETRIGGER, super::RETRIGGER, actions);
            let list = [(DELAY, "Delay"), (FADE, "Fade in")];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            if self.parts.large {
                self.parts.mark(ui);
                self.drawing_controls(ui, knobs, actions);
            }
        });
    }

    /// Show the buttons of the line and of the grid of a drawn shape. The device box has them in
    /// the menu of the picture.
    fn drawing_controls(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let size = super::button(68.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(3.0, 4.0);
            ui.spacing_mut().interact_size.y = size.y;
            ui.add_space((self.parts.knob_height() - 2.0 * BUTTON_HEIGHT - 4.0) / 2.0);
            ui.horizontal(|ui| self.drawing.line_buttons(ui, knobs, size, actions));
            ui.horizontal(|ui| self.drawing.grid_buttons(ui, size));
        });
    }

    /// Show the cycle with all handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "LFO picture");
        let axes = Axes::new(super::room_of(rect), 1.0, -1.0).within(rect);
        let places = Places {
            place: &|[time, level]| pos2(axes.x(time), axes.y(2.0 * level - 1.0)),
            point: &|at| [axes.part(at.x), 0.5 + 0.5 * axes.value(at.y)],
            is_off: false,
        };
        response.context_menu(|ui| self.menu(ui, None, actions));
        self.parts.turn(ui, &response, SOFTEN, actions);
        self.drawing.add_point(ui, &response, &places, actions);
        response.hint(if self.drawing.is_drawn() {
            "One cycle of the LFO, as you draw it. Dot: now. Drag a point to move it, double-click \
             the picture to add one (up to 16), double-click a point to remove it.\nWheel: soften. \
             Right-click for the lines, the grid and more."
        } else {
            "One cycle of the LFO. Dot: now. S&H and Random: an example, and a line at the output \
             of now.\nSelect the shape Drawn to draw one, or right-click and use Draw this shape. Wheel: soften."
        });
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes);
        }
        let parts = self.parts;
        let degrees = |x: f32| axes.part(x) * 360.0;
        let speed = |x: f32| SPEED.value(parts, axes.rect, x);
        let list = [
            SPEED.handle(parts, axes.rect, rect.top() + GRIP.y / 2.0, &speed),
            LfoHandle {
                name: "Phase handle",
                text: "P",
                index: PHASE,
                at: lfo_picture::at_bottom(rect, axes.x(parts.values[PHASE] / 360.0)),
                is_off: false,
                help: "the place in the shape where the cycle starts",
                drag: Drag::Along(&degrees),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, None, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
        let menu = |ui: &mut Ui, n, actions: &mut Vec<Action>| self.menu(ui, Some(n), actions);
        self.drawing.handles(ui, rect, &places, actions, menu);
    }

    /// Paint the grid, the start of the cycle, the wave and the dot of now.
    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes) {
        let is_unipolar = self.is_unipolar();
        lfo_picture::paint_grid(ui, rect, axes, &LINES[usize::from(is_unipolar)]);
        self.drawing.paint_grid(ui, rect, axes);
        let phase = self.parts.values[PHASE];
        if phase % 360.0 != 0.0 {
            let ink = sounder_ui::widgets::dim_color(ui.visuals());
            let stroke = Stroke::new(1.0, ink);
            let painter = ui.painter_at(rect);
            painter.vline(axes.x(phase / 360.0), axes.rect.y_range(), stroke);
        }
        let sides = Sides {
            wave: &self.wave,
            ahead: 0.0,
            now: self.live.now.map(|point| {
                // The dot has the place of the output on the axis of the wave.
                let (low, high) = (polar(-1.0, is_unipolar), polar(1.0, is_unipolar));
                let place = |output: f32| 2.0 * (output - low) / (high - low) - 1.0;
                Movement {
                    lfo: point.movement.lfo.map(place),
                    ..point.movement
                }
            }),
        };
        sides.paint(ui, axes, |lfo| lfo);
    }

    /// Show the menu of the picture or of a point.
    fn menu(&self, ui: &mut Ui, point: Option<usize>, actions: &mut Vec<Action>) {
        self.drawing
            .menu(ui, (point, Some(KeyCommand::PanelSwitch)), actions);
        ui.separator();
        self.drawing.menu_settings(ui, actions);
        ui.separator();
        menu_item(ui, "Reset drawn shape", self.drawing.reset(), actions);
        let name = "Reset movement";
        let indices = [SHAPE, RATE, SYNC, PHASE, POLARITY, SOFTEN];
        menu_item(ui, name, self.parts.reset(name, &indices), actions);
        let name = "Reset retrigger";
        let indices = [RETRIGGER, DELAY, FADE];
        menu_item(ui, name, self.parts.reset(name, &indices), actions);
    }

    /// Do the keys of the panel: Left and Right move the phase by 5 degrees, Up and Down the
    /// softening by 5 ms, Page Up and Page Down the speed, Enter draws the present shape, Delete
    /// removes the point under the pointer. Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        self.drawing.keys(ui, actions);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            actions.extend(self.drawing.draw_this());
        }
        for (index, count, step) in [(PHASE, along, 5.0), (SOFTEN, up, 0.005)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * step * fine));
            }
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, Some(SYNC), (page, fine)));
        }
    }
}

/// The hint of the menu of the shapes.
const SHAPE_HINT: &str = "Shape: the form of the wave. Drawn: your own shape from up to 16 points. \
                          S&H and Random make a new random value in each cycle";

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Rate" => lfo_panel::RATE,
        "Phase" => "Phase: the place in the shape where the cycle starts",
        "Soften" => super::SOFTEN,
        "Delay" => {
            "Delay: the time from a note to the start of the cycle. The output is 0 before. It \
             needs Retrigger"
        }
        _ => "Fade in: the time in which the output comes in after the delay. It needs Retrigger",
    }
}
