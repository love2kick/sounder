//! The picture of the repeats over one interval: the length, the level and the pitch of each
//! repeat, what the chance and the variation did this time, and the place of now.

use eframe::egui::{
    self, Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::RunningRepeat;
use sounder_dsp::effects::beat_repeat::{
    CHANCE, DECAY, GATE, GRID, HOLD, OFFSET, PARAMS, PITCH_DECAY, Plan, Repeat, TRIPLET, VOLUME,
};
use sounder_ui::graphs::TimeAxes;
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{Panel, RAIL};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Drag, LfoHandle, at_bottom};
use crate::gui::{small_mono, time_grid};

/// The row of the handles at the top and at the bottom of the picture in points.
const ROW: f32 = GRIP.y + 3.0;

/// The part of the height that the lane of the levels takes.
const LEVEL_PART: f32 = 0.62;

/// The top and the bottom of the lane of the levels in dB.
const LEVELS_DB: (f32, f32) = (6.0, -42.0);

/// The lowest pitch in the lane of the pitches in semitones.
const LOWEST: f32 = -24.0;

/// The most repeats that the picture paints: a gate of 1/1 with triplets of 1/32 has 48.
const MOST: usize = 64;

/// The lanes of the picture.
#[derive(Clone, Copy)]
struct Lanes {
    level: Rect,
    pitch: Rect,
}

impl Lanes {
    /// Divide the area of the picture: a row for a handle over, between and under the lanes.
    fn new(rect: Rect) -> Self {
        let room = rect.shrink2(vec2(0.0, ROW));
        let height = room.height() - ROW;
        let level = Rect::from_min_size(room.min, vec2(room.width(), height * LEVEL_PART));
        let pitch = Rect::from_min_max(pos2(room.left(), level.bottom() + ROW), room.max);
        Self { level, pitch }
    }

    fn level_y(self, gain: f32) -> f32 {
        let part = (LEVELS_DB.0 - gain_to_db(gain)) / (LEVELS_DB.0 - LEVELS_DB.1);
        self.level.top() + self.level.height() * part.clamp(0.0, 1.0)
    }

    /// Give the gain at a place. The bottom is silence.
    fn gain(self, y: f32) -> f32 {
        let part = (y - self.level.top()) / self.level.height();
        if part >= 1.0 {
            0.0
        } else {
            db_to_gain(LEVELS_DB.0 - (LEVELS_DB.0 - LEVELS_DB.1) * part)
        }
    }

    fn pitch_y(self, semitones: f32) -> f32 {
        self.pitch.top() + self.pitch.height() * (semitones / LOWEST).clamp(0.0, 1.0)
    }

    fn semitones(self, y: f32) -> f32 {
        LOWEST * (y - self.pitch.top()) / self.pitch.height()
    }
}

/// Give the place of now on the axis: repeats that began in the last interval go over its end.
fn head(place: f32, interval: f32, running: Option<RunningRepeat>) -> f32 {
    match running {
        Some(now) if now.gate.is_finite() && now.elapsed > place + 1e-3 => place + interval,
        _ => place,
    }
}

/// Give the step of the grid whose length is nearest to `beats` quarter notes.
fn nearest_grid(beats: f32, triplet: f32) -> f32 {
    let length = |step: usize| {
        let mut values = PARAMS.map(|info| info.default);
        (values[GRID], values[TRIPLET]) = (step as f32, triplet);
        Plan::new(&values).grid
    };
    let far = |step: &usize| (length(*step) / beats.max(1e-3)).ln().abs();
    let steps = 0..PARAMS[GRID].steps.len();
    let step = steps.min_by(|a, b| far(a).total_cmp(&far(b)));
    step.unwrap_or_default() as f32
}

/// Give a length of a repeat as a note value.
fn note(beats: f32) -> String {
    let unit = 4.0 / beats;
    if (unit - unit.round()).abs() < 1e-2 && (unit.round() as u32).is_power_of_two() {
        format!("1/{unit:.0}")
    } else {
        // A triplet has two thirds of its note.
        format!("1/{:.0} T", 4.0 / (beats * 1.5))
    }
}

