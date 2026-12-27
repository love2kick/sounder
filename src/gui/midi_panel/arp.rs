//! The panel of the arpeggiator: the notes that the pattern plays, one column for each step, and
//! under them the values of the steps, which a person draws with one drag.

use eframe::egui::{Align2, Id, Rect, Response, Sense, Stroke, Ui, Vec2, pos2, vec2};
use sounder_engine::MidiNow;
use sounder_engine::midi_effects::arp::{
    GATE, HOLD, LENGTH, OCTAVES, PlannedStep, RATE, RETRIGGER, STEPS, STYLE, SWING, is_random,
    length, plan, tie_param, transpose_param, velocity_param,
};
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{BUTTON_HEIGHT, Kind, Live, button, hover_in, label};
use crate::gui::actions::Action;
use crate::gui::drawn_steps;
use crate::gui::info::Hint;
use crate::gui::lfo_panel::{self, step_menu};
use crate::gui::lfo_picture::{self, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::Keys;

/// The keys of the example while nobody plays: C, E and G.
const EXAMPLE: [(u8, u8); 3] = [(60, 100), (64, 100), (67, 100)];

/// The part of the height that the notes take. The rest has the values of the steps.
const NOTES_PART: f32 = 0.55;

/// The height of the row of the handles at the top in points.
const ROW: f32 = 15.0;

/// The least number of semitones of the picture of the notes.
const LEAST_SPAN: f32 = 12.0;

/// The largest transposition of a step in semitones.
const MOST_SHIFT: f32 = 24.0;

/// The value of the steps that the lower picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Lane {
    #[default]
    Velocity,
    Transpose,
    Tie,
}

impl Lane {
    const ALL: [Self; 3] = [Self::Velocity, Self::Transpose, Self::Tie];

    /// Give the name, the width of the button in points and the hint.
    fn button(self) -> (&'static str, f32, &'static str) {
        match self {
            Self::Velocity => (
                "Velocity",
                54.0,
                "Draw the velocity of the steps. A step at the bottom is a rest: it plays nothing \
                 and the next note waits",
            ),
            Self::Transpose => (
                "Transpose",
                66.0,
                "Draw how many semitones the note of each step moves up or down",
            ),
            Self::Tie => (
                "Tie",
                32.0,
                "Draw the steps that hold the note of the step before. They play no new note",
            ),
        }
    }

    /// Give the parameter of a step.
    fn param(self, step: usize) -> usize {
        match self {
            Self::Velocity => velocity_param(step),
            Self::Transpose => transpose_param(step),
            Self::Tie => tie_param(step),
        }
    }
}

/// The panel of an arpeggiator.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    now: Option<&'a MidiNow>,
    lane: Lane,
    /// The number of steps that play.
    length: usize,
    /// The number of steps in the picture.
    columns: usize,
}

/// The areas of the picture.
#[derive(Clone, Copy)]
struct Rooms {
    whole: Rect,
    notes: Rect,
    lane: Rect,
}

impl Rooms {
    fn new(whole: Rect) -> Self {
        let inner = Rect::from_min_max(
            whole.min + vec2(GRIP.x / 2.0, ROW),
            whole.max - vec2(GRIP.x / 2.0, 3.0),
        );
        let split = inner.top() + (inner.height() * NOTES_PART).round();
        Self {
            whole,
            notes: Rect::from_x_y_ranges(inner.x_range(), inner.top()..=split - 2.0),
            lane: Rect::from_x_y_ranges(inner.x_range(), split + 2.0..=inner.bottom()),
        }
    }
}

impl<'a> Panel<'a> {
    pub(super) fn new(ui: &Ui, parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        let length = length(&parts.values);
        let lane = ui.data(|d| d.get_temp(lane_id(parts))).unwrap_or_default();
        Self {
            parts,
            now: live.now,
            lane,
            length,
            columns: if length <= STEPS / 2 {
                STEPS / 2
            } else {
                STEPS
            },
        }
    }

    /// Give the step at a place of the picture.
    fn step_at(&self, room: Rect, x: f32) -> usize {
        let place = (x - room.left()) / room.width() * self.columns as f32;
        (place.max(0.0) as usize).min(self.columns - 1)
    }

    /// Give the column of a step.
    fn column(&self, room: Rect, step: usize) -> Rect {
        let x = |n: usize| room.left() + room.width() * n as f32 / self.columns as f32;
        Rect::from_x_y_ranges(x(step)..=x(step + 1), room.y_range())
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot step")
    }

