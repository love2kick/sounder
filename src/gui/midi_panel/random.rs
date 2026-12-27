//! The panel of the random pitch: the chance of each change in semitones.

use eframe::egui::{Align2, Rect, Stroke, Ui, Vec2, pos2, vec2};
use sounder_engine::midi_effects::random::{
    CHANCE, DIRECTION, INTERVAL, LATE, MAX_RANGE, RANGE, chances,
};
use sounder_ui::handle::GRIP;

use super::{BUTTON_HEIGHT, Kind, Live, hover_in, label};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::Keys;
use crate::gui::theme::Palette;

/// The number of changes from -24 to 24 semitones.
const COUNT: usize = 2 * MAX_RANGE + 1;

/// The time in which the mark of a note goes away in seconds.
const MARK_SECONDS: f64 = 2.0;

/// The buttons of the direction with their hints.
const DIRECTIONS: [(&str, &str); 3] = [
    ("Up", "The changes go up"),
    ("Down", "The changes go down"),
    ("Both", "The changes go up or down, with the same chance"),
];

/// The panel of a random pitch.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self { parts, live }
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, interval, range) in [
            ("Octaves", 12.0, 24.0),
            ("Fifths", 7.0, 14.0),
            ("All semitones", 1.0, 12.0),
        ] {
            let changes = vec![(INTERVAL, interval), (RANGE, range)];
            let action = crate::gui::lfo_panel::edit(self.parts, name, changes);
            menu_item(ui, name, action, actions);
        }
        ui.separator();
        let name = "Reset random";
        let all = [CHANCE, RANGE, DIRECTION, INTERVAL, LATE];
        menu_item(ui, name, self.parts.reset(name, &all), actions);
    }

    /// Give the place of a change in semitones.
    fn x(axes: Axes, change: f32) -> f32 {
        axes.x((change + MAX_RANGE as f32 + 0.5) / COUNT as f32)
    }

    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes, hot: Option<usize>) {
        lfo_picture::paint_grid(ui, rect, axes, &[(0.0, ""), (0.5, ""), (1.0, "")]);
        let painter = ui.painter_at(rect);
        let accent = ui.visuals().selection.stroke.color;
        let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
        for change in [-24, -12, 0, 12, 24] {
            let x = Self::x(axes, change as f32);
            painter.vline(x, axes.rect.y_range(), Stroke::new(1.0, line));
            let align = match change {
                -24 => Align2::LEFT_TOP,
                24 => Align2::RIGHT_TOP,
                _ => Align2::CENTER_TOP,
            };
            label(
                ui,
                &painter,
                (x, rect.top() + 1.0),
                align,
                &format!("{change:+}"),
            );
        }
        // How new the last note with each change is, from 0 to 1.
        let mut marks = [0.0_f32; COUNT];
        if let Some(history) = self.live.history {
            for (input, output) in history.pairs() {
                let change = i32::from(output.pitch) - i32::from(input.pitch) + MAX_RANGE as i32;
                let part = 1.0 - ((history.clock() - output.start) / MARK_SECONDS) as f32;
                let place = usize::try_from(change).ok();
                if let Some(mark) = place.and_then(|place| marks.get_mut(place)) {
                    *mark = mark.max(part);
                }
            }
        }
        let warning = Palette::of_ui(ui).warning;
        let width = (axes.rect.width() / COUNT as f32 - 1.0).max(2.0);
        for (n, chance) in chances(&self.parts.values).into_iter().enumerate() {
            let x = Self::x(axes, n as f32 - MAX_RANGE as f32);
            // The root makes small chances visible.
            let top = axes.y(chance.sqrt());
            let bar = |top: f32| {
                let min = pos2(x - width / 2.0, top);
                Rect::from_min_max(min, pos2(x + width / 2.0, axes.rect.bottom()))
            };
            if chance > 0.0 {
                let part = if hot == Some(n) { 1.0 } else { 0.7 };
                painter.rect_filled(bar(top), 0.0, accent.gamma_multiply(part));
            }
            if marks[n] > 0.0 {
                let top = top.min(axes.rect.bottom() - 6.0);
                painter.rect_filled(bar(top), 0.0, warning.gamma_multiply(marks[n]));
            }
        }
    }
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        for (n, (name, hint)) in DIRECTIONS.into_iter().enumerate() {
            let to = n as f32;
            let look = (vec2(44.0, BUTTON_HEIGHT), name, hint);
            let state = (DIRECTION, to, self.parts.values[DIRECTION] == to);
            self.parts.switch(ui, knobs, look, state, actions);
        }
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Random picture");
        let room = Rect::from_min_max(
            rect.min + vec2(3.0, 13.0),
            rect.max - vec2(GRIP.x + 6.0, GRIP.y + 3.0),
        );
        let axes = Axes::new(room, 1.0, 0.0).within(rect);
        response.context_menu(|ui| self.menu(ui, actions));
        self.parts.turn(ui, &response, CHANCE, actions);
        let hot = hover_in(&response, room).map(|at| {
            let place = axes.part(at.x) * COUNT as f32;
            (place.max(0.0) as usize).min(COUNT - 1)
        });
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes, hot);
        }
        response.hint_with(|| {
            let change = hot.map_or_else(String::new, |n| {
                let change = n as i32 - MAX_RANGE as i32;
                let chance = chances(&self.parts.values)[n] * 100.0;
                format!("{change:+} semitones: {chance:.1} %\n")
            });
            format!(
                "{change}The chance of each change of the pitch: the bar in the middle is no \
                 change. The bars of the last notes are lit. Wheel: Chance.\nRight-click for the \
                 menu."
            )
        });
        let values = &self.parts.values;
        // With "Down" the handle is on the side of the changes.
        let side = if values[DIRECTION] == 1.0 { -1.0 } else { 1.0 };
        let chance = |y: f32| axes.value(y);
        let range = |x: f32| {
            let place = axes.part(x) * COUNT as f32 - 0.5 - MAX_RANGE as f32;
            (place * side).round()
        };
        let list = [
            LfoHandle {
                name: "Chance handle",
                text: "C",
                index: CHANCE,
                at: pos2(rect.right() - 2.0 - GRIP.x / 2.0, axes.y(values[CHANCE])),
                is_off: false,
                help: "the chance that a note gets another pitch",
                drag: Drag::Up(&chance),
            },
            LfoHandle {
                name: "Range handle",
                text: "R",
                index: RANGE,
                at: pos2(
                    Self::x(axes, side * values[RANGE]),
                    rect.bottom() - 1.0 - GRIP.y / 2.0,
                ),
                is_off: values[CHANCE] == 0.0,
                help: "the largest change of the pitch",
                drag: Drag::Along(&range),
            },
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let list = [
            (CHANCE, "Chance"),
            (RANGE, "Range"),
            (INTERVAL, "Interval"),
            (LATE, "Late"),
        ];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right change the range, Up and Down the chance, Page Up and Page Down the
    /// interval.
    fn keys(&self, _: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let parts = self.parts;
        let [along, up, page] = keys.steps;
        let fine = if keys.fine { 0.01 } else { 0.05 };
        for (index, by) in [(RANGE, along), (CHANCE, up * fine), (INTERVAL, page)] {
            if by != 0.0 {
                actions.push(parts.set(index, parts.values[index] + by));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Chance" => "Chance: how many of the notes get another pitch",
        "Range" => "Range: the largest change in semitones",
        "Interval" => {
            "Interval: the distance between two possible changes. 12 gives octaves, 1 all semitones"
        }
        _ => "Late: each note starts late by a random time up to this one. Its length stays",
    }
}