impl Panel<'_> {
    /// Show the picture of the repeats and the rail of the chance.
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = RAIL.y;
            self.repeats(ui, size - vec2(RAIL.x + RAIL.y, 0.0), actions);
            self.chance_rail(ui, vec2(RAIL.x, size.y), actions);
        });
    }

    fn repeats(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plan = &self.plan;
        let wanted = plan.interval.max(plan.start + plan.gate.max(plan.grid));
        let span = time_grid::held_span(ui, self.parts.part_id("span"), wanted);
        // A quarter note counts as a second: the grid is in notes.
        let (response, axes) = time_grid::show(ui, size, span, Some(60.0));
        response.widget_info(|| {
            let text = "Beat repeat time picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        self.turn_chance(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "One interval with the repeats. Upper boxes: the length and the level of each repeat, \
             the first one is the recorded part. Lower steps: the pitch. Strong boxes: what plays \
             now, also with a variation. Vertical line: now.\nDrag the handles: O offset, L \
             length of a repeat, G gate, V volume, D decay, P pitch decay. Wheel: chance. \
             Right-click for the menu.",
        );
        let lanes = Lanes::new(axes.rect);
        if ui.is_rect_visible(axes.rect) {
            self.paint(ui, &axes, lanes);
        }
        self.time_handles(ui, &axes, lanes, actions);
    }

    fn paint(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes) {
        let plan = &self.plan;
        let painter = ui.painter_at(axes.rect);
        let visuals = ui.visuals();
        let (accent, quiet) = (visuals.selection.stroke.color, dim_color(visuals));
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        painter.hline(axes.rect.x_range(), lanes.level_y(1.0), line);
        painter.hline(axes.rect.x_range(), lanes.pitch_y(0.0), line);
        if plan.interval < axes.seconds {
            // The next interval starts here.
            let x = axes.x(plan.interval);
            painter.vline(x, axes.rect.y_range(), Stroke::new(1.0, quiet));
        }
        let running = self.now.and_then(|now| now.running);
        // While other repeats play, or none by chance, the plan is weak.
        let is_plan = self.now.is_none_or(|now| match now.running {
            Some(_) => false,
            None => now.draw.is_none_or(|draw| draw < self.parts.values[CHANCE]),
        });
        let boxes = Boxes {
            painter: &painter,
            axes,
            lanes,
        };
        let color = accent.gamma_multiply(if is_plan { 0.6 } else { 0.25 });
        for repeat in plan.repeats(MOST) {
            boxes.paint(plan.start, &repeat, color, false);
        }
        let Some(now) = self.now else {
            return;
        };
        let head = head(now.place, plan.interval, running);
        if let Some(running) = running {
            let first = head - running.elapsed;
            let gate = if running.gate.is_finite() {
                running.gate
            } else {
                running.elapsed + running.grid
            };
            let mut heard = *plan;
            (heard.grid, heard.gate) = (running.grid, gate);
            let number = (running.elapsed / running.grid) as usize;
            // Hold can have many repeats: only the ones in the picture.
            let skipped = ((-first).max(0.0) / running.grid) as usize;
            for repeat in heard.repeats(skipped + 4 * MOST).skip(skipped) {
                boxes.paint(first, &repeat, accent, repeat.number == number);
            }
        }
        let strong = Stroke::new(1.0, visuals.strong_text_color());
        painter.vline(axes.x(head), axes.rect.y_range(), strong);
        if let Some(text) = self.story() {
            let at = axes.rect.right_top() + vec2(-4.0, 3.0);
            let font = small_mono(ui.style());
            painter.text(at, Align2::RIGHT_TOP, text, font, visuals.text_color());
        }
    }

    /// Tell what plays: Hold, a repeat of another length, or nothing by chance.
    fn story(&self) -> Option<String> {
        let now = self.now?;
        match now.running {
            Some(running) if !running.gate.is_finite() => {
                Some(format!("Hold {}", note(running.grid)))
            }
            Some(running) if (running.grid / self.plan.grid - 1.0).abs() > 0.01 => {
                Some(format!("Variation {}", note(running.grid)))
            }
            Some(_) => None,
            None => {
                let is_skipped = now.draw? >= self.parts.values[CHANCE];
                is_skipped.then(|| "No repeats this time".to_owned())
            }
        }
    }

    fn time_handles(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes, actions: &mut Vec<Action>) {
        let (plan, values) = (&self.plan, &self.parts.values);
        let rect = axes.rect;
        let one = plan.start + plan.grid;
        let has_repeat = plan.gate > plan.grid * 1.001;
        let repeat_x = axes
            .x(one + plan.grid * 0.5)
            .max(axes.x(one) + GRIP.x * 0.6);
        // A long offset in a short interval keeps its full intervals.
        let full = values[OFFSET] * 0.25 - plan.start;
        let offset = |x: f32| ((axes.seconds_at(x) + full) * 4.0).round();
        let grid = |x: f32| nearest_grid(axes.seconds_at(x) - plan.start, values[TRIPLET]);
        let gate = |x: f32| ((axes.seconds_at(x) - plan.start) * 4.0).round();
        let volume = |y: f32| gain_to_db(lanes.gain(y)).max(PARAMS[VOLUME].min);
        let decay = |y: f32| 1.0 - lanes.gain(y) / db_to_gain(values[VOLUME]);
        let pitch = |y: f32| -lanes.semitones(y);
        let middle = (lanes.level.bottom() + lanes.pitch.top()) / 2.0;
        let list = [
            LfoHandle {
                name: "Repeat offset handle",
                text: "O",
                index: OFFSET,
                at: pos2(axes.x(plan.start), rect.top() + GRIP.y / 2.0),
                is_off: self.is_on(HOLD),
                help: "where the repeats start in the interval",
                drag: Drag::Along(&offset),
            },
            LfoHandle {
                name: "Repeat gate handle",
                text: "G",
                index: GATE,
                at: at_bottom(rect, axes.x(plan.start + plan.gate)),
                is_off: self.is_on(HOLD),
                help: "the end of the last repeat",
                drag: Drag::Along(&gate),
            },
            LfoHandle {
                name: "Repeat length handle",
                text: "L",
                index: GRID,
                at: pos2(axes.x(one), middle),
                is_off: false,
                help: "the length of the recorded part and of each repeat",
                drag: Drag::Along(&grid),
            },
            LfoHandle {
                name: "Repeat pitch handle",
                text: "P",
                index: PITCH_DECAY,
                at: pos2(repeat_x, lanes.pitch_y(-values[PITCH_DECAY])),
                is_off: !has_repeat,
                help: "how much lower each repeat is",
                drag: Drag::Up(&pitch),
            },
            LfoHandle {
                name: "Repeat decay handle",
                text: "D",
                index: DECAY,
                at: pos2(repeat_x, lanes.level_y(plan.gain(1))),
                is_off: !has_repeat,
                help: "how much quieter each repeat is",
                drag: Drag::Up(&decay),
            },
            LfoHandle {
                name: "Repeat volume handle",
                text: "V",
                index: VOLUME,
                at: pos2(
                    rect.left() + GRIP.x / 2.0,
                    lanes.level_y(db_to_gain(values[VOLUME])),
                ),
                is_off: !has_repeat,
                help: "the level of the repeats",
                drag: Drag::Up(&volume),
            },
        ];
        lfo_picture::handles(ui, &self.parts, rect, &list, actions, |ui, actions| {
            self.menu(ui, actions);
        });
    }

    /// Show the chance as a bar with the random value of this interval.
    fn chance_rail(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Beat repeat chance picture");
        self.turn_chance(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The chance of the repeats. Dot: the random number of this interval. Under the top of \
             the bar the repeats play, over it they do not.\nWheel: chance. Right-click for the \
             menu.",
        );
        let chance = self.parts.values[CHANCE];
        let room = rect.shrink2(GRIP / 2.0 + vec2(0.0, 1.0));
        let y = |part: f32| room.bottom() - room.height() * part;
        let at = pos2(rect.center().x, y(chance));
        if ui.is_rect_visible(rect) {
            let painter = ui.painter_at(rect);
            let visuals = ui.visuals();
            painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
            let accent = visuals.selection.stroke.color;
            let bar = Rect::from_min_max(pos2(rect.left(), at.y), rect.max);
            painter.rect_filled(bar, 3.0, accent.gamma_multiply(0.25));
            if let Some(draw) = self.now.and_then(|now| now.draw) {
                // At the left edge: the handle does not cover it.
                let dot = pos2(rect.left() + lfo_picture::DOT + 0.5, y(draw));
                lfo_picture::paint_dot(ui, &painter, dot, 1.0);
            }
        }
        let value = |y: f32| (room.bottom() - y) / room.height();
        let handle = LfoHandle {
            name: "Repeat chance handle",
            text: "C",
            index: CHANCE,
            at,
            is_off: self.is_on(HOLD),
            help: "how often the repeats play",
            drag: Drag::Up(&value),
        };
        lfo_picture::handles(ui, &self.parts, rect, &[handle], actions, |ui, actions| {
            self.menu(ui, actions);
        });
    }
}