    /// Set the values of the steps under the pointer. The first step of a drag tells if the drag
    /// makes ties or takes them away.
    fn draw(&self, ui: &Ui, room: Rect, response: &Response, actions: &mut Vec<Action>) {
        let step_at = |x: f32| self.step_at(room, x);
        if response.double_clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let index = self.lane.param(step_at(at.x));
                actions.extend(self.parts.reset("Reset step", &[index]));
            }
            return;
        }
        let id = self.parts.part_id("last place");
        let Some(drawn) = drawn_steps::drawn(ui, id, room, response) else {
            return;
        };
        let steps = drawn.steps(step_at);
        let tie_id = self.parts.part_id("drawn tie");
        if let Some((step, _)) = steps.first().filter(|_| drawn.starts) {
            let to = 1.0 - self.parts.values[tie_param(*step)];
            ui.data_mut(|d| d.insert_temp(tie_id, to));
        }
        let tie = ui.data(|d| d.get_temp::<f32>(tie_id)).unwrap_or(1.0);
        let fine = ui.input(|i| i.modifiers.shift);
        let value = |y: f32| {
            let part = ((room.bottom() - y) / room.height()).clamp(0.0, 1.0);
            let grid = if fine { 100.0 } else { 20.0 };
            match self.lane {
                Lane::Velocity => (part * grid).round() / grid,
                Lane::Transpose => ((2.0 * part - 1.0) * MOST_SHIFT).round(),
                Lane::Tie => tie,
            }
        };
        let changes: Vec<(usize, f32)> = (steps.into_iter())
            .map(|(step, y)| (self.lane.param(step), value(y)))
            .filter(|(index, value)| self.parts.values[*index] != *value)
            .collect();
        if !changes.is_empty() {
            actions.push(Action::DrawDeviceParams(
                self.parts.id,
                drawn.stroke,
                changes,
            ));
        }
    }

    /// Give the notes of the pattern: the ones that play, or an example. Also tell if they are
    /// only an example.
    fn plan(&self) -> (Vec<PlannedStep>, bool) {
        let values = &self.parts.values;
        let arp = self.now.and_then(|now| now.arp.as_ref());
        let steps = arp.map_or_else(
            || plan(values, &EXAMPLE, 0, self.length),
            |arp| plan(values, arp.notes.as_slice(), arp.order, self.length),
        );
        (steps, arp.is_none() || is_random(values))
    }

    /// Give the action of a change of the whole pattern, or `None` if nothing changes.
    fn edit(&self, name: &str, seed: f64) -> Option<Action> {
        let values = &self.parts.values;
        let mut steps: Vec<[f32; 3]> = (0..self.length)
            .map(|n| Lane::ALL.map(|lane| values[lane.param(n)]))
            .collect();
        let mut extra = None;
        let label = match name {
            "Left" => {
                steps.rotate_left(1);
                "Shift steps left"
            }
            "Right" => {
                steps.rotate_right(1);
                "Shift steps right"
            }
            "Reverse" => {
                steps.reverse();
                "Reverse steps"
            }
            "Double" => {
                if 2 * self.length > STEPS {
                    return None;
                }
                steps.extend_from_within(..);
                extra = Some((LENGTH, steps.len() as f32));
                "Double steps"
            }
            _ => {
                // About a fifth of the steps are rests, the others are soft or loud.
                let mut random = sounder_model::Random::new(seed.to_bits() | 1);
                for step in &mut steps {
                    let part = random.next_f64();
                    step[0] = if part < 0.2 {
                        0.0
                    } else {
                        (part * 20.0).round() as f32 / 20.0
                    };
                }
                "Random steps"
            }
        };
        let steps = steps.iter().enumerate();
        let changes = steps.flat_map(|(n, step)| {
            let values = Lane::ALL.into_iter().zip(*step);
            values.map(move |(lane, value)| (lane.param(n), value))
        });
        lfo_panel::edit(self.parts, label, changes.chain(extra).collect())
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = self.parts;
        for name in ["Left", "Right", "Reverse", "Double"] {
            menu_item(ui, name, self.edit(name, 0.0), actions);
        }
        let seed = ui.input(|i| i.time);
        menu_item(ui, "Random velocity", self.edit("Random", seed), actions);
        ui.separator();
        let name = "Reset steps";
        let steps: Vec<usize> = (0..STEPS)
            .flat_map(|n| Lane::ALL.map(|lane| lane.param(n)))
            .collect();
        menu_item(ui, name, parts.reset(name, &steps), actions);
    }

    /// Give the texts of a step for the hint.
    fn describe(&self, step: usize) -> String {
        let text = |lane: Lane| self.parts.text(lane.param(step));
        format!(
            "Step {}: velocity {}, transpose {}, tie {}\n",
            step + 1,
            text(Lane::Velocity),
            text(Lane::Transpose),
            text(Lane::Tie),
        )
    }

    /// Paint the columns, the notes and the values of the steps.
    fn paint(&self, ui: &Ui, rooms: Rooms, hot: Option<usize>) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(rooms.whole);
        let accent = visuals.selection.stroke.color;
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        painter.rect_filled(rooms.whole, 3.0, visuals.extreme_bg_color);
        let playing = self.now.and_then(|now| now.arp).map(|arp| arp.step);
        let both = Rect::from_min_max(rooms.notes.min, rooms.lane.max);
        for step in 0..self.columns {
            let column = self.column(both, step);
            let is_now = playing == Some(step);
            if is_now || hot == Some(step) {
                let part = if is_now { 0.25 } else { 0.12 };
                painter.rect_filled(column, 0.0, accent.gamma_multiply(part));
            }
            let part = if step % 4 == 0 { 1.0 } else { 0.5 };
            let edge = Stroke::new(1.0, line.gamma_multiply(part));
            painter.vline(column.left(), column.y_range(), edge);
            self.paint_value(ui, self.column(rooms.lane, step), step);
        }
        painter.hline(
            both.x_range(),
            rooms.lane.top() - 2.0,
            Stroke::new(1.0, line),
        );
        let (plan, is_example) = self.plan();
        self.paint_notes(ui, rooms.notes, &plan, is_example);
        if self.now.and_then(|now| now.arp).is_none() {
            let at = (both.right() - 3.0, rooms.notes.top());
            label(ui, &painter, at, Align2::RIGHT_TOP, "Example: C E G");
        }
    }

    fn paint_notes(&self, ui: &Ui, room: Rect, plan: &[PlannedStep], is_example: bool) {
        let painter = ui.painter_at(room);
        let pitches = plan.iter().flat_map(|step| step.notes.as_slice());
        let (low, high) = pitches.fold((127.0_f32, 0.0_f32), |(low, high), (pitch, _)| {
            (low.min(f32::from(*pitch)), high.max(f32::from(*pitch)))
        });
        let span = (high - low).max(LEAST_SPAN);
        let foot = (low + high - span) / 2.0;
        let bar = (room.height() / (span + 1.0)).clamp(3.0, 7.0);
        let y = |pitch: u8| {
            let part = (f32::from(pitch) - foot) / span;
            room.bottom() - bar / 2.0 - part * (room.height() - bar)
        };
        let gate = self.parts.values[GATE];
        let accent = ui.visuals().selection.stroke.color;
        for (n, step) in plan.iter().enumerate() {
            let column = self.column(room, n);
            let holds = plan.get(n + 1).is_some_and(|next| next.is_tie);
            let part = if holds { 1.0 } else { gate };
            let left = column.left() + if step.is_tie { 0.0 } else { 1.0 };
            let right = (column.left() + column.width() * part).max(left + 2.0);
            for (pitch, velocity) in step.notes.as_slice() {
                let strength = 0.35 + 0.65 * f32::from(*velocity) / 127.0;
                let weak = if is_example { 0.6 } else { 1.0 };
                let middle = y(*pitch);
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(left, middle - bar / 2.0),
                        pos2(right, middle + bar / 2.0),
                    ),
                    1.0,
                    accent.gamma_multiply(strength * weak),
                );
            }
        }
    }

    fn paint_value(&self, ui: &Ui, column: Rect, step: usize) {
        let visuals = ui.visuals();
        let painter = ui.painter_at(column.expand(1.0));
        let color = if step < self.length {
            visuals.selection.stroke.color.gamma_multiply(0.6)
        } else {
            dim_color(visuals).gamma_multiply(0.35)
        };
        let value = self.parts.values[self.lane.param(step)];
        let (from, to): (f32, f32) = match self.lane {
            Lane::Velocity => (0.0, value),
            Lane::Transpose => (0.5, 0.5 + value / MOST_SHIFT / 2.0),
            Lane::Tie => (0.3, if value >= 0.5 { 0.7 } else { 0.3 }),
        };
        let y = |part: f32| column.bottom() - column.height() * part;
        let bar = Rect::from_x_y_ranges(
            column.left() + 1.0..=column.right() - 1.0,
            y(from.max(to)) - 0.5..=y(from.min(to)) + 0.5,
        );
        painter.rect_filled(bar, 0.0, color);
    }
}

