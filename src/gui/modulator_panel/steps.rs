//! The panel of the step modulator: the values of the steps, which a person draws with one drag,
//! and the output with the swing and the glide.

use eframe::egui::{Id, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::modulator::steps::{
    GLIDE, LENGTH, RATE, RETRIGGER, STEPS, SWING, SYNC, length, output, param_of,
};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::random::LINES;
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

/// The numbers of steps that the picture can have: the least one that has all steps that play.
const COLUMNS: [usize; 3] = [8, 16, STEPS];

/// The grid of the values that a drag gives, and the one with Shift.
const GRID: (f32, f32) = (20.0, 100.0);

/// The names of the undo steps of the buttons over the picture, with their hints.
const EDITS: [(&str, f32, &str); 4] = [
    ("Left", 40.0, "Move the pattern one step to the left"),
    ("Right", 44.0, "Move the pattern one step to the right"),
    (
        "Reverse",
        60.0,
        "Play the steps from the last one to the first one",
    ),
    ("Random", 60.0, "Give each step that plays a random value"),
];

/// The panel of a step modulator.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
    /// The number of steps that play.
    length: usize,
    /// The number of steps in the picture.
    columns: usize,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        let length = length(&parts.values);
        let columns = COLUMNS.into_iter().find(|count| *count >= length);
        Self {
            parts,
            live,
            length,
            columns: columns.unwrap_or(STEPS),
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
        button_row(ui, size.x, |ui| {
            step_menu(ui, knobs, SYNC, STEP_SYNC, actions);
            for (name, width, hint) in EDITS {
                let button = eframe::egui::Button::new(name);
                if (ui.add_sized(super::button(width), button).hint(hint)).clicked() {
                    actions.extend(self.edit(name, ui.input(|i| i.time)));
                }
            }
            self.parts.large_button(ui);
        });
        let (height, lower) = super::heights(ui, self.parts, size.y);
        self.picture(ui, Vec2::new(size.x, height), actions);
        if let Some(lower) = lower {
            history::show(ui, Vec2::new(size.x, lower), self.live, -1.0, &LINES);
        }
        ui.horizontal_top(|ui| {
            let list = [
                (RATE, "Rate"),
                (LENGTH, "Length"),
                (GLIDE, "Glide"),
                (SWING, "Swing"),
            ];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            self.parts.mark(ui);
            super::named(ui, knobs, RETRIGGER, super::RETRIGGER, actions);
        });
    }

    /// Give the values of the steps that play.
    fn values(&self) -> Vec<f32> {
        let steps = 0..self.length;
        steps.map(|n| self.parts.values[param_of(n)]).collect()
    }

    /// Give the action of a button or a menu item with a name. `seed` changes from click to click.
    fn edit(&self, name: &'static str, seed: f64) -> Option<Action> {
        let mut values = self.values();
        let label = match name {
            "Left" => {
                values.rotate_left(1);
                "Shift steps left"
            }
            "Right" => {
                values.rotate_right(1);
                "Shift steps right"
            }
            "Reverse" => {
                values.reverse();
                "Reverse steps"
            }
            "Invert" => {
                values.iter_mut().for_each(|value| *value = -*value);
                "Invert steps"
            }
            "Random" => {
                let mut random = seed.to_bits() | 1;
                for value in &mut values {
                    random ^= random << 13;
                    random ^= random >> 7;
                    random ^= random << 17;
                    // The values of the grid from -1 to 1.
                    let count = 2 * GRID.0 as u64 + 1;
                    *value = (random % count) as f32 / GRID.0 - 1.0;
                }
                "Random steps"
            }
            "Double" => {
                if 2 * self.length > self.parts.infos[LENGTH].max as usize {
                    return None;
                }
                values.extend_from_within(..);
                "Double steps"
            }
            _ => {
                values.fill(0.0);
                "Set steps to 0"
            }
        };
        let mut changes = changes_of(values);
        if name == "Double" {
            changes.push((LENGTH, (2 * self.length) as f32));
        }
        lfo_panel::edit(self.parts, label, changes)
    }

    /// Give the start and the end of a step on the picture, in steps.
    fn span(&self, step: usize) -> (f32, f32) {
        let swing = self.parts.values[SWING];
        let start = |n: usize| n as f32 + if n % 2 == 1 { swing } else { 0.0 };
        (start(step), start(step + 1))
    }

    /// Give the step at a place of the picture.
    fn step_at(&self, axes: Axes, x: f32) -> usize {
        let place = axes.part(x) * self.columns as f32;
        let is_after = |step: &usize| place < self.span(*step).1;
        (0..self.columns).find(is_after).unwrap_or(self.columns - 1)
    }

    /// Give the place of a part of a step.
    fn x(&self, axes: Axes, step: usize, part: f32) -> f32 {
        let (start, end) = self.span(step);
        axes.x((start + (end - start) * part) / self.columns as f32)
    }

    /// Show the steps with all handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, clicks) = lfo_picture::area(ui, size, "Step picture");
        let axes = Axes::new(super::room_of(rect), 1.0, -1.0).within(rect);
        let id = self.parts.part_id("steps");
        let response = clicks | ui.interact(axes.rect, id, Sense::click_and_drag());
        self.draw(ui, axes, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let hover = (response.hover_pos()).filter(|at| axes.rect.contains(*at));
        let hot = hover.map(|at| self.step_at(axes, at.x));
        ui.data_mut(|d| d.insert_temp(self.hot_id(), hot));
        if let Some(step) = hot {
            super::turn(ui, self.parts, &response, param_of(step), actions);
        }
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes, hot);
        }
        response.hint_with(|| {
            let step = hot.map_or_else(String::new, |step| {
                format!("Step {}: {}\n", step + 1, self.parts.text(param_of(step)))
            });
            format!(
                "{step}Draw the values: drag over the steps. Shift: steps of 1 %. Wheel: the step \
                 under the pointer. Double-click: the value of the start. Line: the output with the glide. Dot: now.\nRight-click \
                 for the menu."
            )
        });
        let parts = self.parts;
        let rail = axes.rect;
        let most = parts.infos[LENGTH].max;
        let steps = |x: f32| (1.0 + axes.part(x) * (most - 1.0)).round();
        let speed = |x: f32| SPEED.value(parts, rail, x);
        let list = [
            LfoHandle {
                name: "Length handle",
                text: "L",
                index: LENGTH,
                at: pos2(
                    axes.x((parts.values[LENGTH] - 1.0) / (most - 1.0)),
                    rect.top() + GRIP.y / 2.0,
                ),
                is_off: false,
                help: "the number of steps that play, from 1 on the left to the most on the right",
                drag: Drag::Along(&steps),
            },
            SPEED.handle(parts, rail, rect.bottom() - GRIP.y / 2.0, &speed),
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, parts, rect, &list, actions, menu);
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot step")
    }

    /// Set the steps between the last place of the pointer and the present one. A fast drag
    /// leaves no step out.
    fn draw(&self, ui: &Ui, axes: Axes, response: &Response, actions: &mut Vec<Action>) {
        let id = self.parts.part_id("last place");
        if response.double_clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let index = param_of(self.step_at(axes, at.x));
                actions.extend(self.parts.reset("Reset step", &[index]));
            }
            return;
        }
        let is_down = response.is_pointer_button_down_on()
            && ui.input(|i| i.pointer.button_down(PointerButton::Primary));
        let at = response.interact_pointer_pos().filter(|_| is_down);
        let last = ui.data(|d| d.get_temp::<Option<(Pos2, u64)>>(id)).flatten();
        // The numbers next to the steps take no value.
        let at = at.filter(|at| last.is_some() || axes.rect.contains(*at));
        // The frame of the press is the number of the drag.
        let stroke = last.map_or_else(|| ui.ctx().cumulative_frame_nr(), |(_, stroke)| stroke);
        ui.data_mut(|d| d.insert_temp(id, at.map(|at| (at, stroke))));
        let Some(to) = at else {
            return;
        };
        let last = last.map(|(at, _)| at);
        let from = last.unwrap_or(to);
        if last == Some(to) {
            return;
        }
        let (first, final_step) = (self.step_at(axes, from.x), self.step_at(axes, to.x));
        let grid = if ui.input(|i| i.modifiers.shift) {
            GRID.1
        } else {
            GRID.0
        };
        let (low, high) = (first.min(final_step), first.max(final_step));
        let changes: Vec<(usize, f32)> = (low..=high)
            // The first step has its value from the frame before.
            .filter(|step| last.is_none() || *step != first || first == final_step)
            .map(|step| {
                let part = if first == final_step {
                    1.0
                } else {
                    (step as f32 - first as f32) / (final_step as f32 - first as f32)
                };
                let value = axes.value(from.y + (to.y - from.y) * part).clamp(-1.0, 1.0);
                (param_of(step), (value * grid).round() / grid)
            })
            .filter(|(index, value)| self.parts.values[*index] != *value)
            .collect();
        if !changes.is_empty() {
            actions.push(Action::DrawDeviceParams(self.parts.id, stroke, changes));
        }
    }

    /// Paint the grid, the bars of the steps, the output and the dot of now.
    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes, hot: Option<usize>) {
        lfo_picture::paint_grid(ui, rect, axes, &LINES);
        let painter = ui.painter_at(axes.clip());
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let values = &self.parts.values;
        let now = self.live.now.map(|point| {
            let place = point.movement.phase * self.length as f32;
            let step = (place as usize).min(self.length - 1);
            (step, place - step as f32, point.movement.lfo[0])
        });
        for step in 0..self.columns {
            let (left, right) = (self.x(axes, step, 0.0), self.x(axes, step, 1.0));
            let column = Rect::from_x_y_ranges(left..=right, axes.rect.y_range());
            let is_now = now.is_some_and(|(now, ..)| now == step);
            if is_now || hot == Some(step) {
                let part = if is_now { 0.25 } else { 0.12 };
                painter.rect_filled(column, 0.0, accent.gamma_multiply(part));
            }
            let is_beat = step % 4 == 0;
            let color = line.gamma_multiply(if is_beat { 1.0 } else { 0.5 });
            painter.vline(left, axes.rect.y_range(), Stroke::new(1.0, color));
            let color = if step < self.length {
                accent.gamma_multiply(0.45)
            } else {
                dim_color(visuals).gamma_multiply(0.35)
            };
            let (zero, y) = (axes.y(0.0), axes.y(values[param_of(step)]));
            // A value of 0 has a thin bar.
            let bar = Rect::from_x_y_ranges(
                left + 1.0..=(right - 1.0).max(left + 1.5),
                (zero.min(y) - 0.5)..=(zero.max(y) + 0.5),
            );
            painter.rect_filled(bar, 0.0, color);
        }
        let points = (0..self.length).flat_map(|step| {
            let count = (self.x(axes, step, 1.0) - self.x(axes, step, 0.0)).max(2.0) as usize;
            (0..=count).map(move |n| {
                let part = n as f32 / count as f32;
                (step, part.min(0.999_99))
            })
        });
        let points = points.map(|(step, part)| {
            let y = axes.y(output(values, step, part));
            pos2(self.x(axes, step, part), y)
        });
        painter.add(Shape::line(points.collect(), Stroke::new(1.5, accent)));
        if let Some((step, part, output)) = now {
            let at = pos2(self.x(axes, step, part), axes.y(output));
            lfo_picture::paint_dot(ui, &painter, at, 1.0);
        }
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = self.parts;
        for name in ["Double", "Invert", "Set to 0"] {
            menu_item(ui, name, self.edit(name, 0.0), actions);
        }
        ui.separator();
        let name = "Reset steps";
        let steps: Vec<usize> = (0..STEPS).map(param_of).collect();
        menu_item(ui, name, parts.reset(name, &steps), actions);
        let name = "Reset movement";
        let indices = [SYNC, RATE, LENGTH, GLIDE, SWING, RETRIGGER];
        menu_item(ui, name, parts.reset(name, &indices), actions);
    }

    /// Do the keys of the panel: Left and Right move the pattern by a step, Up and Down the value
    /// of the step under the pointer by 5 %, Page Up and Page Down the speed. Shift gives fine
    /// steps.
    pub(super) fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (self.parts, if keys.fine { 0.1 } else { 1.0 });
        if along != 0.0 {
            actions.extend(self.edit(if along < 0.0 { "Left" } else { "Right" }, 0.0));
        }
        let hot = ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()));
        if let Some(step) = hot.flatten().filter(|_| up != 0.0) {
            let index = param_of(step);
            actions.push(parts.set(index, parts.values[index] + up * fine / GRID.0));
        }
        if page != 0.0 {
            actions.push(faster(parts, RATE, Some(SYNC), (page, fine)));
        }
    }
}

/// Give the changes that store the values of the first steps.
fn changes_of(values: Vec<f32>) -> Vec<(usize, f32)> {
    let values = values.into_iter().enumerate();
    values
        .map(|(step, value)| (param_of(step), value))
        .collect()
}

/// The hint of the sync menu.
const STEP_SYNC: &str = "Sync: the length of a step in note values. Free: the knob Rate sets it";

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Rate" => "Rate: how many steps play in a second while Sync is Free",
        "Length" => "Length: the number of steps that play",
        "Glide" => {
            "Glide: the last part of each step in which the output goes to the next value. 100 % \
             takes the whole step"
        }
        _ => "Swing: each second step starts later by this part of a step",
    }
}