/// The painter of the repeats.
struct Boxes<'a> {
    painter: &'a Painter,
    axes: &'a TimeAxes,
    lanes: Lanes,
}

impl Boxes<'_> {
    /// Paint a repeat of the repeats that begin at `first`. The recorded part has only a frame:
    /// it is the input.
    fn paint(&self, first: f32, repeat: &Repeat, color: Color32, is_now: bool) {
        let [from, to] = [repeat.beats.0, repeat.beats.1].map(|beats| self.axes.x(first + beats));
        if to <= self.axes.rect.left()
            || from >= self.axes.rect.right()
            || first + repeat.beats.1 <= 0.0
        {
            return;
        }
        // A thin space between two boxes.
        let to = (to - 1.0).max(from + 1.0);
        let level = self.lanes.level;
        let top: Pos2 = pos2(from, self.lanes.level_y(repeat.gain));
        let area = Rect::from_min_max(top, pos2(to, level.bottom()));
        if repeat.number > 0 && repeat.gain > db_to_gain(LEVELS_DB.1) {
            let fill = color.gamma_multiply(if is_now { 0.8 } else { 0.35 });
            self.painter.rect_filled(area, 0.0, fill);
        }
        let edge = Stroke::new(1.0, color);
        self.painter
            .rect_stroke(area, 0.0, edge, StrokeKind::Inside);
        let y = self.lanes.pitch_y(repeat.semitones);
        let width = if is_now { 3.0 } else { 1.5 };
        self.painter.hline(from..=to, y, Stroke::new(width, color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_of_the_length_finds_a_grid() {
        for (step, beats) in [0.125, 0.25, 0.5, 1.0, 2.0].into_iter().enumerate() {
            assert_eq!(nearest_grid(beats * 1.2, 0.0), step as f32);
            assert_eq!(nearest_grid(beats * 0.8, 1.0), step as f32);
        }
        assert_eq!([0.125, 0.5, 2.0].map(note), ["1/32", "1/8", "1/2"]);
        assert_eq!([1.0 / 6.0, 2.0 / 3.0].map(note), ["1/16 T", "1/4 T"]);
    }

    #[test]
    fn the_lanes_find_the_value_of_a_place() {
        let lanes = Lanes::new(Rect::from_min_size(pos2(5.0, 9.0), vec2(300.0, 160.0)));
        for gain in [0.05, 0.5, 1.0, 1.9] {
            assert!((lanes.gain(lanes.level_y(gain)) - gain).abs() < 1e-3);
        }
        assert_eq!(lanes.gain(lanes.level_y(0.0)), 0.0);
        assert!((lanes.semitones(lanes.pitch_y(-7.0)) + 7.0).abs() < 1e-3);
    }

    /// The repeats of the last interval go over its end, but Hold goes round.
    #[test]
    fn the_place_of_now_belongs_to_its_repeats() {
        let running = |gate, elapsed| {
            Some(RunningRepeat {
                grid: 0.5,
                gate,
                elapsed,
            })
        };
        assert_eq!(head(1.0, 4.0, None), 1.0);
        assert_eq!(head(1.0, 4.0, running(2.0, 0.5)), 1.0);
        assert_eq!(head(1.0, 4.0, running(4.0, 3.0)), 5.0);
        assert_eq!(head(1.0, 4.0, running(f32::INFINITY, 30.0)), 1.0);
    }
}
