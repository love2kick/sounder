//! The panel of the random modulator: its output over the last seconds with its range.

use eframe::egui::{Rect, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::modulator::random::{CHANCE, HIGH, LOW, NEW_VALUE, RATE, SMOOTH, SOFTEN, SYNC};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{Live, Speed, history};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_panel::{self, button_row, faster, step_menu};
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture;

const SPEED: Speed = Speed {
    rate: RATE,
    sync: SYNC,
};

/// The values with a line and a number.
pub(super) const LINES: [(f32, &str); 5] =
    [(0.0, "0"), (0.5, ""), (-0.5, ""), (1.0, "1"), (-1.0, "-1")];

/// The buttons over the picture: the parameter, its step, the name with the width in points, and the hint.
const BUTTONS: [(usize, f32, (&str, f32), &str); 4] = [
    (
        SMOOTH,
        0.0,
        ("Hold", 46.0),
        "The output stays at each value",
    ),
    (
        SMOOTH,
        1.0,
        ("Glide", 46.0),
        "The output goes to the next value in one step of the rate",
    ),
    (
        NEW_VALUE,
        0.0,
        ("By rate", 58.0),
        "A new value comes at the rate",
    ),
    (
        NEW_VALUE,
        1.0,
        ("By notes", 58.0),
        "A new value comes with each note of this track. The rate sets the time of the glide. A \
         track without notes (audio, return, master) has no new value",
    ),
];

/// The panel of a random modulator.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self { parts, live }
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
            for (n, (index, to, (name, width), hint)) in BUTTONS.into_iter().enumerate() {
                if n == 2 {
                    ui.add_space(6.0);
                }
                let state = (index, to, self.parts.values[index] == to);
                let look = (super::button(width), name, hint);
                self.parts.switch(ui, knobs, look, state, actions);
            }
            ui.add_space(6.0);
            step_menu(ui, knobs, SYNC, lfo_panel::SYNC, actions);
            self.parts.large_button(ui);
        });
        self.picture(ui, size, actions);
        ui.horizontal_top(|ui| {
            let list = [
                (RATE, "Rate"),
                (CHANCE, "Chance"),
                (LOW, "Low"),
                (HIGH, "High"),
                (SOFTEN, "Soften"),
            ];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
        });
    }

    /// Show the output of the last seconds with all handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Random modulator picture");
        let axes = Axes::new(super::room_of(rect), 1.0, -1.0).within(rect);
        response.context_menu(|ui| self.menu(ui, actions));
        super::turn(ui, self.parts, &response, SOFTEN, actions);
        response.hint(
            "The output over the last 5 seconds. Dashed lines: the range of the values.\n\
             Wheel: soften. Right-click for the menu.",
        );
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes);
        }
        let parts = self.parts;
        let level = |y: f32| axes.value(y);
        let speed = |x: f32| SPEED.value(parts, axes.rect, x);
        // One handle at each side: they do not cover each other at the same value.
        let [left, right] = [
            axes.rect.left() + GRIP.x / 2.0,
            rect.right() - GRIP.x / 2.0 - 1.0,
        ];
        let range = |name, text, index: usize, x: f32, help| LfoHandle {
            name,
            text,
            index,
            at: pos2(x, axes.y(parts.values[index])),
            is_off: false,
            help,
            drag: Drag::Up(&level),
        };
        let list = [
            SPEED.handle(parts, axes.rect, rect.top() + GRIP.y / 2.0, &speed),
            range(
                "Low handle",
                "L",
                LOW,
                left,
                "one end of the range of the values",
            ),
            range(
                "High handle",
                "H",
                HIGH,
                right,
                "the other end of the range",
            ),
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
    }

    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes) {
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        history::paint_seconds(ui, rect, axes);
        let line = Stroke::new(1.0, dim_color(ui.visuals()));
        for index in [LOW, HIGH] {
            let y = axes.y(self.parts.values[index]);
            let ends = [pos2(axes.rect.left(), y), pos2(axes.rect.right(), y)];
            let dashes = Shape::dashed_line(&ends, line, 4.0, 4.0);
            ui.painter_at(rect).extend(dashes);
        }
        history::paint(ui, axes, self.live, false);
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = self.parts;
        for (name, low, high) in [
            ("Full range", -1.0, 1.0),
            ("Only up", 0.0, 1.0),
            ("Only down", -1.0, 0.0),
        ] {
            let action = lfo_panel::edit(parts, name, vec![(LOW, low), (HIGH, high)]);
            menu_item(ui, name, action, actions);
        }
        ui.separator();
        let name = "Reset movement";
        let indices = [RATE, SYNC, SMOOTH, NEW_VALUE, CHANCE, LOW, HIGH, SOFTEN];
        menu_item(ui, name, parts.reset(name, &indices), actions);
    }

    /// Do the keys of the panel: Left and Right move the chance by 5 %, Up and Down the
    /// softening by 5 ms, Page Up and Page Down the speed, Enter changes between Hold and Glide.
    /// Shift gives fine steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let to = f32::from(parts.values[SMOOTH] < 0.5);
            actions.extend(lfo_panel::edit(parts, "Smooth", vec![(SMOOTH, to)]));
        }
        for (index, count, step) in [(CHANCE, along, 0.05), (SOFTEN, up, 0.005)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * step * fine));
            }
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, Some(SYNC), (page, fine)));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Rate" => "Rate: how many new values come in a second while Sync is Free",
        "Chance" => {
            "Chance: how often a new value comes. At 100 % it comes each time, else the last value \
             can stay"
        }
        "Low" => "Low: one end of the range of the values",
        "High" => "High: the other end of the range of the values",
        _ => super::SOFTEN,
    }
}