fn lane_id(parts: &Parts<'_>) -> Id {
    parts.part_id("lane")
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let hint = "Style: the order of the notes. Repeat plays all held notes in each step";
        step_menu(ui, knobs, STYLE, hint, actions);
        let is_on = self.parts.values[HOLD] >= 0.5;
        let hint = "Hold: the notes play on after you release the keys. The next chord takes \
                    their place. A stop of the song ends them";
        let to = f32::from(u8::from(!is_on));
        let look = (vec2(38.0, BUTTON_HEIGHT), "Hold", hint);
        (self.parts).switch(ui, knobs, look, (HOLD, to, is_on), actions);
        ui.add_space(4.0);
        for lane in Lane::ALL {
            let (name, width, hint) = lane.button();
            if button(ui, (name, width), lane == self.lane, hint) {
                ui.data_mut(|d| d.insert_temp(lane_id(self.parts), lane));
            }
        }
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, clicks) = lfo_picture::area(ui, size, "Step picture");
        let rooms = Rooms::new(rect);
        let id = self.parts.part_id("steps");
        let response = clicks | ui.interact(rooms.lane, id, Sense::click_and_drag());
        self.draw(ui, rooms.lane, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let both = Rect::from_min_max(rooms.notes.min, rooms.lane.max);
        let hot = hover_in(&response, both).map(|at| self.step_at(both, at.x));
        ui.data_mut(|d| d.insert_temp(self.hot_id(), hot));
        if let Some(step) = hot {
            (self.parts).turn(ui, &response, self.lane.param(step), actions);
        }
        if ui.is_rect_visible(rect) {
            self.paint(ui, rooms, hot);
        }
        response.hint_with(|| {
            let step = hot.map_or_else(String::new, |step| self.describe(step));
            format!(
                "{step}Top: the notes of the steps in their order. Bottom: draw the values, drag \
                 over the steps. Shift: fine steps. Wheel: the step under the pointer. \
                 Double-click: the value of the start.\nRight-click for the menu."
            )
        });
        let room = rooms.lane;
        let part = |step: f32| room.left() + room.width() * step / self.columns as f32;
        // The number of columns changes at 8 steps: the rail always has all 16.
        let steps = |x: f32| {
            let part = (x - room.left()) / room.width();
            1.0 + (part * (STEPS - 1) as f32).round()
        };
        let gate = |x: f32| (x - room.left()) / (part(1.0) - room.left());
        let most = (STEPS - 1) as f32;
        let list = [
            LfoHandle {
                name: "Steps handle",
                text: "L",
                index: LENGTH,
                at: pos2(
                    room.left() + room.width() * (self.length as f32 - 1.0) / most,
                    rect.top() + GRIP.y / 2.0,
                ),
                is_off: false,
                help: "the number of steps that play, from 1 on the left to 16 on the right",
                drag: Drag::Along(&steps),
            },
            LfoHandle {
                name: "Gate handle",
                text: "G",
                index: GATE,
                at: pos2(
                    part(self.parts.values[GATE]),
                    rooms.notes.bottom() - GRIP.y / 2.0,
                ),
                is_off: false,
                help: "the part of a step that a note plays",
                drag: Drag::Along(&gate),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let list = [
            (RATE, "Rate"),
            (OCTAVES, "Octaves"),
            (GATE, "Gate"),
            (SWING, "Swing"),
            (RETRIGGER, "Retrigger"),
            (LENGTH, "Steps"),
        ];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right move the pattern by a step, Up and Down change the step under the pointer,
    /// Page Up and Page Down the note value.
    fn keys(&self, ui: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let [along, up, page] = keys.steps;
        let parts = self.parts;
        if along != 0.0 {
            actions.extend(self.edit(if along < 0.0 { "Left" } else { "Right" }, 0.0));
        }
        let hot = ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()));
        if let Some(step) = hot.flatten().filter(|_| up != 0.0) {
            let index = self.lane.param(step);
            let by = match self.lane {
                Lane::Velocity if keys.fine => 0.01,
                Lane::Velocity => 0.05,
                Lane::Transpose | Lane::Tie => 1.0,
            };
            actions.push(parts.set(index, parts.values[index] + up * by));
        }
        if page != 0.0 {
            actions.push(parts.set(RATE, parts.values[RATE] - page));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Rate" => "Rate: the length of a step as a note value",
        "Octaves" => "Octaves: the order goes on in this many octaves",
        "Gate" => "Gate: the part of a step that a note plays",
        "Swing" => "Swing: each second step starts later by this part of a step",
        "Retrigger" => {
            "Retrigger: a new note or each beat of the song starts the order and the pattern again"
        }
        _ => "Steps: the number of steps of the pattern",
    }
}
